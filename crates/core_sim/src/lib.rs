#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::float_arithmetic,
    clippy::float_cmp,
    clippy::float_cmp_const,
    clippy::lossy_float_literal
)]

extern crate alloc;

pub mod ai;
pub mod combat;
pub mod data;
pub mod maps;
pub mod math;
pub mod pathfinding;
pub mod scenario;
pub mod serialization;
pub mod traits;
pub mod world;

pub use ai::{
    AI_CHUNK_SIDE_TILES, AI_MAX_CATALOG_DOCTRINES, AI_MAX_CATALOG_POWERS,
    AI_MAX_CATALOG_STRUCTURES, AI_MAX_CATALOG_UNITS, AI_MAX_COMMANDS_PER_TURN,
    AI_MAX_UNIT_IDS_ARENA, AI_MIN_CADENCE_TICKS, AiArena, AiCatalog, AiCommandSliceDesc,
    AiCommander4Layer, AiDifficulty, AiDoctrineEntry, AiInfluenceMap, AiPersonality,
    AiPlayerConfig, AiPowerEntry, AiStructureEntry, AiUnitEntry, AiWeatherModifiers,
    COUNTER_BUCKET_COUNT, COUNTER_BUCKET_TICKS, COUNTER_WINDOW_TICKS, CounterTelemetry30s,
    FixedAiCommandBuffer, MAX_AI_CHUNKS, MAX_AI_CHUNKS_X, MAX_AI_CHUNKS_Y, TelemetryBucket,
    TelemetrySummary,
};

