use alloc::vec;
use alloc::vec::Vec;

pub const RENDER_ENTITY_CAPACITY: u32 = 1_024;
pub const RENDER_PROJECTILE_CAPACITY: u32 = 384;
pub const RENDER_RADAR_BLIP_CAPACITY: u32 = 600;
pub const RENDER_VFX_EVENT_CAPACITY: u32 = 512;
pub const RENDER_AUDIO_EVENT_CAPACITY: u32 = 128;
pub const RENDER_PRODUCTION_QUEUE_CAPACITY: u32 = 32;
pub const RENDER_TACTICAL_PING_CAPACITY: u32 = 16;
pub const RENDER_WAYPOINT_SEGMENT_CAPACITY: u32 = 256;
pub const RENDER_RALLY_POINT_CAPACITY: u32 = 32;

pub const FOW_R8_UNEXPLORED: u8 = 0;
pub const FOW_R8_SHROUD_EXPLORED: u8 = 128;
pub const FOW_R8_VISIBLE: u8 = 255;

/// Normative `SPEC.md` §8.2 `RenderEntityPacked.flags` bit layout.
pub struct RenderEntityFlags;

impl RenderEntityFlags {
    pub const NONE: u8 = 0;
    pub const FROZEN_GHOST: u8 = 1 << 0;
    pub const CLOAKED_FRIENDLY: u8 = 1 << 1;
    pub const EMP_DISABLED: u8 = 1 << 2;
    /// `Bit3`: `50%` emissive dim on Low Power (`0 < produced < consumed`), NO barrel droop.
    pub const LOW_POWER_DIM: u8 = 1 << 3;
    /// `Bit4`: `barrel_droop` / `-15°` powered-down frame on Total Blackout (`produced == 0` or sabotage).
    pub const TOTAL_BLACKOUT_DROOP: u8 = 1 << 4;
    /// `Bit5`: Snap render interpolation on tunnel/transport/burrow/airdrop emergence.
    pub const DISCONTINUOUS_TELEPORT: u8 = 1 << 5;
    pub const HIT_FLASH: u8 = 1 << 6;
    pub const TARGET_MARKED: u8 = 1 << 7;
}

/// Normative `SPEC.md` §8.2 `RenderProjectilePacked.flags` bit layout.
pub struct RenderProjectileFlags;

impl RenderProjectileFlags {
    pub const NONE: u8 = 0;
    pub const HIGH_ALT_ORDNANCE: u8 = 1 << 0;
    pub const INTERCEPTABLE: u8 = 1 << 1;
    pub const BALLISTIC_ARC: u8 = 1 << 2;
    pub const BEAM_ACTIVE: u8 = 1 << 3;
}

/// Normative `SPEC.md` §8.2 `RenderEntityPacked` (`40B`).
/// All headings are `i16` centidegrees in `(-18000, +18000]`:
/// `0 = +X East`, `+9000 = +Y South`, `±18000 = -X West`, `-9000 = -Y North`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct RenderEntityPacked {
    pub entity_id: u32,
    pub archetype_bucket_id: u16,
    pub owner_slot: u8,
    pub flags: u8,
    pub pos_x_cm: i32,
    pub pos_y_cm: i32,
    pub pos_z_cm: i32,
    pub hull_yaw_cdeg: i16,
    pub turret_yaw_cdeg: i16,
    pub pitch_cdeg: i16,
    pub roll_cdeg: i16,
    pub hp_ratio_bps: u16,
    pub build_progress_bps: u16,
    pub squad_alive: u8,
    pub veterancy_rank: u8,
    pub anim_clip: u8,
    pub anim_frame: u8,
    /// `[0..1] stance`, `[2] emcon_active`, `[3] overcharge_active`,
    /// `[4..5] ammo_or_cargo_tier (0..3)`, `[6] recoil_triggered`, `[7] salvage_or_shield_active`.
    pub custom_state: u8,
    pub reserved: [u8; 3],
}
const _: () = assert!(core::mem::size_of::<RenderEntityPacked>() == 40);

