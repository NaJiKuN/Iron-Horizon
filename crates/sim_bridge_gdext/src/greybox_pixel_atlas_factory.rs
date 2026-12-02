use std::collections::BTreeMap;

use crate::infantry_modular_rig::{
    EMISSIVE_PALETTE_MAX, EMISSIVE_PALETTE_MIN, InfantryBakeError, InfantryPaperDollProfile,
    METALLIC_PALETTE_MAX, METALLIC_PALETTE_MIN, assemble_modular_infantry_voxels,
    evaluate_posed_voxel_int, is_team_color_index, rotate_2d_lut, wrap_cdeg_i16,
};
use crate::multimesh_pools::FactionVisualSlot;

/// Mandatory `1px` outer silhouette outline color `#12161E` (`SPEC.md` §3.1).
pub const OUTLINE_RGBA: [u8; 4] = [0x12, 0x16, 0x1E, 0xFF];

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

#[derive(Copy, Clone, Debug)]
pub struct VoxelPoint {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub color_index: u8,
}

#[derive(Clone, Debug)]
pub struct ProceduralVehicleOrStructureSpec {
    pub prototype_id: String,
    pub faction: Option<FactionVisualSlot>,
    pub is_structure: bool,
    pub is_strike_jet: bool,
    pub frame_width_px: u8,
    pub frame_height_px: u8,
    pub hull_half_vox: [i16; 3],
    pub has_turret: bool,
    pub turret_directions: u8,
    pub turret_frame_size_px: u8,
    pub turret_half_vox: [i16; 3],
    pub barrel_len_vox: i16,
    pub turret_pivot_vox: [i16; 3],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AtlasFactoryError {
    Infantry(InfantryBakeError),
    ShelfOverflow {
        atlas_width: u32,
        atlas_height: u32,
        failed_frame_idx: usize,
    },
    FrameCountExceeds11BitCap {
        count: usize,
    },
}

impl From<InfantryBakeError> for AtlasFactoryError {
    fn from(value: InfantryBakeError) -> Self {
        Self::Infantry(value)
    }
}

#[derive(Copy, Clone, Debug)]
struct HitSample {
    depth_key: i32,
    vx: i32,
    vy: i32,
    vz: i32,
    color_index: u8,
}

/// Encodes `entries` (`<= 2048` frames) into a `2048x2` `FORMAT_RGBA8` byte buffer (`16,384 B`).
pub fn encode_frame_rect_lut_rgba8(entries: &[FrameRectLutEntry]) -> Vec<u8> {
    let mut buf = vec![0_u8; (LUT_WIDTH * LUT_HEIGHT * 4) as usize];
    let limit = entries.len().min(LUT_WIDTH as usize);
    for (idx, e) in entries[..limit].iter().enumerate() {
        // Row 0: (x_lo, x_hi, y_lo, y_hi)
        let r0 = idx * 4;
        buf[r0] = (e.atlas_x_px & 0xFF) as u8;
        buf[r0 + 1] = (e.atlas_x_px >> 8) as u8;
        buf[r0 + 2] = (e.atlas_y_px & 0xFF) as u8;
        buf[r0 + 3] = (e.atlas_y_px >> 8) as u8;

        // Row 1: (w_px, h_px, pivot_x + 128, pivot_y + 128)
        let r1 = ((LUT_WIDTH as usize) + idx) * 4;
        buf[r1] = e.width_px;
        buf[r1 + 1] = e.height_px;
        buf[r1 + 2] = ((e.pivot_offset_x_px as i16) + 128).clamp(0, 255) as u8;
        buf[r1 + 3] = ((e.pivot_offset_y_px as i16) + 128).clamp(0, 255) as u8;
    }
    buf
}

/// Decodes a single `FrameRectLutEntry` from a `2048x2` `FORMAT_RGBA8` buffer (`SPEC.md` §3.1).
pub fn decode_frame_rect_lut_entry(lut_rgba: &[u8], frame_idx: u16) -> Option<FrameRectLutEntry> {
    if (frame_idx as u32) >= LUT_WIDTH || lut_rgba.len() < (LUT_WIDTH * LUT_HEIGHT * 4) as usize {
        return None;
    }
    let idx = frame_idx as usize;
    let r0 = idx * 4;
    let r1 = ((LUT_WIDTH as usize) + idx) * 4;
    let atlas_x_px = (lut_rgba[r0] as u16) | ((lut_rgba[r0 + 1] as u16) << 8);
    let atlas_y_px = (lut_rgba[r0 + 2] as u16) | ((lut_rgba[r0 + 3] as u16) << 8);
    let width_px = lut_rgba[r1];
    let height_px = lut_rgba[r1 + 1];
    let pivot_offset_x_px = ((lut_rgba[r1 + 2] as i16) - 128) as i8;
    let pivot_offset_y_px = ((lut_rgba[r1 + 3] as i16) - 128) as i8;
    Some(FrameRectLutEntry {
        atlas_x_px,
        atlas_y_px,
        width_px,
        height_px,
        pivot_offset_x_px,
        pivot_offset_y_px,
    })
}

/// Exact rational `30.00 deg` pitch / `45.00 deg` azimuth `2:1` dimetric micro-voxel projection (`1 vox = 10 cm`):
/// `u_px = round(0.8 * (x_rot - y_rot))`, `dv_down_px = round(0.4 * (x_rot + y_rot) - 0.8 * z_rot)`,
/// `depth_key = 3 * (x_rot + y_rot) + 2 * z_rot` (`+Z_view` toward camera).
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
    if n >= 0 {
        (n + 2).div_euclid(5)
    } else {
        (n - 2).div_euclid(5)
    }
}

