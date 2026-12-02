use std::collections::BTreeMap;

use core_sim::{
    CloakMode, FOW_R8_VISIBLE, NavDomain, RenderEntityFlags, RenderEntityPacked, RenderFrameArena,
    RenderProjectileFlags, SimVfxEvent, SimWorld, SuperweaponPatternKind, TILE_SIZE_CM, TraitBits,
};
use godot::classes::{Node3D, OmniLight3D};
use godot::prelude::*;

use crate::asset_manifest_loader::{VfxBufferKind, VfxClipManifestRecord};
use crate::coords_and_picking::{
    INSTANCE_CUSTOM_MAX_U11, interpolate_entity_pose, okabe_ito_team_color,
    pack_entity_instance_custom_fp16_safe, quantize_direction_index, sim_cm_to_godot_yup,
};
use crate::multimesh_pools::{
    CAP_VFX_ADDITIVE, CAP_VFX_ALPHA_COSMETIC, CAP_VFX_NIGHT_HEADLIGHTS, CAP_VFX_PERSISTENT_ZONES,
    CAP_VFX_RIBBONS, CAP_VFX_SCORCH_DECALS, CAP_VFX_TANK_TREADS, CAP_VFX_TURRET_POPOFF,
    CAP_VFX_WATER_WAKES, FactionVisualSlot, MultiMeshBucketKey, MultiMeshPoolManager,
};
use crate::sim_bridge_node::ArchetypeVisualEntry;

pub const POOL_OMNI_LIGHTS: usize = 6;
pub const MAX_DESTROYED_RUBBLE_SCARS: usize = 64;

/// Strictly `11`-bit `[0..2047]` `FP16`-safe `INSTANCE_CUSTOM` packer for `vfx_flipbook_25d*.gdshader`.
#[inline]
pub fn pack_vfx_flipbook_custom_fp16_safe(
    frame_idx: u16,
    alpha_or_intensity_u10: u16,
    flip_x: bool,
    scale_u10: u16,
    flags_u11: u16,
) -> Color {
    let r = frame_idx.min(INSTANCE_CUSTOM_MAX_U11);
    let g = (alpha_or_intensity_u10 & 0x03FF) | ((flip_x as u16) << 10);
    let b = scale_u10.clamp(1, 1_023);
    let a = flags_u11.min(INSTANCE_CUSTOM_MAX_U11);
    Color::from_rgba(r as f32, g as f32, b as f32, a as f32)
}

/// Strictly `11`-bit `[0..2047]` `FP16`-safe `INSTANCE_CUSTOM` packer for `vfx_pixel_ribbon_25d.gdshader`.
#[inline]
pub fn pack_vfx_ribbon_custom_fp16_safe(
    ribbon_kind: u16,
    phase_u11: u16,
    intensity_u11: u16,
    flags_u11: u16,
) -> Color {
    Color::from_rgba(
        ribbon_kind.min(INSTANCE_CUSTOM_MAX_U11) as f32,
        phase_u11.min(INSTANCE_CUSTOM_MAX_U11) as f32,
        intensity_u11.min(INSTANCE_CUSTOM_MAX_U11) as f32,
        flags_u11.min(INSTANCE_CUSTOM_MAX_U11) as f32,
    )
}

/// Strictly `11`-bit `[0..2047]` `FP16`-safe `INSTANCE_CUSTOM` packer for `vfx_battlefield_decal_25d.gdshader`.
#[inline]
pub fn pack_vfx_decal_custom_fp16_safe(
    decal_kind: u16,
    fade_u11: u16,
    variant_u11: u16,
    flags_u11: u16,
) -> Color {
    Color::from_rgba(
        decal_kind.min(INSTANCE_CUSTOM_MAX_U11) as f32,
        fade_u11.min(INSTANCE_CUSTOM_MAX_U11) as f32,
        variant_u11.min(INSTANCE_CUSTOM_MAX_U11) as f32,
        flags_u11.min(INSTANCE_CUSTOM_MAX_U11) as f32,
    )
}

#[derive(Copy, Clone, Debug)]
pub struct ResolvedClipSlot {
    pub base_frame_idx: u16,
    pub frame_count: u16,
    pub ticks_per_frame: u16,
    pub buffer_kind: VfxBufferKind,
}