/// Packs `RenderEntityPacked.custom_state` verbatim per `SPEC.md` §8.2.
pub const fn pack_render_custom_state(
    stance: u8,
    emcon_active: bool,
    overcharge_active: bool,
    ammo_or_cargo_tier: u8,
    recoil_triggered: bool,
    salvage_or_shield_active: bool,
) -> u8 {
    (stance & 0b11)
        | ((emcon_active as u8) << 2)
        | ((overcharge_active as u8) << 3)
        | ((ammo_or_cargo_tier & 0b11) << 4)
        | ((recoil_triggered as u8) << 6)
        | ((salvage_or_shield_active as u8) << 7)
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct RenderProjectilePacked {
    pub projectile_id: u32,
    pub weapon_archetype_id: u16,
    pub owner_slot: u8,
    pub flags: u8,
    pub pos_x_cm: i32,
    pub pos_y_cm: i32,
    pub pos_z_cm: i32,
    pub yaw_cdeg: i16,
    pub pitch_cdeg: i16,
    pub intercept_hp_ratio_bps: u16,
    pub reserved: u16,
}
const _: () = assert!(core::mem::size_of::<RenderProjectilePacked>() == 28);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ProductionQueueSlot {
    pub producer_entity_id: u32,
    pub prototype_hash_id: u32,
    pub category: u8, // 0=Base, 1=Defense, 2=Infantry, 3=Vehicle, 4=Air, 5=Naval
    pub queued_count: u8,
    pub is_paused: u8,
    pub reserved: u8,
    pub progress_bps: u16,
    pub remaining_ticks: u16,
}
const _: () = assert!(core::mem::size_of::<ProductionQueueSlot>() == 16);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct TacticalPingEvent {
    pub ping_type: u8, // 0=Attack, 1=Defend, 2=Warning, 3=Rally, 4=Superweapon
    pub owner_slot: u8,
    pub remaining_ticks: u16,
    pub x_cm: i32,
    pub y_cm: i32,
}
const _: () = assert!(core::mem::size_of::<TacticalPingEvent>() == 12);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct RenderWaypointSegment {
    pub entity_id: u32,
    pub order_type: u8, // 0=Move, 1=AttackMove, 2=AttackTarget, 3=RetreatRepair, 4=Interact
    pub seq_index: u8,
    pub reserved: u16,
    pub x0_cm: i32,
    pub y0_cm: i32,
    pub x1_cm: i32,
    pub y1_cm: i32,
}
const _: () = assert!(core::mem::size_of::<RenderWaypointSegment>() == 24);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct RenderRallyPoint {
    pub producer_entity_id: u32, // 0 if unified category rally point
    pub category: u8,            // 2=Infantry, 3=Vehicle, 4=Air, 5=Naval
    pub is_per_building_override: u8,
    pub reserved: u16,
    pub origin_x_cm: i32,
    pub origin_y_cm: i32,
    pub target_x_cm: i32,
    pub target_y_cm: i32,
}
const _: () = assert!(core::mem::size_of::<RenderRallyPoint>() == 24);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ScenarioObjectiveView {
    pub objective_hash_id: u32,
    pub state: u8, // 0=Hidden, 1=Active, 2=Completed, 3=Failed
    pub is_bonus: u8,
    pub progress_current: u16,
    pub progress_target: u16,
    pub reserved: u16,
}
const _: () = assert!(core::mem::size_of::<ScenarioObjectiveView>() == 12);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ScenarioHudState {
    pub active_scenario_hash: u32,
    pub highlight_control_hash: u32, // 0 if none (Tutorial HUD callout)
    pub objective_count: u8,         // 0..=8
    pub reserved: [u8; 3],
    pub objectives: [ScenarioObjectiveView; 8],
}
const _: () = assert!(core::mem::size_of::<ScenarioHudState>() == 108);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SimVfxEvent {
    pub vfx_id: u16,
    pub owner_slot: u8,
    pub flags: u8,
    pub x0_cm: i32,
    pub y0_cm: i32,
    pub z0_cm: i32,
    pub x1_cm: i32,
    pub y1_cm: i32,
    pub z1_cm: i32,
}
const _: () = assert!(core::mem::size_of::<SimVfxEvent>() == 28);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SimAudioEvent {
    pub cue_id: u16,
    pub bus_id: u8,
    pub priority: u8,
    pub x_cm: i32,
    pub y_cm: i32,
    pub source_entity_id: u32,
}
const _: () = assert!(core::mem::size_of::<SimAudioEvent>() == 16);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SuperweaponTimerView {
    pub owner_slot: u8,
    pub state: u8, // 0=None, 1=Charging, 2=PausedLowPower, 3=Ready
    pub archetype_id: u16,
    pub remaining_ticks: u32,
}
const _: () = assert!(core::mem::size_of::<SuperweaponTimerView>() == 8);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectedEntityTelemetry {
    pub entity_id: u32, // 0 if none or hidden by FoW
    pub archetype_id: u16,
    pub owner_slot: u8,
    pub armor_class: u8,
    pub hp_current: i32,
    pub hp_max: i32,
    pub weapon0_id: u16,
    pub weapon1_id: u16,
    pub veterancy_rank: u8,
    pub squad_alive: u8,
    pub squad_max: u8,
    pub ammo_current: u8,
    pub ammo_max: u8,
    pub cargo_used: u8,
    pub cargo_cap: u8,
    pub stance: u8,
    pub ability_count: u8,
    pub flags: u8,
    pub ability_cooldown_ticks: [u16; 2],
    pub reserved: u16,
}
const _: () = assert!(core::mem::size_of::<SelectedEntityTelemetry>() == 36);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerHudTelemetry {
    pub cash: i32,
    pub power_produced: i32,
    pub power_consumed: i32,
    pub power_state: u8, // 0 = Normal, 1 = LowPower, 2 = TotalBlackout
    pub commander_xp_points: u8,
    pub active_doctrine_id: u8,
    pub unlocked_powers_mask: u8,
    pub xp_progress_pts: u32,
    pub entity_count: u16,
    pub entity_cap: u16,
    pub power_cooldown_ticks: [u16; 6],
    pub superweapon_remaining_ticks: u32,
    pub active_superweapon_count: u8,
    pub match_outcome: u8, // 0=InProgress, 1=Victory, 2=Defeat, 3=DrawNoContest
    pub match_end_reason: u8, // 0=None, 1=Elimination, 2=Surrender, 3=ScenarioObjective, 4=DesyncNoContest, 5=StalemateDraw
    pub reserved: u8,
    pub anti_hide_reveal_ticks: u16,
    pub stalemate_warning_ticks: u16,
    pub superweapons: [SuperweaponTimerView; 8],
    pub selected_entity: SelectedEntityTelemetry,
}
const _: () = assert!(core::mem::size_of::<PlayerHudTelemetry>() == 148);

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum RadarBlipType {
    #[default]
    Ground = 0,
    Heavy = 1,
    AirLow = 2,
    AirHigh = 3,
    Naval = 4,
    Structure = 5,
    Superweapon = 6,
    TbmDrill = 7,
    RadarSpoof = 8,
    Harvester = 9,
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum RadarBlipRelation {
    #[default]
    SelfOwned = 0,
    Ally = 1,
    Enemy = 2,
    Neutral = 3,
}

/// Packs a `u32` radar blip per `SPEC.md` §8.2:
/// `[0..8] tile_x (0..511)`, `[9..17] tile_y (0..511)`, `[18..20] owner_slot (0..7)`,
/// `[21..24] blip_type`, `[25..26] relation`, `[27] is_stealth_detected`, `[28..31] reserved`.
pub const fn pack_radar_blip_u32(
    tile_x: u16,
    tile_y: u16,
    owner_slot: u8,
    blip_type: RadarBlipType,
    relation: RadarBlipRelation,
    is_stealth_detected: bool,
) -> u32 {
    let tx = (tile_x as u32) & 0x1FF;
    let ty = (tile_y as u32) & 0x1FF;
    let owner = if matches!(relation, RadarBlipRelation::Neutral) {
        0_u32
    } else {
        (owner_slot as u32) & 0x07
    };
    let btype = (blip_type as u32) & 0x0F;
    let rel = (relation as u32) & 0x03;
    let det = if is_stealth_detected { 1_u32 } else { 0_u32 };
    tx | (ty << 9) | (owner << 18) | (btype << 21) | (rel << 25) | (det << 27)
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UnpackedRadarBlip {
    pub tile_x: u16,
    pub tile_y: u16,
    pub owner_slot: u8,
    pub blip_type: u8,
    pub relation: u8,
    pub is_stealth_detected: bool,
}

pub const fn unpack_radar_blip_u32(packed: u32) -> UnpackedRadarBlip {
    UnpackedRadarBlip {
        tile_x: (packed & 0x1FF) as u16,
        tile_y: ((packed >> 9) & 0x1FF) as u16,
        owner_slot: ((packed >> 18) & 0x07) as u8,
        blip_type: ((packed >> 21) & 0x0F) as u8,
        relation: ((packed >> 25) & 0x03) as u8,
        is_stealth_detected: ((packed >> 27) & 0x01) != 0,
    }
}

/// Zero-heap-allocation viewer-filtered render buffer (`SPEC.md` §8.2 — `10` fixed-capacity slices).
/// Backed by two pre-allocated `RenderFrameArena` instances (`prev_frame`, `curr_frame`) swapped via `core::mem::swap`.
#[repr(C)]
pub struct RenderFrameBuffer<'a> {
    pub tick: u32,
    pub fow_width: u16,
    pub fow_height: u16,
    pub visible_entity_count: u32,
    pub projectile_count: u32,
    pub radar_blip_count: u32,
    pub vfx_event_count: u32,
    pub audio_event_count: u32,
    pub production_queue_count: u32,
    pub tactical_ping_count: u32,
    pub waypoint_segment_count: u32,
    pub rally_point_count: u32,
    pub hud: PlayerHudTelemetry,
    pub scenario_hud: ScenarioHudState,
    pub entities: &'a mut [RenderEntityPacked],
    pub projectiles: &'a mut [RenderProjectilePacked],
    pub radar_blips: &'a mut [u32],
    pub fow_r8_grid: &'a mut [u8],
    pub vfx_events: &'a mut [SimVfxEvent],
    pub audio_events: &'a mut [SimAudioEvent],
    pub production_queues: &'a mut [ProductionQueueSlot],
    pub tactical_pings: &'a mut [TacticalPingEvent],
    pub waypoint_segments: &'a mut [RenderWaypointSegment],
    pub rally_points: &'a mut [RenderRallyPoint],
}

/// Match-scoped pre-allocated arena backing `RenderFrameBuffer<'_>` (`prev_frame` / `curr_frame`).
/// Allocated **once** at match start; `as_frame_buffer(&mut self)` borrows all `10` slices with **`0` heap allocations**.
pub struct RenderFrameArena {
    pub tick: u32,
    pub fow_width: u16,
    pub fow_height: u16,
    pub visible_entity_count: u32,
    pub projectile_count: u32,
    pub radar_blip_count: u32,
    pub vfx_event_count: u32,
    pub audio_event_count: u32,
    pub production_queue_count: u32,
    pub tactical_ping_count: u32,
    pub waypoint_segment_count: u32,
    pub rally_point_count: u32,
    pub hud: PlayerHudTelemetry,
    pub scenario_hud: ScenarioHudState,
    pub entities: Vec<RenderEntityPacked>,
    pub projectiles: Vec<RenderProjectilePacked>,
    pub radar_blips: Vec<u32>,
    pub fow_r8_grid: Vec<u8>,
    pub vfx_events: Vec<SimVfxEvent>,
    pub audio_events: Vec<SimAudioEvent>,
    pub production_queues: Vec<ProductionQueueSlot>,
    pub tactical_pings: Vec<TacticalPingEvent>,
    pub waypoint_segments: Vec<RenderWaypointSegment>,
    pub rally_points: Vec<RenderRallyPoint>,
}

impl RenderFrameArena {
    pub fn new(fow_width: u16, fow_height: u16) -> Self {
        let fow_len = (fow_width as u32) * (fow_height as u32);
        Self {
            tick: 0,
            fow_width,
            fow_height,
            visible_entity_count: 0,
            projectile_count: 0,
            radar_blip_count: 0,
            vfx_event_count: 0,
            audio_event_count: 0,
            production_queue_count: 0,
            tactical_ping_count: 0,
            waypoint_segment_count: 0,
            rally_point_count: 0,
            hud: PlayerHudTelemetry::default(),
            scenario_hud: ScenarioHudState::default(),
            entities: vec![RenderEntityPacked::default(); RENDER_ENTITY_CAPACITY as usize],
            projectiles: vec![
                RenderProjectilePacked::default();
                RENDER_PROJECTILE_CAPACITY as usize
            ],
            radar_blips: vec![0_u32; RENDER_RADAR_BLIP_CAPACITY as usize],
            fow_r8_grid: vec![FOW_R8_UNEXPLORED; fow_len as usize],
            vfx_events: vec![SimVfxEvent::default(); RENDER_VFX_EVENT_CAPACITY as usize],
            audio_events: vec![SimAudioEvent::default(); RENDER_AUDIO_EVENT_CAPACITY as usize],
            production_queues: vec![
                ProductionQueueSlot::default();
                RENDER_PRODUCTION_QUEUE_CAPACITY as usize
            ],
            tactical_pings: vec![
                TacticalPingEvent::default();
                RENDER_TACTICAL_PING_CAPACITY as usize
            ],
            waypoint_segments: vec![
                RenderWaypointSegment::default();
                RENDER_WAYPOINT_SEGMENT_CAPACITY as usize
            ],
            rally_points: vec![RenderRallyPoint::default(); RENDER_RALLY_POINT_CAPACITY as usize],
        }
    }

    pub fn with_buffer<F, R>(&mut self, f: F) -> R
    where
        F: FnOnce(&mut RenderFrameBuffer<'_>) -> R,
    {
        let mut buf = RenderFrameBuffer {
            tick: self.tick,
            fow_width: self.fow_width,
            fow_height: self.fow_height,
            visible_entity_count: self.visible_entity_count,
            projectile_count: self.projectile_count,
            radar_blip_count: self.radar_blip_count,
            vfx_event_count: self.vfx_event_count,
            audio_event_count: self.audio_event_count,
            production_queue_count: self.production_queue_count,
            tactical_ping_count: self.tactical_ping_count,
            waypoint_segment_count: self.waypoint_segment_count,
            rally_point_count: self.rally_point_count,
            hud: self.hud,
            scenario_hud: self.scenario_hud,
            entities: &mut self.entities,
            projectiles: &mut self.projectiles,
            radar_blips: &mut self.radar_blips,
            fow_r8_grid: &mut self.fow_r8_grid,
            vfx_events: &mut self.vfx_events,
            audio_events: &mut self.audio_events,
            production_queues: &mut self.production_queues,
            tactical_pings: &mut self.tactical_pings,
            waypoint_segments: &mut self.waypoint_segments,
            rally_points: &mut self.rally_points,
        };
        let out = f(&mut buf);
        self.tick = buf.tick;
        self.fow_width = buf.fow_width;
        self.fow_height = buf.fow_height;
        self.visible_entity_count = buf.visible_entity_count;
        self.projectile_count = buf.projectile_count;
        self.radar_blip_count = buf.radar_blip_count;
        self.vfx_event_count = buf.vfx_event_count;
        self.audio_event_count = buf.audio_event_count;
        self.production_queue_count = buf.production_queue_count;
        self.tactical_ping_count = buf.tactical_ping_count;
        self.waypoint_segment_count = buf.waypoint_segment_count;
        self.rally_point_count = buf.rally_point_count;
        self.hud = buf.hud;
        self.scenario_hud = buf.scenario_hud;
        out
    }
}
