#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use core_sim::data::pure_int_json::{PureIntJsonValue, parse_pure_int_json};
use image::{ImageFormat, RgbaImage};

use super::procedural_vox_gen::{
    BakeEntitySpec, EMISSIVE_PALETTE_MAX, EMISSIVE_PALETTE_MIN, InfantryPaperDollProfile,
    LoadedPalettes, METALLIC_PALETTE_MAX, METALLIC_PALETTE_MIN, RigMicroVoxel,
    assemble_modular_infantry_voxels, evaluate_posed_voxel_int,
    extract_infantry_rig_voxels_from_vox, is_team_color_index, load_bake_entity_specs,
    load_or_synthesize_entity_vox, rotate_2d_lut, synthesize_infantry_vox_file, wrap_cdeg_i16,
};
use super::vox_format::{VoxFile, VoxMatlType};

/// Tactically tinted `1px` dark outer silhouette outline helper (`SPEC.md` §3.1):
/// derived per-pixel from the adjacent solid pixel (~25-31% luminance with slight cool bias,
/// clamped dark enough for crisp silhouette separation across all biomes).
#[inline]
pub fn compute_tactical_outline_rgba(adj_rgb: [u8; 3]) -> [u8; 4] {
    let r = ((adj_rgb[0] as u32 * 25) / 100).clamp(10, 48) as u8;
    let g = ((adj_rgb[1] as u32 * 27) / 100).clamp(12, 52) as u8;
    let b = (((adj_rgb[2] as u32 * 31) / 100) + 5).clamp(16, 60) as u8;
    [r, g, b, 0xFF]
}

/// Compression-safe neutral View-Space normal `(128, 128, 255, 255)` -> `(0, 0, +1)` for transparent pixels.
pub const NEUTRAL_NORMAL_RGBA: [u8; 4] = [128, 128, 255, 255];

/// Canonical `2048x2` lossless `FORMAT_RGBA8` `FrameRect LUT` dimensions (`16 KiB` exact).
pub const LUT_WIDTH: u32 = 2_048;
pub const LUT_HEIGHT: u32 = 2;

/// Shelf-packer inter-frame transparent padding (`2 px` mandatory per `SPEC.md` §3.1).
pub const SHELF_PADDING_PX: u16 = 2;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FrameRectLutEntry {
    pub atlas_x_px: u16,
    pub atlas_y_px: u16,
    pub width_px: u8,
    pub height_px: u8,
    pub pivot_offset_x_px: i8,
    pub pivot_offset_y_px: i8,
}

