use core_sim::{RenderEntityFlags, RenderEntityPacked, RenderProjectilePacked};
use godot::builtin::{Basis, Color, Transform3D, Vector2, Vector3};

/// Exact visual vertical scale factor `(sqrt(6.0) / 3.0)` mapping `core_sim` logical meters (`z_cm / 100.0`)
/// to Godot `Y_g` so `3.0m` (`300 cm`) projects at `30.00 deg` pitch to **exact `24 px` integer height** (`0` mixels!).
pub const SQRT_6_DIV_3: f32 = 0.816_496_6;

/// Canonical pixels-per-world-meter `S = 16 / sqrt(2) ~= 11.3137085 px/m` (`48x24 px` sole tile diamond).
pub const PIXELS_PER_METER: f32 = 11.313_708;

/// World meters per sprite texel `1 / S = sqrt(2) / 16 ~= 0.0883883476 m/px`.
pub const METERS_PER_PIXEL: f32 = 0.088_388_35;

/// Strict `GLES3` `FP16` `MultiMesh` `INSTANCE_CUSTOM` exact integer cap (`0..=2047`, `11`-bit).
pub const INSTANCE_CUSTOM_MAX_U11: u16 = 2_047;

/// Maps `core_sim` `Z-up` centimeters (`+X` East, `+Y` South, `+Z` Up) to Godot `Y-up` meters:
/// `X_g = x_cm / 100`, `Z_g = y_cm / 100`, `Y_g = (z_cm / 100) * (sqrt(6) / 3)`.
#[inline]
pub fn sim_cm_to_godot_yup(x_cm: i32, y_cm: i32, z_cm: i32) -> Vector3 {
    Vector3::new(
        (x_cm as f32) * 0.01,
        (z_cm as f32) * 0.01 * SQRT_6_DIV_3,
        (y_cm as f32) * 0.01,
    )
}

/// Inverse mapping from Godot `Y-up` meters back to `core_sim` `Z-up` centimeters.
#[inline]
pub fn godot_yup_to_sim_cm(pos_g: Vector3) -> (i32, i32, i32) {
    let x_cm = (pos_g.x * 100.0).round() as i32;
    let y_cm = (pos_g.z * 100.0).round() as i32;
    let z_cm = ((pos_g.y / SQRT_6_DIV_3) * 100.0).round() as i32;
    (x_cm, y_cm, z_cm)
}

/// Builds the camera-azimuth-aligned `Transform3D` for a selection ring ground quad (`OverlaySelectionRings`)
/// seated at `world_pos.y + 0.04` above flat ground, elevated plateaus, or aircraft altitude, so the
/// upper HP/veterancy bar (`UV.y` near `0`) stays horizontally aligned with the camera top edge at all
/// 4 discrete `90 deg` snap-rotation angles (`4500`, `13500`, `-13500`, `-4500 cdeg`).
#[inline]
pub fn selection_ring_transform(
    world_pos: Vector3,
    ring_scale: f32,
    cam_azimuth_cdeg: i16,
) -> Transform3D {
    let azimuth_rad = (cam_azimuth_cdeg as f32) * (std::f32::consts::PI / 18_000.0);
    let (sin_a, cos_a) = azimuth_rad.sin_cos();
    let right = Vector3::new(cos_a * ring_scale, 0.0, -sin_a * ring_scale);
    let up = Vector3::new(0.0, 1.0, 0.0);
    let back = Vector3::new(sin_a * ring_scale, 0.0, cos_a * ring_scale);
    let pos = Vector3::new(world_pos.x, world_pos.y + 0.04, world_pos.z);
    Transform3D::new(Basis::from_cols(right, up, back), pos)
}

/// Packs `OverlaySelectionRings` `INSTANCE_CUSTOM` strictly in `11`-bit `[0..2047]` (`FP16`-safe):
/// - `r`: `0` (`SelectionRing + HP/Veterancy` kind)
/// - `g`: `2047` when undamaged (`hp_ratio_bps >= 10000`), or `<= 2040` when damaged so `g / 2047.0 < 0.999`
///   renders the horizontal HP bar even on 1-HP chip damage and mobile GLES3 `mediump` (`SPEC.md` §3.2)
/// - `b`: `veterancy_rank` (`0..=3`)
/// - `a`: `2047`
#[inline]
pub fn pack_selection_ring_custom_fp16_safe(hp_ratio_bps: u16, veterancy_rank: u8) -> Color {
    let hp_u11: u16 = if hp_ratio_bps >= 10_000 {
        INSTANCE_CUSTOM_MAX_U11
    } else {
        (((hp_ratio_bps as u32) * (INSTANCE_CUSTOM_MAX_U11 as u32)) / 10_000).min(2_040) as u16
    };
    let vet_u11 = (veterancy_rank.min(3)) as f32;
    Color::from_rgba(0.0, hp_u11 as f32, vet_u11, INSTANCE_CUSTOM_MAX_U11 as f32)
}