impl Default for ResolvedClipSlot {
    fn default() -> Self {
        Self {
            base_frame_idx: 0,
            frame_count: 1,
            ticks_per_frame: 2,
            buffer_kind: VfxBufferKind::Light,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct VfxClipCatalog {
    pub muzzle_flash_kinetic: ResolvedClipSlot,
    pub muzzle_flash_autocannon: ResolvedClipSlot,
    pub helion_plasma_burst: ResolvedClipSlot,
    pub helion_beam_flare: ResolvedClipSlot,
    pub arc_rail_lightning: ResolvedClipSlot,
    pub emp_pulse_arc: ResolvedClipSlot,
    pub shell_explosion_small_light: ResolvedClipSlot,
    pub shell_explosion_small_color: ResolvedClipSlot,
    pub artillery_explosion_large_light: ResolvedClipSlot,
    pub artillery_explosion_large_color: ResolvedClipSlot,
    pub smoke_plume_tactical: ResolvedClipSlot,
    pub shrapnel_impact_sparks: ResolvedClipSlot,
    pub shrapnel_impact_dust: ResolvedClipSlot,
    pub turret_cookoff_fire: ResolvedClipSlot,
    pub crater_burn_embers: ResolvedClipSlot,
    pub water_splash_shell: ResolvedClipSlot,
    pub naval_wake_foam: ResolvedClipSlot,
    pub hazmat_zone_cloud: ResolvedClipSlot,
    pub solaris_orbital_lance: ResolvedClipSlot,
    pub tremor_siege_salvo: ResolvedClipSlot,
    pub eclipse_tectonic_swarm: ResolvedClipSlot,
}

impl VfxClipCatalog {
    pub fn from_manifest_clips(clips: &BTreeMap<String, VfxClipManifestRecord>) -> Self {
        let lookup = |name: &str, default_kind: VfxBufferKind| -> ResolvedClipSlot {
            if let Some(c) = clips.get(name) {
                ResolvedClipSlot {
                    base_frame_idx: c.base_frame_idx,
                    frame_count: c.frame_count.max(1),
                    ticks_per_frame: c.ticks_per_frame.max(1),
                    buffer_kind: c.buffer_kind,
                }
            } else {
                ResolvedClipSlot {
                    base_frame_idx: 0,
                    frame_count: 1,
                    ticks_per_frame: 2,
                    buffer_kind: default_kind,
                }
            }
        };

        Self {
            muzzle_flash_kinetic: lookup("muzzle_flash_kinetic", VfxBufferKind::Light),
            muzzle_flash_autocannon: lookup("muzzle_flash_autocannon", VfxBufferKind::Light),
            helion_plasma_burst: lookup("helion_plasma_burst", VfxBufferKind::Light),
            helion_beam_flare: lookup("helion_beam_flare", VfxBufferKind::Light),
            arc_rail_lightning: lookup("arc_rail_lightning", VfxBufferKind::Light),
            emp_pulse_arc: lookup("emp_pulse_arc", VfxBufferKind::Light),
            shell_explosion_small_light: lookup(
                "shell_explosion_small_light",
                VfxBufferKind::Light,
            ),
            shell_explosion_small_color: lookup(
                "shell_explosion_small_color",
                VfxBufferKind::Color,
            ),
            artillery_explosion_large_light: lookup(
                "artillery_explosion_large_light",
                VfxBufferKind::Light,
            ),
            artillery_explosion_large_color: lookup(
                "artillery_explosion_large_color",
                VfxBufferKind::Color,
            ),
            smoke_plume_tactical: lookup("smoke_plume_tactical", VfxBufferKind::Color),
            shrapnel_impact_sparks: lookup("shrapnel_impact_sparks", VfxBufferKind::Light),
            shrapnel_impact_dust: lookup("shrapnel_impact_dust", VfxBufferKind::Color),
            turret_cookoff_fire: lookup("turret_cookoff_fire", VfxBufferKind::Light),
            crater_burn_embers: lookup("crater_burn_embers", VfxBufferKind::Color),
            water_splash_shell: lookup("water_splash_shell", VfxBufferKind::Color),
            naval_wake_foam: lookup("naval_wake_foam", VfxBufferKind::Color),
            hazmat_zone_cloud: lookup("hazmat_zone_cloud", VfxBufferKind::Color),
            solaris_orbital_lance: lookup("solaris_orbital_lance", VfxBufferKind::Light),
            tremor_siege_salvo: lookup("tremor_siege_salvo", VfxBufferKind::Light),
            eclipse_tectonic_swarm: lookup("eclipse_tectonic_swarm", VfxBufferKind::Light),
        }
    }
}

#[derive(Copy, Clone, Debug)]
struct ActiveFlipbookVfx {
    clip: ResolvedClipSlot,
    world_pos: Vector3,
    tint: Color,
    elapsed_sec: f32,
    duration_sec: f32,
    scale_u10: u16,
    intensity_u10: u16,
    flip_x: bool,
    flags_u11: u16,
    is_superweapon: bool,
    looping: bool,
}

#[derive(Copy, Clone, Debug)]
struct ActiveRibbonVfx {
    kind: u16, // 0=Tracer, 1=SmokeTrail, 2=CiwsStream, 3=HelionBeam, 4=ArcRailLightning, 5=EmpShockwaveRing, 6=SolarisSkyBeam, 7=EclipseFissure
    p0: Vector3,
    p1: Vector3,
    width_m: f32,
    tint: Color,
    elapsed_sec: f32,
    duration_sec: f32,
    intensity_u11: u16,
    flags_u11: u16,
    is_superweapon: bool,
}

#[derive(Copy, Clone, Debug)]
struct ActiveGroundDecal {
    kind: u16, // 0=ScorchCrater, 1=TankTread, 2=WaterWake, 3=NightHeadlightCone, 4=TelegraphRing, 5=LightSplash, 6=GroundFissure
    pos: Vector3,
    yaw_rad: f32,
    width_m: f32,
    length_m: f32,
    tint: Color,
    elapsed_sec: f32,
    duration_sec: f32,
    variant_u11: u16,
    flags_u11: u16,
    permanent: bool,
}

#[derive(Copy, Clone, Debug)]
struct ActiveTurretPopOff {
    pos: Vector3,
    vel: Vector3,
    ground_y: f32,
    yaw_cdeg: i16,
    spin_cdeg_per_sec: i32,
    elapsed_sec: f32,
    duration_sec: f32,
    faction: FactionVisualSlot,
    turret_base_frame_idx: u16,
    turret_directions: u8,
    team_color: Color,
}

#[derive(Copy, Clone, Debug)]
struct DestroyedStructureRubble {
    body_key: MultiMeshBucketKey,
    rubble_frame_idx: u16,
    world_pos: Vector3,
    sink_offset_m: f32,
    elapsed_sec: f32,
    team_color: Color,
}

#[derive(Copy, Clone, Debug, Default)]
struct PooledOmniLightState {
    active: bool,
    pos: Vector3,
    color: Color,
    peak_energy: f32,
    range_m: f32,
    elapsed_sec: f32,
    duration_sec: f32,
}

#[derive(Copy, Clone, Debug)]
struct ActiveSuperweaponShowcase {
    pattern: SuperweaponPatternKind,
    center_cm: (i32, i32),
    center_z_cm: i32,
    elapsed_sec: f32,
    duration_sec: f32,
    stage_fired_mask: u32,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct VfxTelemetrySnapshot {
    pub vfx_clips_count: u32,
    pub thermal_governor_tier: i32,
    pub strategic_zoom: bool,
    pub competitive_clarity_mode: bool,
    pub night_combat_mode: bool,
    pub active_additive_count: i32,
    pub active_alpha_cosmetic_count: i32,
    pub active_persistent_zones_count: i32,
    pub active_ribbons_count: i32,
    pub active_scorch_decals_count: i32,
    pub active_tank_treads_count: i32,
    pub active_water_wakes_count: i32,
    pub active_turret_popoff_count: i32,
    pub active_night_headlights_count: i32,
    pub active_omni_lights_count: i32,
    pub active_rubble_count: i32,
    pub total_vfx_events_routed: u64,
    pub superweapon_spectacles_triggered: u64,
}

pub struct VfxEngine {
    pub catalog: VfxClipCatalog,
    pub vfx_clips_count: u32,
    pub thermal_governor_tier: i32,
    pub strategic_zoom: bool,
    pub competitive_clarity_mode: bool,
    pub night_combat_mode: bool,
    pub telemetry: VfxTelemetrySnapshot,

    additive_particles: Vec<ActiveFlipbookVfx>,
    cosmetic_particles: Vec<ActiveFlipbookVfx>,
    persistent_zones: Vec<ActiveFlipbookVfx>,
    ribbons: Vec<ActiveRibbonVfx>,

    scorch_decals: Vec<ActiveGroundDecal>,
    scorch_cursor: usize,
    tank_treads: Vec<ActiveGroundDecal>,
    tread_cursor: usize,
    water_wakes: Vec<ActiveGroundDecal>,
    wake_cursor: usize,

    turret_popoffs: Vec<ActiveTurretPopOff>,
    destroyed_rubble: Vec<DestroyedStructureRubble>,
    rubble_cursor: usize,

    light_states: [PooledOmniLightState; POOL_OMNI_LIGHTS],
    omni_lights: Vec<Gd<OmniLight3D>>,
    light_cursor: usize,

    superweapon_showcases: Vec<ActiveSuperweaponShowcase>,
    seen_strike_uids: Vec<u32>,
    prev_alive_entities: BTreeMap<u32, RenderEntityPacked>,
    prev_tick_processed: u32,
    rng_state: u64,
}

impl Default for VfxEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl VfxEngine {
    pub fn new() -> Self {
        Self {
            catalog: VfxClipCatalog::default(),
            vfx_clips_count: 0,
            thermal_governor_tier: 0,
            strategic_zoom: false,
            competitive_clarity_mode: false,
            night_combat_mode: false,
            telemetry: VfxTelemetrySnapshot::default(),
            additive_particles: Vec::with_capacity(CAP_VFX_ADDITIVE as usize),
            cosmetic_particles: Vec::with_capacity(CAP_VFX_ALPHA_COSMETIC as usize),
            persistent_zones: Vec::with_capacity(CAP_VFX_PERSISTENT_ZONES as usize),
            ribbons: Vec::with_capacity(CAP_VFX_RIBBONS as usize),
            scorch_decals: Vec::with_capacity(CAP_VFX_SCORCH_DECALS as usize),
            scorch_cursor: 0,
            tank_treads: Vec::with_capacity(CAP_VFX_TANK_TREADS as usize),
            tread_cursor: 0,
            water_wakes: Vec::with_capacity(CAP_VFX_WATER_WAKES as usize),
            wake_cursor: 0,
            turret_popoffs: Vec::with_capacity(CAP_VFX_TURRET_POPOFF as usize),
            destroyed_rubble: Vec::with_capacity(MAX_DESTROYED_RUBBLE_SCARS),
            rubble_cursor: 0,
            light_states: [PooledOmniLightState::default(); POOL_OMNI_LIGHTS],
            omni_lights: Vec::with_capacity(POOL_OMNI_LIGHTS),
            light_cursor: 0,
            superweapon_showcases: Vec::with_capacity(16),
            seen_strike_uids: Vec::with_capacity(16),
            prev_alive_entities: BTreeMap::new(),
            prev_tick_processed: 0,
            rng_state: 0x9E37_79B9_7F4A_7C15,
        }
    }

    pub fn initialize_for_match(
        &mut self,
        clips: &BTreeMap<String, VfxClipManifestRecord>,
        mut parent_3d: Option<Gd<Node3D>>,
    ) {
        self.teardown();
        self.catalog = VfxClipCatalog::from_manifest_clips(clips);
        self.vfx_clips_count = clips.len() as u32;
        self.telemetry.vfx_clips_count = self.vfx_clips_count;

        if let Some(ref mut root) = parent_3d {
            for idx in 0..POOL_OMNI_LIGHTS {
                let mut light = OmniLight3D::new_alloc();
                light.set_name(&format!("VfxOmniLight_{idx}"));
                light.set_param(godot::classes::light_3d::Param::RANGE, 18.0);
                light.set_param(godot::classes::light_3d::Param::ENERGY, 0.0);
                light.set_param(godot::classes::light_3d::Param::ATTENUATION, 1.4);
                light.set_shadow(false);
                light.set_visible(false);
                root.add_child(&light);
                self.omni_lights.push(light);
            }
        }
    }

    pub fn teardown(&mut self) {
        for light in self.omni_lights.drain(..) {
            if let Some(mut parent) = light.get_parent() {
                parent.remove_child(&light);
            }
            light.free();
        }
        self.light_states = [PooledOmniLightState::default(); POOL_OMNI_LIGHTS];
        self.additive_particles.clear();
        self.cosmetic_particles.clear();
        self.persistent_zones.clear();
        self.ribbons.clear();
        self.scorch_decals.clear();
        self.scorch_cursor = 0;
        self.tank_treads.clear();
        self.tread_cursor = 0;
        self.water_wakes.clear();
        self.wake_cursor = 0;
        self.turret_popoffs.clear();
        self.destroyed_rubble.clear();
        self.rubble_cursor = 0;
        self.superweapon_showcases.clear();
        self.seen_strike_uids.clear();
        self.prev_alive_entities.clear();
        self.prev_tick_processed = 0;
        self.telemetry = VfxTelemetrySnapshot {
            vfx_clips_count: self.vfx_clips_count,
            thermal_governor_tier: self.thermal_governor_tier,
            strategic_zoom: self.strategic_zoom,
            competitive_clarity_mode: self.competitive_clarity_mode,
            night_combat_mode: self.night_combat_mode,
            ..Default::default()
        };
    }

    #[inline]
    fn next_u32(&mut self) -> u32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        (x >> 16) as u32
    }

    /// Processes deterministic `SimVfxEvent`s, entity destruction/treads/wakes, and active `superweapon_strikes`.
    pub fn on_sim_tick(
        &mut self,
        curr_frame: &RenderFrameArena,
        sim_world: Option<&SimWorld>,
        archetypes: &BTreeMap<u16, ArchetypeVisualEntry>,
        viewer_slot: u8,
    ) {
        let cur_tick = curr_frame.tick;
        if cur_tick == self.prev_tick_processed && cur_tick != 0 {
            return;
        }
        self.prev_tick_processed = cur_tick;

        // 1. Route viewer-filtered `SimVfxEvent`s
        let vfx_len = (curr_frame.vfx_event_count as usize).min(curr_frame.vfx_events.len());
        for &ev in curr_frame.vfx_events.iter().take(vfx_len) {
            self.route_sim_vfx_event(&ev, viewer_slot, sim_world);
        }

        // 2. Detect newly destroyed entities for turret pop-off / rubble sink, plus treads & water wakes
        let vis_len = (curr_frame.visible_entity_count as usize).min(curr_frame.entities.len());
        let mut next_alive: BTreeMap<u32, RenderEntityPacked> = BTreeMap::new();
        for ent in &curr_frame.entities[..vis_len] {
            if ent.entity_id == 0 || (ent.flags & RenderEntityFlags::FROZEN_GHOST) != 0 {
                continue;
            }
            next_alive.insert(ent.entity_id, *ent);

            let Some(arch) = archetypes.get(&ent.archetype_bucket_id) else {
                continue;
            };
            if arch.is_structure || arch.is_infantry_or_hero {
                continue;
            }

            if let Some(prev) = self.prev_alive_entities.get(&ent.entity_id) {
                let dx = ent.pos_x_cm - prev.pos_x_cm;
                let dy = ent.pos_y_cm - prev.pos_y_cm;
                let dist_sq = (dx as i64) * (dx as i64) + (dy as i64) * (dy as i64);
                if dist_sq >= 100 {
                    let yaw_rad = (ent.hull_yaw_cdeg as f32) * (std::f32::consts::PI / 18_000.0);
                    let pos_g = sim_cm_to_godot_yup(ent.pos_x_cm, ent.pos_y_cm, ent.pos_z_cm);
                    let in_water = arch.is_naval_only
                        || sim_world.is_some_and(|w| {
                            let tc = w
                                .terrain
                                .world_cm_to_clamped_tile(ent.pos_x_cm, ent.pos_y_cm);
                            let t = w.terrain.tile_at(tc.x, tc.y);
                            t.is_deep_naval_only() || t.is_flooded()
                        });
                    if in_water {
                        self.push_water_wake(pos_g, yaw_rad);
                        if cur_tick.is_multiple_of(3) {
                            self.spawn_cosmetic(
                                self.catalog.naval_wake_foam,
                                pos_g,
                                Color::from_rgba(0.85, 0.96, 1.0, 0.85),
                                0.55,
                                128,
                                0,
                            );
                        }
                    } else if !arch.is_aircraft && cur_tick.is_multiple_of(2) {
                        self.push_tank_tread(pos_g, yaw_rad);
                    }
                }
            }
        }

        // Check entities that vanished since last tick
        let vanished: Vec<RenderEntityPacked> = self
            .prev_alive_entities
            .iter()
            .filter(|(id, prev)| !next_alive.contains_key(id) && prev.hp_ratio_bps > 0)
            .map(|(_, prev)| *prev)
            .collect();
        for dead in vanished {
            // Only spawn destruction if truly dead in SimWorld (or world absent in tests)
            let still_exists_alive = sim_world
                .and_then(|w| w.entities.get(dead.entity_id))
                .is_some_and(|e| e.hp_current > 0);
            if !still_exists_alive {
                self.on_entity_destroyed_visual(&dead, archetypes, viewer_slot);
            }
        }
        self.prev_alive_entities = next_alive;

        // 3. Detect newly triggered `SimWorld` active superweapon strikes (`[8]`)
        if let Some(world) = sim_world {
            for strike in &world.traits.superweapon_strikes {
                if strike.active
                    && strike.strike_uid != 0
                    && !self.seen_strike_uids.contains(&strike.strike_uid)
                {
                    if self.seen_strike_uids.len() >= 32 {
                        self.seen_strike_uids.remove(0);
                    }
                    self.seen_strike_uids.push(strike.strike_uid);
                    let z_cm = world.terrain.sample_surface_z_cm(
                        strike.center_x_cm,
                        strike.center_y_cm,
                        NavDomain::Ground,
                    );
                    self.trigger_superweapon_spectacle(
                        strike.pattern,
                        strike.center_x_cm,
                        strike.center_y_cm,
                        z_cm,
                        strike.owner_slot,
                    );
                }
            }
        }
    }

    fn route_sim_vfx_event(
        &mut self,
        ev: &SimVfxEvent,
        viewer_slot: u8,
        sim_world: Option<&SimWorld>,
    ) {
        self.telemetry.total_vfx_events_routed += 1;
        let p0 = sim_cm_to_godot_yup(ev.x0_cm, ev.y0_cm, ev.z0_cm);
        let p1 = sim_cm_to_godot_yup(ev.x1_cm, ev.y1_cm, ev.z1_cm);
        let team_col = okabe_ito_team_color(ev.owner_slot, viewer_slot, false);

        match ev.vfx_id {
            1 => {
                // Weapon fired: muzzle flash + tracer/beam ribbon + impact sparks/dust
                let flash_clip = if (ev.flags & 1) != 0 {
                    self.catalog.helion_plasma_burst
                } else if (ev.flags & 2) != 0 {
                    self.catalog.muzzle_flash_autocannon
                } else {
                    self.catalog.muzzle_flash_kinetic
                };
                self.spawn_additive(
                    flash_clip,
                    p0,
                    Color::from_rgba(1.0, 0.92, 0.72, 1.0),
                    0.35,
                    128,
                    700,
                    0,
                );
                let ribbon_kind = if (ev.flags & 1) != 0 {
                    3 // HelionBeam
                } else if (ev.flags & 4) != 0 {
                    4 // ArcRailLightning
                } else {
                    0 // Tracer
                };
                self.spawn_ribbon(
                    ribbon_kind,
                    p0,
                    p1,
                    if ribbon_kind == 0 { 0.24 } else { 0.48 },
                    team_col,
                    0.28,
                    760,
                    0,
                    false,
                );
                self.spawn_additive(
                    self.catalog.shrapnel_impact_sparks,
                    p1,
                    Color::from_rgba(1.0, 0.85, 0.55, 1.0),
                    0.35,
                    128,
                    640,
                    0,
                );
                self.spawn_cosmetic(
                    self.catalog.shrapnel_impact_dust,
                    p1,
                    Color::from_rgba(0.86, 0.82, 0.74, 0.85),
                    0.45,
                    128,
                    0,
                );
            }
            2 => {
                // Entity destroyed: explosion light + color smoke + omni-light flash + crater scar
                let is_water = sim_world.is_some_and(|w| {
                    let tc = w.terrain.world_cm_to_clamped_tile(ev.x0_cm, ev.y0_cm);
                    let t = w.terrain.tile_at(tc.x, tc.y);
                    t.is_deep_naval_only() || t.is_flooded()
                });
                self.spawn_additive(
                    self.catalog.shell_explosion_small_light,
                    p0,
                    Color::from_rgba(1.0, 0.82, 0.45, 1.0),
                    0.65,
                    160,
                    820,
                    0,
                );
                if is_water {
                    self.spawn_cosmetic(
                        self.catalog.water_splash_shell,
                        p0,
                        Color::from_rgba(0.75, 0.92, 1.0, 0.95),
                        0.75,
                        160,
                        0,
                    );
                } else {
                    self.spawn_cosmetic(
                        self.catalog.shell_explosion_small_color,
                        p0,
                        Color::from_rgba(0.95, 0.88, 0.78, 0.95),
                        0.85,
                        160,
                        0,
                    );
                    self.spawn_cosmetic(
                        self.catalog.smoke_plume_tactical,
                        p0 + Vector3::new(0.0, 0.6, 0.0),
                        Color::from_rgba(0.45, 0.45, 0.48, 0.85),
                        1.4,
                        160,
                        0,
                    );
                    self.push_scorch_crater(p0, 3.2);
                }
                self.trigger_omni_light(
                    p0 + Vector3::new(0.0, 2.2, 0.0),
                    Color::from_rgba(1.0, 0.68, 0.25, 1.0),
                    4.2,
                    16.0,
                    0.42,
                );
            }
            10..=15 => {
                // General Powers (Recon Sweep, Repair/Airdrop, Glide Strike, Orbital Designator, Artillery, EMP)
                let power_idx = ev.vfx_id - 10;
                match power_idx {
                    0 => {
                        self.spawn_ribbon(
                            5, // EmpShockwaveRing
                            p1,
                            p1,
                            10.0,
                            Color::from_rgba(0.32, 0.88, 1.0, 0.95),
                            0.9,
                            720,
                            1,
                            false,
                        );
                    }
                    1 | 3 => {
                        self.spawn_additive(
                            self.catalog.helion_beam_flare,
                            p1,
                            Color::from_rgba(0.45, 0.92, 1.0, 1.0),
                            0.75,
                            192,
                            800,
                            2,
                        );
                        self.spawn_cosmetic(
                            self.catalog.smoke_plume_tactical,
                            p1,
                            Color::from_rgba(0.76, 0.82, 0.88, 0.9),
                            1.1,
                            160,
                            0,
                        );
                    }
                    2 => {
                        self.trigger_superweapon_spectacle(
                            SuperweaponPatternKind::SweepingBeam,
                            ev.x1_cm,
                            ev.y1_cm,
                            ev.z1_cm,
                            ev.owner_slot,
                        );
                    }
                    4 => {
                        self.spawn_additive(
                            self.catalog.artillery_explosion_large_light,
                            p1,
                            Color::from_rgba(1.0, 0.72, 0.28, 1.0),
                            0.85,
                            192,
                            920,
                            2,
                        );
                        self.spawn_cosmetic(
                            self.catalog.artillery_explosion_large_color,
                            p1,
                            Color::from_rgba(0.92, 0.84, 0.72, 0.95),
                            1.1,
                            192,
                            0,
                        );
                        self.push_scorch_crater(p1, 5.0);
                        self.trigger_omni_light(
                            p1 + Vector3::new(0.0, 3.0, 0.0),
                            Color::from_rgba(1.0, 0.58, 0.18, 1.0),
                            6.0,
                            22.0,
                            0.60,
                        );
                    }
                    _ => {
                        self.spawn_additive(
                            self.catalog.emp_pulse_arc,
                            p1,
                            Color::from_rgba(0.32, 0.82, 1.0, 1.0),
                            0.80,
                            192,
                            880,
                            2,
                        );
                        self.spawn_ribbon(
                            5, // EmpShockwaveRing
                            p1,
                            p1,
                            12.0,
                            Color::from_rgba(0.32, 0.84, 1.0, 0.95),
                            0.85,
                            900,
                            1,
                            false,
                        );
                        self.trigger_omni_light(
                            p1 + Vector3::new(0.0, 2.8, 0.0),
                            Color::from_rgba(0.28, 0.78, 1.0, 1.0),
                            5.5,
                            20.0,
                            0.55,
                        );
                    }
                }
            }
            _ => {
                // Generic impact / persistent smoke fallback
                self.spawn_additive(
                    self.catalog.shrapnel_impact_sparks,
                    p0,
                    team_col,
                    0.45,
                    128,
                    640,
                    0,
                );
            }
        }
    }

    fn on_entity_destroyed_visual(
        &mut self,
        dead: &RenderEntityPacked,
        archetypes: &BTreeMap<u16, ArchetypeVisualEntry>,
        viewer_slot: u8,
    ) {
        let Some(arch) = archetypes.get(&dead.archetype_bucket_id) else {
            return;
        };
        let pos_g = sim_cm_to_godot_yup(dead.pos_x_cm, dead.pos_y_cm, dead.pos_z_cm);
        let team_col = okabe_ito_team_color(dead.owner_slot, viewer_slot, false);
        let faction = arch.faction.unwrap_or(FactionVisualSlot::Atc);

        if arch.is_structure {
            // Destruction sink + permanent Rubble sprite swap (`base_frame_idx + 3`)
            let body_key = if arch.faction.is_none() {
                MultiMeshBucketKey::NeutralProps
            } else if arch.is_naval_only {
                MultiMeshBucketKey::NavalHull(faction)
            } else {
                MultiMeshBucketKey::BuildingsBody(faction)
            };
            let rubble = DestroyedStructureRubble {
                body_key,
                rubble_frame_idx: arch.base_frame_idx.saturating_add(3),
                world_pos: pos_g,
                sink_offset_m: 0.0,
                elapsed_sec: 0.0,
                team_color: team_col,
            };
            if self.destroyed_rubble.len() < MAX_DESTROYED_RUBBLE_SCARS {
                self.destroyed_rubble.push(rubble);
            } else {
                let slot = self.rubble_cursor % MAX_DESTROYED_RUBBLE_SCARS;
                self.destroyed_rubble[slot] = rubble;
                self.rubble_cursor = self.rubble_cursor.wrapping_add(1);
            }
            self.push_scorch_crater(pos_g, 5.4);
        } else if arch.has_turret && !arch.is_infantry_or_hero {
            // Turret Pop-Off parabolic pixel sprite!
            let rnd = self.next_u32();
            let angle = ((rnd & 0xFF) as f32) * (std::f32::consts::TAU / 256.0);
            let speed_xz = 2.4 + (((rnd >> 8) & 0x3F) as f32) * 0.04;
            let vy = 6.5 + (((rnd >> 14) & 0x1F) as f32) * 0.12;
            self.spawn_turret_popoff(ActiveTurretPopOff {
                pos: pos_g + arch.turret_pivot_offset_m,
                vel: Vector3::new(angle.cos() * speed_xz, vy, angle.sin() * speed_xz),
                ground_y: pos_g.y + 0.15,
                yaw_cdeg: dead.turret_yaw_cdeg,
                spin_cdeg_per_sec: if (rnd & 1) == 0 { 24_000 } else { -24_000 },
                elapsed_sec: 0.0,
                duration_sec: 1.45,
                faction,
                turret_base_frame_idx: arch.turret_base_frame_idx,
                turret_directions: arch.turret_directions.max(1),
                team_color: team_col,
            });
        }
    }

    pub fn trigger_superweapon_spectacle(
        &mut self,
        pattern: SuperweaponPatternKind,
        center_x_cm: i32,
        center_y_cm: i32,
        center_z_cm: i32,
        _owner_slot: u8,
    ) {
        self.telemetry.superweapon_spectacles_triggered += 1;
        if self.superweapon_showcases.len() >= 16 {
            self.superweapon_showcases.remove(0);
        }
        let duration_sec = match pattern {
            SuperweaponPatternKind::SweepingBeam => 2.2,
            SuperweaponPatternKind::StaggeredSalvo => 2.4,
            SuperweaponPatternKind::SpawnLoiterers => 2.2,
        };
        let pos_g = sim_cm_to_godot_yup(center_x_cm, center_y_cm, center_z_cm);
        let (tele_col, light_col) = match pattern {
            SuperweaponPatternKind::SweepingBeam => (
                Color::from_rgba(0.24, 0.90, 1.0, 0.95),
                Color::from_rgba(0.32, 0.88, 1.0, 1.0),
            ),
            SuperweaponPatternKind::StaggeredSalvo => (
                Color::from_rgba(1.0, 0.56, 0.16, 0.95),
                Color::from_rgba(1.0, 0.55, 0.18, 1.0),
            ),
            SuperweaponPatternKind::SpawnLoiterers => (
                Color::from_rgba(0.68, 0.96, 0.22, 0.95),
                Color::from_rgba(0.78, 0.98, 0.24, 1.0),
            ),
        };
        // Ground Telegraph Ring + Light Flash immediately
        self.push_decal_to_scorch_ring(ActiveGroundDecal {
            kind: 4, // TelegraphRing
            pos: pos_g + Vector3::new(0.0, 0.08, 0.0),
            yaw_rad: 0.0,
            width_m: 14.0,
            length_m: 14.0,
            tint: tele_col,
            elapsed_sec: 0.0,
            duration_sec,
            variant_u11: 0,
            flags_u11: 1,
            permanent: false,
        });
        self.trigger_omni_light(
            pos_g + Vector3::new(0.0, 5.0, 0.0),
            light_col,
            7.5,
            34.0,
            1.4,
        );

        self.superweapon_showcases.push(ActiveSuperweaponShowcase {
            pattern,
            center_cm: (center_x_cm, center_y_cm),
            center_z_cm,
            elapsed_sec: 0.0,
            duration_sec,
            stage_fired_mask: 0,
        });
    }

    pub fn spawn_persistent_tactical_zone(
        &mut self,
        x_cm: i32,
        y_cm: i32,
        z_cm: i32,
        is_hazmat: bool,
        duration_sec: f32,
    ) {
        let pos = sim_cm_to_godot_yup(x_cm, y_cm, z_cm);
        let (clip, tint, scale_u10, flags) = if is_hazmat {
            (
                self.catalog.hazmat_zone_cloud,
                Color::from_rgba(0.76, 0.98, 0.24, 0.95),
                176,
                1 | 4, // self_emissive | persistent_zone
            )
        } else {
            (
                self.catalog.smoke_plume_tactical,
                Color::from_rgba(0.84, 0.88, 0.92, 0.92),
                160,
                4, // persistent_zone
            )
        };
        let flip_x = (self.next_u32() & 1) != 0;
        if self.persistent_zones.len() >= (CAP_VFX_PERSISTENT_ZONES as usize) {
            self.persistent_zones.remove(0);
        }
        self.persistent_zones.push(ActiveFlipbookVfx {
            clip,
            world_pos: pos,
            tint,
            elapsed_sec: 0.0,
            duration_sec: duration_sec.max(0.5),
            scale_u10,
            intensity_u10: 960,
            flip_x,
            flags_u11: flags,
            is_superweapon: false,
            looping: true,
        });
    }

    /// Emits a deterministic multi-bucket combat + superweapon VFX showcase for `godot_m09b_vfx_audio_smoke.gd`
    /// and unit tests (`0 = Combat+Scars+Hazmat+TurretPopOff`, `1 = Solaris`, `2 = Tremor`, `3 = Eclipse`, `4 = All`).
    pub fn emit_test_vfx_showcase(
        &mut self,
        center_x_cm: i32,
        center_y_cm: i32,
        center_z_cm: i32,
        spectacle_kind: i32,
    ) {
        let base_pos = sim_cm_to_godot_yup(center_x_cm, center_y_cm, center_z_cm);

        if spectacle_kind == 0 || spectacle_kind == 4 {
            // 1. Additive muzzle + plasma + Arc-Rail + EMP
            self.spawn_additive(
                self.catalog.muzzle_flash_kinetic,
                base_pos + Vector3::new(-4.0, 0.8, -2.0),
                Color::from_rgba(1.0, 0.90, 0.65, 1.0),
                0.8,
                160,
                820,
                2,
            );
            self.spawn_additive(
                self.catalog.helion_plasma_burst,
                base_pos + Vector3::new(3.5, 1.0, 1.5),
                Color::from_rgba(0.32, 0.88, 1.0, 1.0),
                0.9,
                160,
                840,
                2,
            );
            self.spawn_additive(
                self.catalog.arc_rail_lightning,
                base_pos + Vector3::new(-1.5, 1.2, 3.0),
                Color::from_rgba(0.45, 0.86, 1.0, 1.0),
                0.9,
                160,
                860,
                2,
            );

            // 2. Alpha Cosmetic smoke, shrapnel dust, water splash
            self.spawn_cosmetic(
                self.catalog.artillery_explosion_large_color,
                base_pos + Vector3::new(2.0, 0.2, -3.0),
                Color::from_rgba(0.95, 0.86, 0.72, 0.96),
                1.2,
                160,
                2,
            );
            self.spawn_cosmetic(
                self.catalog.smoke_plume_tactical,
                base_pos + Vector3::new(-2.5, 0.6, 2.5),
                Color::from_rgba(0.55, 0.58, 0.62, 0.92),
                1.5,
                160,
                2,
            );
            self.spawn_cosmetic(
                self.catalog.water_splash_shell,
                base_pos + Vector3::new(5.0, 0.1, 4.0),
                Color::from_rgba(0.75, 0.92, 1.0, 0.95),
                1.0,
                160,
                2,
            );

            // 3. Persistent Tactical Zones (`HazmatZone` + tactical smoke — immune to thermal culling & strategic zoom!)
            self.spawn_persistent_tactical_zone(
                center_x_cm - 300,
                center_y_cm + 200,
                center_z_cm,
                true,
                12.0,
            );
            self.spawn_persistent_tactical_zone(
                center_x_cm + 300,
                center_y_cm - 200,
                center_z_cm,
                false,
                12.0,
            );

            // 4. Instanced Pixel Ribbons (Tracer, Helion Beam, Arc-Rail Lightning, EMP Shockwave)
            self.spawn_ribbon(
                0,
                base_pos + Vector3::new(-5.0, 1.0, -3.0),
                base_pos + Vector3::new(2.0, 1.0, 1.0),
                0.28,
                Color::from_rgba(1.0, 0.86, 0.35, 1.0),
                0.9,
                850,
                1,
                false,
            );
            self.spawn_ribbon(
                3,
                base_pos + Vector3::new(-4.0, 1.2, 4.0),
                base_pos + Vector3::new(5.0, 1.2, -1.0),
                0.52,
                Color::from_rgba(0.28, 0.92, 1.0, 1.0),
                1.0,
                920,
                1,
                false,
            );
            self.spawn_ribbon(
                4,
                base_pos + Vector3::new(0.0, 1.0, -4.0),
                base_pos + Vector3::new(4.0, 1.0, 4.0),
                0.48,
                Color::from_rgba(0.55, 0.88, 1.0, 1.0),
                1.0,
                900,
                1,
                false,
            );

            // 5. Scars, Tank Treads, Water Wake, Turret Pop-Off, OmniLight3D
            self.push_scorch_crater(base_pos, 4.2);
            self.push_tank_tread(base_pos + Vector3::new(-3.0, 0.0, 0.0), 0.78);
            self.push_water_wake(base_pos + Vector3::new(5.0, 0.0, 4.0), 0.2);
            self.spawn_turret_popoff(ActiveTurretPopOff {
                pos: base_pos + Vector3::new(0.0, 0.8, 0.0),
                vel: Vector3::new(1.8, 7.2, -1.4),
                ground_y: base_pos.y + 0.15,
                yaw_cdeg: 4_500,
                spin_cdeg_per_sec: 24_000,
                elapsed_sec: 0.0,
                duration_sec: 1.6,
                faction: FactionVisualSlot::Vid,
                turret_base_frame_idx: 0,
                turret_directions: 16,
                team_color: Color::from_rgba(0.84, 0.37, 0.0, 1.0),
            });
            self.trigger_omni_light(
                base_pos + Vector3::new(0.0, 2.5, 0.0),
                Color::from_rgba(1.0, 0.72, 0.30, 1.0),
                5.5,
                20.0,
                1.2,
            );
        }

        if spectacle_kind == 1 || spectacle_kind == 4 {
            self.trigger_superweapon_spectacle(
                SuperweaponPatternKind::SweepingBeam,
                center_x_cm - 450,
                center_y_cm,
                center_z_cm,
                0,
            );
        }
        if spectacle_kind == 2 || spectacle_kind == 4 {
            self.trigger_superweapon_spectacle(
                SuperweaponPatternKind::StaggeredSalvo,
                center_x_cm,
                center_y_cm + 300,
                center_z_cm,
                1,
            );
        }
        if spectacle_kind == 3 || spectacle_kind == 4 {
            self.trigger_superweapon_spectacle(
                SuperweaponPatternKind::SpawnLoiterers,
                center_x_cm + 450,
                center_y_cm - 250,
                center_z_cm,
                2,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_and_emit(
        &mut self,
        dt_sec: f32,
        alpha: f32,
        curr_frame: &RenderFrameArena,
        prev_frame: &RenderFrameArena,
        prev_entity_index_by_id: &[u16],
        sim_world: Option<&SimWorld>,
        archetypes: &BTreeMap<u16, ArchetypeVisualEntry>,
        pools: &mut MultiMeshPoolManager,
        viewer_slot: u8,
        cam_azimuth_cdeg: i16,
        snap_quarter_turn: u8,
    ) {
        let dt = dt_sec.clamp(0.0, 0.2);

        // 1. Advance active Superweapon spectacles & spawn staged flipbooks/ribbons/hazmat/lights
        self.step_superweapon_showcases(dt);

        // 2. Advance particle & ribbon lifetimes
        self.additive_particles.retain_mut(|p| {
            p.elapsed_sec += dt;
            p.elapsed_sec < p.duration_sec
        });
        self.cosmetic_particles.retain_mut(|p| {
            p.elapsed_sec += dt;
            p.elapsed_sec < p.duration_sec
        });
        self.persistent_zones.retain_mut(|p| {
            p.elapsed_sec += dt;
            p.elapsed_sec < p.duration_sec
        });
        self.ribbons.retain_mut(|r| {
            r.elapsed_sec += dt;
            r.elapsed_sec < r.duration_sec
        });
        for d in &mut self.scorch_decals {
            if !d.permanent {
                d.elapsed_sec += dt;
            }
        }
        self.scorch_decals
            .retain(|d| d.permanent || d.elapsed_sec < d.duration_sec);
        for t in &mut self.tank_treads {
            t.elapsed_sec += dt;
        }
        self.tank_treads.retain(|t| t.elapsed_sec < t.duration_sec);
        for w in &mut self.water_wakes {
            w.elapsed_sec += dt;
        }
        self.water_wakes.retain(|w| w.elapsed_sec < w.duration_sec);

        let smoke_clip = self.catalog.smoke_plume_tactical;
        let mut pop_smoke_spawns: Vec<Vector3> = Vec::new();
        self.turret_popoffs.retain_mut(|tp| {
            let prev_t = tp.elapsed_sec;
            tp.elapsed_sec += dt;
            if tp.elapsed_sec >= tp.duration_sec {
                return false;
            }
            tp.pos += tp.vel * dt;
            tp.vel.y -= 13.5 * dt;
            if tp.pos.y <= tp.ground_y {
                tp.pos.y = tp.ground_y;
                tp.vel.y = (tp.vel.y.abs() * 0.28).max(0.0);
                tp.vel.x *= 0.65;
                tp.vel.z *= 0.65;
            }
            let d_yaw = ((tp.spin_cdeg_per_sec as f32) * dt).round() as i32;
            let mut next_y = (tp.yaw_cdeg as i32) + d_yaw;
            while next_y > 18_000 {
                next_y -= 36_000;
            }
            while next_y <= -18_000 {
                next_y += 36_000;
            }
            tp.yaw_cdeg = next_y as i16;
            if ((tp.elapsed_sec * 12.0) as i32) > ((prev_t * 12.0) as i32) {
                pop_smoke_spawns.push(tp.pos);
            }
            true
        });
        for sp in pop_smoke_spawns {
            self.spawn_cosmetic(
                smoke_clip,
                sp,
                Color::from_rgba(0.32, 0.34, 0.38, 0.85),
                0.75,
                96,
                0,
            );
        }

        for r in &mut self.destroyed_rubble {
            r.elapsed_sec += dt;
            let sink_t = (r.elapsed_sec / 0.60).clamp(0.0, 1.0);
            r.sink_offset_m = -0.35 * sink_t;
        }

        // 3. Advance pooled `OmniLight3D` ring (0 mid-match node creation!)
        let mut active_lights = 0_i32;
        for (idx, st) in self.light_states.iter_mut().enumerate() {
            if st.active {
                st.elapsed_sec += dt;
                if st.elapsed_sec >= st.duration_sec {
                    st.active = false;
                }
            }
            if st.active {
                active_lights += 1;
                let frac = 1.0 - (st.elapsed_sec / st.duration_sec.max(0.01)).clamp(0.0, 1.0);
                let energy = st.peak_energy * frac * frac;
                if let Some(light) = self.omni_lights.get_mut(idx) {
                    light.set_position(st.pos);
                    light.set_color(st.color);
                    light.set_param(godot::classes::light_3d::Param::RANGE, st.range_m);
                    light.set_param(godot::classes::light_3d::Param::ENERGY, energy);
                    light.set_visible(energy > 0.05);
                }
            } else if let Some(light) = self.omni_lights.get_mut(idx) {
                light.set_param(godot::classes::light_3d::Param::ENERGY, 0.0);
                light.set_visible(false);
            }
        }

        // 4. Emit `Additive Pixel VFX` (`512` cap, thermal-governed)
        let add_cap = match self.thermal_governor_tier {
            0 => CAP_VFX_ADDITIVE as usize,
            1 => 384,
            2 => 256,
            _ => 64,
        };
        let add_stride = if self.thermal_governor_tier >= 3 {
            2
        } else {
            1
        };
        let mut add_count = 0_i32;
        if let Some(ab) = pools.bucket_mut(MultiMeshBucketKey::VfxAdditive) {
            for (idx, p) in self.additive_particles.iter().enumerate() {
                if add_count as usize >= add_cap {
                    break;
                }
                if !p.is_superweapon && (idx % add_stride) != 0 {
                    continue;
                }
                let frame = self.sample_clip_frame(p.clip, p.elapsed_sec, p.looping);
                let life_fade = (1.0 - (p.elapsed_sec / p.duration_sec.max(0.01))).clamp(0.0, 1.0);
                let mut col = p.tint;
                col.a *= life_fade;
                let custom = pack_vfx_flipbook_custom_fp16_safe(
                    frame,
                    p.intensity_u10,
                    p.flip_x,
                    p.scale_u10,
                    p.flags_u11,
                );
                if ab.push_instance(Transform3D::new(Basis::IDENTITY, p.world_pos), col, custom) {
                    add_count += 1;
                }
            }
        }

        // 5. Emit `Alpha Cosmetic` (`512` cap — throttled by Thermal Governor, hidden in Strategic Zoom & Competitive Clarity!)
        let mut cos_count = 0_i32;
        let suppress_cosmetic =
            self.strategic_zoom || self.competitive_clarity_mode || self.thermal_governor_tier >= 3;
        if !suppress_cosmetic {
            let (cos_cap, cos_stride) = match self.thermal_governor_tier {
                0 => (CAP_VFX_ALPHA_COSMETIC as usize, 1_usize),
                1 => (256, 2),
                2 => (128, 4),
                _ => (0, 8),
            };
            if let Some(cb) = pools.bucket_mut(MultiMeshBucketKey::VfxAlphaCosmetic) {
                for (idx, p) in self.cosmetic_particles.iter().enumerate() {
                    if cos_count as usize >= cos_cap {
                        break;
                    }
                    if (idx % cos_stride) != 0 {
                        continue;
                    }
                    let frame = self.sample_clip_frame(p.clip, p.elapsed_sec, p.looping);
                    let life_fade =
                        (1.0 - (p.elapsed_sec / p.duration_sec.max(0.01))).clamp(0.0, 1.0);
                    let alpha_u10 = ((life_fade * (p.intensity_u10 as f32)).round() as i32)
                        .clamp(16, 1_023) as u16;
                    let custom = pack_vfx_flipbook_custom_fp16_safe(
                        frame,
                        alpha_u10,
                        p.flip_x,
                        p.scale_u10,
                        p.flags_u11,
                    );
                    if cb.push_instance(
                        Transform3D::new(Basis::IDENTITY, p.world_pos),
                        p.tint,
                        custom,
                    ) {
                        cos_count += 1;
                    }
                }
            }
        }

        // 6. Emit `Persistent Tactical Zones` (`128` cap — 100% IMMUNE to Thermal Culling, Strategic Zoom & Competitive Clarity!)
        let mut pz_count = 0_i32;
        let sim_tick_sec = (curr_frame.tick as f32) * 0.05;
        if let Some(pb) = pools.bucket_mut(MultiMeshBucketKey::VfxPersistentZones) {
            // 6a. Real `SimWorld` active `HazmatZoneRecord`s (`[32]`)
            if let Some(world) = sim_world {
                for hz in &world.traits.hazmat_zones {
                    if !hz.active || pz_count >= CAP_VFX_PERSISTENT_ZONES {
                        break;
                    }
                    let tc = world
                        .terrain
                        .world_cm_to_clamped_tile(hz.center_x_cm, hz.center_y_cm);
                    let fow_vis =
                        sample_fow_at_tile(curr_frame, tc.x as usize, tc.y as usize) >= 128;
                    if hz.owner_slot != viewer_slot && !fow_vis {
                        continue;
                    }
                    let z_cm = world.terrain.sample_surface_z_cm(
                        hz.center_x_cm,
                        hz.center_y_cm,
                        NavDomain::Ground,
                    );
                    let pos = sim_cm_to_godot_yup(hz.center_x_cm, hz.center_y_cm, z_cm);
                    let frame =
                        self.sample_clip_frame(self.catalog.hazmat_zone_cloud, sim_tick_sec, true);
                    let scale_u10 = (((hz.radius_cm as f32) / 300.0) * 128.0)
                        .round()
                        .clamp(96.0, 512.0) as u16;
                    let custom = pack_vfx_flipbook_custom_fp16_safe(
                        frame,
                        960,
                        false,
                        scale_u10,
                        1 | 4, // self_emissive | persistent_zone
                    );
                    if pb.push_instance(
                        Transform3D::new(Basis::IDENTITY, pos),
                        Color::from_rgba(0.76, 0.98, 0.24, 0.95),
                        custom,
                    ) {
                        pz_count += 1;
                    }
                }
            }
            // 6b. Active tactical smoke / persistent hazard clouds
            for p in &self.persistent_zones {
                if pz_count >= CAP_VFX_PERSISTENT_ZONES {
                    break;
                }
                let frame = self.sample_clip_frame(p.clip, p.elapsed_sec, p.looping);
                let custom = pack_vfx_flipbook_custom_fp16_safe(
                    frame,
                    p.intensity_u10,
                    p.flip_x,
                    p.scale_u10,
                    p.flags_u11 | 4,
                );
                if pb.push_instance(
                    Transform3D::new(Basis::IDENTITY, p.world_pos),
                    p.tint,
                    custom,
                ) {
                    pz_count += 1;
                }
            }
        }

        // 7. Emit `Instanced Pixel Ribbons` (`512` cap: tracers, ATGM/SAM smoke trails, CIWS streams, Helion beams, Arc-Rail, EMP rings, Solaris sky beam)
        let cam_back = camera_back_dir(cam_azimuth_cdeg);
        let mut rib_count = 0_i32;
        if let Some(rb) = pools.bucket_mut(MultiMeshBucketKey::VfxRibbons) {
            // 7a. Active projectile trails directly from `curr_frame.projectiles`
            let p_len = (curr_frame.projectile_count as usize).min(curr_frame.projectiles.len());
            for proj in &curr_frame.projectiles[..p_len] {
                if rib_count >= CAP_VFX_RIBBONS {
                    break;
                }
                let pos_g = sim_cm_to_godot_yup(proj.pos_x_cm, proj.pos_y_cm, proj.pos_z_cm);
                let yaw_rad = (proj.yaw_cdeg as f32) * (std::f32::consts::PI / 18_000.0);
                let dir_xz = Vector3::new(yaw_rad.cos(), 0.0, yaw_rad.sin());
                let (kind, trail_len, width_m, col) = match proj.weapon_archetype_id {
                    2 => (
                        2_u16, // CiwsStream
                        2.6,
                        0.26,
                        Color::from_rgba(1.0, 0.88, 0.38, 0.95),
                    ),
                    4..=7 => (
                        1_u16, // SmokeTrail (ATGM / SAM / Artillery / Thermobaric)
                        3.4,
                        0.42,
                        Color::from_rgba(0.84, 0.86, 0.90, 0.85),
                    ),
                    8 => (
                        3_u16, // HelionBeam
                        4.2,
                        0.46,
                        Color::from_rgba(0.28, 0.92, 1.0, 0.98),
                    ),
                    _ => (
                        0_u16, // Tracer
                        2.2,
                        0.22,
                        Color::from_rgba(1.0, 0.90, 0.48, 0.95),
                    ),
                };
                let tail = pos_g - dir_xz * trail_len
                    + Vector3::new(
                        0.0,
                        if (proj.flags & RenderProjectileFlags::BALLISTIC_ARC) != 0 {
                            -0.4
                        } else {
                            0.0
                        },
                        0.0,
                    );
                if let Some(xf) = ribbon_billboard_transform(tail, pos_g, width_m, cam_back) {
                    let custom = pack_vfx_ribbon_custom_fp16_safe(
                        kind,
                        ((curr_frame.tick * 97) & 2_047) as u16,
                        820,
                        0,
                    );
                    if rb.push_instance(xf, col, custom) {
                        rib_count += 1;
                    }
                }
            }

            // 7b. Timed event ribbons (Helion cascade, Arc-Rail chains, EMP shockwaves, Solaris beam, Eclipse dive trails)
            for r in &self.ribbons {
                if rib_count >= CAP_VFX_RIBBONS {
                    break;
                }
                if self.thermal_governor_tier >= 3 && !r.is_superweapon && r.kind == 1 {
                    continue;
                }
                let prog = (r.elapsed_sec / r.duration_sec.max(0.01)).clamp(0.0, 1.0);
                let phase_u11 = ((prog * 2_047.0).round() as i32).clamp(0, 2_047) as u16;
                let fade = 1.0 - prog * 0.85;
                let mut col = r.tint;
                col.a *= fade;
                let xform_opt = if r.kind == 5 {
                    // Expanding ground shockwave ring
                    Some(ground_decal_transform(r.p0, 0.0, r.width_m, r.width_m))
                } else {
                    ribbon_billboard_transform(r.p0, r.p1, r.width_m, cam_back)
                };
                if let Some(xf) = xform_opt {
                    let custom = pack_vfx_ribbon_custom_fp16_safe(
                        r.kind,
                        phase_u11,
                        r.intensity_u11,
                        r.flags_u11,
                    );
                    if rb.push_instance(xf, col, custom) {
                        rib_count += 1;
                    }
                }
            }
        }

        // 8. Battlefield Scars & Clutter (`Scorch/Crater 128`, `Tank Treads 256`, `Water Wakes 128`, `Turret Pop-Off 128`)
        let mut scorch_count = 0_i32;
        let mut tread_count = 0_i32;
        let mut wake_count = 0_i32;
        let mut pop_count = 0_i32;
        let mut rubble_count = 0_i32;

        if !self.competitive_clarity_mode {
            if self.thermal_governor_tier < 3
                && let Some(sb) = pools.bucket_mut(MultiMeshBucketKey::VfxScorchDecals)
            {
                for d in &self.scorch_decals {
                    if scorch_count >= CAP_VFX_SCORCH_DECALS {
                        break;
                    }
                    let fade = if d.permanent {
                        1.0
                    } else {
                        (1.0 - (d.elapsed_sec / d.duration_sec.max(0.01))).clamp(0.0, 1.0)
                    };
                    let fade_u11 = ((fade * 2_047.0).round() as i32).clamp(0, 2_047) as u16;
                    let xf = ground_decal_transform(d.pos, d.yaw_rad, d.width_m, d.length_m);
                    let custom = pack_vfx_decal_custom_fp16_safe(
                        d.kind,
                        fade_u11,
                        d.variant_u11,
                        d.flags_u11,
                    );
                    if sb.push_instance(xf, d.tint, custom) {
                        scorch_count += 1;
                    }
                }
            }

            if !self.strategic_zoom && self.thermal_governor_tier < 2 {
                if let Some(tb) = pools.bucket_mut(MultiMeshBucketKey::VfxTankTreads) {
                    for d in &self.tank_treads {
                        if tread_count >= CAP_VFX_TANK_TREADS {
                            break;
                        }
                        let fade =
                            (1.0 - (d.elapsed_sec / d.duration_sec.max(0.01))).clamp(0.0, 1.0);
                        let fade_u11 = ((fade * 2_047.0).round() as i32).clamp(0, 2_047) as u16;
                        let xf = ground_decal_transform(d.pos, d.yaw_rad, d.width_m, d.length_m);
                        let custom = pack_vfx_decal_custom_fp16_safe(
                            d.kind,
                            fade_u11,
                            d.variant_u11,
                            d.flags_u11,
                        );
                        if tb.push_instance(xf, d.tint, custom) {
                            tread_count += 1;
                        }
                    }
                }
                if let Some(wb) = pools.bucket_mut(MultiMeshBucketKey::VfxWaterWakes) {
                    for d in &self.water_wakes {
                        if wake_count >= CAP_VFX_WATER_WAKES {
                            break;
                        }
                        let fade =
                            (1.0 - (d.elapsed_sec / d.duration_sec.max(0.01))).clamp(0.0, 1.0);
                        let fade_u11 = ((fade * 2_047.0).round() as i32).clamp(0, 2_047) as u16;
                        let xf = ground_decal_transform(d.pos, d.yaw_rad, d.width_m, d.length_m);
                        let custom = pack_vfx_decal_custom_fp16_safe(
                            d.kind,
                            fade_u11,
                            d.variant_u11,
                            d.flags_u11,
                        );
                        if wb.push_instance(xf, d.tint, custom) {
                            wake_count += 1;
                        }
                    }
                }
            }

            if self.thermal_governor_tier < 3 {
                // Emit fiery turret cookoff sprite in `VfxTurretPopOff` AND faction turret sprite in `UnitsTurret`
                for tp in &self.turret_popoffs {
                    if pop_count >= CAP_VFX_TURRET_POPOFF {
                        break;
                    }
                    let cook_frame = self.sample_clip_frame(
                        self.catalog.turret_cookoff_fire,
                        tp.elapsed_sec,
                        true,
                    );
                    let custom = pack_vfx_flipbook_custom_fp16_safe(cook_frame, 920, false, 112, 1);
                    if let Some(pb) = pools.bucket_mut(MultiMeshBucketKey::VfxTurretPopOff)
                        && pb.push_instance(
                            Transform3D::new(Basis::IDENTITY, tp.pos),
                            Color::from_rgba(1.0, 0.72, 0.34, 0.95),
                            custom,
                        )
                    {
                        pop_count += 1;
                    }
                    let dir = quantize_direction_index(
                        tp.yaw_cdeg,
                        snap_quarter_turn,
                        tp.turret_directions,
                    );
                    let t_frame = tp.turret_base_frame_idx + (dir as u16);
                    let dummy_ent = RenderEntityPacked {
                        flags: RenderEntityFlags::TOTAL_BLACKOUT_DROOP,
                        hp_ratio_bps: 0,
                        ..Default::default()
                    };
                    let t_custom =
                        pack_entity_instance_custom_fp16_safe(t_frame, &dummy_ent, false);
                    if let Some(tb) = pools.bucket_mut(MultiMeshBucketKey::UnitsTurret(tp.faction))
                    {
                        let _ = tb.push_instance(
                            Transform3D::new(Basis::IDENTITY, tp.pos),
                            tp.team_color,
                            t_custom,
                        );
                    }
                }
            }

            // Permanent Rubble sprites for destroyed structures (`base_frame_idx + 3` sinking onto ground)
            for r in &self.destroyed_rubble {
                let dummy_ent = RenderEntityPacked {
                    flags: RenderEntityFlags::TOTAL_BLACKOUT_DROOP,
                    hp_ratio_bps: 0,
                    build_progress_bps: 10_000,
                    ..Default::default()
                };
                let custom =
                    pack_entity_instance_custom_fp16_safe(r.rubble_frame_idx, &dummy_ent, true);
                if let Some(bb) = pools.bucket_mut(r.body_key) {
                    let pos = r.world_pos + Vector3::new(0.0, r.sink_offset_m, 0.0);
                    if bb.push_instance(
                        Transform3D::new(Basis::IDENTITY, pos),
                        r.team_color,
                        custom,
                    ) {
                        rubble_count += 1;
                    }
                }
            }
        }

        // 9. FoW-Gated Night Headlights Cones (`256` cap)
        // Strictly OFF for `optical_stealth` units, and enemy cones strictly gated inside viewer's `FOW_R8_VISIBLE`!
        let mut headlight_count = 0_i32;
        if self.night_combat_mode && !self.competitive_clarity_mode && !self.strategic_zoom {
            let vis_len = (curr_frame.visible_entity_count as usize).min(curr_frame.entities.len());
            if let Some(hb) = pools.bucket_mut(MultiMeshBucketKey::VfxNightHeadlights) {
                for ent in &curr_frame.entities[..vis_len] {
                    if headlight_count >= CAP_VFX_NIGHT_HEADLIGHTS {
                        break;
                    }
                    if !should_emit_night_headlight(
                        ent,
                        curr_frame,
                        sim_world,
                        archetypes,
                        viewer_slot,
                    ) {
                        continue;
                    }
                    let prev =
                        lookup_prev_entity(prev_frame, prev_entity_index_by_id, ent.entity_id);
                    let pose = interpolate_entity_pose(prev, ent, alpha);
                    let yaw_rad = (pose.hull_yaw_cdeg as f32) * (std::f32::consts::PI / 18_000.0);
                    let fwd = Vector3::new(yaw_rad.cos(), 0.0, yaw_rad.sin());
                    let cone_pos = pose.world_pos + fwd * 3.1 + Vector3::new(0.0, 0.09, 0.0);
                    let xf = ground_decal_transform(cone_pos, yaw_rad, 2.4, 5.2);
                    let custom = pack_vfx_decal_custom_fp16_safe(3, 1_900, 0, 0);
                    if hb.push_instance(xf, Color::from_rgba(1.0, 0.94, 0.72, 0.42), custom) {
                        headlight_count += 1;
                    }
                }
            }
        }

        self.telemetry = VfxTelemetrySnapshot {
            vfx_clips_count: self.vfx_clips_count,
            thermal_governor_tier: self.thermal_governor_tier,
            strategic_zoom: self.strategic_zoom,
            competitive_clarity_mode: self.competitive_clarity_mode,
            night_combat_mode: self.night_combat_mode,
            active_additive_count: add_count,
            active_alpha_cosmetic_count: cos_count,
            active_persistent_zones_count: pz_count,
            active_ribbons_count: rib_count,
            active_scorch_decals_count: scorch_count,
            active_tank_treads_count: tread_count,
            active_water_wakes_count: wake_count,
            active_turret_popoff_count: pop_count,
            active_night_headlights_count: headlight_count,
            active_omni_lights_count: active_lights,
            active_rubble_count: rubble_count,
            total_vfx_events_routed: self.telemetry.total_vfx_events_routed,
            superweapon_spectacles_triggered: self.telemetry.superweapon_spectacles_triggered,
        };
    }

    fn step_superweapon_showcases(&mut self, dt: f32) {
        let mut active = std::mem::take(&mut self.superweapon_showcases);
        active.retain_mut(|sw| {
            sw.elapsed_sec += dt;
            let prog = (sw.elapsed_sec / sw.duration_sec.max(0.01)).clamp(0.0, 1.0);
            match sw.pattern {
                SuperweaponPatternKind::SweepingBeam => {
                    // Solaris Orbital Lance: sweeping sky-beam (`0..6` stages) + 192x192 flare + OmniLight pulse
                    let stage = ((prog * 6.0) as u32).min(5);
                    if (sw.stage_fired_mask & (1 << stage)) == 0 {
                        sw.stage_fired_mask |= 1 << stage;
                        let sweep_x = sw.center_cm.0 + (-750 + (stage as i32) * 300);
                        let ground = sim_cm_to_godot_yup(sweep_x, sw.center_cm.1, sw.center_z_cm);
                        let sky = ground + Vector3::new(-4.0, 38.0, -4.0);
                        self.spawn_ribbon(
                            6, // SolarisSkyBeam
                            sky,
                            ground,
                            3.6,
                            Color::from_rgba(0.32, 0.92, 1.0, 1.0),
                            0.48,
                            1_200,
                            1,
                            true,
                        );
                        self.spawn_additive(
                            self.catalog.solaris_orbital_lance,
                            ground,
                            Color::from_rgba(0.45, 0.94, 1.0, 1.0),
                            0.55,
                            160,
                            980,
                            2 | 1,
                        );
                        self.push_scorch_crater(ground, 4.4);
                        self.trigger_omni_light(
                            ground + Vector3::new(0.0, 4.0, 0.0),
                            Color::from_rgba(0.36, 0.90, 1.0, 1.0),
                            7.0,
                            30.0,
                            0.50,
                        );
                    }
                }
                SuperweaponPatternKind::StaggeredSalvo => {
                    // Tremor Cruise Salvo: 3-stage impacts (`192x192`) + hazmat fire + normal-light pulse
                    let stage = ((prog * 3.0) as u32).min(2);
                    if (sw.stage_fired_mask & (1 << stage)) == 0 {
                        sw.stage_fired_mask |= 1 << stage;
                        let off_x = ((stage as i32) - 1) * 360;
                        let off_y = if stage == 1 { -240 } else { 180 };
                        let ix = sw.center_cm.0 + off_x;
                        let iy = sw.center_cm.1 + off_y;
                        let ground = sim_cm_to_godot_yup(ix, iy, sw.center_z_cm);
                        self.spawn_ribbon(
                            1, // missile dive smoke trail
                            ground + Vector3::new(-6.0, 26.0, -6.0),
                            ground,
                            1.1,
                            Color::from_rgba(1.0, 0.72, 0.34, 0.95),
                            0.55,
                            900,
                            1,
                            true,
                        );
                        self.spawn_additive(
                            self.catalog.tremor_siege_salvo,
                            ground,
                            Color::from_rgba(1.0, 0.66, 0.24, 1.0),
                            0.85,
                            160,
                            960,
                            2 | 1,
                        );
                        self.spawn_cosmetic(
                            self.catalog.artillery_explosion_large_color,
                            ground,
                            Color::from_rgba(0.95, 0.80, 0.68, 0.95),
                            1.1,
                            192,
                            2,
                        );
                        self.spawn_cosmetic(
                            self.catalog.crater_burn_embers,
                            ground,
                            Color::from_rgba(1.0, 0.56, 0.20, 0.95),
                            1.8,
                            160,
                            1,
                        );
                        self.push_scorch_crater(ground, 6.2);
                        self.spawn_persistent_tactical_zone(ix, iy, sw.center_z_cm, true, 8.0);
                        self.trigger_omni_light(
                            ground + Vector3::new(0.0, 4.5, 0.0),
                            Color::from_rgba(1.0, 0.52, 0.16, 1.0),
                            7.5,
                            32.0,
                            0.75,
                        );
                    }
                }
                SuperweaponPatternKind::SpawnLoiterers => {
                    // Eclipse Tectonic Swarm: ground fissure + 12 warhead dives + 192x192 climax + EMP shockwave
                    if (sw.stage_fired_mask & 1) == 0 {
                        sw.stage_fired_mask |= 1;
                        let ground =
                            sim_cm_to_godot_yup(sw.center_cm.0, sw.center_cm.1, sw.center_z_cm);
                        self.push_decal_to_scorch_ring(ActiveGroundDecal {
                            kind: 6, // GroundFissure
                            pos: ground + Vector3::new(0.0, 0.07, 0.0),
                            yaw_rad: 0.45,
                            width_m: 12.0,
                            length_m: 14.0,
                            tint: Color::from_rgba(0.86, 0.96, 0.24, 0.95),
                            elapsed_sec: 0.0,
                            duration_sec: 12.0,
                            variant_u11: 128,
                            flags_u11: 1,
                            permanent: false,
                        });
                        self.spawn_additive(
                            self.catalog.eclipse_tectonic_swarm,
                            ground,
                            Color::from_rgba(0.78, 0.98, 0.26, 1.0),
                            1.1,
                            160,
                            960,
                            2 | 1,
                        );
                        // 12 warhead dives!
                        for k in 0..12_i32 {
                            let dx = ((k % 4) - 2) * 180 + 90;
                            let dy = ((k / 4) - 1) * 180;
                            let target = sim_cm_to_godot_yup(
                                sw.center_cm.0 + dx,
                                sw.center_cm.1 + dy,
                                sw.center_z_cm,
                            );
                            let sky = target
                                + Vector3::new(((k % 3) - 1) as f32 * 2.5, 20.0 + (k as f32), -3.0);
                            self.spawn_ribbon(
                                4, // ArcRailLightning / dive streak
                                sky,
                                target,
                                0.42,
                                Color::from_rgba(0.76, 0.98, 0.24, 0.95),
                                0.75,
                                880,
                                1,
                                true,
                            );
                        }
                    }
                    if prog >= 0.45 && (sw.stage_fired_mask & 2) == 0 {
                        sw.stage_fired_mask |= 2;
                        let ground =
                            sim_cm_to_godot_yup(sw.center_cm.0, sw.center_cm.1, sw.center_z_cm);
                        self.spawn_additive(
                            self.catalog.emp_pulse_arc,
                            ground,
                            Color::from_rgba(0.45, 0.92, 1.0, 1.0),
                            0.85,
                            192,
                            900,
                            2 | 1,
                        );
                        self.spawn_ribbon(
                            5, // EmpShockwaveRing
                            ground,
                            ground,
                            15.0,
                            Color::from_rgba(0.68, 0.98, 0.28, 0.95),
                            0.95,
                            960,
                            1,
                            true,
                        );
                        self.trigger_omni_light(
                            ground + Vector3::new(0.0, 4.5, 0.0),
                            Color::from_rgba(0.76, 0.98, 0.26, 1.0),
                            7.2,
                            32.0,
                            0.85,
                        );
                    }
                }
            }
            sw.elapsed_sec < sw.duration_sec
        });
        self.superweapon_showcases = active;
    }

    fn sample_clip_frame(&self, clip: ResolvedClipSlot, elapsed_sec: f32, looping: bool) -> u16 {
        let count = clip.frame_count.max(1) as u32;
        let step_sec = (clip.ticks_per_frame.max(1) as f32) * 0.05;
        let idx = (elapsed_sec / step_sec).floor().max(0.0) as u32;
        let local = if looping {
            idx % count
        } else {
            idx.min(count - 1)
        };
        (clip.base_frame_idx as u32 + local).min(2_047) as u16
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_additive(
        &mut self,
        clip: ResolvedClipSlot,
        world_pos: Vector3,
        tint: Color,
        duration_sec: f32,
        scale_u10: u16,
        intensity_u10: u16,
        flags_u11: u16,
    ) {
        if self.additive_particles.len() >= (CAP_VFX_ADDITIVE as usize) {
            self.additive_particles.remove(0);
        }
        let flip_x = (self.next_u32() & 1) != 0;
        self.additive_particles.push(ActiveFlipbookVfx {
            clip,
            world_pos,
            tint,
            elapsed_sec: 0.0,
            duration_sec: duration_sec.max(0.1),
            scale_u10,
            intensity_u10,
            flip_x,
            flags_u11,
            is_superweapon: (flags_u11 & 2) != 0,
            looping: false,
        });
    }

    fn spawn_cosmetic(
        &mut self,
        clip: ResolvedClipSlot,
        world_pos: Vector3,
        tint: Color,
        duration_sec: f32,
        scale_u10: u16,
        flags_u11: u16,
    ) {
        if self.cosmetic_particles.len() >= (CAP_VFX_ALPHA_COSMETIC as usize) {
            self.cosmetic_particles.remove(0);
        }
        let flip_x = (self.next_u32() & 1) != 0;
        self.cosmetic_particles.push(ActiveFlipbookVfx {
            clip,
            world_pos,
            tint,
            elapsed_sec: 0.0,
            duration_sec: duration_sec.max(0.1),
            scale_u10,
            intensity_u10: 960,
            flip_x,
            flags_u11,
            is_superweapon: false,
            looping: false,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_ribbon(
        &mut self,
        kind: u16,
        p0: Vector3,
        p1: Vector3,
        width_m: f32,
        tint: Color,
        duration_sec: f32,
        intensity_u11: u16,
        flags_u11: u16,
        is_superweapon: bool,
    ) {
        if self.ribbons.len() >= (CAP_VFX_RIBBONS as usize) {
            self.ribbons.remove(0);
        }
        self.ribbons.push(ActiveRibbonVfx {
            kind,
            p0,
            p1,
            width_m,
            tint,
            elapsed_sec: 0.0,
            duration_sec: duration_sec.max(0.08),
            intensity_u11,
            flags_u11,
            is_superweapon,
        });
    }

    fn push_scorch_crater(&mut self, pos: Vector3, diameter_m: f32) {
        let var = (self.next_u32() & 1_023) as u16;
        self.push_decal_to_scorch_ring(ActiveGroundDecal {
            kind: 0,
            pos: pos + Vector3::new(0.0, 0.04, 0.0),
            yaw_rad: 0.0,
            width_m: diameter_m,
            length_m: diameter_m,
            tint: Color::from_rgba(0.18, 0.16, 0.15, 0.85),
            elapsed_sec: 0.0,
            duration_sec: 18.0,
            variant_u11: var,
            flags_u11: 0,
            permanent: false,
        });
    }

    fn push_decal_to_scorch_ring(&mut self, decal: ActiveGroundDecal) {
        let cap = CAP_VFX_SCORCH_DECALS as usize;
        if self.scorch_decals.len() < cap {
            self.scorch_decals.push(decal);
        } else {
            let slot = self.scorch_cursor % cap;
            self.scorch_decals[slot] = decal;
            self.scorch_cursor = self.scorch_cursor.wrapping_add(1);
        }
    }

    fn push_tank_tread(&mut self, pos: Vector3, yaw_rad: f32) {
        let cap = CAP_VFX_TANK_TREADS as usize;
        let decal = ActiveGroundDecal {
            kind: 1,
            pos: pos + Vector3::new(0.0, 0.03, 0.0),
            yaw_rad,
            width_m: 1.5,
            length_m: 1.4,
            tint: Color::from_rgba(0.16, 0.14, 0.12, 0.55),
            elapsed_sec: 0.0,
            duration_sec: 6.5,
            variant_u11: 0,
            flags_u11: 0,
            permanent: false,
        };
        if self.tank_treads.len() < cap {
            self.tank_treads.push(decal);
        } else {
            let slot = self.tread_cursor % cap;
            self.tank_treads[slot] = decal;
            self.tread_cursor = self.tread_cursor.wrapping_add(1);
        }
    }

    fn push_water_wake(&mut self, pos: Vector3, yaw_rad: f32) {
        let cap = CAP_VFX_WATER_WAKES as usize;
        let decal = ActiveGroundDecal {
            kind: 2,
            pos: pos + Vector3::new(0.0, 0.04, 0.0),
            yaw_rad,
            width_m: 2.2,
            length_m: 3.0,
            tint: Color::from_rgba(0.75, 0.94, 1.0, 0.72),
            elapsed_sec: 0.0,
            duration_sec: 2.4,
            variant_u11: 0,
            flags_u11: 0,
            permanent: false,
        };
        if self.water_wakes.len() < cap {
            self.water_wakes.push(decal);
        } else {
            let slot = self.wake_cursor % cap;
            self.water_wakes[slot] = decal;
            self.wake_cursor = self.wake_cursor.wrapping_add(1);
        }
    }

    fn spawn_turret_popoff(&mut self, pop: ActiveTurretPopOff) {
        if self.turret_popoffs.len() >= (CAP_VFX_TURRET_POPOFF as usize) {
            self.turret_popoffs.remove(0);
        }
        self.turret_popoffs.push(pop);
    }

    fn trigger_omni_light(
        &mut self,
        pos: Vector3,
        color: Color,
        peak_energy: f32,
        range_m: f32,
        duration_sec: f32,
    ) {
        let slot = self
            .light_states
            .iter()
            .position(|s| !s.active)
            .unwrap_or_else(|| {
                let idx = self.light_cursor % POOL_OMNI_LIGHTS;
                self.light_cursor = self.light_cursor.wrapping_add(1);
                idx
            });
        self.light_states[slot] = PooledOmniLightState {
            active: true,
            pos,
            color,
            peak_energy,
            range_m,
            elapsed_sec: 0.0,
            duration_sec: duration_sec.max(0.15),
        };
    }
}

#[inline]
pub fn sample_fow_at_tile(frame: &RenderFrameArena, tx: usize, ty: usize) -> u8 {
    let w = frame.fow_width as usize;
    let h = frame.fow_height as usize;
    if w == 0 || h == 0 || tx >= w || ty >= h {
        return 0;
    }
    frame.fow_r8_grid.get(ty * w + tx).copied().unwrap_or(0)
}

/// Pure function deciding whether a vehicle/vessel emits a Night Headlight cone:
/// - **Strictly OFF** for structures, infantry, frozen ghosts, aircraft, and ANY `optical_stealth` unit
/// - **Strictly gated** inside viewer's `FOW_R8_VISIBLE` (`>= 200`) `Visual Bitmask` for enemy entities!
pub fn should_emit_night_headlight(
    ent: &RenderEntityPacked,
    curr_frame: &RenderFrameArena,
    sim_world: Option<&SimWorld>,
    archetypes: &BTreeMap<u16, ArchetypeVisualEntry>,
    viewer_slot: u8,
) -> bool {
    if ent.entity_id == 0
        || ent.hp_ratio_bps == 0
        || (ent.flags & RenderEntityFlags::FROZEN_GHOST) != 0
        || (ent.flags & RenderEntityFlags::CLOAKED_FRIENDLY) != 0
        || (ent.flags & RenderEntityFlags::EMP_DISABLED) != 0
        || (ent.flags & RenderEntityFlags::TOTAL_BLACKOUT_DROOP) != 0
    {
        return false;
    }

    let Some(arch) = archetypes.get(&ent.archetype_bucket_id) else {
        return false;
    };
    if arch.is_structure
        || arch.is_infantry_or_hero
        || arch.is_aircraft
        || arch.is_optical_stealth
        || arch.faction.is_none()
    {
        return false;
    }

    // Belt-and-suspenders `optical_stealth` check (`cloak_mode != None`, `TraitBits::CLOAK_RULE`, or stealth ID)
    let id_lower = arch.prototype_id.to_ascii_lowercase();
    if id_lower.contains("stealth")
        || id_lower.contains("infiltrator")
        || id_lower.contains("chameleon")
        || id_lower.contains("pathfinder")
        || id_lower.contains("specter")
        || id_lower.contains("cipher")
        || id_lower.contains("zero_trace")
        || id_lower.contains("vortex")
        || id_lower.contains("holo")
        || id_lower.contains("ambush")
    {
        return false;
    }

    if let Some(world) = sim_world {
        if let Some(e_state) = world.entities.get(ent.entity_id)
            && e_state.cloak_mode != CloakMode::None
        {
            return false;
        }
        if (world.traits.trait_mask_for(arch.prototype_hash_id) & TraitBits::CLOAK_RULE) != 0 {
            return false;
        }
    }

    // Enemy headlight cones are STRICTLY gated inside viewer's `FOW_R8_VISIBLE` (`255`, `>= 200`) `Visual Bitmask`!
    let is_friendly = if ent.owner_slot == viewer_slot {
        true
    } else if let Some(world) = sim_world {
        (viewer_slot as usize) < world.economy.players.len()
            && (ent.owner_slot as usize) < world.economy.players.len()
            && world.economy.players[viewer_slot as usize].team_id
                == world.economy.players[ent.owner_slot as usize].team_id
    } else {
        false
    };
    if !is_friendly {
        let w = (curr_frame.fow_width as i32).max(1);
        let h = (curr_frame.fow_height as i32).max(1);
        let tx = (ent.pos_x_cm.div_euclid(TILE_SIZE_CM)).clamp(0, w - 1) as usize;
        let ty = (ent.pos_y_cm.div_euclid(TILE_SIZE_CM)).clamp(0, h - 1) as usize;
        let fow_val = sample_fow_at_tile(curr_frame, tx, ty);
        if fow_val < FOW_R8_VISIBLE {
            return false;
        }
    }

    true
}

fn lookup_prev_entity<'a>(
    prev_frame: &'a RenderFrameArena,
    prev_entity_index_by_id: &[u16],
    entity_id: u32,
) -> Option<&'a RenderEntityPacked> {
    let idx = *prev_entity_index_by_id.get(entity_id as usize)?;
    if idx == u16::MAX {
        return None;
    }
    let ent = prev_frame.entities.get(idx as usize)?;
    if ent.entity_id == entity_id {
        Some(ent)
    } else {
        None
    }
}

fn camera_back_dir(cam_azimuth_cdeg: i16) -> Vector3 {
    const COS_30: f32 = 0.866_025_4;
    const SIN_30: f32 = 0.5;
    let azimuth_rad = (cam_azimuth_cdeg as f32) * (std::f32::consts::PI / 18_000.0);
    let (sin_a, cos_a) = azimuth_rad.sin_cos();
    Vector3::new(COS_30 * sin_a, SIN_30, COS_30 * cos_a).normalized()
}

fn ribbon_billboard_transform(
    p0: Vector3,
    p1: Vector3,
    width_m: f32,
    cam_back: Vector3,
) -> Option<Transform3D> {
    let seg = p1 - p0;
    let len = seg.length();
    if len < 0.05 {
        return None;
    }
    let dir = seg / len;
    let mut side = cam_back.cross(dir);
    if side.length_squared() < 1e-5 {
        side = Vector3::new(1.0, 0.0, 0.0).cross(dir);
    }
    if side.length_squared() < 1e-5 {
        side = Vector3::new(0.0, 0.0, 1.0);
    }
    let right = side.normalized() * width_m;
    let up = dir.cross(right).normalized();
    let mid = (p0 + p1) * 0.5;
    Some(Transform3D::new(Basis::from_cols(right, up, seg), mid))
}

fn ground_decal_transform(pos: Vector3, yaw_rad: f32, width_m: f32, length_m: f32) -> Transform3D {
    let (sin_y, cos_y) = yaw_rad.sin_cos();
    let fwd = Vector3::new(cos_y, 0.0, sin_y) * length_m;
    let right = Vector3::new(-sin_y, 0.0, cos_y) * width_m;
    let up = Vector3::new(0.0, 1.0, 0.0);
    Transform3D::new(Basis::from_cols(right, up, fwd), pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multimesh_pools::MatchAtlasLoadPlan;

    fn sample_clips() -> BTreeMap<String, VfxClipManifestRecord> {
        let mut m = BTreeMap::new();
        for (idx, (id, kind, size)) in [
            ("muzzle_flash_kinetic", VfxBufferKind::Light, 32_u16),
            ("muzzle_flash_autocannon", VfxBufferKind::Light, 32),
            ("helion_plasma_burst", VfxBufferKind::Light, 64),
            ("helion_beam_flare", VfxBufferKind::Light, 96),
            ("arc_rail_lightning", VfxBufferKind::Light, 64),
            ("emp_pulse_arc", VfxBufferKind::Light, 128),
            ("shell_explosion_small_light", VfxBufferKind::Light, 64),
            ("shell_explosion_small_color", VfxBufferKind::Color, 64),
            ("artillery_explosion_large_light", VfxBufferKind::Light, 128),
            ("artillery_explosion_large_color", VfxBufferKind::Color, 128),
            ("smoke_plume_tactical", VfxBufferKind::Color, 64),
            ("shrapnel_impact_sparks", VfxBufferKind::Light, 32),
            ("shrapnel_impact_dust", VfxBufferKind::Color, 32),
            ("turret_cookoff_fire", VfxBufferKind::Light, 64),
            ("crater_burn_embers", VfxBufferKind::Color, 64),
            ("water_splash_shell", VfxBufferKind::Color, 64),
            ("naval_wake_foam", VfxBufferKind::Color, 32),
            ("hazmat_zone_cloud", VfxBufferKind::Color, 96),
            ("solaris_orbital_lance", VfxBufferKind::Light, 192),
            ("tremor_siege_salvo", VfxBufferKind::Light, 192),
            ("eclipse_tectonic_swarm", VfxBufferKind::Light, 192),
        ]
        .into_iter()
        .enumerate()
        {
            m.insert(
                String::from(id),
                VfxClipManifestRecord {
                    clip_id: String::from(id),
                    category: String::from("explosions"),
                    buffer_kind: kind,
                    faction_palette: String::from("neutral"),
                    base_frame_idx: (idx as u16) * 8,
                    frame_count: 8,
                    frame_size_px: (size, size),
                    ticks_per_frame: 2,
                    total_duration_ticks: 16,
                },
            );
        }
        m
    }

    #[test]
    fn vfx_custom_packers_strictly_stay_within_11_bit_fp16_bounds() {
        for c in [
            pack_vfx_flipbook_custom_fp16_safe(2_047, 1_023, true, 1_023, 2_047),
            pack_vfx_ribbon_custom_fp16_safe(7, 2_047, 1_200, 2_047),
            pack_vfx_decal_custom_fp16_safe(6, 2_047, 2_047, 2_047),
        ] {
            for ch in [c.r, c.g, c.b, c.a] {
                assert!((0.0..=2_047.0).contains(&ch));
                assert_eq!(ch.fract(), 0.0);
            }
        }
    }

    #[test]
    fn persistent_tactical_zones_are_immune_to_thermal_culling_strategic_zoom_and_clarity() {
        let mut engine = VfxEngine::new();
        engine.initialize_for_match(&sample_clips(), None);
        let plan = MatchAtlasLoadPlan::new(&[FactionVisualSlot::Atc, FactionVisualSlot::Vid], true);
        let mut pools = MultiMeshPoolManager::new_headless_plan_only(plan);
        let frame = RenderFrameArena::new(64, 64);
        let archetypes = BTreeMap::new();

        engine.emit_test_vfx_showcase(3_000, 3_000, 0, 0);

        pools.begin_all_frames();
        engine.update_and_emit(
            0.05,
            1.0,
            &frame,
            &frame,
            &[],
            None,
            &archetypes,
            &mut pools,
            0,
            4_500,
            0,
        );
        let baseline_cosmetic = engine.telemetry.active_alpha_cosmetic_count;
        let baseline_zones = engine.telemetry.active_persistent_zones_count;
        assert!(baseline_cosmetic > 0);
        assert_eq!(baseline_zones, 2);

        // Thermal Tier 3 MUST throttle/hide Alpha Cosmetic while keeping Persistent Tactical Zones 100% intact!
        engine.thermal_governor_tier = 3;
        pools.begin_all_frames();
        engine.update_and_emit(
            0.05,
            1.0,
            &frame,
            &frame,
            &[],
            None,
            &archetypes,
            &mut pools,
            0,
            4_500,
            0,
        );
        assert_eq!(engine.telemetry.active_alpha_cosmetic_count, 0);
        assert_eq!(
            engine.telemetry.active_persistent_zones_count,
            baseline_zones
        );

        // Strategic Zoom + Competitive Clarity Mode MUST ALSO preserve Persistent Tactical Zones 100%!
        engine.thermal_governor_tier = 0;
        engine.strategic_zoom = true;
        engine.competitive_clarity_mode = true;
        pools.begin_all_frames();
        engine.update_and_emit(
            0.05,
            1.0,
            &frame,
            &frame,
            &[],
            None,
            &archetypes,
            &mut pools,
            0,
            4_500,
            0,
        );
        assert_eq!(engine.telemetry.active_alpha_cosmetic_count, 0);
        assert_eq!(engine.telemetry.active_scorch_decals_count, 0);
        assert_eq!(engine.telemetry.active_tank_treads_count, 0);
        assert_eq!(
            engine.telemetry.active_persistent_zones_count,
            baseline_zones
        );
        assert!(engine.telemetry.active_ribbons_count > 0);
    }

    #[test]
    fn night_headlights_gate_out_optical_stealth_and_non_visible_enemies() {
        let mut archetypes = BTreeMap::new();
        archetypes.insert(
            1,
            ArchetypeVisualEntry {
                archetype_id: 1,
                prototype_id: String::from("atc_vanguard_mbt"),
                prototype_hash_id: 1,
                faction: Some(FactionVisualSlot::Atc),
                is_structure: false,
                is_naval_only: false,
                is_infantry_or_hero: false,
                is_aircraft: false,
                is_strike_jet: false,
                is_optical_stealth: false,
                has_turret: true,
                hull_directions: 16,
                turret_directions: 16,
                base_frame_idx: 0,
                turret_base_frame_idx: 0,
                barrel_droop_frame_idx: 0,
                frame_size_px: (64, 64),
                turret_pivot_offset_m: Vector3::ZERO,
                pick_profile: Default::default(),
            },
        );
        archetypes.insert(
            2,
            ArchetypeVisualEntry {
                archetype_id: 2,
                prototype_id: String::from("hfs_eclipse_holo_tank"),
                prototype_hash_id: 2,
                faction: Some(FactionVisualSlot::Hfs),
                is_structure: false,
                is_naval_only: false,
                is_infantry_or_hero: false,
                is_aircraft: false,
                is_strike_jet: false,
                is_optical_stealth: true,
                has_turret: true,
                hull_directions: 16,
                turret_directions: 16,
                base_frame_idx: 0,
                turret_base_frame_idx: 0,
                barrel_droop_frame_idx: 0,
                frame_size_px: (64, 64),
                turret_pivot_offset_m: Vector3::ZERO,
                pick_profile: Default::default(),
            },
        );

        let mut frame = RenderFrameArena::new(32, 32);
        // Tile (5, 5) = SHROUD (128, NOT FOW_R8_VISIBLE); Tile (10, 10) = VISIBLE (255)
        frame.fow_r8_grid[5 * 32 + 5] = 128;
        frame.fow_r8_grid[10 * 32 + 10] = FOW_R8_VISIBLE;

        let own_mbt = RenderEntityPacked {
            entity_id: 10,
            archetype_bucket_id: 1,
            owner_slot: 0,
            hp_ratio_bps: 10_000,
            pos_x_cm: 5 * 300 + 150,
            pos_y_cm: 5 * 300 + 150,
            ..Default::default()
        };
        let enemy_in_shroud = RenderEntityPacked {
            entity_id: 11,
            archetype_bucket_id: 1,
            owner_slot: 1,
            hp_ratio_bps: 10_000,
            pos_x_cm: 5 * 300 + 150,
            pos_y_cm: 5 * 300 + 150,
            ..Default::default()
        };
        let enemy_visible = RenderEntityPacked {
            entity_id: 12,
            archetype_bucket_id: 1,
            owner_slot: 1,
            hp_ratio_bps: 10_000,
            pos_x_cm: 10 * 300 + 150,
            pos_y_cm: 10 * 300 + 150,
            ..Default::default()
        };
        let stealth_tank = RenderEntityPacked {
            entity_id: 13,
            archetype_bucket_id: 2,
            owner_slot: 0,
            hp_ratio_bps: 10_000,
            pos_x_cm: 10 * 300 + 150,
            pos_y_cm: 10 * 300 + 150,
            ..Default::default()
        };

        assert!(should_emit_night_headlight(
            &own_mbt,
            &frame,
            None,
            &archetypes,
            0
        ));
        assert!(!should_emit_night_headlight(
            &enemy_in_shroud,
            &frame,
            None,
            &archetypes,
            0
        ));
        assert!(should_emit_night_headlight(
            &enemy_visible,
            &frame,
            None,
            &archetypes,
            0
        ));
        assert!(!should_emit_night_headlight(
            &stealth_tank,
            &frame,
            None,
            &archetypes,
            0
        ));
    }

    #[test]
    fn all_three_superweapon_spectacles_emit_ribbons_lights_and_hazmat_zones() {
        let mut engine = VfxEngine::new();
        engine.initialize_for_match(&sample_clips(), None);
        let plan = MatchAtlasLoadPlan::new(&[FactionVisualSlot::Atc, FactionVisualSlot::Vid], true);
        let mut pools = MultiMeshPoolManager::new_headless_plan_only(plan);
        let frame = RenderFrameArena::new(64, 64);
        let archetypes = BTreeMap::new();

        engine.emit_test_vfx_showcase(6_000, 6_000, 0, 4);
        for _ in 0..8 {
            pools.begin_all_frames();
            engine.update_and_emit(
                0.20,
                1.0,
                &frame,
                &frame,
                &[],
                None,
                &archetypes,
                &mut pools,
                0,
                4_500,
                0,
            );
        }

        assert_eq!(engine.telemetry.superweapon_spectacles_triggered, 3);
        assert!(engine.telemetry.active_additive_count > 0);
        assert!(engine.telemetry.active_ribbons_count > 0);
        assert!(engine.telemetry.active_persistent_zones_count > 0);
        assert!(engine.telemetry.active_omni_lights_count > 0);
        assert!(engine.telemetry.active_scorch_decals_count > 0);
    }

    #[test]
    fn destruction_emits_turret_popoff_rubble_sink_and_sim_vfx_routing() {
        let mut engine = VfxEngine::new();
        engine.initialize_for_match(&sample_clips(), None);
        let plan = MatchAtlasLoadPlan::new(&[FactionVisualSlot::Atc, FactionVisualSlot::Vid], true);
        let mut pools = MultiMeshPoolManager::new_headless_plan_only(plan);
        let mut archetypes = BTreeMap::new();
        archetypes.insert(
            1,
            ArchetypeVisualEntry {
                archetype_id: 1,
                prototype_id: String::from("atc_vanguard_mbt"),
                prototype_hash_id: 1,
                faction: Some(FactionVisualSlot::Atc),
                is_structure: false,
                is_naval_only: false,
                is_infantry_or_hero: false,
                is_aircraft: false,
                is_strike_jet: false,
                is_optical_stealth: false,
                has_turret: true,
                hull_directions: 16,
                turret_directions: 16,
                base_frame_idx: 0,
                turret_base_frame_idx: 16,
                barrel_droop_frame_idx: 32,
                frame_size_px: (64, 64),
                turret_pivot_offset_m: Vector3::new(0.0, 0.5, 0.0),
                pick_profile: Default::default(),
            },
        );
        archetypes.insert(
            2,
            ArchetypeVisualEntry {
                archetype_id: 2,
                prototype_id: String::from("vid_war_factory"),
                prototype_hash_id: 2,
                faction: Some(FactionVisualSlot::Vid),
                is_structure: true,
                is_naval_only: false,
                is_infantry_or_hero: false,
                is_aircraft: false,
                is_strike_jet: false,
                is_optical_stealth: false,
                has_turret: false,
                hull_directions: 1,
                turret_directions: 0,
                base_frame_idx: 40,
                turret_base_frame_idx: 0,
                barrel_droop_frame_idx: 0,
                frame_size_px: (160, 144),
                turret_pivot_offset_m: Vector3::ZERO,
                pick_profile: Default::default(),
            },
        );

        let mut frame1 = RenderFrameArena::new(32, 32);
        frame1.tick = 1;
        frame1.visible_entity_count = 2;
        frame1.entities[0] = RenderEntityPacked {
            entity_id: 100,
            archetype_bucket_id: 1,
            owner_slot: 0,
            hp_ratio_bps: 10_000,
            pos_x_cm: 1_500,
            pos_y_cm: 1_500,
            ..Default::default()
        };
        frame1.entities[1] = RenderEntityPacked {
            entity_id: 200,
            archetype_bucket_id: 2,
            owner_slot: 1,
            hp_ratio_bps: 10_000,
            pos_x_cm: 2_400,
            pos_y_cm: 2_400,
            ..Default::default()
        };
        engine.on_sim_tick(&frame1, None, &archetypes, 0);

        let mut frame2 = RenderFrameArena::new(32, 32);
        frame2.tick = 2;
        frame2.visible_entity_count = 0;
        frame2.vfx_event_count = 3;
        frame2.vfx_events[0] = SimVfxEvent {
            vfx_id: 1,
            owner_slot: 0,
            flags: 1,
            x0_cm: 1_500,
            y0_cm: 1_500,
            z0_cm: 80,
            x1_cm: 2_400,
            y1_cm: 2_400,
            z1_cm: 60,
        };
        frame2.vfx_events[1] = SimVfxEvent {
            vfx_id: 2,
            owner_slot: 1,
            flags: 0,
            x0_cm: 2_400,
            y0_cm: 2_400,
            z0_cm: 0,
            x1_cm: 2_400,
            y1_cm: 2_400,
            z1_cm: 0,
        };
        frame2.vfx_events[2] = SimVfxEvent {
            vfx_id: 14,
            owner_slot: 0,
            flags: 0,
            x0_cm: 2_400,
            y0_cm: 2_400,
            z0_cm: 0,
            x1_cm: 2_400,
            y1_cm: 2_400,
            z1_cm: 0,
        };
        engine.on_sim_tick(&frame2, None, &archetypes, 0);

        pools.begin_all_frames();
        engine.update_and_emit(
            0.05,
            1.0,
            &frame2,
            &frame1,
            &[],
            None,
            &archetypes,
            &mut pools,
            0,
            4_500,
            0,
        );
        assert_eq!(engine.telemetry.total_vfx_events_routed, 3);
        assert_eq!(engine.telemetry.active_turret_popoff_count, 1);
        assert_eq!(engine.telemetry.active_rubble_count, 1);
        assert!(engine.telemetry.active_scorch_decals_count >= 2);
        assert!(engine.telemetry.active_additive_count > 0);
        assert!(engine.telemetry.active_ribbons_count > 0);
        assert!(engine.telemetry.active_omni_lights_count > 0);
    }
}
