pub mod official_map_builder;

pub use official_map_builder::{
    BfsMapFairnessValidator, MAX_ALLOWED_PATH_DELTA_TILES, MAX_ALLOWED_RESOURCE_DELTA_BPS,
    MapBridgeSpec, MapDamSpec, MapFairnessReport, MapFloodBasinRect, MapResourceNode,
    MapResourceNodeKind, MapSpawnPreset, MapSpawnSlot, OFFICIAL_MAP_SCHEMA_VERSION,
    OfficialMapBuilder, OfficialMapData, OfficialMapError, OfficialMapId, PresetFairnessReport,
    SpawnFairnessMetrics, apply_official_map_environment_to_world, apply_official_map_to_terrain,
    apply_official_map_to_world, build_terrain_grid_for_official_map, build_world_for_official_map,
};