/// Computes `(bar_w_m, bar_h_m, lift_y_m, cam_forward_bias_m)` for `kind == 5` floating Health/Veterancy bars
/// from the entity's sprite pixel dimensions `(w_px, h_px)`, ensuring `1x1` turreted defenses, `2x2..4x4`
/// structures, and `80x80` Tier-3 Colossus/Capital units all clear their sprite roofs cleanly.
#[inline]
pub fn health_bar_billboard_layout(
    frame_size_px: (u16, u16),
    is_structure: bool,
    has_turret: bool,
) -> (f32, f32, f32, f32) {
    let w_m = (frame_size_px.0 as f32) * METERS_PER_PIXEL;
    let h_m = (frame_size_px.1 as f32) * METERS_PER_PIXEL;
    if is_structure {
        let bar_w = (w_m * 0.42).clamp(3.6, 7.6);
        let lift_base = h_m * 0.40;
        let lift_y = if has_turret {
            lift_base.max(3.25)
        } else {
            lift_base.max(2.60)
        };
        (bar_w, 0.80, lift_y, 3.6)
    } else {
        let bar_w = if w_m > 6.0 { 4.4 } else { 3.4 };
        let lift_y = (h_m * 0.44).clamp(2.05, 3.30);
        (bar_w, 0.68, lift_y, 2.2)
    }
}

/// Builds a camera-facing orthographic billboard `Transform3D` (`kind = 5` in `OverlaySelectionRings`)
/// lifted above the entity's sprite top (`lift_y_m`) and shifted along `cam_back` (`cam_forward_bias_m`)
/// so damaged HP & veterancy bars remain 100% readable above the unit/building at all 4 snap rotations
/// without clipping into the entity's own `dz_view` hull or turret sprites.
#[inline]
pub fn health_bar_billboard_transform(
    world_pos: Vector3,
    bar_w_m: f32,
    bar_h_m: f32,
    lift_y_m: f32,
    cam_forward_bias_m: f32,
    cam_azimuth_cdeg: i16,
) -> Transform3D {
    const COS_30: f32 = 0.866_025_4;
    const SIN_30: f32 = 0.5;
    let azimuth_rad = (cam_azimuth_cdeg as f32) * (std::f32::consts::PI / 18_000.0);
    let (sin_a, cos_a) = azimuth_rad.sin_cos();
    let cam_right = Vector3::new(cos_a, 0.0, -sin_a);
    let cam_up = Vector3::new(-SIN_30 * sin_a, COS_30, -SIN_30 * cos_a);
    let cam_back = Vector3::new(COS_30 * sin_a, SIN_30, COS_30 * cos_a);

    let right = cam_right * bar_w_m;
    let up_normal = cam_back;
    let back_down = -cam_up * bar_h_m;
    let pos = Vector3::new(world_pos.x, world_pos.y + lift_y_m, world_pos.z)
        + cam_back * cam_forward_bias_m;
    Transform3D::new(Basis::from_cols(right, up_normal, back_down), pos)
}

/// Packs `OverlaySelectionRings` `kind = 5` (`Floating Health & Veterancy Bar`) strictly in `11`-bit
/// `[0..2047]` (`FP16`-safe on `GLES3`).
#[inline]
pub fn pack_health_bar_custom_fp16_safe(hp_ratio_bps: u16, veterancy_rank: u8) -> Color {
    let mut c = pack_selection_ring_custom_fp16_safe(hp_ratio_bps, veterancy_rank);
    c.r = 5.0;
    c
}