#[derive(Clone, Debug)]
pub struct BakedFrameSprite {
    pub width_px: u8,
    pub height_px: u8,
    pub pivot_offset_x_px: i8,
    pub pivot_offset_y_px: i8,
    pub diffuse_rgba: Vec<u8>,
    pub normal_rgba: Vec<u8>,
    pub mask_rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct BakedPixelAtlasBundle {
    pub atlas_id: String,
    pub atlas_width: u32,
    pub atlas_height: u32,
    pub frame_count: u16,
    pub diffuse_rgba: Vec<u8>,
    pub normal_rgba: Vec<u8>,
    pub mask_rgba: Vec<u8>,
    /// Exact `2048x2` `FORMAT_RGBA8` (`16,384` bytes).
    pub frame_rect_lut_rgba: Vec<u8>,
    pub entries: Vec<FrameRectLutEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RaycasterError {
    InfantryFrameBoundsOverflow {
        clip_idx: u8,
        dir_8: u8,
        keyframe_idx: u8,
        span_u_px: i32,
        span_v_px: i32,
    },
    FrameBoundsClipped {
        entity_id: String,
        branch: String,
        dir: String,
        px: i32,
        py: i32,
        frame_w: u8,
        frame_h: u8,
    },
    ShelfOverflow {
        atlas_id: String,
        atlas_width: u32,
        atlas_height: u32,
        failed_frame_idx: usize,
    },
    FrameCountExceeds11BitCap {
        atlas_id: String,
        count: usize,
    },
    IoOrCodec(String),
}

impl std::fmt::Display for RaycasterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InfantryFrameBoundsOverflow {
                clip_idx,
                dir_8,
                keyframe_idx,
                span_u_px,
                span_v_px,
            } => write!(
                f,
                "infantry frame bounds overflow (clip={clip_idx}, dir={dir_8}, kf={keyframe_idx}): span=({span_u_px}, {span_v_px}) > (20, 20)"
            ),
            Self::FrameBoundsClipped {
                entity_id,
                branch,
                dir,
                px,
                py,
                frame_w,
                frame_h,
            } => write!(
                f,
                "voxel bounds clipped for entity='{entity_id}' branch='{branch}' dir='{dir}': projected pixel ({px}, {py}) outside [1..{}]x[1..{}] in {frame_w}x{frame_h} frame (1px dark silhouette outline requires >=1px margin)",
                frame_w.saturating_sub(2),
                frame_h.saturating_sub(2),
            ),
            Self::ShelfOverflow {
                atlas_id,
                atlas_width,
                atlas_height,
                failed_frame_idx,
            } => write!(
                f,
                "shelf overflow in '{atlas_id}' ({atlas_width}x{atlas_height}) at frame {failed_frame_idx}"
            ),
            Self::FrameCountExceeds11BitCap { atlas_id, count } => write!(
                f,
                "'{atlas_id}' frame count {count} exceeds 2048 FP16 11-bit LUT cap"
            ),
            Self::IoOrCodec(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for RaycasterError {}

#[derive(Copy, Clone, Debug)]
pub struct VoxelHitSample {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub color_index: u8,
}

#[derive(Copy, Clone, Debug)]
struct HitPixel {
    depth_key: i32,
    vx: i32,
    vy: i32,
    vz: i32,
    color_index: u8,
}

/// Exact rational `30.00 deg` pitch / `45.00 deg` azimuth `2:1` dimetric micro-voxel projection (`1 vox = 10 cm`):
/// `u_px = round(0.8 * (x_rot - y_rot))`, `dv_down_px = round(0.4 * (x_rot + y_rot) - 0.8 * z_rot)`,
/// `depth_key = 3 * (x_rot + y_rot) + 2 * z_rot` (`+Z_view` toward camera, ray `(-1, -1, -1)`).
#[inline]
pub const fn project_micro_voxel_dimetric(x_rot: i32, y_rot: i32, z_rot: i32) -> (i32, i32, i32) {
    let num_u = 4 * (x_rot - y_rot);
    let u_px = div_round_5(num_u);
    let num_dv = 2 * (x_rot + y_rot) - 4 * z_rot;
    let dv_down_px = div_round_5(num_dv);
    let depth_key = 3 * (x_rot + y_rot) + 2 * z_rot;
    (u_px, dv_down_px, depth_key)
}

#[inline]
const fn div_round_5(n: i32) -> i32 {
    (n + 2).div_euclid(5)
}

/// Resolves `.vox` `RGBA[color_index - 1]` + `MATL` properties for `(Diffuse, Mask.R/G/B)`.
/// Reserved TeamColor indices `240..=247` strictly yield neutral shaded grayscale luminance (`R == G == B`)
/// in `Diffuse` and `Mask.R = 255` so 4x4 block compression never bleeds magenta!
pub fn resolve_vox_material_channels(vox: &VoxFile, color_index: u8) -> ([u8; 3], u8, u8, u8) {
    let rgba = vox.rgba_for_color_index(color_index);
    if is_team_color_index(color_index) {
        let lum = rgba[0].max(rgba[1]).max(rgba[2]);
        return ([lum, lum, lum], 255, 0, 28);
    }

    let mat = vox.material_for_color_index(color_index);
    let emit_g = if mat.matl_type == VoxMatlType::Emit
        || mat.emit_milli > 0
        || (EMISSIVE_PALETTE_MIN..=EMISSIVE_PALETTE_MAX).contains(&color_index)
    {
        if mat.emit_milli > 0 {
            ((mat.emit_milli as u32 * 255) / 1000).clamp(128, 255) as u8
        } else {
            255
        }
    } else {
        0
    };

    let metal_b = if emit_g > 0 {
        0
    } else if mat.matl_type == VoxMatlType::Metal
        || mat.metal_milli > 0
        || (METALLIC_PALETTE_MIN..=METALLIC_PALETTE_MAX).contains(&color_index)
    {
        if mat.metal_milli > 0 {
            ((mat.metal_milli as u32 * 255) / 1000).clamp(180, 255) as u8
        } else {
            224
        }
    } else {
        24
    };

    ([rgba[0], rgba[1], rgba[2]], 0, emit_g, metal_b)
}

enum VoxelOccupancy {
    Dense {
        min_x: i32,
        min_y: i32,
        min_z: i32,
        sx: usize,
        sy: usize,
        sz: usize,
        cells: Vec<u8>,
    },
    Sparse(BTreeMap<(i16, i16, i16), u8>),
}

impl VoxelOccupancy {
    fn from_samples(voxels: &[VoxelHitSample]) -> Self {
        if voxels.is_empty() {
            return Self::Sparse(BTreeMap::new());
        }
        let mut min_x = i32::MAX;
        let mut max_x = i32::MIN;
        let mut min_y = i32::MAX;
        let mut max_y = i32::MIN;
        let mut min_z = i32::MAX;
        let mut max_z = i32::MIN;
        for v in voxels {
            min_x = min_x.min(v.x);
            max_x = max_x.max(v.x);
            min_y = min_y.min(v.y);
            max_y = max_y.max(v.y);
            min_z = min_z.min(v.z);
            max_z = max_z.max(v.z);
        }
        let sx = (max_x - min_x + 1) as i64;
        let sy = (max_y - min_y + 1) as i64;
        let sz = (max_z - min_z + 1) as i64;
        let vol = sx.saturating_mul(sy).saturating_mul(sz);
        if vol > 0 && vol <= 2_000_000 {
            let sx_u = sx as usize;
            let sy_u = sy as usize;
            let sz_u = sz as usize;
            let mut cells = vec![0_u8; vol as usize];
            for v in voxels {
                let lx = (v.x - min_x) as usize;
                let ly = (v.y - min_y) as usize;
                let lz = (v.z - min_z) as usize;
                cells[(lz * sy_u + ly) * sx_u + lx] = v.color_index;
            }
            Self::Dense {
                min_x,
                min_y,
                min_z,
                sx: sx_u,
                sy: sy_u,
                sz: sz_u,
                cells,
            }
        } else {
            let mut map = BTreeMap::new();
            for v in voxels {
                map.insert((v.x as i16, v.y as i16, v.z as i16), v.color_index);
            }
            Self::Sparse(map)
        }
    }

    #[inline]
    fn get(&self, vx: i32, vy: i32, vz: i32) -> Option<u8> {
        match self {
            Self::Dense {
                min_x,
                min_y,
                min_z,
                sx,
                sy,
                sz,
                cells,
            } => {
                let lx = vx - *min_x;
                let ly = vy - *min_y;
                let lz = vz - *min_z;
                if lx < 0 || ly < 0 || lz < 0 {
                    return None;
                }
                let (lx, ly, lz) = (lx as usize, ly as usize, lz as usize);
                if lx >= *sx || ly >= *sy || lz >= *sz {
                    return None;
                }
                let c = cells[(lz * *sy + ly) * *sx + lx];
                if c == 0 { None } else { Some(c) }
            }
            Self::Sparse(map) => map.get(&(vx as i16, vy as i16, vz as i16)).copied(),
        }
    }
}

/// Raycasts `voxels` into `(frame_w, frame_h)` around `(origin_x_px, origin_y_px)` producing
/// `Diffuse` (`1px` tactically tinted dark outline), `3x3x3` View-Space Bevel `Normal`, and `Lossless RGBA8 Mask`.
pub fn rasterize_voxels_to_sprite_frame(
    vox: &VoxFile,
    voxels: &[VoxelHitSample],
    frame_w: u8,
    frame_h: u8,
    origin_x_px: i32,
    origin_y_px: i32,
) -> BakedFrameSprite {
    let w = frame_w as usize;
    let h = frame_h as usize;
    let px_count = w * h;

    let mut hit_buf: Vec<Option<HitPixel>> = vec![None; px_count];
    let occupied = VoxelOccupancy::from_samples(voxels);

    for v in voxels {
        let (du, dv_down, depth_key) = project_micro_voxel_dimetric(v.x, v.y, v.z);
        let px = origin_x_px + du;
        let py = origin_y_px + dv_down;
        if px >= 1 && px < (w as i32 - 1) && py >= 1 && py < (h as i32 - 1) {
            let idx = (py as usize) * w + (px as usize);
            let replace = match hit_buf[idx] {
                None => true,
                Some(prev) => depth_key >= prev.depth_key,
            };
            if replace {
                hit_buf[idx] = Some(HitPixel {
                    depth_key,
                    vx: v.x,
                    vy: v.y,
                    vz: v.z,
                    color_index: v.color_index,
                });
            }
        }
    }

    let mut diffuse_rgba = vec![0_u8; px_count * 4];
    let mut normal_rgba = vec![0_u8; px_count * 4];
    let mut mask_rgba = vec![0_u8; px_count * 4];

    for i in 0..px_count {
        normal_rgba[i * 4..i * 4 + 4].copy_from_slice(&NEUTRAL_NORMAL_RGBA);
    }

    for (idx, hit_opt) in hit_buf.iter().enumerate() {
        let Some(hit) = *hit_opt else {
            continue;
        };
        let (base_rgb, team_r, emit_g, metal_b) =
            resolve_vox_material_channels(vox, hit.color_index);
        let is_team = team_r == 255;
        let is_emit = emit_g > 0;
        let is_metal = metal_b >= 160;

        let (bevel_n_rgba, lit_rgb, ao_u8) = compute_voxel_lighting_and_normal_int(
            &occupied,
            hit.vx,
            hit.vy,
            hit.vz,
            hit.color_index,
            base_rgb,
            is_team,
            is_emit,
            is_metal,
        );

        let p = idx * 4;
        diffuse_rgba[p] = lit_rgb[0];
        diffuse_rgba[p + 1] = lit_rgb[1];
        diffuse_rgba[p + 2] = lit_rgb[2];
        diffuse_rgba[p + 3] = 255;

        normal_rgba[p..p + 4].copy_from_slice(&bevel_n_rgba);

        mask_rgba[p] = team_r;
        mask_rgba[p + 1] = emit_g;
        mask_rgba[p + 2] = metal_b;
        mask_rgba[p + 3] = ao_u8;
    }

    // `1px` tactically tinted dark outer silhouette outline derived from adjacent solid pixel, `Mask = (0, 0, 0, 255)`
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            if hit_buf[idx].is_some() {
                continue;
            }
            let neighbors = [
                if x > 0 {
                    hit_buf[idx - 1].map(|h| (idx - 1, h.depth_key))
                } else {
                    None
                },
                if x + 1 < w {
                    hit_buf[idx + 1].map(|h| (idx + 1, h.depth_key))
                } else {
                    None
                },
                if y > 0 {
                    hit_buf[idx - w].map(|h| (idx - w, h.depth_key))
                } else {
                    None
                },
                if y + 1 < h {
                    hit_buf[idx + w].map(|h| (idx + w, h.depth_key))
                } else {
                    None
                },
            ];
            let mut best_neighbor: Option<(usize, i32)> = None;
            for n in neighbors.into_iter().flatten() {
                if best_neighbor.is_none_or(|b| n.1 > b.1) {
                    best_neighbor = Some(n);
                }
            }
            if let Some((n_idx, _)) = best_neighbor {
                let np = n_idx * 4;
                let adj_rgb = [diffuse_rgba[np], diffuse_rgba[np + 1], diffuse_rgba[np + 2]];
                let outline = compute_tactical_outline_rgba(adj_rgb);
                let p = idx * 4;
                diffuse_rgba[p..p + 4].copy_from_slice(&outline);
                normal_rgba[p..p + 4].copy_from_slice(&NEUTRAL_NORMAL_RGBA);
                mask_rgba[p..p + 4].copy_from_slice(&[0, 0, 0, 255]);
            }
        }
    }

    let center_x = (frame_w as i32) / 2;
    let center_y = (frame_h as i32) / 2;
    let pivot_offset_x_px = (origin_x_px - center_x).clamp(-128, 127) as i8;
    let pivot_offset_y_px = (origin_y_px - center_y).clamp(-128, 127) as i8;

    BakedFrameSprite {
        width_px: frame_w,
        height_px: frame_h,
        pivot_offset_x_px,
        pivot_offset_y_px,
        diffuse_rgba,
        normal_rgba,
        mask_rgba,
    }
}

#[inline]
const fn isqrt_u64(n: u64) -> u64 {
    if n == 0 {
        return 0;
    }
    let shift = (64 - n.leading_zeros()).div_ceil(2);
    let mut x = if shift >= 32 {
        u32::MAX as u64 + 1
    } else {
        1_u64 << shift
    };
    loop {
        let next = (x + n / x) >> 1;
        if next >= x {
            return x;
        }
        x = next;
    }
}

/// Pure integer-math View-Space bevel normal + multi-radius 3D cavity/hemisphere AO
/// + contact shadow (`z == 0` and under turrets/overhangs) + bevel specular + panel crevice darkening.
#[allow(clippy::too_many_arguments)]
fn compute_voxel_lighting_and_normal_int(
    occupied: &VoxelOccupancy,
    vx: i32,
    vy: i32,
    vz: i32,
    color_index: u8,
    base_rgb: [u8; 3],
    is_team: bool,
    is_emit: bool,
    is_metal: bool,
) -> ([u8; 4], [u8; 3], u8) {
    let mut gx: i32 = 0;
    let mut gy: i32 = 0;
    let mut gz: i32 = 0;
    let mut r1_upper_occ: i32 = 0;
    let mut r1_total_occ: i32 = 0;
    let mut diff_neighbors: i32 = 0;
    let mut open_x = true;
    let mut open_y = true;
    let mut open_z = true;

    for dz in -1_i32..=1 {
        for dy in -1_i32..=1 {
            for dx in -1_i32..=1 {
                if dx == 0 && dy == 0 && dz == 0 {
                    continue;
                }
                if let Some(n_ci) = occupied.get(vx + dx, vy + dy, vz + dz) {
                    r1_total_occ += 1;
                    let manhattan = dx.abs() + dy.abs() + dz.abs();
                    if manhattan == 1 {
                        if dx == 1 {
                            open_x = false;
                        } else if dy == 1 {
                            open_y = false;
                        } else if dz == 1 {
                            open_z = false;
                        }
                        if n_ci != color_index {
                            diff_neighbors += 1;
                        }
                    }
                    if dz >= 0 && (dx + dy + dz) > 0 {
                        let w = match manhattan {
                            1 => 12,
                            2 => 7,
                            _ => 4,
                        };
                        r1_upper_occ += w;
                    }
                } else {
                    gx += dx;
                    gy += dy;
                    gz += dz;
                }
            }
        }
    }

    let (fx, fy, fz): (i32, i32, i32) = if open_z && !open_x && !open_y {
        (0, 0, 400)
    } else if open_x && !open_z && !open_y {
        (400, 0, 0)
    } else if open_y && !open_z && !open_x {
        (0, 400, 0)
    } else {
        (
            if open_x { 300 } else { 0 },
            if open_y { 300 } else { 0 },
            if open_z { 350 } else { 100 },
        )
    };

    // Radius-2 upper/front hemisphere cavity probes (16 deterministic offsets)
    const R2_HEMI_OFFSETS: [(i32, i32, i32); 16] = [
        (0, 0, 2),
        (2, 0, 0),
        (0, 2, 0),
        (1, 0, 2),
        (0, 1, 2),
        (2, 0, 1),
        (0, 2, 1),
        (2, 1, 0),
        (1, 2, 0),
        (1, 1, 2),
        (2, 1, 1),
        (1, 2, 1),
        (-1, 0, 2),
        (0, -1, 2),
        (2, -1, 1),
        (-1, 2, 1),
    ];
    let mut r2_occ: i32 = 0;
    for &(dx, dy, dz) in &R2_HEMI_OFFSETS {
        if occupied.get(vx + dx, vy + dy, vz + dz).is_some() {
            r2_occ += 1;
        }
    }

    // Contact shadow at z==0..=1 and under turrets / roof overhangs (air gap directly above + solid 2..=6 above)
    let ground_contact_penalty: i32 = if vz <= 0 {
        44
    } else if vz == 1 {
        14
    } else {
        0
    };

    let mut overhang_penalty: i32 = 0;
    if open_z {
        for dz in 2_i32..=6 {
            let under_above = occupied.get(vx, vy, vz + dz).is_some()
                || occupied.get(vx + 1, vy, vz + dz).is_some()
                || occupied.get(vx, vy + 1, vz + dz).is_some();
            if under_above {
                overhang_penalty = match dz {
                    2 => 52,
                    3 => 40,
                    4 => 30,
                    5 => 20,
                    _ => 12,
                };
                break;
            }
        }
    }

    let r1_cavity_penalty = (r1_total_occ - 12).max(0) * 3;
    let ao_penalty = (r1_upper_occ * 2 / 3)
        + (r2_occ * 3).min(42)
        + r1_cavity_penalty
        + ground_contact_penalty
        + overhang_penalty;
    let ao_u8 = (255 - ao_penalty).clamp(88, 255) as u8;

    // 3x3x3 Bevel Normal transformed into View Space in Q12 (4096 = 1.0)
    let nx = fx + gx * 38;
    let ny = fy + gy * 38;
    let nz = fz + gz * 38;

    // Q12 projection constants: 1/sqrt(2)=2896, sqrt(3)/2=3547, 0.5/sqrt(2)=1448, sqrt(6)/4=2508, 0.5=2048
    let vx_64 = (nx as i64 - ny as i64) * 2896;
    let vy_64 = (nz as i64) * 3547 - (nx as i64 + ny as i64) * 1448;
    let vz_64 = ((nx as i64 + ny as i64) * 2508 + (nz as i64) * 2048).max(16_384);

    let len_sq = (vx_64 * vx_64 + vy_64 * vy_64 + vz_64 * vz_64) as u64;
    let len = isqrt_u64(len_sq).max(1) as i64;

    let view_x = ((vx_64 * 4096) / len).clamp(-4096, 4096) as i32;
    let view_y = ((vy_64 * 4096) / len).clamp(-4096, 4096) as i32;
    let view_z = (((vz_64 * 4096) / len) as i32).clamp(205, 4096);

    let nr = (((view_x + 4096) * 255 + 4096) / 8192).clamp(0, 255) as u8;
    let ng = (((view_y + 4096) * 255 + 4096) / 8192).clamp(0, 255) as u8;
    let nb = (((view_z + 4096) * 255 + 4096) / 8192).clamp(128, 255) as u8;
    let bevel_n_rgba = [nr, ng, nb, 255];

    if is_emit {
        // Keep emissive beacons/visors crisp and uncrushed
        return (bevel_n_rgba, base_rgb, ao_u8);
    }

    // Crevice darkening (panel lines) where 6-connected solid neighbors differ in color_index
    let crevice_q10: i32 = 1024 - diff_neighbors.min(3) * 28;

    // Integer Q10 lighting model (1024 = 1.0):
    // 1. Directional warm sun key from upper-left: L_sun_q12 = (-1966, +2703, +2376)
    let sun_dot_q12 = ((view_x as i64 * -1966 + view_y as i64 * 2703 + view_z as i64 * 2376) >> 12)
        .clamp(0, 4096) as i32;

    // 2. Cool sky fill from top: sky_fac in [400..4096]
    let sky_fac_q12 = ((view_y + 4096) / 2).clamp(400, 4096);

    // 3. Faint warm ground bounce on downward-facing / lower side faces
    let bounce_fac_q12 = ((-view_y + 1024) * 3 / 4).clamp(0, 4096);

    // AO factor in Q10 (`ao_u8` mapped to ~0.64..1.00 in Diffuse; Mask.A carries full 88..255 for shader)
    let ao_q10 = ((ao_u8 as i32) * 1024) / 255;
    let diffuse_ao_q10 = 656 + ((368 * ao_q10) >> 10);
    let sun_ao_q10 = 512 + ((512 * ao_q10) >> 10);

    // 4. Bevel-edge specular catch on upward/forward edges: H_q12 = (-1106, +1520, +3637)
    let ndoth_q12 = ((view_x as i64 * -1106 + view_y as i64 * 1520 + view_z as i64 * 3637) >> 12)
        .clamp(0, 4096) as i32;
    let p2 = (ndoth_q12 * ndoth_q12) >> 12;
    let p4 = (p2 * p2) >> 12;
    let p8 = (p4 * p4) >> 12;
    let is_convex_bevel = (open_z && (open_x || open_y)) && (gx.abs() + gy.abs() >= 4);
    let edge_boost_q10: i32 = if is_convex_bevel { 1280 } else { 900 };
    let spec_strength = if is_metal { 48 } else { 18 };
    let spec_luma: i32 = (((((p8 * edge_boost_q10) >> 10) * spec_strength) >> 12) * ao_q10) >> 10;

    if is_team {
        // TeamColor indices 240..=247 MUST stay strictly neutral grayscale (R == G == B) in Diffuse!
        let indirect_luma_q10 = 450 + ((140 * sky_fac_q12) >> 12) + ((105 * bounce_fac_q12) >> 12);
        let key_luma_q10 = (520 * sun_dot_q12) >> 12;
        let total_luma_q10 = (((((indirect_luma_q10 * diffuse_ao_q10) >> 10)
            + ((key_luma_q10 * sun_ao_q10) >> 10))
            * crevice_q10)
            >> 10)
            .clamp(380, 1220);

        let v = base_rgb[0] as i32;
        let lit = (((v * total_luma_q10) >> 10) + spec_luma).clamp(0, 255) as u8;
        return (bevel_n_rgba, [lit, lit, lit], ao_u8);
    }

    // Per-channel RGB lighting (Q10):
    // Base indirect [420, 445, 495] + Cool sky [105, 140, 195] + Warm bounce [135, 105, 72] + Warm sun [580, 520, 415]
    let ind_r = 420 + ((105 * sky_fac_q12) >> 12) + ((135 * bounce_fac_q12) >> 12);
    let ind_g = 445 + ((140 * sky_fac_q12) >> 12) + ((105 * bounce_fac_q12) >> 12);
    let ind_b = 495 + ((195 * sky_fac_q12) >> 12) + ((72 * bounce_fac_q12) >> 12);

    let key_r = (580 * sun_dot_q12) >> 12;
    let key_g = (520 * sun_dot_q12) >> 12;
    let key_b = (415 * sun_dot_q12) >> 12;

    let mul_r = (((((ind_r * diffuse_ao_q10) >> 10) + ((key_r * sun_ao_q10) >> 10)) * crevice_q10)
        >> 10)
        .clamp(340, 1240);
    let mul_g = (((((ind_g * diffuse_ao_q10) >> 10) + ((key_g * sun_ao_q10) >> 10)) * crevice_q10)
        >> 10)
        .clamp(340, 1240);
    let mul_b = (((((ind_b * diffuse_ao_q10) >> 10) + ((key_b * sun_ao_q10) >> 10)) * crevice_q10)
        >> 10)
        .clamp(340, 1240);

    let spec_r = spec_luma;
    let spec_g = (spec_luma * 96) / 100;
    let spec_b = (spec_luma * 88) / 100;

    let r = (((base_rgb[0] as i32 * mul_r) >> 10) + spec_r).clamp(0, 255) as u8;
    let g = (((base_rgb[1] as i32 * mul_g) >> 10) + spec_g).clamp(0, 255) as u8;
    let b = (((base_rgb[2] as i32 * mul_b) >> 10) + spec_b).clamp(0, 255) as u8;

    (bevel_n_rgba, [r, g, b], ao_u8)
}

/// Computes `normalize(n_face + k * grad_3x3x3)` in camera View Space (`+X` right, `+Y` up, `+Z >= 0`),
/// preventing `(0,0,0)` degenerate normals on `1`-voxel-thick fins/wings/barrels.
pub fn compute_3x3x3_view_bevel_normal_and_ao(
    occupied: &BTreeMap<(i16, i16, i16), u8>,
    vx: i16,
    vy: i16,
    vz: i16,
) -> ([u8; 4], u8, u8) {
    let color_index = occupied.get(&(vx, vy, vz)).copied().unwrap_or(32);
    let occ_ref = VoxelOccupancy::Sparse(occupied.clone());
    let (bevel_n_rgba, lit_rgb, ao_u8) = compute_voxel_lighting_and_normal_int(
        &occ_ref,
        vx as i32,
        vy as i32,
        vz as i32,
        color_index,
        [220, 220, 220],
        true,
        false,
        false,
    );
    (bevel_n_rgba, lit_rgb[0], ao_u8)
}

/// Bakes all `128` unclipped `24x24 px` pose frames (`Idle, Sprint, Fire, KneelProne` x `4` frames x `8` dirs)
/// at locked stride `clip*32 + dir_8*4 + kf`, enforcing raw hit span `<= 20x20` and `>= 1px` transparent perimeter.
pub fn bake_infantry_128_frames_from_rig(
    vox: &VoxFile,
    rest_voxels: &[RigMicroVoxel],
) -> Result<Vec<BakedFrameSprite>, RaycasterError> {
    let mut frames = Vec::with_capacity(128);

    for clip_idx in 0_u8..4 {
        for dir_8 in 0_u8..8 {
            for kf in 0_u8..4 {
                let mut posed: Vec<VoxelHitSample> = Vec::with_capacity(rest_voxels.len());
                let mut min_du = i32::MAX;
                let mut max_du = i32::MIN;
                let mut min_dv = i32::MAX;
                let mut max_dv = i32::MIN;

                for mv in rest_voxels {
                    let [wx, wy, wz] = evaluate_posed_voxel_int(mv, clip_idx, dir_8, kf);
                    let (du, dv_down, _) = project_micro_voxel_dimetric(wx, wy, wz);
                    min_du = min_du.min(du);
                    max_du = max_du.max(du);
                    min_dv = min_dv.min(dv_down);
                    max_dv = max_dv.max(dv_down);
                    posed.push(VoxelHitSample {
                        x: wx,
                        y: wy,
                        z: wz,
                        color_index: mv.color_index,
                    });
                }

                let span_u = max_du - min_du + 1;
                let span_v = max_dv - min_dv + 1;
                if span_u > 20 || span_v > 20 {
                    return Err(RaycasterError::InfantryFrameBoundsOverflow {
                        clip_idx,
                        dir_8,
                        keyframe_idx: kf,
                        span_u_px: span_u,
                        span_v_px: span_v,
                    });
                }

                let origin_x_px = (23 - min_du - max_du).div_euclid(2);
                let origin_y_px = (23 - min_dv - max_dv).div_euclid(2);
                frames.push(rasterize_voxels_to_sprite_frame(
                    vox,
                    &posed,
                    24,
                    24,
                    origin_x_px,
                    origin_y_px,
                ));
            }
        }
    }

    Ok(frames)
}

pub fn bake_infantry_128_frames_from_profile(
    profile: &InfantryPaperDollProfile,
    palettes: &LoadedPalettes,
) -> Result<Vec<BakedFrameSprite>, RaycasterError> {
    let vox = synthesize_infantry_vox_file(profile, palettes);
    let rest = assemble_modular_infantry_voxels(profile);
    bake_infantry_128_frames_from_rig(&vox, &rest)
}

/// Verifies that every voxel in `voxels` projects strictly inside `[1..frame_w-2] x [1..frame_h-2]`
/// so the `1px` dark outer silhouette outline never clips at frame edges.
pub fn check_voxels_frame_bounds(
    entity_id: &str,
    branch: &str,
    dir: &str,
    voxels: &[VoxelHitSample],
    frame_size_px: [u8; 2],
    origin_px: [i32; 2],
) -> Result<(), RaycasterError> {
    let [frame_w, frame_h] = frame_size_px;
    let [origin_x_px, origin_y_px] = origin_px;
    let max_px = (frame_w as i32) - 2;
    let max_py = (frame_h as i32) - 2;
    for v in voxels {
        let (du, dv_down, _) = project_micro_voxel_dimetric(v.x, v.y, v.z);
        let px = origin_x_px + du;
        let py = origin_y_px + dv_down;
        if px < 1 || px > max_px || py < 1 || py > max_py {
            return Err(RaycasterError::FrameBoundsClipped {
                entity_id: entity_id.to_string(),
                branch: branch.to_string(),
                dir: dir.to_string(),
                px,
                py,
                frame_w,
                frame_h,
            });
        }
    }
    Ok(())
}

pub fn bake_entity_frames_from_vox(
    spec: &BakeEntitySpec,
    vox: &VoxFile,
    is_single_prop: bool,
) -> Result<(Vec<BakedFrameSprite>, Vec<BakedFrameSprite>), RaycasterError> {
    bake_entity_frames_from_vox_checked(spec, vox, is_single_prop, false)
}

pub fn bake_entity_frames_from_vox_checked(
    spec: &BakeEntitySpec,
    vox: &VoxFile,
    is_single_prop: bool,
    strict_bounds: bool,
) -> Result<(Vec<BakedFrameSprite>, Vec<BakedFrameSprite>), RaycasterError> {
    if spec.is_infantry {
        let rig = extract_infantry_rig_voxels_from_vox(vox).map_err(RaycasterError::IoOrCodec)?;
        let frames = bake_infantry_128_frames_from_rig(vox, &rig)?;
        return Ok((frames, Vec::new()));
    }

    let flat = vox
        .flatten_scene_to_world_voxels()
        .map_err(|e| RaycasterError::IoOrCodec(format!("flatten {}: {e}", spec.entity_id)))?;

    let mut hull_voxels = Vec::new();
    let mut turret_voxels = Vec::new();
    for wv in &flat.voxels {
        let sample = VoxelHitSample {
            x: wv.x,
            y: wv.y,
            z: wv.z,
            color_index: wv.color_index,
        };
        if wv.branch_name.as_deref() == Some("turret") {
            turret_voxels.push(sample);
        } else {
            hull_voxels.push(sample);
        }
    }

    let fw = spec.frame_size_px[0].min(255) as u8;
    let fh = spec.frame_size_px[1].min(255) as u8;
    let mut hull_frames = Vec::new();

    if is_single_prop {
        let cx = (fw as i32) / 2;
        let cy = (fh as i32) / 2 + 4;
        if strict_bounds {
            check_voxels_frame_bounds(
                &spec.entity_id,
                "hull",
                "prop_0",
                &hull_voxels,
                [fw, fh],
                [cx, cy],
            )?;
        }
        hull_frames.push(rasterize_voxels_to_sprite_frame(
            vox,
            &hull_voxels,
            fw,
            fh,
            cx,
            cy,
        ));
    } else if spec.is_structure {
        for dmg_tier in 0_u8..4 {
            let damaged = apply_structural_damage_voxels(&hull_voxels, dmg_tier);
            let origin_x = (fw as i32) / 2;
            let origin_y = ((fh as i32) * 3) / 5;
            if strict_bounds {
                check_voxels_frame_bounds(
                    &spec.entity_id,
                    "hull",
                    &format!("dmg_{dmg_tier}"),
                    &damaged,
                    [fw, fh],
                    [origin_x, origin_y],
                )?;
            }
            hull_frames.push(rasterize_voxels_to_sprite_frame(
                vox, &damaged, fw, fh, origin_x, origin_y,
            ));
        }
    } else if spec.roll_bank_states == 3 {
        let bank_rolls: [i16; 3] = [0, -2_500, 2_500];
        for (bank_idx, &roll_cdeg) in bank_rolls.iter().enumerate() {
            for dir_16 in 0_u8..spec.hull_directions.max(16) {
                let rot = rotate_voxels_hull(&hull_voxels, dir_16, 16, roll_cdeg);
                let cx = (fw as i32) / 2;
                let cy = (fh as i32) / 2 + 2;
                if strict_bounds {
                    check_voxels_frame_bounds(
                        &spec.entity_id,
                        "hull",
                        &format!("bank_{bank_idx}_dir_{dir_16}"),
                        &rot,
                        [fw, fh],
                        [cx, cy],
                    )?;
                }
                hull_frames.push(rasterize_voxels_to_sprite_frame(vox, &rot, fw, fh, cx, cy));
            }
        }
    } else {
        let dirs = spec.hull_directions.max(1);
        for dir in 0_u8..dirs {
            let rot = rotate_voxels_hull(&hull_voxels, dir, dirs, 0);
            let cx = (fw as i32) / 2;
            let cy = (fh as i32) / 2 + 4;
            if strict_bounds {
                check_voxels_frame_bounds(
                    &spec.entity_id,
                    "hull",
                    &format!("dir_{dir}"),
                    &rot,
                    [fw, fh],
                    [cx, cy],
                )?;
            }
            hull_frames.push(rasterize_voxels_to_sprite_frame(vox, &rot, fw, fh, cx, cy));
        }
    }

    let mut turret_frames = Vec::new();
    if spec.turret_directions > 0 && !turret_voxels.is_empty() {
        let tw = spec.turret_frame_size_px.clamp(32, 255) as u8;
        let cx = (tw as i32) / 2;
        let cy = (tw as i32) / 2 + 2;
        let pivot = flat
            .branch_pivots_vox
            .get("turret")
            .map(|p| [p[0] as i16, p[1] as i16, p[2] as i16])
            .unwrap_or(spec.turret_pivot_vox);

        for dir in 0..spec.turret_directions {
            let rot =
                rotate_voxels_around_pivot(&turret_voxels, pivot, 0, dir, spec.turret_directions);
            if strict_bounds {
                check_voxels_frame_bounds(
                    &spec.entity_id,
                    "turret",
                    &format!("dir_{dir}"),
                    &rot,
                    [tw, tw],
                    [cx, cy],
                )?;
            }
            turret_frames.push(rasterize_voxels_to_sprite_frame(vox, &rot, tw, tw, cx, cy));
        }

        // Mandatory `-15.00 deg` (`-1500 cdeg`) `barrel_droop` frame pitched in 3D voxel space
        let drooped = rotate_voxels_around_pivot(&turret_voxels, pivot, -1_500, 2, 16);
        if strict_bounds {
            check_voxels_frame_bounds(
                &spec.entity_id,
                "turret",
                "barrel_droop_-15deg",
                &drooped,
                [tw, tw],
                [cx, cy],
            )?;
        }
        turret_frames.push(rasterize_voxels_to_sprite_frame(
            vox, &drooped, tw, tw, cx, cy,
        ));
    }

    Ok((hull_frames, turret_frames))
}

fn apply_structural_damage_voxels(voxels: &[VoxelHitSample], dmg_tier: u8) -> Vec<VoxelHitSample> {
    if dmg_tier == 0 {
        return voxels.to_vec();
    }
    let mut out = Vec::with_capacity(voxels.len());
    for v in voxels {
        let hash = (v.x as u32).wrapping_mul(73_856_093)
            ^ (v.y as u32).wrapping_mul(19_349_663)
            ^ (v.z as u32).wrapping_mul(83_492_791);
        match dmg_tier {
            1 => {
                if v.z > 8 && hash.is_multiple_of(11) {
                    continue;
                }
                out.push(*v);
            }
            2 => {
                if v.z > 5 && hash.is_multiple_of(4) {
                    continue;
                }
                let mut scorched = *v;
                if hash.is_multiple_of(5) && !is_team_color_index(scorched.color_index) {
                    scorched.color_index = 88;
                }
                out.push(scorched);
            }
            _ => {
                if v.z <= 4 && !hash.is_multiple_of(3) {
                    out.push(VoxelHitSample {
                        x: v.x,
                        y: v.y,
                        z: v.z.min(3),
                        color_index: 90,
                    });
                }
            }
        }
    }
    out
}

fn rotate_voxels_hull(
    voxels: &[VoxelHitSample],
    dir_idx: u8,
    total_dirs: u8,
    roll_cdeg: i16,
) -> Vec<VoxelHitSample> {
    let step_cdeg = 36_000 / (total_dirs.max(1) as i32);
    let target_yaw = (dir_idx as i32) * step_cdeg;
    let rot_from_rest_south = wrap_cdeg_i16(target_yaw - 9_000);

    let mut out = Vec::with_capacity(voxels.len());
    for v in voxels {
        let (rx, rz) = rotate_2d_lut(v.x as i64, (v.z - 3) as i64, roll_cdeg);
        let (wx, wy) = rotate_2d_lut(rx, v.y as i64, rot_from_rest_south);
        out.push(VoxelHitSample {
            x: wx as i32,
            y: wy as i32,
            z: (rz + 3).max(0) as i32,
            color_index: v.color_index,
        });
    }
    out
}

fn rotate_voxels_around_pivot(
    voxels: &[VoxelHitSample],
    pivot_vox: [i16; 3],
    pitch_cdeg: i16,
    dir_idx: u8,
    total_dirs: u8,
) -> Vec<VoxelHitSample> {
    let step_cdeg = 36_000 / (total_dirs.max(1) as i32);
    let target_yaw = (dir_idx as i32) * step_cdeg;
    let rot_from_rest_south = wrap_cdeg_i16(target_yaw - 9_000);

    let px = pivot_vox[0] as i64;
    let py = pivot_vox[1] as i64;
    let pz = pivot_vox[2] as i64;

    let mut out = Vec::with_capacity(voxels.len());
    for v in voxels {
        let lx = (v.x as i64) - px;
        let ly = (v.y as i64) - py;
        let lz = (v.z as i64) - pz;

        let (ly_p, lz_p) = rotate_2d_lut(ly, lz, pitch_cdeg);
        let (wx, wy) = rotate_2d_lut(lx + px, ly_p + py, rot_from_rest_south);
        out.push(VoxelHitSample {
            x: wx as i32,
            y: wy as i32,
            z: (lz_p + pz).max(0) as i32,
            color_index: v.color_index,
        });
    }
    out
}

pub fn encode_frame_rect_lut_rgba8(entries: &[FrameRectLutEntry]) -> Vec<u8> {
    let mut buf = vec![0_u8; (LUT_WIDTH * LUT_HEIGHT * 4) as usize];
    let limit = entries.len().min(LUT_WIDTH as usize);
    for (idx, e) in entries[..limit].iter().enumerate() {
        let r0 = idx * 4;
        buf[r0] = (e.atlas_x_px & 0xFF) as u8;
        buf[r0 + 1] = (e.atlas_x_px >> 8) as u8;
        buf[r0 + 2] = (e.atlas_y_px & 0xFF) as u8;
        buf[r0 + 3] = (e.atlas_y_px >> 8) as u8;

        let r1 = ((LUT_WIDTH as usize) + idx) * 4;
        buf[r1] = e.width_px;
        buf[r1 + 1] = e.height_px;
        buf[r1 + 2] = ((e.pivot_offset_x_px as i16) + 128).clamp(0, 255) as u8;
        buf[r1 + 3] = ((e.pivot_offset_y_px as i16) + 128).clamp(0, 255) as u8;
    }
    buf
}

pub fn decode_frame_rect_lut_entry(lut_rgba: &[u8], frame_idx: u16) -> Option<FrameRectLutEntry> {
    if (frame_idx as u32) >= LUT_WIDTH || lut_rgba.len() < (LUT_WIDTH * LUT_HEIGHT * 4) as usize {
        return None;
    }
    let idx = frame_idx as usize;
    let r0 = idx * 4;
    let r1 = ((LUT_WIDTH as usize) + idx) * 4;
    Some(FrameRectLutEntry {
        atlas_x_px: (lut_rgba[r0] as u16) | ((lut_rgba[r0 + 1] as u16) << 8),
        atlas_y_px: (lut_rgba[r0 + 2] as u16) | ((lut_rgba[r0 + 3] as u16) << 8),
        width_px: lut_rgba[r1],
        height_px: lut_rgba[r1 + 1],
        pivot_offset_x_px: ((lut_rgba[r1 + 2] as i16) - 128) as i8,
        pivot_offset_y_px: ((lut_rgba[r1 + 3] as i16) - 128) as i8,
    })
}

pub fn shelf_pack_frames_into_atlas(
    atlas_id: &str,
    frames: &[BakedFrameSprite],
    atlas_width: u32,
    atlas_height: u32,
) -> Result<BakedPixelAtlasBundle, RaycasterError> {
    if frames.len() > 2_048 {
        return Err(RaycasterError::FrameCountExceeds11BitCap {
            atlas_id: atlas_id.to_string(),
            count: frames.len(),
        });
    }
    let total_px = (atlas_width as usize) * (atlas_height as usize);
    let mut diffuse_rgba = vec![0_u8; total_px * 4];
    let mut normal_rgba = vec![0_u8; total_px * 4];
    let mut mask_rgba = vec![0_u8; total_px * 4];

    for i in 0..total_px {
        normal_rgba[i * 4..i * 4 + 4].copy_from_slice(&NEUTRAL_NORMAL_RGBA);
    }

    let placeholder_entry = FrameRectLutEntry {
        atlas_x_px: 0,
        atlas_y_px: 0,
        width_px: 0,
        height_px: 0,
        pivot_offset_x_px: 0,
        pivot_offset_y_px: 0,
    };
    let mut entries = vec![placeholder_entry; frames.len()];
    let mut order: Vec<usize> = (0..frames.len()).collect();
    order.sort_by_key(|&idx| {
        let f = &frames[idx];
        (
            std::cmp::Reverse(f.height_px),
            std::cmp::Reverse(f.width_px),
            idx,
        )
    });

    let mut cur_x: u32 = SHELF_PADDING_PX as u32;
    let mut cur_y: u32 = SHELF_PADDING_PX as u32;
    let mut row_h: u32 = 0;

    for orig_idx in order {
        let f = &frames[orig_idx];
        let fw = f.width_px as u32;
        let fh = f.height_px as u32;
        if cur_x + fw + (SHELF_PADDING_PX as u32) > atlas_width {
            cur_x = SHELF_PADDING_PX as u32;
            cur_y = cur_y + row_h + (SHELF_PADDING_PX as u32);
            row_h = 0;
        }
        if cur_y + fh + (SHELF_PADDING_PX as u32) > atlas_height {
            return Err(RaycasterError::ShelfOverflow {
                atlas_id: atlas_id.to_string(),
                atlas_width,
                atlas_height,
                failed_frame_idx: orig_idx,
            });
        }

        for ry in 0..fh {
            let src_off = ((ry * fw) as usize) * 4;
            let dst_off = (((cur_y + ry) * atlas_width + cur_x) as usize) * 4;
            let row_bytes = (fw as usize) * 4;
            diffuse_rgba[dst_off..dst_off + row_bytes]
                .copy_from_slice(&f.diffuse_rgba[src_off..src_off + row_bytes]);
            normal_rgba[dst_off..dst_off + row_bytes]
                .copy_from_slice(&f.normal_rgba[src_off..src_off + row_bytes]);
            mask_rgba[dst_off..dst_off + row_bytes]
                .copy_from_slice(&f.mask_rgba[src_off..src_off + row_bytes]);
        }

        entries[orig_idx] = FrameRectLutEntry {
            atlas_x_px: cur_x as u16,
            atlas_y_px: cur_y as u16,
            width_px: f.width_px,
            height_px: f.height_px,
            pivot_offset_x_px: f.pivot_offset_x_px,
            pivot_offset_y_px: f.pivot_offset_y_px,
        };

        cur_x += fw + (SHELF_PADDING_PX as u32);
        row_h = row_h.max(fh);
    }

    let frame_rect_lut_rgba = encode_frame_rect_lut_rgba8(&entries);
    Ok(BakedPixelAtlasBundle {
        atlas_id: atlas_id.to_string(),
        atlas_width,
        atlas_height,
        frame_count: entries.len() as u16,
        diffuse_rgba,
        normal_rgba,
        mask_rgba,
        frame_rect_lut_rgba,
        entries,
    })
}

/// Bakes ALL `10` logical entity atlases (`149/149` canonical entities + `projectile_ordnance_16dir`)
/// from `.vox` assets / deterministic synthesis while preserving all `data/asset_manifest.json` frame indices.
pub fn bake_all_10_entity_atlases(
    workspace_root: &Path,
) -> Result<BTreeMap<String, BakedPixelAtlasBundle>, RaycasterError> {
    let palettes =
        LoadedPalettes::from_workspace(workspace_root).map_err(RaycasterError::IoOrCodec)?;
    let specs = load_bake_entity_specs(workspace_root).map_err(RaycasterError::IoOrCodec)?;

    let am_raw =
        fs::read_to_string(workspace_root.join("data/asset_manifest.json")).map_err(|e| {
            RaycasterError::IoOrCodec(format!("failed to read data/asset_manifest.json: {e}"))
        })?;
    let am_doc = parse_pure_int_json(&am_raw).map_err(|e| {
        RaycasterError::IoOrCodec(format!("data/asset_manifest.json parse error: {e:?}"))
    })?;

    let atlases_obj = am_doc
        .get_field("atlases")
        .and_then(PureIntJsonValue::as_object)
        .ok_or_else(|| {
            RaycasterError::IoOrCodec("asset_manifest.json missing atlases".to_string())
        })?;
    let entities_obj = am_doc
        .get_field("entities")
        .and_then(PureIntJsonValue::as_object)
        .ok_or_else(|| {
            RaycasterError::IoOrCodec("asset_manifest.json missing entities".to_string())
        })?;

    let mut per_atlas_slots: BTreeMap<String, BTreeMap<u16, BakedFrameSprite>> = BTreeMap::new();
    for aid in atlases_obj.keys() {
        per_atlas_slots.insert(aid.clone(), BTreeMap::new());
    }

    // Reserve `projectile_ordnance_16dir` at `map_neutral_props_atlas` frames `2..18`
    {
        let proj_vox_file = VoxFile {
            palette: palettes.palette_255,
            materials: palettes.materials.clone(),
            ..Default::default()
        };
        let mut base_proj = Vec::new();
        for y in -3_i32..=4 {
            base_proj.push(VoxelHitSample {
                x: 0,
                y,
                z: 2,
                color_index: if y >= 2 { 230 } else { 212 },
            });
        }
        let neutral_slots = per_atlas_slots
            .get_mut("map_neutral_props_atlas")
            .ok_or_else(|| {
                RaycasterError::IoOrCodec("missing map_neutral_props_atlas".to_string())
            })?;
        for dir_16 in 0_u8..16 {
            let rot = rotate_voxels_hull(&base_proj, dir_16, 16, 0);
            neutral_slots.insert(
                2 + (dir_16 as u16),
                rasterize_voxels_to_sprite_frame(&proj_vox_file, &rot, 24, 24, 12, 12),
            );
        }
    }

    let single_prop_ids: BTreeSet<&str> = [
        "neutral_ore_standard",
        "neutral_ore_rich",
        "sub_salvage_crate",
        "sub_cluster_mine",
    ]
    .into_iter()
    .collect();

    for (eid, eval) in entities_obj {
        let Some(spec) = specs.get(eid) else {
            return Err(RaycasterError::IoOrCodec(format!(
                "bake_manifest.json missing entity '{eid}'"
            )));
        };
        let has_custom_vox = workspace_root.join(&spec.vox_source_rel).is_file();
        let vox = load_or_synthesize_entity_vox(workspace_root, spec, &specs, &palettes)
            .map_err(RaycasterError::IoOrCodec)?;

        let is_single_prop = single_prop_ids.contains(eid.as_str());
        let (hulls, turrets) =
            bake_entity_frames_from_vox_checked(spec, &vox, is_single_prop, has_custom_vox)?;

        let slots = per_atlas_slots.get_mut(&spec.atlas_id).ok_or_else(|| {
            RaycasterError::IoOrCodec(format!("unknown atlas '{}'", spec.atlas_id))
        })?;

        if let Some(base_idx) = eval
            .get_field("base_frame_idx")
            .and_then(PureIntJsonValue::as_i64)
            .map(|v| v as u16)
        {
            for (i, frame) in hulls.into_iter().enumerate() {
                let slot_idx = base_idx + (i as u16);
                slots.insert(slot_idx, frame);
            }
        }

        if spec.turret_directions > 0
            && let Some(t_base) = eval
                .get_field("turret_base_frame_idx")
                .and_then(PureIntJsonValue::as_i64)
                .map(|v| v as u16)
        {
            for (i, frame) in turrets.into_iter().enumerate() {
                let slot_idx = t_base + (i as u16);
                slots.insert(slot_idx, frame);
            }
        }
    }

    let mut out = BTreeMap::new();
    for (aid, aval) in atlases_obj {
        let logical_size = aval
            .get_field("logical_size_px")
            .and_then(PureIntJsonValue::as_array)
            .ok_or_else(|| {
                RaycasterError::IoOrCodec(format!("missing logical_size_px on {aid}"))
            })?;
        let aw = logical_size[0].as_i64().unwrap_or(2048) as u32;
        let ah = logical_size[1].as_i64().unwrap_or(1024) as u32;

        let slots = per_atlas_slots.remove(aid).unwrap_or_default();
        let max_idx = slots.keys().next_back().copied().unwrap_or(0) as usize;
        let dense_len = if slots.is_empty() { 0 } else { max_idx + 1 };
        let placeholder = BakedFrameSprite {
            width_px: 8,
            height_px: 8,
            pivot_offset_x_px: 0,
            pivot_offset_y_px: 0,
            diffuse_rgba: vec![0_u8; 8 * 8 * 4],
            normal_rgba: vec![128_u8; 8 * 8 * 4],
            mask_rgba: vec![0_u8; 8 * 8 * 4],
        };
        let mut dense = Vec::with_capacity(dense_len);
        for idx in 0..dense_len {
            dense.push(
                slots
                    .get(&(idx as u16))
                    .cloned()
                    .unwrap_or_else(|| placeholder.clone()),
            );
        }

        let bundle = shelf_pack_frames_into_atlas(aid, &dense, aw, ah)?;
        out.insert(aid.clone(), bundle);
    }

    Ok(out)
}

/// Writes `diffuse`, `normal`, `mask`, and `lut` PNGs using pure-Rust `image` (`png` feature)
/// PLUS deterministic `.png.import` sidecars (`mipmaps/generate=false`, `compress/mode=2` VRAM on Diffuse/Normal,
/// `compress/mode=0` Lossless on Mask/LUT).
pub fn write_atlas_bundle_with_imports(
    out_dir: &Path,
    atlas_stem: &str,
    bundle: &BakedPixelAtlasBundle,
) -> Result<(), RaycasterError> {
    fs::create_dir_all(out_dir).map_err(|e| RaycasterError::IoOrCodec(e.to_string()))?;

    let items = [
        (
            format!("{atlas_stem}_diffuse.png"),
            bundle.atlas_width,
            bundle.atlas_height,
            &bundle.diffuse_rgba,
            ImportKind::DiffuseVram,
        ),
        (
            format!("{atlas_stem}_normal.png"),
            bundle.atlas_width,
            bundle.atlas_height,
            &bundle.normal_rgba,
            ImportKind::NormalVram,
        ),
        (
            format!("{atlas_stem}_mask.png"),
            bundle.atlas_width,
            bundle.atlas_height,
            &bundle.mask_rgba,
            ImportKind::LosslessData,
        ),
        (
            format!("{atlas_stem}_lut.png"),
            LUT_WIDTH,
            LUT_HEIGHT,
            &bundle.frame_rect_lut_rgba,
            ImportKind::LosslessData,
        ),
    ];

    for (filename, w, h, rgba, kind) in items {
        let png_path = out_dir.join(&filename);
        write_rgba_png(&png_path, w, h, rgba)?;
        let import_path = out_dir.join(format!("{filename}.import"));
        fs::write(&import_path, render_png_import_sidecar(kind))
            .map_err(|e| RaycasterError::IoOrCodec(e.to_string()))?;
    }

    Ok(())
}

pub fn write_rgba_png(
    path: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), RaycasterError> {
    let img = RgbaImage::from_raw(width, height, rgba.to_vec()).ok_or_else(|| {
        RaycasterError::IoOrCodec(format!(
            "invalid RGBA buffer len {} for {width}x{height}",
            rgba.len()
        ))
    })?;
    img.save_with_format(path, ImageFormat::Png)
        .map_err(|e| RaycasterError::IoOrCodec(format!("failed to write {}: {e}", path.display())))
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ImportKind {
    DiffuseVram,
    NormalVram,
    LosslessData,
}

pub fn render_png_import_sidecar(kind: ImportKind) -> String {
    let (compress_mode, normal_map, fix_alpha_border) = match kind {
        ImportKind::DiffuseVram => (2, 0, "true"),
        ImportKind::NormalVram => (2, 1, "false"),
        ImportKind::LosslessData => (0, 0, "false"),
    };
    format!(
        "[remap]\n\n\
         importer=\"texture\"\n\
         type=\"CompressedTexture2D\"\n\n\
         [params]\n\n\
         compress/mode={compress_mode}\n\
         compress/high_quality=false\n\
         compress/lossy_quality=0.7\n\
         compress/hdr_compression=1\n\
         compress/normal_map={normal_map}\n\
         compress/channel_pack=0\n\
         mipmaps/generate=false\n\
         mipmaps/limit=-1\n\
         roughness/mode=0\n\
         roughness/src_normal=\"\"\n\
         process/fix_alpha_border={fix_alpha_border}\n\
         process/premult_alpha=false\n\
         process/normal_map_invert_y=false\n\
         process/hdr_as_srgb=false\n\
         process/hdr_clamp_exposure=false\n\
         process/size_limit=0\n\
         detect_3d/compress_to=1\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vox_pipeline::procedural_vox_gen::{
        BackpackKitSlot, FactionSlot, HeadgearOpticsSlot, LegsBootsSlot, RigPartId, TorsoArmorSlot,
        WeaponPropSlot, verify_18_canonical_infantry_ids, verify_socket_parity,
    };
    use crate::vox_pipeline::vox_format::{
        VOX_VERSION_150, VOX_VERSION_200, VoxGroupNode, VoxMaterial, VoxMatlType, VoxModel,
        VoxPoint, VoxSceneNode, VoxShapeModelRef, VoxShapeNode, VoxTransformNode, VoxTrnFrame,
    };

    fn workspace_root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("workspace root")
            .to_path_buf()
    }

    #[test]
    fn vox_riff_round_trip_rgba_index_and_scene_centering() {
        let mut orig = VoxFile::default();
        orig.palette[239] = [158, 158, 158, 255]; // color_index 240 -> RGBA[239]
        orig.palette[224] = [0x38, 0xBD, 0xF8, 255]; // color_index 225 -> RGBA[224]
        orig.materials.insert(
            225,
            VoxMaterial {
                matl_type: VoxMatlType::Emit,
                rough_milli: 200,
                metal_milli: 0,
                emit_milli: 1000,
                flux: 2,
            },
        );
        orig.materials.insert(
            210,
            VoxMaterial {
                matl_type: VoxMatlType::Metal,
                rough_milli: 320,
                metal_milli: 850,
                emit_milli: 0,
                flux: 0,
            },
        );
        orig.models.push(VoxModel {
            size: [5, 5, 4],
            voxels: vec![
                VoxPoint {
                    x: 2,
                    y: 2,
                    z: 0,
                    color_index: 240,
                },
                VoxPoint {
                    x: 2,
                    y: 4,
                    z: 3,
                    color_index: 210,
                },
            ],
        });
        orig.models.push(VoxModel {
            size: [3, 3, 2],
            voxels: vec![VoxPoint {
                x: 1,
                y: 2,
                z: 1,
                color_index: 225,
            }],
        });

        // Root nTRN(0) -> nGRP(1) -> [hull nTRN(2) -> nSHP(3), turret nTRN(4) -> nGRP(5) -> nTRN(6) -> nSHP(7)]
        orig.scene_nodes.insert(
            0,
            VoxSceneNode::Transform(VoxTransformNode {
                node_id: 0,
                name: None,
                attrs: BTreeMap::new(),
                child_node_id: 1,
                reserved_id: -1,
                layer_id: 0,
                frames: vec![VoxTrnFrame::default()],
            }),
        );
        orig.scene_nodes.insert(
            1,
            VoxSceneNode::Group(VoxGroupNode {
                node_id: 1,
                attrs: BTreeMap::new(),
                child_node_ids: vec![2, 4],
            }),
        );
        orig.scene_nodes.insert(
            2,
            VoxSceneNode::Transform(VoxTransformNode {
                node_id: 2,
                name: Some("hull".to_string()),
                attrs: BTreeMap::new(),
                child_node_id: 3,
                reserved_id: -1,
                layer_id: 0,
                frames: vec![VoxTrnFrame {
                    translation: [0, 0, 2], // floor(4/2) = 2 => bottom at z=0
                    rotation_byte: 4,
                    extra_attrs: BTreeMap::new(),
                }],
            }),
        );
        orig.scene_nodes.insert(
            3,
            VoxSceneNode::Shape(VoxShapeNode {
                node_id: 3,
                attrs: BTreeMap::new(),
                models: vec![VoxShapeModelRef {
                    model_id: 0,
                    attrs: BTreeMap::new(),
                }],
            }),
        );
        orig.scene_nodes.insert(
            4,
            VoxSceneNode::Transform(VoxTransformNode {
                node_id: 4,
                name: Some("turret".to_string()),
                attrs: BTreeMap::new(),
                child_node_id: 5,
                reserved_id: -1,
                layer_id: 0,
                frames: vec![VoxTrnFrame {
                    translation: [0, 0, 7],
                    rotation_byte: 4,
                    extra_attrs: BTreeMap::new(),
                }],
            }),
        );
        orig.scene_nodes.insert(
            5,
            VoxSceneNode::Group(VoxGroupNode {
                node_id: 5,
                attrs: BTreeMap::new(),
                child_node_ids: vec![6],
            }),
        );
        orig.scene_nodes.insert(
            6,
            VoxSceneNode::Transform(VoxTransformNode {
                node_id: 6,
                name: None,
                attrs: BTreeMap::new(),
                child_node_id: 7,
                reserved_id: -1,
                layer_id: 0,
                frames: vec![VoxTrnFrame {
                    translation: [0, 0, 1],
                    rotation_byte: 4,
                    extra_attrs: BTreeMap::new(),
                }],
            }),
        );
        orig.scene_nodes.insert(
            7,
            VoxSceneNode::Shape(VoxShapeNode {
                node_id: 7,
                attrs: BTreeMap::new(),
                models: vec![VoxShapeModelRef {
                    model_id: 1,
                    attrs: BTreeMap::new(),
                }],
            }),
        );

        let bytes = orig.to_bytes();
        let parsed = VoxFile::from_bytes(&bytes).expect("round-trip .vox");
        assert_eq!(parsed.models, orig.models);
        assert_eq!(parsed.rgba_for_color_index(240), [158, 158, 158, 255]);
        assert_eq!(parsed.rgba_for_color_index(225), [0x38, 0xBD, 0xF8, 255]);
        assert_eq!(parsed.materials[&225].matl_type, VoxMatlType::Emit);
        assert_eq!(parsed.materials[&210].matl_type, VoxMatlType::Metal);

        let flat = parsed.flatten_scene_to_world_voxels().expect("flatten");
        assert_eq!(flat.branch_pivots_vox["hull"], [0, 0, 0]);
        assert_eq!(flat.branch_pivots_vox["turret"], [0, 0, 7]);
        assert!(
            flat.voxels
                .iter()
                .any(|v| v.x == 0 && v.y == 0 && v.z == 0 && v.color_index == 240)
        );
        assert!(
            flat.voxels
                .iter()
                .any(|v| v.x == 0 && v.y == 1 && v.z == 8 && v.color_index == 225)
        );

        // Legacy v150 single-model fallback centering `(vx - sx/2, vy - sy/2, vz)`
        let mut legacy = VoxFile {
            version: 150,
            models: vec![VoxModel {
                size: [4, 6, 3],
                voxels: vec![VoxPoint {
                    x: 2,
                    y: 3,
                    z: 0,
                    color_index: 40,
                }],
            }],
            ..Default::default()
        };
        let legacy_bytes = legacy.to_bytes();
        legacy = VoxFile::from_bytes(&legacy_bytes).expect("legacy parse");
        let legacy_flat = legacy
            .flatten_scene_to_world_voxels()
            .expect("legacy flatten");
        assert_eq!(legacy_flat.voxels.len(), 1);
        assert_eq!(
            (
                legacy_flat.voxels[0].x,
                legacy_flat.voxels[0].y,
                legacy_flat.voxels[0].z
            ),
            (0, 0, 0)
        );
    }

    #[test]
    fn bevel_3x3x3_normals_never_degenerate_on_1_voxel_thick_fins_and_barrels() {
        let mut occ = BTreeMap::new();
        // Isolated 1-voxel-thick horizontal fin & vertical barrel tip
        for y in 0..=8_i16 {
            occ.insert((0, y, 4), 212);
        }
        for x in -4_i16..=4 {
            occ.insert((x, 0, 3), 38);
        }
        for &(vx, vy, vz) in occ.keys() {
            let (rgba, _shade, _ao) = compute_3x3x3_view_bevel_normal_and_ao(&occ, vx, vy, vz);
            assert!(rgba[2] >= 128, "View-Space normal Z must stay >= 0");
            assert_ne!(
                [rgba[0], rgba[1], rgba[2]],
                [128, 128, 128],
                "1-voxel-thick voxel at ({vx},{vy},{vz}) produced degenerate zero normal"
            );
        }
    }

    #[test]
    fn socket_parity_100_percent_matches_m02a_tables() {
        let root = workspace_root();
        let checked = verify_socket_parity(&root).expect("100% socket parity against M02a tables");
        assert!(
            checked >= 45,
            "expected >= 45 socket triples checked, got {checked}"
        );
    }

    #[test]
    fn exhaustive_18_by_128_infantry_and_hero_frames_preserve_bounds_and_1px_margin() {
        let root = workspace_root();
        let palettes = LoadedPalettes::from_workspace(&root).expect("palettes");
        let specs = load_bake_entity_specs(&root).expect("bake_manifest");
        let infantry_ids = verify_18_canonical_infantry_ids(&specs);
        assert_eq!(
            infantry_ids.len(),
            18,
            "expected all 18 infantry & hero archetypes"
        );

        // Verify the 3 `extends` sub-commander variants keep parent torso/legs & distinct gear
        for (child, parent) in [
            ("atc_pathfinder_squad", "atc_sentinel_squad"),
            ("vid_pyro_assault_guards", "vid_shock_guards"),
            ("hfs_sapper_raider_cell", "hfs_raider_cell"),
        ] {
            let cs = &specs[child];
            let ps = &specs[parent];
            assert_eq!(cs.extends_visual_hull.as_deref(), Some(parent));
            let cp = cs.infantry_profile.unwrap();
            let pp = ps.infantry_profile.unwrap();
            assert_eq!(cp.torso_armor, pp.torso_armor);
            assert_eq!(cp.legs_boots, pp.legs_boots);
            assert_ne!(cp.weapon_prop, pp.weapon_prop);
        }

        let mut total_frames = 0_usize;
        for id in &infantry_ids {
            let spec = &specs[id];
            let vox = load_or_synthesize_entity_vox(&root, spec, &specs, &palettes)
                .expect("synthesize infantry .vox");
            // Verify .vox round-trip preserves 6-part RigPartId nodes
            let rt = VoxFile::from_bytes(&vox.to_bytes()).expect("round-trip infantry .vox");
            let (frames, turrets) =
                bake_entity_frames_from_vox(spec, &rt, false).expect("bake 128 infantry frames");
            assert!(turrets.is_empty());
            assert_eq!(frames.len(), 128);

            for (f_idx, f) in frames.iter().enumerate() {
                assert_eq!((f.width_px, f.height_px), (24, 24));
                let mut outline_px = 0_u32;
                let mut team_px = 0_u32;

                for y in 0..24_usize {
                    for x in 0..24_usize {
                        let p = (y * 24 + x) * 4;
                        let alpha = f.diffuse_rgba[p + 3];
                        if x == 0 || x == 23 || y == 0 || y == 23 {
                            assert_eq!(
                                alpha, 0,
                                "{id} frame {f_idx} violated >=1px transparent perimeter margin at ({x},{y})"
                            );
                        }
                        let is_outline_px = alpha == 255 && f.mask_rgba[p..p + 4] == [0, 0, 0, 255];
                        if is_outline_px {
                            outline_px += 1;
                            assert_eq!(&f.normal_rgba[p..p + 4], &NEUTRAL_NORMAL_RGBA);
                            let max_rgb = f.diffuse_rgba[p]
                                .max(f.diffuse_rgba[p + 1])
                                .max(f.diffuse_rgba[p + 2]);
                            assert!(
                                max_rgb <= 64,
                                "{id} frame {f_idx} outline pixel at ({x},{y}) too bright: {:?}",
                                &f.diffuse_rgba[p..p + 4]
                            );
                        }
                        if f.mask_rgba[p] == 255 {
                            team_px += 1;
                            assert_eq!(f.diffuse_rgba[p], f.diffuse_rgba[p + 1]);
                            assert_eq!(f.diffuse_rgba[p + 1], f.diffuse_rgba[p + 2]);
                        }
                        if alpha == 0 {
                            assert_eq!(&f.normal_rgba[p..p + 4], &NEUTRAL_NORMAL_RGBA);
                        } else if !is_outline_px {
                            assert!(f.normal_rgba[p + 2] >= 128);
                        }
                    }
                }
                assert!(
                    outline_px > 8,
                    "{id} frame {f_idx} missing 1px dark tactical outline"
                );
                assert!(
                    team_px > 0,
                    "{id} frame {f_idx} missing TeamColor 240..=247 mask"
                );
            }
            total_frames += frames.len();
        }
        assert_eq!(total_frames, 18 * 128);

        // Negative falsification probe: oversized 22-vox weapon prop MUST fail with Err(InfantryFrameBoundsOverflow)
        let bad_profile = InfantryPaperDollProfile {
            faction: FactionSlot::Atc,
            headgear_optics: HeadgearOpticsSlot::CompositeVisor,
            torso_armor: TorsoArmorSlot::CeramicPlate,
            legs_boots: LegsBootsSlot::ExoGreaves,
            backpack_kit: BackpackKitSlot::CompactComms,
            weapon_prop: WeaponPropSlot::OversizedTestBarrel {
                forward_reach_vox: 22,
            },
        };
        let err = bake_infantry_128_frames_from_profile(&bad_profile, &palettes)
            .expect_err("oversized weapon prop must return Err(InfantryFrameBoundsOverflow)");
        assert!(matches!(
            err,
            RaycasterError::InfantryFrameBoundsOverflow { .. }
        ));
    }

    #[test]
    fn bake_all_10_entity_atlases_fits_within_vram_and_lut_limits() {
        let root = workspace_root();
        let bundles = bake_all_10_entity_atlases(&root).expect("bake all 10 entity atlases");
        assert_eq!(bundles.len(), 10);
        for (aid, b) in &bundles {
            assert!(b.frame_count <= 2_048, "{aid} exceeded 2048 LUT cap");
            assert_eq!(b.frame_rect_lut_rgba.len(), 16_384);
            for (i, expected) in b.entries.iter().enumerate() {
                let decoded = decode_frame_rect_lut_entry(&b.frame_rect_lut_rgba, i as u16)
                    .expect("LUT entry decode");
                assert_eq!(&decoded, expected);
            }
        }
        // Verify frozen manifest invariants preserved
        assert!(bundles["hfs_naval_atlas"].frame_count >= 70);
        assert!(bundles["atc_units_atlas"].frame_count >= 1_326);
    }

    #[test]
    fn all_149_sculpted_vox_files_exist_parse_match_pivots_and_bake_cleanly() {
        let root = workspace_root();
        let voxels_dir = root.join("assets_raw/voxels");
        let specs = load_bake_entity_specs(&root).expect("bake_manifest");
        assert_eq!(specs.len(), 149, "expected 149 canonical entities");

        // 1. Exact 149/149 files on disk in `assets_raw/voxels/` (45 ATC + 45 VID + 45 HFS + 14 Neutral/Sub, 0 stray files)
        let mut disk_files: Vec<String> = Vec::new();
        for entry in fs::read_dir(&voxels_dir).expect("read assets_raw/voxels") {
            let entry = entry.expect("dir entry");
            let file_type = entry.file_type().expect("file_type");
            assert!(
                file_type.is_file(),
                "unexpected non-file entry in assets_raw/voxels: {}",
                entry.path().display()
            );
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".gitkeep" {
                continue;
            }
            assert!(
                name.ends_with(".vox"),
                "unexpected non-.vox file in assets_raw/voxels: {name}"
            );
            disk_files.push(name);
        }
        disk_files.sort();
        assert_eq!(
            disk_files.len(),
            149,
            "assets_raw/voxels must contain exact 149 .vox files, got {}",
            disk_files.len()
        );
        let atc_count = disk_files.iter().filter(|n| n.starts_with("atc_")).count();
        let vid_count = disk_files.iter().filter(|n| n.starts_with("vid_")).count();
        let hfs_count = disk_files.iter().filter(|n| n.starts_with("hfs_")).count();
        let neutral_count = disk_files.len() - atc_count - vid_count - hfs_count;
        assert_eq!(atc_count, 45, "expected 45 atc_*.vox");
        assert_eq!(vid_count, 45, "expected 45 vid_*.vox");
        assert_eq!(hfs_count, 45, "expected 45 hfs_*.vox");
        assert_eq!(neutral_count, 14, "expected 14 neutral/sub .vox");

        // 2. Verify socket parity (offset_cm == offset_vox * 10)
        let checked_sockets = verify_socket_parity(&root).expect("100% [0,0,0] socket parity");
        assert!(checked_sockets >= 45);

        // 3. Parse every `.vox` on disk as valid v200 multi-node scene graph & check pivots + strict bounds
        let single_prop_ids: BTreeSet<&str> = [
            "neutral_ore_standard",
            "neutral_ore_rich",
            "sub_salvage_crate",
            "sub_cluster_mine",
        ]
        .into_iter()
        .collect();
        let mut infantry_frames_baked = 0_usize;

        for (entity_id, spec) in &specs {
            let vox_path = root.join(&spec.vox_source_rel);
            assert!(
                vox_path.is_file(),
                "missing .vox file for {entity_id}: {}",
                vox_path.display()
            );
            let bytes = fs::read(&vox_path).expect("read .vox");
            let vox = VoxFile::from_bytes(&bytes)
                .unwrap_or_else(|e| panic!("failed parsing {}: {e}", vox_path.display()));
            assert!(
                vox.version == VOX_VERSION_150 || vox.version == VOX_VERSION_200,
                "{entity_id}.vox must be VOX v150/v200, got {}",
                vox.version
            );
            assert!(
                !vox.scene_nodes.is_empty(),
                "{entity_id}.vox must contain multi-node v200 scene graph"
            );

            if spec.is_infantry {
                let rig = extract_infantry_rig_voxels_from_vox(&vox)
                    .unwrap_or_else(|e| panic!("{entity_id} infantry rig extract failed: {e}"));
                let present_parts: BTreeSet<RigPartId> = rig.iter().map(|m| m.part).collect();
                for part in RigPartId::ALL {
                    assert!(
                        present_parts.contains(&part),
                        "{entity_id}.vox missing RigPartId::{part:?} ('{}')",
                        part.node_name()
                    );
                }
                let (frames, turrets) =
                    bake_entity_frames_from_vox_checked(spec, &vox, false, true)
                        .unwrap_or_else(|e| panic!("{entity_id} strict infantry bake failed: {e}"));
                assert_eq!(frames.len(), 128);
                assert!(turrets.is_empty());
                infantry_frames_baked += frames.len();
            } else {
                let flat = vox
                    .flatten_scene_to_world_voxels()
                    .unwrap_or_else(|e| panic!("{entity_id} scene flatten failed: {e}"));
                assert!(
                    flat.branch_pivots_vox.contains_key("hull"),
                    "{entity_id}.vox missing 'hull' branch node"
                );
                let hull_count = flat
                    .voxels
                    .iter()
                    .filter(|v| v.branch_name.as_deref() == Some("hull"))
                    .count();
                assert!(hull_count > 0, "{entity_id}.vox has empty 'hull' voxels");

                if spec.turret_directions > 0 {
                    let pivot = flat
                        .branch_pivots_vox
                        .get("turret")
                        .unwrap_or_else(|| panic!("{entity_id}.vox missing 'turret' branch node"));
                    let turret_count = flat
                        .voxels
                        .iter()
                        .filter(|v| v.branch_name.as_deref() == Some("turret"))
                        .count();
                    assert!(
                        turret_count > 0,
                        "{entity_id}.vox has empty 'turret' voxels"
                    );
                    let expected_pivot = [
                        spec.turret_pivot_vox[0] as i32,
                        spec.turret_pivot_vox[1] as i32,
                        spec.turret_pivot_vox[2] as i32,
                    ];
                    assert_eq!(
                        *pivot, expected_pivot,
                        "{entity_id}.vox turret pivot mismatch: got {pivot:?}, expected {expected_pivot:?}"
                    );
                }

                let is_single_prop = single_prop_ids.contains(entity_id.as_str());
                bake_entity_frames_from_vox_checked(spec, &vox, is_single_prop, true)
                    .unwrap_or_else(|e| panic!("{entity_id} strict bake failed: {e}"));
            }
        }
        assert_eq!(
            infantry_frames_baked, 2_304,
            "expected exact 18 * 128 = 2304 infantry frames"
        );
    }

    #[test]
    fn turret_barrel_droop_and_png_import_sidecar_round_trip() {
        let root = workspace_root();
        let palettes = LoadedPalettes::from_workspace(&root).expect("palettes");
        let specs = load_bake_entity_specs(&root).expect("bake_manifest");
        assert_eq!(specs.len(), 149, "expected all 149/149 canonical entities");

        let mbt_spec = &specs["atc_vanguard_mbt"];
        let vox = load_or_synthesize_entity_vox(&root, mbt_spec, &specs, &palettes)
            .expect("synthesize MBT .vox");
        let (hulls, turrets) =
            bake_entity_frames_from_vox(mbt_spec, &vox, false).expect("bake MBT");
        assert_eq!(hulls.len(), 16);
        assert_eq!(turrets.len(), 17);
        assert_ne!(
            turrets[2].diffuse_rgba, turrets[16].diffuse_rgba,
            "-15 deg barrel_droop frame must differ from active turret[2]"
        );

        let bundle = shelf_pack_frames_into_atlas("mbt_test_atlas", &turrets, 256, 256)
            .expect("shelf pack test atlas");
        let tmp_dir =
            std::env::temp_dir().join(format!("iron_horizon_vox_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        write_atlas_bundle_with_imports(&tmp_dir, "mbt_test", &bundle)
            .expect("write PNG bundle + .import sidecars");

        let decoded_lut = image::open(tmp_dir.join("mbt_test_lut.png"))
            .expect("read back PNG via pure-Rust image crate")
            .to_rgba8();
        assert_eq!(
            (decoded_lut.width(), decoded_lut.height()),
            (LUT_WIDTH, LUT_HEIGHT)
        );
        assert_eq!(decoded_lut.as_raw(), &bundle.frame_rect_lut_rgba);

        let diff_imp = fs::read_to_string(tmp_dir.join("mbt_test_diffuse.png.import"))
            .expect("read diffuse .import");
        assert!(diff_imp.contains("mipmaps/generate=false"));
        assert!(diff_imp.contains("compress/mode=2"));
        let mask_imp = fs::read_to_string(tmp_dir.join("mbt_test_mask.png.import"))
            .expect("read mask .import");
        assert!(mask_imp.contains("mipmaps/generate=false"));
        assert!(mask_imp.contains("compress/mode=0"));

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn div_round_5_and_solid_slab_have_zero_center_cracks() {
        let expected: [(i32, i32); 17] = [
            (-8, -2),
            (-7, -1),
            (-6, -1),
            (-5, -1),
            (-4, -1),
            (-3, -1),
            (-2, 0),
            (-1, 0),
            (0, 0),
            (1, 0),
            (2, 0),
            (3, 1),
            (4, 1),
            (5, 1),
            (6, 1),
            (7, 1),
            (8, 2),
        ];
        for (input, exp) in expected {
            assert_eq!(
                div_round_5(input),
                exp,
                "div_round_5({input}) must equal {exp}"
            );
        }

        let root = workspace_root();
        let palettes = LoadedPalettes::from_workspace(&root).expect("palettes");
        let vox = VoxFile {
            palette: palettes.palette_255,
            materials: palettes.materials,
            ..Default::default()
        };
        let mut slab = Vec::new();
        for x in -5_i32..=5 {
            for y in -5_i32..=5 {
                for z in 0_i32..4 {
                    slab.push(VoxelHitSample {
                        x,
                        y,
                        z,
                        color_index: 12,
                    });
                }
            }
        }
        let frame = rasterize_voxels_to_sprite_frame(&vox, &slab, 64, 64, 32, 32);
        // Check interior 5x5 region around sprite center (32, 32): must be solid opaque non-outline pixels
        for py in 29_u32..=34 {
            for px in 29_u32..=34 {
                let off = ((py * 64 + px) as usize) * 4;
                let px_rgba = [
                    frame.diffuse_rgba[off],
                    frame.diffuse_rgba[off + 1],
                    frame.diffuse_rgba[off + 2],
                    frame.diffuse_rgba[off + 3],
                ];
                let mask_px = [
                    frame.mask_rgba[off],
                    frame.mask_rgba[off + 1],
                    frame.mask_rgba[off + 2],
                    frame.mask_rgba[off + 3],
                ];
                assert_eq!(px_rgba[3], 255, "interior gap at ({px}, {py})");
                assert_ne!(
                    mask_px,
                    [0, 0, 0, 255],
                    "interior 1px outline crack at ({px}, {py})"
                );
            }
        }
    }

    #[test]
    fn vox_aux_chunks_nshp_name_matl_milli_and_bounds_clipping_check() {
        // 1. Verify MATL float/milli strings, nSHP _name fallback, and auxiliary chunks (PACK/LAYR/rOBJ/rCAM/NOTE/IMAP)
        let mut raw_vox = Vec::new();
        raw_vox.extend_from_slice(b"VOX ");
        raw_vox.extend_from_slice(&200_u32.to_le_bytes());

        let mut children = Vec::new();
        let push_chunk = |out: &mut Vec<u8>, id: &[u8; 4], content: &[u8]| {
            out.extend_from_slice(id);
            out.extend_from_slice(&(content.len() as u32).to_le_bytes());
            out.extend_from_slice(&0_u32.to_le_bytes());
            out.extend_from_slice(content);
        };
        let push_str = |out: &mut Vec<u8>, s: &str| {
            out.extend_from_slice(&(s.len() as u32).to_le_bytes());
            out.extend_from_slice(s.as_bytes());
        };
        let push_dict = |out: &mut Vec<u8>, pairs: &[(&str, &str)]| {
            out.extend_from_slice(&(pairs.len() as u32).to_le_bytes());
            for (k, v) in pairs {
                push_str(out, k);
                push_str(out, v);
            }
        };

        // PACK chunk (numModels = 1)
        push_chunk(&mut children, b"PACK", &1_u32.to_le_bytes());
        // SIZE + XYZI
        let mut size_buf = Vec::new();
        size_buf.extend_from_slice(&3_u32.to_le_bytes());
        size_buf.extend_from_slice(&3_u32.to_le_bytes());
        size_buf.extend_from_slice(&3_u32.to_le_bytes());
        push_chunk(&mut children, b"SIZE", &size_buf);
        let mut xyzi_buf = Vec::new();
        xyzi_buf.extend_from_slice(&1_u32.to_le_bytes());
        xyzi_buf.extend_from_slice(&[1_u8, 1, 1, 225]);
        push_chunk(&mut children, b"XYZI", &xyzi_buf);

        // nTRN(0, unnamed) -> nSHP(1, _name = "turret")
        let mut trn_buf = Vec::new();
        trn_buf.extend_from_slice(&0_u32.to_le_bytes());
        push_dict(&mut trn_buf, &[]);
        trn_buf.extend_from_slice(&1_u32.to_le_bytes());
        trn_buf.extend_from_slice(&(-1_i32).to_le_bytes());
        trn_buf.extend_from_slice(&0_i32.to_le_bytes());
        trn_buf.extend_from_slice(&1_u32.to_le_bytes());
        push_dict(&mut trn_buf, &[("_t", "0 0 5")]);
        push_chunk(&mut children, b"nTRN", &trn_buf);

        let mut shp_buf = Vec::new();
        shp_buf.extend_from_slice(&1_u32.to_le_bytes());
        push_dict(&mut shp_buf, &[("_name", "turret")]);
        shp_buf.extend_from_slice(&1_u32.to_le_bytes());
        shp_buf.extend_from_slice(&0_u32.to_le_bytes());
        push_dict(&mut shp_buf, &[]);
        push_chunk(&mut children, b"nSHP", &shp_buf);

        // Auxiliary chunks: LAYR, rOBJ, rCAM, NOTE, IMAP
        let mut layr_buf = Vec::new();
        layr_buf.extend_from_slice(&0_i32.to_le_bytes());
        push_dict(&mut layr_buf, &[("_name", "Default")]);
        layr_buf.extend_from_slice(&(-1_i32).to_le_bytes());
        push_chunk(&mut children, b"LAYR", &layr_buf);
        let mut robj_buf = Vec::new();
        push_dict(&mut robj_buf, &[("_type", "_uni"), ("_i", "0.5")]);
        push_chunk(&mut children, b"rOBJ", &robj_buf);
        let mut rcam_buf = Vec::new();
        rcam_buf.extend_from_slice(&0_i32.to_le_bytes());
        push_dict(&mut rcam_buf, &[("_mode", "ortho")]);
        push_chunk(&mut children, b"rCAM", &rcam_buf);
        let mut note_buf = Vec::new();
        note_buf.extend_from_slice(&1_u32.to_le_bytes());
        push_str(&mut note_buf, "palette_note");
        push_chunk(&mut children, b"NOTE", &note_buf);
        push_chunk(&mut children, b"IMAP", &[0_u8; 256]);

        // MATL with float string ".32", "0.85", "_flux: 2.0" and integer milli string "850"
        let mut matl_emit = Vec::new();
        matl_emit.extend_from_slice(&225_u32.to_le_bytes());
        push_dict(
            &mut matl_emit,
            &[
                ("_type", "_emit"),
                ("_rough", ".25"),
                ("_emit", "0.95"),
                ("_flux", "2.0"),
            ],
        );
        push_chunk(&mut children, b"MATL", &matl_emit);

        let mut matl_metal = Vec::new();
        matl_metal.extend_from_slice(&210_u32.to_le_bytes());
        push_dict(
            &mut matl_metal,
            &[("_type", "_metal"), ("_rough", "320"), ("_metal", "850")],
        );
        push_chunk(&mut children, b"MATL", &matl_metal);

        raw_vox.extend_from_slice(b"MAIN");
        raw_vox.extend_from_slice(&0_u32.to_le_bytes());
        raw_vox.extend_from_slice(&(children.len() as u32).to_le_bytes());
        raw_vox.extend_from_slice(&children);

        let parsed = VoxFile::from_bytes(&raw_vox).expect("parse vox with aux chunks");
        assert_eq!(parsed.materials[&225].rough_milli, 250);
        assert_eq!(parsed.materials[&225].emit_milli, 950);
        assert_eq!(parsed.materials[&225].flux, 2);
        assert_eq!(parsed.materials[&210].rough_milli, 320);
        assert_eq!(parsed.materials[&210].metal_milli, 850);

        let flat = parsed.flatten_scene_to_world_voxels().expect("flatten");
        assert_eq!(flat.voxels.len(), 1);
        assert_eq!(flat.voxels[0].branch_name.as_deref(), Some("turret"));
        assert_eq!(flat.branch_pivots_vox["turret"], [0, 0, 4]);

        // 2. Strict bounds clipping check must fail with FrameBoundsClipped
        let root = workspace_root();
        let specs = load_bake_entity_specs(&root).expect("bake_manifest");
        let mbt_spec = &specs["atc_vanguard_mbt"];
        let mut oversized = VoxFile::default();
        oversized.models.push(VoxModel {
            size: [120, 120, 40],
            voxels: vec![VoxPoint {
                x: 119,
                y: 0,
                z: 39,
                color_index: 38,
            }],
        });
        let err = bake_entity_frames_from_vox_checked(mbt_spec, &oversized, false, true)
            .expect_err("oversized voxel must fail strict bounds check");
        assert!(
            matches!(err, RaycasterError::FrameBoundsClipped { .. }),
            "expected FrameBoundsClipped, got {err:?}"
        );
    }

    #[test]
    fn integer_lighting_model_key_ao_overhang_crevice_metal_and_tactical_outline() {
        let root = workspace_root();
        let palettes = LoadedPalettes::from_workspace(&root).expect("palettes");
        let vox = VoxFile {
            palette: palettes.palette_255,
            materials: palettes.materials,
            ..Default::default()
        };

        // 1. Directional key + ground contact (z==0) + overhang shadow + panel crevice + _metal specular
        let mut occ = BTreeMap::new();
        for x in -2_i16..=2 {
            for y in -2_i16..=2 {
                for z in 0_i16..=2 {
                    occ.insert((x, y, z), 38);
                }
            }
        }
        // Upper overhang block above (-1, -1, 2) at z = 4..=5
        for x in -2_i16..=0 {
            for y in -2_i16..=0 {
                occ.insert((x, y, 4), 210);
                occ.insert((x, y, 5), 210);
            }
        }
        let occ_wrap = VoxelOccupancy::Sparse(occ.clone());

        // Upper-left sunlit side (+Y face) vs shaded right side (+X face)
        let (_, lit_left, _) = compute_voxel_lighting_and_normal_int(
            &occ_wrap,
            0,
            2,
            2,
            38,
            [140, 150, 165],
            false,
            false,
            false,
        );
        let (_, lit_right, _) = compute_voxel_lighting_and_normal_int(
            &occ_wrap,
            2,
            0,
            2,
            38,
            [140, 150, 165],
            false,
            false,
            false,
        );
        assert!(
            lit_left[0] > lit_right[0] && lit_left[1] > lit_right[1],
            "upper-left sun key must illuminate +Y face brighter than +X face: left={lit_left:?} right={lit_right:?}"
        );

        // Ground contact at z==0 must have lower AO than upper exposed rim z==2
        let (_, _, ao_ground) = compute_voxel_lighting_and_normal_int(
            &occ_wrap,
            2,
            2,
            0,
            38,
            [140, 150, 165],
            false,
            false,
            false,
        );
        let (_, _, ao_rim) = compute_voxel_lighting_and_normal_int(
            &occ_wrap,
            2,
            2,
            2,
            38,
            [140, 150, 165],
            false,
            false,
            false,
        );
        assert!(
            ao_ground < ao_rim,
            "z==0 contact shadow AO ({ao_ground}) must be darker than exposed upper rim ({ao_rim})"
        );

        // Overhang contact shadow at (-1, -1, 2) under z=4..5 must reduce AO vs open deck (1, 1, 2)
        let (_, _, ao_under_overhang) = compute_voxel_lighting_and_normal_int(
            &occ_wrap,
            -1,
            -1,
            2,
            38,
            [140, 150, 165],
            false,
            false,
            false,
        );
        let (_, _, ao_open_deck) = compute_voxel_lighting_and_normal_int(
            &occ_wrap,
            1,
            1,
            2,
            38,
            [140, 150, 165],
            false,
            false,
            false,
        );
        assert!(
            ao_under_overhang < ao_open_deck,
            "overhang AO ({ao_under_overhang}) must be darker than open deck ({ao_open_deck})"
        );

        // _metal bevel edge must catch stronger specular than _diffuse on identical geometry
        let (_, lit_diffuse_bevel, _) = compute_voxel_lighting_and_normal_int(
            &occ_wrap,
            0,
            2,
            2,
            38,
            [120, 128, 138],
            false,
            false,
            false,
        );
        let (_, lit_metal_bevel, _) = compute_voxel_lighting_and_normal_int(
            &occ_wrap,
            0,
            2,
            2,
            38,
            [120, 128, 138],
            false,
            false,
            true,
        );
        assert!(
            lit_metal_bevel[0] > lit_diffuse_bevel[0],
            "_metal bevel ({lit_metal_bevel:?}) must catch stronger specular than _diffuse ({lit_diffuse_bevel:?})"
        );

        // Crevice darkening where neighbor color_index differs
        let mut occ_seam = occ.clone();
        occ_seam.insert((1, 2, 2), 44);
        occ_seam.insert((0, 2, 1), 44);
        let occ_seam_wrap = VoxelOccupancy::Sparse(occ_seam);
        let (_, lit_seam, _) = compute_voxel_lighting_and_normal_int(
            &occ_seam_wrap,
            0,
            2,
            2,
            38,
            [140, 150, 165],
            false,
            false,
            false,
        );
        assert!(
            lit_seam[0] < lit_left[0],
            "panel seam crevice ({lit_seam:?}) must darken relative to uniform neighborhood ({lit_left:?})"
        );

        // 2. Rasterized sprite frame preserves TeamColor grayscale, Emissive Mask.G, and tactical dark outline
        let samples = vec![
            VoxelHitSample {
                x: 0,
                y: 0,
                z: 1,
                color_index: 242, // TeamColor
            },
            VoxelHitSample {
                x: 1,
                y: 0,
                z: 1,
                color_index: 226, // Emit
            },
            VoxelHitSample {
                x: 0,
                y: 1,
                z: 1,
                color_index: 210, // Metal
            },
        ];
        let frame = rasterize_voxels_to_sprite_frame(&vox, &samples, 24, 24, 12, 12);
        let mut outline_count = 0_u32;
        let mut team_count = 0_u32;
        let mut emit_count = 0_u32;
        let mut metal_count = 0_u32;
        for i in 0..(24 * 24) {
            let p = i * 4;
            let a = frame.diffuse_rgba[p + 3];
            if a == 0 {
                continue;
            }
            assert_eq!(a, 255, "alpha must be strictly binary");
            if frame.mask_rgba[p..p + 4] == [0, 0, 0, 255] {
                outline_count += 1;
                assert_eq!(&frame.normal_rgba[p..p + 4], &NEUTRAL_NORMAL_RGBA);
                assert!(frame.diffuse_rgba[p + 2] >= frame.diffuse_rgba[p]);
                assert!(frame.diffuse_rgba[p + 2] <= 60);
            } else {
                if frame.mask_rgba[p] == 255 {
                    team_count += 1;
                    assert_eq!(frame.diffuse_rgba[p], frame.diffuse_rgba[p + 1]);
                    assert_eq!(frame.diffuse_rgba[p + 1], frame.diffuse_rgba[p + 2]);
                }
                if frame.mask_rgba[p + 1] > 0 {
                    emit_count += 1;
                }
                if frame.mask_rgba[p + 2] >= 160 {
                    metal_count += 1;
                }
            }
        }
        assert!(outline_count > 4);
        assert!(team_count > 0);
        assert!(emit_count > 0);
        assert!(metal_count > 0);
    }
}