pub use combat::airfield_fsm::{
    AIRFIELD_PAD_COUNT, AircraftFlightState, AircraftFsmRecord, AirfieldFsmArena,
    AirfieldInstanceRecord, AirfieldPadState, DEFAULT_REARM_TICKS, DEFAULT_STRIKE_JET_AMMO,
    MAX_AIRCRAFT_RECORDS, MAX_AIRFIELDS, can_weapon_engage_entity, can_weapon_intercept_ordnance,
};
pub use combat::ballistics_384::{
    ALLIED_ARTILLERY_SPLASH_BPS, APS_INTERCEPT_RADIUS_CM, AT_KINETIC_INFANTRY_MINI_SPLASH_CM,
    BallisticsArena384, BallisticsTickReport, DelayedHitscanEntry, EMCON_ARM_MIN_DEFLECT_DIST_CM,
    FireWeaponParams, MAX_ACTIVE_PROJECTILES, MAX_DELAYED_HITSCAN_OVERFLOW, ProjectileArchetype,
    ProjectileFlags, ProjectileSlot, SUPERWEAPON_SELF_SPLASH_BPS,
    classify_weapon_ballistic_archetype, compute_impact_arc, determine_entity_cover_state,
};
pub use combat::per_player_ghost_map::{
    FrozenGhostRecord, MAX_GHOSTS_PER_PLAYER, PerPlayerGhostMap,
};
pub use combat::sensor_grid_4hz::{
    ENTITY_VIS_NONE, ENTITY_VIS_RADAR, ENTITY_VIS_STEALTH_REVEALED, ENTITY_VIS_THERMAL,
    ENTITY_VIS_VISUAL, HIGH_GROUND_SIGHT_BONUS_BPS, HIGH_GROUND_WEAPON_RANGE_BONUS_BPS,
    MAX_SMOKE_CLOUDS, PlayerSensorContext, SENSOR_UPDATE_CADENCE_TICKS,
    STEALTH_PROXIMITY_AUTO_REVEAL_CM, SensorGrid4Hz, SensorMask, SmokeCloudRecord,
};
pub use data::balance_matrix::{
    ArmorClass, BalanceMatrix, BalanceMatrixError, CoverState, ImpactArc, WeaponDamageType,
};
pub use data::canonical_map_hasher::{
    Base64DecodeError, CanonicalMapHasher, Sha256, base64_decode, base64_encode, sha256_bytes,
    sha256_hex_lowercase,
};
pub use data::faction_registry::{
    ActiveAbilityBlueprint, AltitudeBand, BuildLineKind, BuildingUpgradeBlueprint,
    CANONICAL_FULL_ROSTER_NEUTRAL_SUB_COUNT, CANONICAL_FULL_ROSTER_STRUCTURE_COUNT,
    CANONICAL_FULL_ROSTER_TOTAL_COUNT, CANONICAL_FULL_ROSTER_UNIT_COUNT, CounterPillar,
    DoctrineBlueprint, FactionBlueprint, FactionRegistry, FactionRegistryError,
    GeneralPowerBlueprint, GlobalGeneralPowerSpec, NeutralAndSubEntityBlueprint,
    ProductionCategory, StructureBlueprint, SubCommanderBlueprint, SuperweaponSpecBlueprint,
    UnitBlueprint, WeaponBlueprint, prototype_hash_id_from_str,
};
pub use data::socket_tables::{
    CANONICAL_SOUTH_FACING_CDEG, OffsetCm3, SocketProfileKind, SocketTables, SocketTablesError,
};
pub use maps::{
    BfsMapFairnessValidator, MAX_ALLOWED_PATH_DELTA_TILES, MAX_ALLOWED_RESOURCE_DELTA_BPS,
    MapBridgeSpec, MapDamSpec, MapFairnessReport, MapFloodBasinRect, MapResourceNode,
    MapResourceNodeKind, MapSpawnPreset, MapSpawnSlot, OFFICIAL_MAP_SCHEMA_VERSION,
    OfficialMapBuilder, OfficialMapData, OfficialMapError, OfficialMapId, PresetFairnessReport,
    SpawnFairnessMetrics, apply_official_map_environment_to_world, apply_official_map_to_terrain,
    apply_official_map_to_world, build_terrain_grid_for_official_map, build_world_for_official_map,
};
pub use math::fixed64::Fixed64;
pub use math::lut_trig::{
    TRIG_LUT_LEN, angle_delta_cdeg, atan2_cdeg, atan2_cm, atan2_fixed64, cos_cdeg, cos_lut_index,
    normalize_cdeg, sin_cdeg, sin_lut_index,
};
pub use math::xoshiro256ss::Xoshiro256StarStar;
pub use pathfinding::chunked_hpa::{
    ChunkedHpaStar, HpaQueryResult, MAX_RADIAL_FALLBACK_RADIUS_TILES, TargetTileResolution,
    resolve_destination_with_radial_fallback,
};
pub use pathfinding::lazy_flow_field::{
    FLOW_COST_CARDINAL, FLOW_COST_DIAGONAL, FLOW_TURN_TIEBREAK_EPSILON, FlowFieldCacheKey,
    LazyFlowField, LazyFlowFieldCache,
};
pub use pathfinding::nav_world::NavigationWorld;
pub use pathfinding::rvo_nonholonomic::{
    LocomotionMode, MAX_RVO_AGENTS, RvoAgentState, RvoLocomotionArena, STUCK_NUDGE_THRESHOLD_TICKS,
};
pub use pathfinding::terrain_grid::{
    CHUNK_SIDE_TILES, ELEVATION_STEP_CM, MAX_BRIDGE_SPANS, MAX_HYDRO_DAMS, TILE_SIZE_CM,
    TerrainGrid,
};
pub use pathfinding::tile_packed::{
    BridgeAxis, BridgeSpanRecord, CardinalDir, DamBreachState, NavDomain, PassabilityBits,
    TileCoord, TileCoverKind, TilePacked4B, TileResourceKind, TileSlopeKind,
};
pub use scenario::{
    ALLOWED_HUD_CONTROL_IDS, MAX_SCENARIO_OBJECTIVES, MAX_SCENARIO_TRIGGERS, MAX_TRIGGER_ACTIONS,
    MAX_TRIGGER_CONDITIONS, ScenarioActionKind, ScenarioActionSpec, ScenarioBridgeEventKind,
    ScenarioBridgeInitialState, ScenarioCategory, ScenarioConditionKind, ScenarioConditionSpec,
    ScenarioDefinition, ScenarioEntityKindFilter, ScenarioError, ScenarioObjectiveSpec,
    ScenarioPlayerSpec, ScenarioRunner, ScenarioStartingStructure, ScenarioStartingUnit,
    ScenarioTargetDomainKind, ScenarioTriggerSpec, ScenarioTunnelPair, apply_scenario_to_world,
    boot_scenario_world, default_power_index_from_id, hud_control_hash_from_str,
    is_allowed_hud_control_id,
};
pub use serialization::lz4_snapshot::{
    LZ4_SNAPSHOT_HEADER_BYTES, LZ4_SNAPSHOT_MAGIC, LZ4_SNAPSHOT_VERSION, Lz4SnapshotHeader,
    SnapshotError, SnapshotReader, SnapshotWriter, pack_lz4_snapshot_into,
    unpack_lz4_snapshot_into,
};
pub use serialization::render_state_view::{
    FOW_R8_SHROUD_EXPLORED, FOW_R8_UNEXPLORED, FOW_R8_VISIBLE, PlayerHudTelemetry,
    ProductionQueueSlot, RENDER_AUDIO_EVENT_CAPACITY, RENDER_ENTITY_CAPACITY,
    RENDER_PRODUCTION_QUEUE_CAPACITY, RENDER_PROJECTILE_CAPACITY, RENDER_RADAR_BLIP_CAPACITY,
    RENDER_RALLY_POINT_CAPACITY, RENDER_TACTICAL_PING_CAPACITY, RENDER_VFX_EVENT_CAPACITY,
    RENDER_WAYPOINT_SEGMENT_CAPACITY, RadarBlipRelation, RadarBlipType, RenderEntityFlags,
    RenderEntityPacked, RenderFrameArena, RenderFrameBuffer, RenderProjectileFlags,
    RenderProjectilePacked, RenderRallyPoint, RenderWaypointSegment, ScenarioHudState,
    ScenarioObjectiveView, SelectedEntityTelemetry, SimAudioEvent, SimVfxEvent,
    SuperweaponTimerView, TacticalPingEvent, UnpackedRadarBlip, pack_radar_blip_u32,
    pack_render_custom_state, unpack_radar_blip_u32,
};
pub use serialization::split_sub_hasher::{SplitSubHasher, SplitSubHashes};
pub use serialization::visibility_command_gate::{
    VisibilityGateVerdict, apply_gated_attack_order_to_selection, gate_player_command,
    step_visibility_target_locks,
};
pub use traits::trait_registry::{
    ActiveSuperweaponStrike, BURROW_TELEGRAPH_TICKS, BurrowOperationRecord, HazmatZoneRecord,
    PrototypeTraitSpec, ReconSweepRecord, STAGGERED_SALVO_REINFORCED_BURN_CAP_HP,
    SalvageCrateRecord, SuperweaponPatternKind, TraitBits, TraitRegistry, TraitValidationError,
    parse_trait_tag,
};
pub use wire_protocol::{
    CommandHeader, CommandOpcode, DecodedPlayerTurnBatch, LockstepCommandView,
    MAX_PLAYER_TURN_BYTES, MAX_PLAYER_TURN_COMMANDS, MAX_SELECTION_UNIT_IDS, WireProtocolError,
    decode_command_le, decode_player_turn_le, encode_command_le, encode_player_turn_le,
};
pub use world::economy_production::{
    EconomyCommandError, EconomyProductionSystem, MatchEndReason, MatchOutcome, PlayerEconomyState,
    PowerGridTier, STALEMATE_QUIET_THRESHOLD_TICKS, STALEMATE_WARNING_COUNTDOWN_TICKS,
    StalemateDetector, StructureRuntimeSpec, SubCommanderRuntimeProfile, UnitRuntimeSpec,
};
pub use world::entity::{
    BuildingUpgradeFlags, CloakMode, EntityKind, EntityState, EntityStatusFlags,
    FireportProxyState, NativeWeaponSlot, UnitStance, VeterancyRank, WeaponSlotFlags,
};
pub use world::sim_world::{
    MAX_WORLD_ENTITY_CAPACITY, PLAYER_ENTITY_CAP_DEFAULT, SimWorld, SimulationWorld,
};
pub use world::sparse_set::{INVALID_ENTITY_ID, SnapshotSerialize, SparseSet, SparseSetError};