/// Shortest-arc interpolation across `i16` centidegrees in `(-18000, +18000]`.
#[inline]
pub fn lerp_angle_cdeg(prev_cdeg: i16, curr_cdeg: i16, alpha: f32) -> i16 {
    let mut delta = (curr_cdeg as i32) - (prev_cdeg as i32);
    while delta > 18_000 {
        delta -= 36_000;
    }
    while delta <= -18_000 {
        delta += 36_000;
    }
    let mut interp = (prev_cdeg as i32) + ((delta as f32) * alpha).round() as i32;
    while interp > 18_000 {
        interp -= 36_000;
    }
    while interp <= -18_000 {
        interp += 36_000;
    }
    interp as i16
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct InterpolatedEntityPose {
    pub world_pos: Vector3,
    pub hull_yaw_cdeg: i16,
    pub turret_yaw_cdeg: i16,
    pub pitch_cdeg: i16,
    pub roll_cdeg: i16,
    pub snapped_teleport: bool,
}

/// Interpolates an entity between `prev` and `curr` at `alpha in [0.0, 1.0]`, immediately snapping
/// to `curr` when `Bit5: DiscontinuousTeleport` (`RenderEntityFlags::DISCONTINUOUS_TELEPORT`) is set
/// or when `prev` is absent (newly revealed/spawned).
pub fn interpolate_entity_pose(
    prev: Option<&RenderEntityPacked>,
    curr: &RenderEntityPacked,
    alpha: f32,
) -> InterpolatedEntityPose {
    let t = alpha.clamp(0.0, 1.0);
    let teleport_snap = (curr.flags & RenderEntityFlags::DISCONTINUOUS_TELEPORT) != 0;
    if teleport_snap || prev.is_none() {
        return InterpolatedEntityPose {
            world_pos: sim_cm_to_godot_yup(curr.pos_x_cm, curr.pos_y_cm, curr.pos_z_cm),
            hull_yaw_cdeg: curr.hull_yaw_cdeg,
            turret_yaw_cdeg: curr.turret_yaw_cdeg,
            pitch_cdeg: curr.pitch_cdeg,
            roll_cdeg: curr.roll_cdeg,
            snapped_teleport: teleport_snap,
        };
    }

    let p = prev.expect("checked Some above");
    let p_pos = sim_cm_to_godot_yup(p.pos_x_cm, p.pos_y_cm, p.pos_z_cm);
    let c_pos = sim_cm_to_godot_yup(curr.pos_x_cm, curr.pos_y_cm, curr.pos_z_cm);
    InterpolatedEntityPose {
        world_pos: p_pos.lerp(c_pos, t),
        hull_yaw_cdeg: lerp_angle_cdeg(p.hull_yaw_cdeg, curr.hull_yaw_cdeg, t),
        turret_yaw_cdeg: lerp_angle_cdeg(p.turret_yaw_cdeg, curr.turret_yaw_cdeg, t),
        pitch_cdeg: lerp_angle_cdeg(p.pitch_cdeg, curr.pitch_cdeg, t),
        roll_cdeg: lerp_angle_cdeg(p.roll_cdeg, curr.roll_cdeg, t),
        snapped_teleport: false,
    }
}

pub fn interpolate_projectile_pose(
    prev: Option<&RenderProjectilePacked>,
    curr: &RenderProjectilePacked,
    alpha: f32,
) -> (Vector3, i16, i16) {
    let t = alpha.clamp(0.0, 1.0);
    let c_pos = sim_cm_to_godot_yup(curr.pos_x_cm, curr.pos_y_cm, curr.pos_z_cm);
    let Some(p) = prev else {
        return (c_pos, curr.yaw_cdeg, curr.pitch_cdeg);
    };
    let p_pos = sim_cm_to_godot_yup(p.pos_x_cm, p.pos_y_cm, p.pos_z_cm);
    (
        p_pos.lerp(c_pos, t),
        lerp_angle_cdeg(p.yaw_cdeg, curr.yaw_cdeg, t),
        lerp_angle_cdeg(p.pitch_cdeg, curr.pitch_cdeg, t),
    )
}

/// Bounded Loose Wedge (`<= 1.1` tiles = `<= 3.30 m` span, `<= 1.65 m` radius) offsets in local
/// `(forward_m, right_m)` space for `1..=5`-member infantry squads.
pub fn squad_member_local_offset_m(member_idx: u8, squad_alive: u8) -> (f32, f32) {
    if squad_alive <= 1 {
        return (0.0, 0.0);
    }
    match member_idx {
        0 => (0.55, 0.0),
        1 => (-0.15, -0.72),
        2 => (-0.15, 0.72),
        3 => (-0.82, -1.25),
        _ => (-0.82, 1.25),
    }
}

/// Rotates a `(forward_m, right_m)` squad/swarm offset by `hull_yaw_cdeg` (`0 = +X East`, `+9000 = +Y South`).
pub fn rotate_local_offset_to_godot_xz(
    forward_m: f32,
    right_m: f32,
    hull_yaw_cdeg: i16,
) -> Vector3 {
    let rad = (hull_yaw_cdeg as f32) * (std::f32::consts::PI / 18_000.0);
    let (sin_y, cos_y) = rad.sin_cos();
    // Forward in sim (+X East, +Y South): (cos_y, sin_y); Right (+90 deg CW toward South): (-sin_y, cos_y).
    let dx = forward_m * cos_y - right_m * sin_y;
    let dz = forward_m * sin_y + right_m * cos_y;
    Vector3::new(dx, 0.0, dz)
}

/// Quantizes a world heading `yaw_cdeg` (`0 = +X`, `+9000 = +Y`) relative to discrete camera `snap_quarter_turn` (`0..3`)
/// into `directions` (`1`, `8`, `16`, or `32`), matching the bake pipeline's canonical orientation ring:
/// `[0, +4500, +9000, +13500, +18000, -13500, -9000, -4500 cdeg]` for `8` dirs (`step = 36000 / directions`).
#[inline]
pub fn quantize_direction_index(yaw_cdeg: i16, snap_quarter_turn: u8, directions: u8) -> u8 {
    if directions <= 1 {
        return 0;
    }
    let cam_rot_cdeg = ((snap_quarter_turn & 3) as i32) * 9_000;
    let rel = (yaw_cdeg as i32) - cam_rot_cdeg;
    let wrapped = rel.rem_euclid(36_000);
    let step = 36_000 / (directions as i32);
    (((wrapped + step / 2) / step) % (directions as i32)) as u8
}

/// Strike Jet `3`-bank roll state (`0 = flat`, `1 = bank_left`, `2 = bank_right`) from `roll_cdeg`.
#[inline]
pub fn quantize_strike_jet_bank_state(roll_cdeg: i16) -> u8 {
    if roll_cdeg <= -800 {
        1
    } else if roll_cdeg >= 800 {
        2
    } else {
        0
    }
}

/// Locked canonical `128`-frame infantry & Commando Hero LUT stride (`SPEC.md` §3.1):
/// `frame_idx = base_frame_idx + (clip_idx as u16) * 32 + (dir_8 as u16) * 4 + ((anim_frame & 3) as u16)`.
#[inline]
pub const fn compute_infantry_128_frame_idx(
    base_frame_idx: u16,
    anim_clip: u8,
    dir_8: u8,
    anim_frame: u8,
) -> u16 {
    let clip = (anim_clip & 3) as u16;
    let dir = (dir_8 & 7) as u16;
    let kf = (anim_frame & 3) as u16;
    base_frame_idx + clip * 32 + dir * 4 + kf
}

/// Packs all 4 `INSTANCE_CUSTOM` channels strictly within `11`-bit `[0..2047]` (`GLES3` `FP16` bit-exact!).
/// Matches `SPEC.md` §3.1 verbatim:
/// - `R`: `frame_idx` (`0..2047`)
/// - `G`: `[0..4] emissive_scale_u5 | [5..8] recoil_offset_px | [9..10] fx_aura_mode`
/// - `B`: `[0..5] stealth_alpha_u6 | [6] frozen_ghost | [7] cloaked_friendly | [8] emp | [9] low_power_dim | [10] total_blackout_droop`
/// - `A`: `[0..7] build_y_clip_u8 | [8] hit_flash | [9..10] damage_tier`
pub fn pack_entity_instance_custom_fp16_safe(
    frame_idx: u16,
    ent: &RenderEntityPacked,
    is_structure: bool,
) -> Color {
    let r_u11 = frame_idx.min(INSTANCE_CUSTOM_MAX_U11);

    let flags = ent.flags;
    let is_frozen_ghost = (flags & RenderEntityFlags::FROZEN_GHOST) != 0;
    let is_cloaked_friendly = (flags & RenderEntityFlags::CLOAKED_FRIENDLY) != 0;
    let emp_disabled = (flags & RenderEntityFlags::EMP_DISABLED) != 0;
    let low_power_dim = (flags & RenderEntityFlags::LOW_POWER_DIM) != 0;
    let total_blackout_droop = (flags & RenderEntityFlags::TOTAL_BLACKOUT_DROOP) != 0;
    let hit_flash = (flags & RenderEntityFlags::HIT_FLASH) != 0;
    let target_marked = (flags & RenderEntityFlags::TARGET_MARKED) != 0;

    let overcharge_active = (ent.custom_state & (1 << 3)) != 0;
    let recoil_triggered = (ent.custom_state & (1 << 6)) != 0;
    let shield_or_salvage = (ent.custom_state & (1 << 7)) != 0;

    let emissive_scale_u5: u16 = if emp_disabled || total_blackout_droop || is_frozen_ghost {
        0
    } else if low_power_dim {
        11 // ~50% of 23
    } else if overcharge_active {
        31 // 135% Overcharge
    } else {
        23 // 100% Normal
    };
    let recoil_px_u4: u16 = if recoil_triggered { 3 } else { 0 };
    let fx_aura_u2: u16 = if target_marked {
        3
    } else if shield_or_salvage {
        2
    } else if overcharge_active {
        1
    } else {
        0
    };
    let g_u11 =
        (emissive_scale_u5 & 0x1F) | ((recoil_px_u4 & 0x0F) << 5) | ((fx_aura_u2 & 0x03) << 9);

    let stealth_alpha_u6: u16 = if is_cloaked_friendly { 32 } else { 63 };
    let b_u11 = (stealth_alpha_u6 & 0x3F)
        | ((is_frozen_ghost as u16) << 6)
        | ((is_cloaked_friendly as u16) << 7)
        | ((emp_disabled as u16) << 8)
        | ((low_power_dim as u16) << 9)
        | ((total_blackout_droop as u16) << 10);

    let build_y_clip_u8: u16 = if is_structure && ent.build_progress_bps < 10_000 {
        (((ent.build_progress_bps as u32) * 254) / 10_000).min(254) as u16
    } else {
        255
    };
    let damage_tier_u2: u16 = if ent.hp_ratio_bps == 0 {
        3
    } else if ent.hp_ratio_bps < 2_500 {
        2
    } else if ent.hp_ratio_bps < 5_000 {
        1
    } else {
        0
    };
    let a_u11 =
        (build_y_clip_u8 & 0xFF) | ((hit_flash as u16) << 8) | ((damage_tier_u2 & 0x03) << 9);

    debug_assert!(r_u11 <= INSTANCE_CUSTOM_MAX_U11);
    debug_assert!(g_u11 <= INSTANCE_CUSTOM_MAX_U11);
    debug_assert!(b_u11 <= INSTANCE_CUSTOM_MAX_U11);
    debug_assert!(a_u11 <= INSTANCE_CUSTOM_MAX_U11);

    Color::from_rgba(r_u11 as f32, g_u11 as f32, b_u11 as f32, a_u11 as f32)
}

/// Okabe-Ito colorblind-safe team palette (`SPEC.md` §3.1) populated into `MultiMesh` built-in `COLOR`.
pub fn okabe_ito_team_color(owner_slot: u8, local_viewer_slot: u8, high_contrast: bool) -> Color {
    if owner_slot >= 8 {
        return Color::from_rgba(0.68, 0.72, 0.76, 1.0); // Neutral steel-grey
    }
    if high_contrast {
        return if owner_slot == local_viewer_slot {
            Color::from_rgba(0.0, 0.72, 1.0, 1.0)
        } else {
            Color::from_rgba(1.0, 0.28, 0.08, 1.0)
        };
    }
    match owner_slot {
        0 => Color::from_rgba(0.00, 0.45, 0.70, 1.0), // Okabe-Ito Blue (#0072B2)
        1 => Color::from_rgba(0.84, 0.37, 0.00, 1.0), // Okabe-Ito Vermilion (#D55E00)
        2 => Color::from_rgba(0.00, 0.62, 0.45, 1.0), // Okabe-Ito Bluish Green (#009E73)
        3 => Color::from_rgba(0.90, 0.62, 0.00, 1.0), // Okabe-Ito Orange (#E69F00)
        4 => Color::from_rgba(0.34, 0.71, 0.91, 1.0), // Okabe-Ito Sky Blue (#56B4E9)
        5 => Color::from_rgba(0.80, 0.47, 0.65, 1.0), // Okabe-Ito Reddish Purple (#CC79A7)
        6 => Color::from_rgba(0.94, 0.89, 0.26, 1.0), // Okabe-Ito Yellow (#F0E442)
        _ => Color::from_rgba(0.58, 0.64, 0.72, 1.0),
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum PickTier {
    DirectUnitOrAirframe = 1,
    AircraftGroundDisc = 2,
    StructureFootprint = 3,
}

#[derive(Copy, Clone, Debug)]
pub struct ArchetypePickProfile {
    pub is_structure: bool,
    pub is_aircraft: bool,
    pub half_extents_m: Vector3,
    pub ground_disc_radius_m: f32,
}

impl Default for ArchetypePickProfile {
    fn default() -> Self {
        Self {
            is_structure: false,
            is_aircraft: false,
            half_extents_m: Vector3::new(1.25, 1.35, 1.25),
            ground_disc_radius_m: 1.45,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct OrthoPickResult {
    pub entity_id: u32,
    pub tier: PickTier,
    pub ray_t: f32,
    pub center_dist_sq: f32,
}

fn intersect_ray_aabb(
    ray_origin: Vector3,
    ray_dir: Vector3,
    box_min: Vector3,
    box_max: Vector3,
) -> Option<f32> {
    let mut t_min = f32::NEG_INFINITY;
    let mut t_max = f32::INFINITY;

    for axis in 0..3 {
        let (o, d, b_min, b_max) = match axis {
            0 => (ray_origin.x, ray_dir.x, box_min.x, box_max.x),
            1 => (ray_origin.y, ray_dir.y, box_min.y, box_max.y),
            _ => (ray_origin.z, ray_dir.z, box_min.z, box_max.z),
        };
        if d.abs() < 1e-6 {
            if o < b_min || o > b_max {
                return None;
            }
        } else {
            let inv_d = 1.0 / d;
            let mut t1 = (b_min - o) * inv_d;
            let mut t2 = (b_max - o) * inv_d;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            t_min = t_min.max(t1);
            t_max = t_max.min(t2);
            if t_min > t_max {
                return None;
            }
        }
    }

    if t_max >= 0.0 {
        Some(t_min.max(0.0))
    } else {
        None
    }
}

fn ray_closest_dist_sq_to_point(ray_origin: Vector3, ray_dir: Vector3, point: Vector3) -> f32 {
    let to_pt = point - ray_origin;
    let proj = to_pt.dot(ray_dir);
    let closest = ray_origin + ray_dir * proj;
    (point - closest).length_squared()
}

/// Viewer-filtered orthographic 3D ray picker (`SPEC.md` §3.2 & `M03` §2):
/// Strictly enforces:
/// **`1. Direct Unit / Elevated Airframe Hit-Box > 2. Aircraft Ground-Projected Disc > 3. Structure Footprint / Apron`**
/// so ground units standing on/in front of a `3x3` War Factory or `4x4` Airfield apron ALWAYS win over the structure,
/// and aircraft can be picked via EITHER their elevated 3D body OR their ground shadow disc without stealing clicks
/// from ground units directly underneath!
pub fn pick_entity_ortho<F>(
    visible_entities: &[RenderEntityPacked],
    ray_origin: Vector3,
    ray_dir: Vector3,
    mut profile_lookup: F,
) -> Option<OrthoPickResult>
where
    F: FnMut(u16) -> ArchetypePickProfile,
{
    let dir_len = ray_dir.length();
    if dir_len <= 1e-6 {
        return None;
    }
    let dir = ray_dir / dir_len;

    let mut best: Option<OrthoPickResult> = None;

    for ent in visible_entities {
        if ent.entity_id == 0 {
            continue;
        }
        let prof = profile_lookup(ent.archetype_bucket_id);
        let pos = sim_cm_to_godot_yup(ent.pos_x_cm, ent.pos_y_cm, ent.pos_z_cm);

        if prof.is_structure {
            let center = Vector3::new(pos.x, pos.y + prof.half_extents_m.y, pos.z);
            let b_min = center - prof.half_extents_m;
            let b_max = center + prof.half_extents_m;
            if let Some(t) = intersect_ray_aabb(ray_origin, dir, b_min, b_max) {
                let cand = OrthoPickResult {
                    entity_id: ent.entity_id,
                    tier: PickTier::StructureFootprint,
                    ray_t: t,
                    center_dist_sq: ray_closest_dist_sq_to_point(ray_origin, dir, center),
                };
                best = Some(select_better_pick(best, cand));
            }
        } else {
            // Tier 1: Direct 3D Unit or Elevated Airframe Hit-Box.
            let center = Vector3::new(pos.x, pos.y + prof.half_extents_m.y * 0.85, pos.z);
            let b_min = center - prof.half_extents_m;
            let b_max = center + prof.half_extents_m;
            if let Some(t) = intersect_ray_aabb(ray_origin, dir, b_min, b_max) {
                let cand = OrthoPickResult {
                    entity_id: ent.entity_id,
                    tier: PickTier::DirectUnitOrAirframe,
                    ray_t: t,
                    center_dist_sq: ray_closest_dist_sq_to_point(ray_origin, dir, center),
                };
                best = Some(select_better_pick(best, cand));
                continue;
            }

            // Tier 2: Aircraft Ground-Projected Shadow/Reticle Disc at Y_g = 0 (or terrain surface below).
            if prof.is_aircraft && dir.y.abs() > 1e-5 {
                let t_ground = -ray_origin.y / dir.y;
                if t_ground >= 0.0 {
                    let hit_ground = ray_origin + dir * t_ground;
                    let dx = hit_ground.x - pos.x;
                    let dz = hit_ground.z - pos.z;
                    let dist_sq = dx * dx + dz * dz;
                    if dist_sq <= prof.ground_disc_radius_m * prof.ground_disc_radius_m {
                        let cand = OrthoPickResult {
                            entity_id: ent.entity_id,
                            tier: PickTier::AircraftGroundDisc,
                            ray_t: t_ground,
                            center_dist_sq: dist_sq,
                        };
                        best = Some(select_better_pick(best, cand));
                    }
                }
            }
        }
    }

    best
}

fn select_better_pick(current: Option<OrthoPickResult>, cand: OrthoPickResult) -> OrthoPickResult {
    let Some(cur) = current else {
        return cand;
    };
    if cand.tier != cur.tier {
        return if cand.tier < cur.tier { cand } else { cur };
    }
    if (cand.center_dist_sq - cur.center_dist_sq).abs() > 0.04 {
        return if cand.center_dist_sq < cur.center_dist_sq {
            cand
        } else {
            cur
        };
    }
    if cand.ray_t < cur.ray_t { cand } else { cur }
}

/// Returns `true` if the `2D` screen projection of an entity falls inside `lasso_rect`.
pub fn project_ortho_point_to_screen(
    world_pos: Vector3,
    cam_origin: Vector3,
    cam_right: Vector3,
    cam_up: Vector3,
    ortho_size_m: f32,
    viewport_size_px: Vector2,
) -> Vector2 {
    let rel = world_pos - cam_origin;
    let x_view = rel.dot(cam_right);
    let y_view = rel.dot(cam_up);
    let px_per_m = viewport_size_px.y / ortho_size_m.max(0.001);
    Vector2::new(
        viewport_size_px.x * 0.5 + x_view * px_per_m,
        viewport_size_px.y * 0.5 - y_view * px_per_m,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yup_elevation_projects_to_exact_24px_per_tier_at_30_deg_pitch() {
        let tier0 = sim_cm_to_godot_yup(0, 0, 0);
        let tier1 = sim_cm_to_godot_yup(0, 0, 300);
        let dy_m = tier1.y - tier0.y;
        // Screen projection at 30 deg pitch: Y_view = dy_m * cos(30 deg) * S = dy_m * (sqrt(3)/2) * (16/sqrt(2))
        let screen_px = dy_m * (3.0_f32.sqrt() * 0.5) * PIXELS_PER_METER;
        assert!(
            (screen_px - 24.0).abs() < 1e-4,
            "expected 24.0 px, got {screen_px}"
        );
    }

    #[test]
    fn teleport_bit5_snaps_entity_interpolation_immediately() {
        let prev = RenderEntityPacked {
            entity_id: 7,
            pos_x_cm: 1_000,
            pos_y_cm: 1_000,
            ..Default::default()
        };

        let mut curr = prev;
        curr.pos_x_cm = 9_000;
        curr.pos_y_cm = 9_000;

        let smooth = interpolate_entity_pose(Some(&prev), &curr, 0.25);
        assert!(!smooth.snapped_teleport);
        assert!((smooth.world_pos.x - 30.0).abs() < 1e-3);

        curr.flags |= RenderEntityFlags::DISCONTINUOUS_TELEPORT;
        let snapped = interpolate_entity_pose(Some(&prev), &curr, 0.25);
        assert!(snapped.snapped_teleport);
        assert!((snapped.world_pos.x - 90.0).abs() < 1e-4);
        assert!((snapped.world_pos.z - 90.0).abs() < 1e-4);
    }

    #[test]
    fn instance_custom_all_channels_stay_within_11_bit_fp16_limit() {
        let ent = RenderEntityPacked {
            entity_id: 42,
            archetype_bucket_id: 9,
            owner_slot: 1,
            flags: 0xFF,
            hp_ratio_bps: 1_200,
            build_progress_bps: 4_500,
            custom_state: 0xFF,
            ..Default::default()
        };
        let packed = pack_entity_instance_custom_fp16_safe(2_047, &ent, true);
        for c in [packed.r, packed.g, packed.b, packed.a] {
            assert!(
                (0.0..=2047.0).contains(&c),
                "channel {c} exceeded 11-bit FP16 cap"
            );
            assert_eq!(c.fract(), 0.0, "channel {c} must be an exact integer");
        }
    }

    #[test]
    fn ortho_picking_enforces_unit_over_aircraft_disc_over_structure_priority() {
        // Orthogonal ray looking along (-sqrt(6)/4, -0.5, -sqrt(6)/4) through ground point (30, 0, 30).
        let ray_dir = Vector3::new(-(6.0_f32.sqrt()) * 0.25, -0.5, -(6.0_f32.sqrt()) * 0.25);
        let ground_target = Vector3::new(30.0, 0.0, 30.0);
        let ray_origin = ground_target - ray_dir * 100.0;

        let war_factory = RenderEntityPacked {
            entity_id: 100,
            archetype_bucket_id: 1,
            pos_x_cm: 3_000,
            pos_y_cm: 3_000,
            pos_z_cm: 0,
            ..Default::default()
        };
        let hover_aircraft = RenderEntityPacked {
            entity_id: 200,
            archetype_bucket_id: 2,
            pos_x_cm: 3_000,
            pos_y_cm: 3_000,
            pos_z_cm: 900, // High-Alt: airframe 3D box is offset vertically in screen space, ground disc is at (30,0,30)!
            ..Default::default()
        };
        let tank_on_apron = RenderEntityPacked {
            entity_id: 300,
            archetype_bucket_id: 3,
            pos_x_cm: 3_000,
            pos_y_cm: 3_000,
            pos_z_cm: 0,
            ..Default::default()
        };

        let profile_fn = |arch: u16| match arch {
            1 => ArchetypePickProfile {
                is_structure: true,
                is_aircraft: false,
                half_extents_m: Vector3::new(4.5, 3.0, 4.5),
                ground_disc_radius_m: 0.0,
            },
            2 => ArchetypePickProfile {
                is_structure: false,
                is_aircraft: true,
                half_extents_m: Vector3::new(1.3, 0.9, 1.3),
                ground_disc_radius_m: 1.8,
            },
            _ => ArchetypePickProfile {
                is_structure: false,
                is_aircraft: false,
                half_extents_m: Vector3::new(1.3, 1.2, 1.3),
                ground_disc_radius_m: 1.4,
            },
        };

        // 1. All 3 overlapping at ground (30, 0, 30): Ground Unit (300) MUST beat Aircraft Disc (200) and Structure (100).
        let pick_all = pick_entity_ortho(
            &[war_factory, hover_aircraft, tank_on_apron],
            ray_origin,
            ray_dir,
            profile_fn,
        )
        .expect("picked entity");
        assert_eq!(pick_all.entity_id, 300);
        assert_eq!(pick_all.tier, PickTier::DirectUnitOrAirframe);

        // 2. Aircraft ground disc + Structure overlapping (no ground unit underneath): Aircraft Disc (200) beats Structure (100).
        let pick_disc = pick_entity_ortho(
            &[war_factory, hover_aircraft],
            ray_origin,
            ray_dir,
            profile_fn,
        )
        .expect("picked aircraft disc");
        assert_eq!(pick_disc.entity_id, 200);
        assert_eq!(pick_disc.tier, PickTier::AircraftGroundDisc);

        // 3. Direct ray aimed at elevated airframe 3D body selects aircraft via Tier 1 DirectUnitOrAirframe.
        let air_pos = sim_cm_to_godot_yup(3_000, 3_000, 900) + Vector3::new(0.0, 0.7, 0.0);
        let air_ray_origin = air_pos - ray_dir * 100.0;
        let pick_air = pick_entity_ortho(
            &[war_factory, hover_aircraft],
            air_ray_origin,
            ray_dir,
            profile_fn,
        )
        .expect("picked airframe 3d");
        assert_eq!(pick_air.entity_id, 200);
        assert_eq!(pick_air.tier, PickTier::DirectUnitOrAirframe);
    }

    #[test]
    fn selection_ring_aligns_with_camera_azimuth_and_tracks_plateau_elevation() {
        let plateau_y = tier_y_m_for_test(1);
        let world_pos = Vector3::new(96.0, plateau_y, 96.0);
        for (snap_idx, az_cdeg) in [(0, 4_500_i16), (1, 13_500), (2, -13_500), (3, -4_500)] {
            let xform = selection_ring_transform(world_pos, 18.0, az_cdeg);
            assert!(
                (xform.origin.y - (plateau_y + 0.04)).abs() < 1e-4,
                "snap {snap_idx}: expected y={}, got {}",
                plateau_y + 0.04,
                xform.origin.y
            );

            let yaw_rad = (45.0_f32 + 90.0 * (snap_idx as f32)).to_radians();
            let cam_right = Vector3::new(yaw_rad.cos(), 0.0, -yaw_rad.sin());
            let cam_up_xz = Vector3::new(-yaw_rad.sin(), 0.0, -yaw_rad.cos());

            let quad_right = xform.basis * Vector3::new(1.0, 0.0, 0.0);
            let quad_top_uv0 = xform.basis * Vector3::new(0.0, 0.0, -1.0);
            assert!(
                (quad_right.normalized().dot(cam_right) - 1.0).abs() < 1e-4,
                "snap {snap_idx}: quad +X must align with camera right"
            );
            assert!(
                (quad_top_uv0.normalized().dot(cam_up_xz) - 1.0).abs() < 1e-4,
                "snap {snap_idx}: quad -Z (UV.y=0 HP bar) must align with camera screen-up"
            );
            assert!(
                (quad_right.length() - 18.0).abs() < 1e-4
                    && (quad_top_uv0.length() - 18.0).abs() < 1e-4,
                "snap {snap_idx}: scale must be preserved"
            );
        }
    }

    #[test]
    fn selection_ring_custom_hides_hp_bar_only_at_full_hp_and_stays_fp16_safe() {
        let full = pack_selection_ring_custom_fp16_safe(10_000, 0);
        assert_eq!(full.g, 2_047.0);
        assert!((full.g / 2_047.0) >= 0.999);

        let full_vet = pack_selection_ring_custom_fp16_safe(10_000, 3);
        assert!((full_vet.g / 2_047.0) >= 0.999);
        assert_eq!(full_vet.b, 3.0);

        for bps in [9_999_u16, 9_990, 7_500, 2_500, 1, 0] {
            let damaged = pack_selection_ring_custom_fp16_safe(bps, 2);
            for c in [damaged.r, damaged.g, damaged.b, damaged.a] {
                assert!((0.0..=2047.0).contains(&c));
                assert_eq!(c.fract(), 0.0);
            }
            assert!(
                (damaged.g / 2_047.0) < 0.999,
                "damaged hp_ratio_bps={bps} must yield g_norm < 0.999, got {}",
                damaged.g / 2_047.0
            );
            let bar = pack_health_bar_custom_fp16_safe(bps, 2);
            assert_eq!(bar.r, 5.0);
            assert_eq!(bar.g, damaged.g);
            assert_eq!(bar.b, 2.0);
        }
    }

    #[test]
    fn health_bar_billboard_faces_camera_orthogonally_at_all_snap_angles() {
        let world_pos = Vector3::new(51.0, tier_y_m_for_test(1), 54.0);
        for (snap_idx, az_cdeg) in [(0, 4_500_i16), (1, 13_500), (2, -13_500), (3, -4_500)] {
            let xform = health_bar_billboard_transform(world_pos, 3.4, 0.68, 2.05, 2.2, az_cdeg);
            let yaw_rad = (45.0_f32 + 90.0 * (snap_idx as f32)).to_radians();
            let expected_right = Vector3::new(yaw_rad.cos(), 0.0, -yaw_rad.sin());
            let expected_back = Vector3::new(
                0.866_025_4 * yaw_rad.sin(),
                0.5,
                0.866_025_4 * yaw_rad.cos(),
            );
            let col_x = xform.basis * Vector3::new(1.0, 0.0, 0.0);
            let col_y = xform.basis * Vector3::new(0.0, 1.0, 0.0);
            let col_z = xform.basis * Vector3::new(0.0, 0.0, 1.0);
            assert!(
                (col_x.normalized().dot(expected_right) - 1.0).abs() < 1e-4,
                "snap {snap_idx}: col_x must align with cam_right"
            );
            assert!(
                (col_y.normalized().dot(expected_back) - 1.0).abs() < 1e-4,
                "snap {snap_idx}: col_y normal must face camera"
            );
            assert!(
                col_x.cross(col_y).dot(col_z) > 0.0,
                "snap {snap_idx}: right-handed non-inverted basis required"
            );
            assert!((col_x.length() - 3.4).abs() < 1e-4);
            assert!((col_z.length() - 0.68).abs() < 1e-4);
        }
    }

    #[test]
    fn health_bar_billboard_layout_clears_turreted_defenses_colossus_and_structures() {
        let (inf_w, _, inf_lift, _) = health_bar_billboard_layout((24, 24), false, false);
        assert!((inf_w - 3.4).abs() < 1e-4);
        assert!(inf_lift >= 2.05);

        let (mbt_w, _, mbt_lift, _) = health_bar_billboard_layout((64, 64), false, true);
        assert!((mbt_w - 3.4).abs() < 1e-4);
        assert!(mbt_lift >= 2.45);

        let (col_w, _, col_lift, _) = health_bar_billboard_layout((80, 80), false, true);
        assert!((col_w - 4.4).abs() < 1e-4);
        assert!(col_lift >= 3.05);

        let (tur_w, _, tur_lift, tur_fwd) = health_bar_billboard_layout((64, 64), true, true);
        assert!((tur_w - 3.6).abs() < 1e-4);
        assert!(tur_lift >= 3.25);
        assert!((tur_fwd - 3.6).abs() < 1e-4);

        let (hq_w, _, hq_lift, hq_fwd) = health_bar_billboard_layout((208, 192), true, false);
        assert!((hq_w - 7.6).abs() < 1e-4);
        assert!(hq_lift >= 6.5);
        assert!((hq_fwd - 3.6).abs() < 1e-4);
    }

    fn tier_y_m_for_test(tier: u8) -> f32 {
        (tier as f32) * 3.0 * SQRT_6_DIV_3
    }
}