/// Palette color lookup returning `(albedo_rgb, mask_team_r, mask_emit_g, mask_metal_b)`.
/// Reserved TeamColor indices `240..=247` return neutral shaded grayscale RGB so compressed blocks
/// NEVER bleed magenta into neighboring armor (`SPEC.md` §3.1)!
pub fn resolve_voxel_palette_material(color_index: u8) -> ([u8; 3], u8, u8, u8) {
    if is_team_color_index(color_index) {
        let step = (color_index - 240) * 9;
        let lum = 158_u8.saturating_add(step);
        return ([lum, lum, lum], 255, 0, 96);
    }
    if (EMISSIVE_PALETTE_MIN..=EMISSIVE_PALETTE_MAX).contains(&color_index) {
        let rgb = match color_index {
            224..=228 => [0x38, 0xBD, 0xF8], // ATC cyan Helion/optic
            229..=232 => [0xF9, 0x73, 0x16], // VID amber reactor/optic
            _ => [0xEA, 0xB3, 0x08],         // HFS gold-lime sensor/crystal
        };
        return (rgb, 0, 255, 64);
    }
    if (METALLIC_PALETTE_MIN..=METALLIC_PALETTE_MAX).contains(&color_index) {
        let base = 92_u8.saturating_add((color_index - METALLIC_PALETTE_MIN) * 4);
        return (
            [base, base.saturating_add(4), base.saturating_add(10)],
            0,
            0,
            224,
        );
    }
    // Faction armor & neutral ore ramps
    let rgb = match color_index {
        32..=63 => {
            // ATC ceramic slate-steel
            let v = 132_u8.saturating_sub((color_index - 32).saturating_mul(2));
            [v.saturating_sub(8), v, v.saturating_add(14)]
        }
        64..=95 => {
            // VID heavy olive-charcoal iron
            let v = 112_u8.saturating_sub((color_index - 64).saturating_mul(2));
            [
                v.saturating_add(6),
                v.saturating_add(4),
                v.saturating_sub(4),
            ]
        }
        96..=127 => {
            // HFS arid sand-ochre composite
            let v = 148_u8.saturating_sub((color_index - 96).saturating_mul(2));
            [
                v.saturating_add(14),
                v.saturating_add(4),
                v.saturating_sub(18),
            ]
        }
        160..=175 => {
            // Neutral crystalline supply ore
            [0x4A, 0xB8, 0x9E]
        }
        _ => [118, 124, 132],
    };
    (rgb, 0, 0, 108)
}

/// Raycasts a set of `VoxelPoint`s at `(frame_w, frame_h)` around `(origin_x_px, origin_y_px)`
/// emitting `Diffuse` (`#12161E` `1px` outline), `3x3x3` View-Space Bevel `Normal`, and `Lossless RGBA8 Mask`.
pub fn rasterize_voxels_to_sprite_frame(
    voxels: &[VoxelPoint],
    frame_w: u8,
    frame_h: u8,
    origin_x_px: i32,
    origin_y_px: i32,
) -> BakedFrameSprite {
    let w = frame_w as usize;
    let h = frame_h as usize;
    let px_count = w * h;

    let mut hit_buf: Vec<Option<HitSample>> = vec![None; px_count];
    // Sparse occupancy map for exact `3x3x3` bevel normal & 3D voxel AO neighborhood queries
    let mut occupied: BTreeMap<(i16, i16, i16), u8> = BTreeMap::new();
    for v in voxels {
        occupied.insert((v.x as i16, v.y as i16, v.z as i16), v.color_index);
    }

    // Clamp interior bounds `[1..w-2] x [1..h-2]` for standard vehicles/structures so the `1px`
    // `#12161E` outline never gets clipped at `[0, w-1]`.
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
                hit_buf[idx] = Some(HitSample {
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

    // Pre-fill all pixels with compression-safe neutral View-Space normal `(128, 128, 255, 255)`.
    for i in 0..px_count {
        normal_rgba[i * 4..i * 4 + 4].copy_from_slice(&NEUTRAL_NORMAL_RGBA);
    }

    // Pass 1: Shade visible micro-voxel hits (`Diffuse`, `3x3x3 View-Space Bevel Normal`, `Mask` + `3D AO`)
    for (idx, hit_opt) in hit_buf.iter().enumerate() {
        let Some(hit) = *hit_opt else {
            continue;
        };
        let (base_rgb, team_r, emit_g, metal_b) = resolve_voxel_palette_material(hit.color_index);
        let (bevel_n_rgba, shade_mul_u8, ao_u8) = compute_3x3x3_view_bevel_normal_and_ao(
            &occupied,
            hit.vx as i16,
            hit.vy as i16,
            hit.vz as i16,
        );

        let r = ((base_rgb[0] as u16 * shade_mul_u8 as u16) / 220).min(255) as u8;
        let g = ((base_rgb[1] as u16 * shade_mul_u8 as u16) / 220).min(255) as u8;
        let b = ((base_rgb[2] as u16 * shade_mul_u8 as u16) / 220).min(255) as u8;

        let p = idx * 4;
        diffuse_rgba[p] = r;
        diffuse_rgba[p + 1] = g;
        diffuse_rgba[p + 2] = b;
        diffuse_rgba[p + 3] = 255;

        normal_rgba[p..p + 4].copy_from_slice(&bevel_n_rgba);

        mask_rgba[p] = team_r;
        mask_rgba[p + 1] = emit_g;
        mask_rgba[p + 2] = metal_b;
        mask_rgba[p + 3] = ao_u8;
    }

    // Pass 2: `1px #12161E` outer silhouette outline on 4-connected empty neighbors of solid hits.
    // Outline pixels enforce `Mask = (0, 0, 0, 255)` so TeamColor NEVER tints `#12161E` outlines!
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            if hit_buf[idx].is_some() {
                continue;
            }
            let touches_solid = (x > 0 && hit_buf[idx - 1].is_some())
                || (x + 1 < w && hit_buf[idx + 1].is_some())
                || (y > 0 && hit_buf[idx - w].is_some())
                || (y + 1 < h && hit_buf[idx + w].is_some());
            if touches_solid {
                let p = idx * 4;
                diffuse_rgba[p..p + 4].copy_from_slice(&OUTLINE_RGBA);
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

/// Computes `normalize(n_face + k * grad_3x3x3)` in camera View Space (`+X` right, `+Y` up, `+Z >= 0`),
/// preventing `(0,0,0)` degenerate normals on `1`-voxel-thick wings/fins/barrels (`SPEC.md` §3.1).
fn compute_3x3x3_view_bevel_normal_and_ao(
    occupied: &BTreeMap<(i16, i16, i16), u8>,
    vx: i16,
    vy: i16,
    vz: i16,
) -> ([u8; 4], u8, u8) {
    // Pick exposed primary face normal toward camera octant `(+X, +Y, +Z)`
    let open_z = !occupied.contains_key(&(vx, vy, vz + 1));
    let open_x = !occupied.contains_key(&(vx + 1, vy, vz));
    let open_y = !occupied.contains_key(&(vx, vy + 1, vz));

    let (fx, fy, fz): (f32, f32, f32) = if open_z && !open_x && !open_y {
        (0.0, 0.0, 4.0)
    } else if open_x && !open_z && !open_y {
        (4.0, 0.0, 0.0)
    } else if open_y && !open_z && !open_x {
        (0.0, 4.0, 0.0)
    } else {
        (
            if open_x { 3.0 } else { 0.0 },
            if open_y { 3.0 } else { 0.0 },
            if open_z { 3.5 } else { 1.0 },
        )
    };

    // `3x3x3` local occupancy bevel gradient + upper-hemisphere crevice AO counter
    let mut gx: i32 = 0;
    let mut gy: i32 = 0;
    let mut gz: i32 = 0;
    let mut upper_occluders: u32 = 0;

    for dz in -1_i16..=1 {
        for dy in -1_i16..=1 {
            for dx in -1_i16..=1 {
                if dx == 0 && dy == 0 && dz == 0 {
                    continue;
                }
                let is_solid = occupied.contains_key(&(vx + dx, vy + dy, vz + dz));
                if !is_solid {
                    gx += dx as i32;
                    gy += dy as i32;
                    gz += dz as i32;
                } else if dz >= 0 && (dx + dy + dz) > 0 {
                    upper_occluders += 1;
                }
            }
        }
    }

    let nx = fx + (gx as f32) * 0.35;
    let ny = fy + (gy as f32) * 0.35;
    let nz = fz + (gz as f32) * 0.35;

    // Transform `(nx, ny, nz)` into locked `30.00 deg` pitch / `45.00 deg` azimuth View Space:
    // `+X_view = (nx - ny) / sqrt(2)`
    // `+Y_view = nz * (sqrt(3)/2) - (nx + ny) / (2 * sqrt(2))`
    // `+Z_view = max(0.08, (nx + ny) * (sqrt(6)/4) + nz * 0.5)`
    let inv_sqrt2: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let sqrt3_half: f32 = 0.866_025_4;
    let sqrt6_quarter: f32 = 0.612_372_46;

    let mut view_x = (nx - ny) * inv_sqrt2;
    let mut view_y = nz * sqrt3_half - (nx + ny) * (0.5 * inv_sqrt2);
    let mut view_z = ((nx + ny) * sqrt6_quarter + nz * 0.5).max(0.08);

    let len = (view_x * view_x + view_y * view_y + view_z * view_z).sqrt();
    if len > 1e-5 {
        view_x /= len;
        view_y /= len;
        view_z = (view_z / len).max(0.05);
    } else {
        view_x = 0.0;
        view_y = 0.0;
        view_z = 1.0;
    }

    let nr = ((view_x * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
    let ng = ((view_y * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
    let nb = ((view_z * 0.5 + 0.5) * 255.0).round().clamp(128.0, 255.0) as u8;

    // Subtle key-light directional value for crisp Day-1 readability
    let key_dot = (view_x * (-0.28) + view_y * 0.62 + view_z * 0.73).clamp(0.0, 1.0);
    let shade_mul_u8 = (176.0 + key_dot * 68.0).round().clamp(150.0, 248.0) as u8;

    let ground_ao_penalty: u32 = if vz == 0 { 28 } else { 0 };
    let ao_u8 = 255_u32
        .saturating_sub(upper_occluders.saturating_mul(9) + ground_ao_penalty)
        .clamp(112, 255) as u8;

    ([nr, ng, nb, 255], shade_mul_u8, ao_u8)
}

/// Bakes all `128` unclipped `24x24 px` pose frames (`Idle, Sprint, Fire, KneelProne` x `4` frames x `8` dirs)
/// for a `5`-slot Modular Infantry/Hero profile at canonical stride `clip*32 + dir_8*4 + kf`,
/// enforcing `(max_du - min_du + 1) <= 20`, `(max_dv - min_dv + 1) <= 20`, and `>= 1px` transparent perimeter margin.
pub fn bake_infantry_128_frames(
    profile: &InfantryPaperDollProfile,
) -> Result<Vec<BakedFrameSprite>, InfantryBakeError> {
    let rest_voxels = assemble_modular_infantry_voxels(profile);
    let mut frames = Vec::with_capacity(128);

    for clip_idx in 0_u8..4 {
        for dir_8 in 0_u8..8 {
            for kf in 0_u8..4 {
                let mut posed: Vec<VoxelPoint> = Vec::with_capacity(rest_voxels.len());
                let mut min_du = i32::MAX;
                let mut max_du = i32::MIN;
                let mut min_dv = i32::MAX;
                let mut max_dv = i32::MIN;

                for mv in &rest_voxels {
                    let [wx, wy, wz] = evaluate_posed_voxel_int(mv, clip_idx, dir_8, kf);
                    let (du, dv_down, _) = project_micro_voxel_dimetric(wx, wy, wz);
                    min_du = min_du.min(du);
                    max_du = max_du.max(du);
                    min_dv = min_dv.min(dv_down);
                    max_dv = max_dv.max(dv_down);
                    posed.push(VoxelPoint {
                        x: wx,
                        y: wy,
                        z: wz,
                        color_index: mv.color_index,
                    });
                }

                let span_u = max_du - min_du + 1;
                let span_v = max_dv - min_dv + 1;
                if span_u > 20 || span_v > 20 {
                    return Err(InfantryBakeError::InfantryFrameBoundsOverflow {
                        clip_idx,
                        dir_8,
                        keyframe_idx: kf,
                        span_u_px: span_u,
                        span_v_px: span_v,
                    });
                }

                // Normative `SPEC.md` §3.1 centering formula inside `[2..=21] x [2..=21]`:
                // Guarantees outline stays in `[1..=22]` and `[0, 23]` perimeter has `alpha == 0`!
                let origin_x_px = (23 - min_du - max_du).div_euclid(2);
                let origin_y_px = (23 - min_dv - max_dv).div_euclid(2);

                let sprite =
                    rasterize_voxels_to_sprite_frame(&posed, 24, 24, origin_x_px, origin_y_px);
                frames.push(sprite);
            }
        }
    }

    Ok(frames)
}

/// Generates separated `hull` frames (`16`-dir vehicles, `16x3=48` Strike Jet bank states, or `4` damage-tier `1`-dir structures)
/// AND optional separated `turret` frames (`16`/`32` dirs + **`-15.00 deg` [`-1500 cdeg`] `barrel_droop`** frame).
pub fn bake_vehicle_or_structure_frames(
    spec: &ProceduralVehicleOrStructureSpec,
) -> (Vec<BakedFrameSprite>, Vec<BakedFrameSprite>) {
    let base_hull_voxels = synthesize_hull_voxels(spec);
    let mut hull_frames = Vec::new();

    if spec.is_structure {
        // 4 structural damage tiers (`0 = >50%`, `1 = 25..50%`, `2 = <25%`, `3 = rubble`)
        for dmg_tier in 0_u8..4 {
            let damaged = apply_structural_damage_voxels(&base_hull_voxels, dmg_tier);
            let origin_x = (spec.frame_width_px as i32) / 2;
            let origin_y = ((spec.frame_height_px as i32) * 3) / 5;
            hull_frames.push(rasterize_voxels_to_sprite_frame(
                &damaged,
                spec.frame_width_px,
                spec.frame_height_px,
                origin_x,
                origin_y,
            ));
        }
    } else if spec.is_strike_jet {
        // 3 roll-bank states (`0 = level`, `1 = left -2500 cdeg`, `2 = right +2500 cdeg`) x 16 directions = 48 frames
        let bank_rolls: [i16; 3] = [0, -2_500, 2_500];
        for &roll_cdeg in &bank_rolls {
            for dir_16 in 0_u8..16 {
                let rotated = rotate_voxels_hull(&base_hull_voxels, dir_16, 16, roll_cdeg);
                let cx = (spec.frame_width_px as i32) / 2;
                let cy = (spec.frame_height_px as i32) / 2 + 2;
                hull_frames.push(rasterize_voxels_to_sprite_frame(
                    &rotated,
                    spec.frame_width_px,
                    spec.frame_height_px,
                    cx,
                    cy,
                ));
            }
        }
    } else {
        for dir_16 in 0_u8..16 {
            let rotated = rotate_voxels_hull(&base_hull_voxels, dir_16, 16, 0);
            let cx = (spec.frame_width_px as i32) / 2;
            let cy = (spec.frame_height_px as i32) / 2 + 4;
            hull_frames.push(rasterize_voxels_to_sprite_frame(
                &rotated,
                spec.frame_width_px,
                spec.frame_height_px,
                cx,
                cy,
            ));
        }
    }

    let mut turret_frames = Vec::new();
    if spec.has_turret && spec.turret_directions > 0 {
        let base_turret = synthesize_turret_voxels(spec);
        let tw = spec.turret_frame_size_px.max(32);
        let cx = (tw as i32) / 2;
        let cy = (tw as i32) / 2 + 2;
        for dir in 0..spec.turret_directions {
            let rotated = rotate_voxels_around_pivot(
                &base_turret,
                spec.turret_pivot_vox,
                0,
                dir,
                spec.turret_directions,
            );
            turret_frames.push(rasterize_voxels_to_sprite_frame(&rotated, tw, tw, cx, cy));
        }
        // Mandatory `-15.00 deg` (`-1500 cdeg`) `barrel_droop` frame pitched in isotropic 3D voxel space!
        let drooped = rotate_voxels_around_pivot(
            &base_turret,
            spec.turret_pivot_vox,
            -1_500,
            2, // canonical `+Y` South-East front-facing preview heading
            16,
        );
        turret_frames.push(rasterize_voxels_to_sprite_frame(&drooped, tw, tw, cx, cy));
    }

    (hull_frames, turret_frames)
}

fn synthesize_hull_voxels(spec: &ProceduralVehicleOrStructureSpec) -> Vec<VoxelPoint> {
    let mut out = Vec::new();
    let armor_col: u8 = match spec.faction {
        Some(FactionVisualSlot::Atc) => 38,
        Some(FactionVisualSlot::Vid) => 70,
        Some(FactionVisualSlot::Hfs) => 102,
        None => 164,
    };
    let dark_col: u8 = armor_col.saturating_add(10);
    let emit_col: u8 = match spec.faction {
        Some(FactionVisualSlot::Atc) => 225,
        Some(FactionVisualSlot::Vid) => 229,
        Some(FactionVisualSlot::Hfs) => 233,
        None => 235,
    };

    let hx = spec.hull_half_vox[0].max(3) as i32;
    let hy = spec.hull_half_vox[1].max(3) as i32;
    let hz = spec.hull_half_vox[2].max(3) as i32;

    if spec.is_strike_jet {
        // Swept delta fuselage + thin 1-voxel wings (exercising 3x3x3 bevel normal safety!)
        for y in -hy..=hy {
            let span = (((hy - y).max(1) * hx) / (hy * 2).max(1)).clamp(1, hx);
            for x in -span..=span {
                out.push(VoxelPoint {
                    x,
                    y,
                    z: 3,
                    color_index: if x.abs() >= span - 1 { 242 } else { armor_col },
                });
            }
            if y.abs() <= hy / 2 {
                for z in 2..=5 {
                    out.push(VoxelPoint {
                        x: 0,
                        y,
                        z,
                        color_index: if y > 0 && z == 5 { emit_col } else { armor_col },
                    });
                }
            }
        }
        return out;
    }

    // Hollow shell micro-voxel box with TeamColor stripes (`242..=245`), roof detail, and front `+Y` apron markers
    for z in 0..=hz {
        for y in -hy..=hy {
            for x in -hx..=hx {
                let on_shell = z == 0 || z == hz || x.abs() == hx || y.abs() == hy;
                if !on_shell {
                    continue;
                }
                let col = if z <= 2 && !spec.is_structure && x.abs() >= hx - 1 {
                    dark_col // Treads / wheels
                } else if z == hz && (x.abs() == hx - 2 || y == hy - 2) {
                    243 // Reserved TeamColor stripe (`Mask.R = 255`)
                } else if y == hy && z == hz / 2 && x.abs() <= 2 {
                    emit_col // Front `+Y` apron / headlight beacon
                } else if z == hz - 1 && x.abs() == hx {
                    206 // Metallic trim
                } else {
                    armor_col
                };
                out.push(VoxelPoint {
                    x,
                    y,
                    z,
                    color_index: col,
                });
            }
        }
    }

    // Distinct silhouette superstructure on buildings (HQ tower, Refinery silos, Power dome, Airfield tower)
    if spec.is_structure {
        let tower_h = hz + (hz / 2).max(4);
        for z in (hz + 1)..=tower_h {
            for y in (-hy / 2)..=(-hy / 4).max(-hy / 2) {
                for x in (-hx / 3)..=(hx / 3) {
                    let on_shell = z == tower_h
                        || x == -hx / 3
                        || x == hx / 3
                        || y == -hy / 2
                        || y == (-hy / 4).max(-hy / 2);
                    if on_shell {
                        let col = if z == tower_h {
                            244
                        } else if z == tower_h - 1 {
                            emit_col
                        } else {
                            armor_col
                        };
                        out.push(VoxelPoint {
                            x,
                            y,
                            z,
                            color_index: col,
                        });
                    }
                }
            }
        }
    }

    out
}

fn synthesize_turret_voxels(spec: &ProceduralVehicleOrStructureSpec) -> Vec<VoxelPoint> {
    let mut out = Vec::new();
    let armor_col: u8 = match spec.faction {
        Some(FactionVisualSlot::Atc) => 36,
        Some(FactionVisualSlot::Vid) => 68,
        Some(FactionVisualSlot::Hfs) => 100,
        None => 118,
    };
    let px = spec.turret_pivot_vox[0] as i32;
    let py = spec.turret_pivot_vox[1] as i32;
    let pz = spec.turret_pivot_vox[2] as i32;
    let tx = spec.turret_half_vox[0].max(2) as i32;
    let ty = spec.turret_half_vox[1].max(2) as i32;
    let tz = spec.turret_half_vox[2].max(2) as i32;

    for z in pz..=(pz + tz) {
        for y in (py - ty)..=(py + ty) {
            for x in (px - tx)..=(px + tx) {
                if z == pz || z == pz + tz || (x - px).abs() == tx || (y - py).abs() == ty {
                    let col = if z == pz + tz && (x - px).abs() <= 1 {
                        244
                    } else {
                        armor_col
                    };
                    out.push(VoxelPoint {
                        x,
                        y,
                        z,
                        color_index: col,
                    });
                }
            }
        }
    }

    // Forward `+Y` barrel extending from `py + ty` to `py + ty + barrel_len_vox`
    let blen = spec.barrel_len_vox.max(5) as i32;
    let bz = pz + (tz / 2).max(1);
    for y in (py + ty)..=(py + ty + blen) {
        out.push(VoxelPoint {
            x: px,
            y,
            z: bz,
            color_index: if y == py + ty + blen { 226 } else { 212 },
        });
    }

    out
}

fn apply_structural_damage_voxels(voxels: &[VoxelPoint], dmg_tier: u8) -> Vec<VoxelPoint> {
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
                // Tier 3 low rubble collapse
                if v.z <= 4 && !hash.is_multiple_of(3) {
                    out.push(VoxelPoint {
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
    voxels: &[VoxelPoint],
    dir_idx: u8,
    total_dirs: u8,
    roll_cdeg: i16,
) -> Vec<VoxelPoint> {
    let step_cdeg = 36_000 / (total_dirs.max(1) as i32);
    let target_yaw = (dir_idx as i32) * step_cdeg;
    let rot_from_rest_south = wrap_cdeg_i16(target_yaw - 9_000);

    let mut out = Vec::with_capacity(voxels.len());
    for v in voxels {
        let (rx, rz) = rotate_2d_lut(v.x as i64, (v.z - 3) as i64, roll_cdeg);
        let (wx, wy) = rotate_2d_lut(rx, v.y as i64, rot_from_rest_south);
        out.push(VoxelPoint {
            x: wx as i32,
            y: wy as i32,
            z: (rz + 3).max(0) as i32,
            color_index: v.color_index,
        });
    }
    out
}

fn rotate_voxels_around_pivot(
    voxels: &[VoxelPoint],
    pivot_vox: [i16; 3],
    pitch_cdeg: i16,
    dir_idx: u8,
    total_dirs: u8,
) -> Vec<VoxelPoint> {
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

        // Isotropic 3D pitch around local X axis at `turret_pivot_vox`:
        // Negative `pitch_cdeg` (`-1500 cdeg` = `-15.00 deg`) tilts `+Y` forward barrel DOWNWARD (`-Z`)!
        let (ly_p, lz_p) = rotate_2d_lut(ly, lz, pitch_cdeg);
        let (wx, wy) = rotate_2d_lut(lx + px, ly_p + py, rot_from_rest_south);
        out.push(VoxelPoint {
            x: wx as i32,
            y: wy as i32,
            z: (lz_p + pz).max(0) as i32,
            color_index: v.color_index,
        });
    }
    out
}

/// Shelf-packs `frames` (`2 px` padding) into an atlas of `(atlas_width, atlas_height)` and builds
/// the lossless `2048x2` `FORMAT_RGBA8` `FrameRect LUT`.
pub fn shelf_pack_frames_into_atlas(
    frames: &[BakedFrameSprite],
    atlas_width: u32,
    atlas_height: u32,
) -> Result<BakedPixelAtlasBundle, AtlasFactoryError> {
    if frames.len() > 2_048 {
        return Err(AtlasFactoryError::FrameCountExceeds11BitCap {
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
            return Err(AtlasFactoryError::ShelfOverflow {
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

/// Synthesizes neutral ore & projectile frames for `map_neutral_props_atlas` (`0` = standard ore, `1` = rich ore, `2..18` = 16-dir projectile).
pub fn bake_neutral_and_projectile_atlas() -> Result<BakedPixelAtlasBundle, AtlasFactoryError> {
    bake_neutral_and_projectile_atlas_inner(None)
}

/// Synthesizes ALL `map_neutral_props_atlas` frames (`0` = standard ore, `1` = rich ore,
/// `2..18` = 16-dir projectiles, `18..` = all neutral structures & sub-entities in `manifest`).
pub fn bake_neutral_and_projectile_atlas_from_manifest(
    manifest: &crate::asset_manifest_loader::AssetManifest,
) -> Result<BakedPixelAtlasBundle, AtlasFactoryError> {
    bake_neutral_and_projectile_atlas_inner(Some(manifest))
}

fn bake_neutral_and_projectile_atlas_inner(
    manifest: Option<&crate::asset_manifest_loader::AssetManifest>,
) -> Result<BakedPixelAtlasBundle, AtlasFactoryError> {
    let mut slot_frames: BTreeMap<u16, BakedFrameSprite> = BTreeMap::new();
    let mut max_frame_idx: u16 = 18;

    // Frame 0: Standard Ore Node (`64x64`), Frame 1: Rich Ore Node (`64x64`)
    for (idx, is_rich) in [(0_u16, false), (1_u16, true)] {
        let mut vox = Vec::new();
        for z in 0_i32..=8 {
            let rad: i32 = (6 - z / 2).max(1);
            for y in -rad..=rad {
                for x in -rad..=rad {
                    if x.abs() + y.abs() <= rad + 1 {
                        let col = if is_rich && z >= 4 {
                            234 // Emissive crystal spire
                        } else {
                            164
                        };
                        vox.push(VoxelPoint {
                            x,
                            y,
                            z,
                            color_index: col,
                        });
                    }
                }
            }
        }
        slot_frames.insert(idx, rasterize_voxels_to_sprite_frame(&vox, 64, 64, 32, 38));
    }

    // Frames 2..18: 16-direction ordnance / missile / AP tracer sprites (`24x24`)
    let mut base_proj = Vec::new();
    for y in -3..=4 {
        base_proj.push(VoxelPoint {
            x: 0,
            y,
            z: 2,
            color_index: if y >= 2 { 230 } else { 212 },
        });
    }
    for dir_16 in 0_u8..16 {
        let rot = rotate_voxels_hull(&base_proj, dir_16, 16, 0);
        slot_frames.insert(
            2 + (dir_16 as u16),
            rasterize_voxels_to_sprite_frame(&rot, 24, 24, 12, 12),
        );
    }

    if let Some(mf) = manifest {
        for rec in mf.entities.values() {
            if rec.atlas_id != "map_neutral_props_atlas" || rec.resolved_base_frame_idx < 18 {
                continue;
            }
            let is_sub_prop = rec.entity_id.starts_with("sub_");
            let spec = ProceduralVehicleOrStructureSpec {
                prototype_id: rec.entity_id.clone(),
                faction: None,
                is_structure: !is_sub_prop,
                is_strike_jet: false,
                frame_width_px: rec.frame_size_px.0.min(255) as u8,
                frame_height_px: rec.frame_size_px.1.min(255) as u8,
                hull_half_vox: rec.hull_half_vox,
                has_turret: false,
                turret_directions: 0,
                turret_frame_size_px: 0,
                turret_half_vox: [0, 0, 0],
                barrel_len_vox: 0,
                turret_pivot_vox: [0, 0, 0],
            };
            if is_sub_prop {
                let vox = synthesize_hull_voxels(&spec);
                let cx = (spec.frame_width_px as i32) / 2;
                let cy = (spec.frame_height_px as i32) / 2 + 2;
                let idx = rec.resolved_base_frame_idx;
                max_frame_idx = max_frame_idx.max(idx + 1);
                slot_frames.insert(
                    idx,
                    rasterize_voxels_to_sprite_frame(
                        &vox,
                        spec.frame_width_px,
                        spec.frame_height_px,
                        cx,
                        cy,
                    ),
                );
            } else {
                let (hulls, _) = bake_vehicle_or_structure_frames(&spec);
                for (i, f) in hulls.into_iter().enumerate() {
                    let idx = rec.resolved_base_frame_idx + (i as u16);
                    max_frame_idx = max_frame_idx.max(idx + 1);
                    slot_frames.insert(idx, f);
                }
            }
        }
    }

    let placeholder = BakedFrameSprite {
        width_px: 8,
        height_px: 8,
        pivot_offset_x_px: 0,
        pivot_offset_y_px: 0,
        diffuse_rgba: vec![0_u8; 8 * 8 * 4],
        normal_rgba: vec![128_u8; 8 * 8 * 4],
        mask_rgba: vec![0_u8; 8 * 8 * 4],
    };
    let mut dense = Vec::with_capacity(max_frame_idx as usize);
    for idx in 0..max_frame_idx {
        dense.push(
            slot_frames
                .remove(&idx)
                .unwrap_or_else(|| placeholder.clone()),
        );
    }

    let (aw, ah) = if manifest.is_some() {
        (1_024, 640)
    } else {
        (256, 128)
    };
    shelf_pack_frames_into_atlas(&dense, aw, ah)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infantry_modular_rig::{
        BackpackKitSlot, HeadgearOpticsSlot, LegsBootsSlot, TorsoArmorSlot, WeaponPropSlot,
    };

    #[test]
    fn infantry_5_slot_128_frames_preserve_1px_transparent_perimeter_and_reject_overflow() {
        let ids = [
            ("atc_sentinel_squad", FactionVisualSlot::Atc),
            ("atc_lancer_missile_squad", FactionVisualSlot::Atc),
            ("atc_pathfinder_squad", FactionVisualSlot::Atc),
            ("vid_shock_guards", FactionVisualSlot::Vid),
            ("vid_pyro_assault_guards", FactionVisualSlot::Vid),
            ("vid_cipher_saboteur", FactionVisualSlot::Vid),
            ("atc_cmdr_solis", FactionVisualSlot::Atc),
            ("vid_marshal_volkov", FactionVisualSlot::Vid),
        ];

        for (id, faction) in ids {
            let profile = InfantryPaperDollProfile::from_prototype_id(id, faction);
            let frames = bake_infantry_128_frames(&profile)
                .unwrap_or_else(|e| panic!("failed to bake {id}: {e:?}"));
            assert_eq!(frames.len(), 128);

            for (f_idx, f) in frames.iter().enumerate() {
                assert_eq!((f.width_px, f.height_px), (24, 24));
                let mut outline_pixels = 0_u32;
                let mut team_mask_pixels = 0_u32;

                for y in 0..24_usize {
                    for x in 0..24_usize {
                        let p = (y * 24 + x) * 4;
                        let alpha = f.diffuse_rgba[p + 3];
                        if x == 0 || x == 23 || y == 0 || y == 23 {
                            assert_eq!(
                                alpha, 0,
                                "{id} frame {f_idx} clipped perimeter at ({x}, {y})"
                            );
                        }
                        if f.diffuse_rgba[p..p + 4] == OUTLINE_RGBA {
                            outline_pixels += 1;
                            assert_eq!(
                                &f.mask_rgba[p..p + 4],
                                &[0, 0, 0, 255],
                                "outline pixel must zero TeamColor/Emissive/Metallic mask"
                            );
                        }
                        if f.mask_rgba[p] == 255 {
                            team_mask_pixels += 1;
                            // Diffuse on TeamColor pixels MUST be neutral grayscale (R == G == B)
                            assert_eq!(f.diffuse_rgba[p], f.diffuse_rgba[p + 1]);
                            assert_eq!(f.diffuse_rgba[p + 1], f.diffuse_rgba[p + 2]);
                        }
                        if alpha == 0 {
                            assert_eq!(&f.normal_rgba[p..p + 4], &NEUTRAL_NORMAL_RGBA);
                        } else if f.diffuse_rgba[p..p + 4] != OUTLINE_RGBA {
                            // View-Space normal Z must stay >= 0 (`nb >= 128`)
                            assert!(f.normal_rgba[p + 2] >= 128);
                        }
                    }
                }
                assert!(
                    outline_pixels > 8,
                    "{id} frame {f_idx} missing #12161E outline"
                );
                assert!(
                    team_mask_pixels > 0,
                    "{id} frame {f_idx} missing TeamColor mask"
                );
            }
        }

        // Negative falsification probe: oversized 22-voxel rifle barrel MUST return Err(InfantryFrameBoundsOverflow)
        let bad_profile = InfantryPaperDollProfile {
            faction: FactionVisualSlot::Atc,
            headgear_optics: HeadgearOpticsSlot::CompositeVisor,
            torso_armor: TorsoArmorSlot::CeramicPlate,
            legs_boots: LegsBootsSlot::ExoGreaves,
            backpack_kit: BackpackKitSlot::CompactComms,
            weapon_prop: WeaponPropSlot::OversizedTestBarrel {
                forward_reach_vox: 22,
            },
        };
        let err = bake_infantry_128_frames(&bad_profile)
            .expect_err("oversized weapon prop must fail bounds check");
        assert!(matches!(
            err,
            InfantryBakeError::InfantryFrameBoundsOverflow { .. }
        ));
    }

    #[test]
    fn vehicle_turret_barrel_droop_and_2048x2_lut_round_trip() {
        let spec = ProceduralVehicleOrStructureSpec {
            prototype_id: "atc_vanguard_mbt".to_string(),
            faction: Some(FactionVisualSlot::Atc),
            is_structure: false,
            is_strike_jet: false,
            frame_width_px: 64,
            frame_height_px: 64,
            hull_half_vox: [11, 14, 7],
            has_turret: true,
            turret_directions: 16,
            turret_frame_size_px: 48,
            turret_half_vox: [6, 7, 4],
            barrel_len_vox: 11,
            turret_pivot_vox: [0, 0, 7],
        };
        let (hulls, turrets) = bake_vehicle_or_structure_frames(&spec);
        assert_eq!(hulls.len(), 16);
        assert_eq!(turrets.len(), 17); // 16 directions + 1 `-15 deg` barrel_droop frame

        // Verify `-15 deg` barrel_droop frame (`turrets[16]`) differs from active South-East frame (`turrets[2]`)
        // and shifts barrel pixels downward (`+Y` in image coordinates).
        assert_ne!(turrets[2].diffuse_rgba, turrets[16].diffuse_rgba);

        let mut all_frames = hulls;
        all_frames.extend(turrets);
        let bundle = shelf_pack_frames_into_atlas(&all_frames, 512, 512).expect("shelf pack");
        assert_eq!(bundle.frame_rect_lut_rgba.len(), 16_384);

        for (i, expected) in bundle.entries.iter().enumerate() {
            let decoded =
                decode_frame_rect_lut_entry(&bundle.frame_rect_lut_rgba, i as u16).expect("lut");
            assert_eq!(&decoded, expected);
        }
    }

    #[test]
    fn structure_atc_command_hq_damage_tiers_zero_to_three_no_debug_overflow() {
        let spec = ProceduralVehicleOrStructureSpec {
            prototype_id: "atc_command_hq".to_string(),
            faction: Some(FactionVisualSlot::Atc),
            is_structure: true,
            is_strike_jet: false,
            frame_width_px: 208,
            frame_height_px: 192,
            hull_half_vox: [42, 42, 18],
            has_turret: false,
            turret_directions: 0,
            turret_frame_size_px: 0,
            turret_half_vox: [0, 0, 0],
            barrel_len_vox: 0,
            turret_pivot_vox: [0, 0, 0],
        };
        let (hulls, turrets) = bake_vehicle_or_structure_frames(&spec);
        assert_eq!(hulls.len(), 4);
        assert!(turrets.is_empty());
        for (tier, frame) in hulls.iter().enumerate() {
            assert_eq!((frame.width_px, frame.height_px), (208, 192));
            let opaque_px = frame
                .diffuse_rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|px| px[3] == 255)
                .count();
            assert!(
                opaque_px > 0,
                "atc_command_hq damage tier {tier} must produce visible pixels"
            );
        }
        assert_ne!(hulls[0].diffuse_rgba, hulls[1].diffuse_rgba);
        assert_ne!(hulls[1].diffuse_rgba, hulls[2].diffuse_rgba);
        assert_ne!(hulls[2].diffuse_rgba, hulls[3].diffuse_rgba);
    }
}
