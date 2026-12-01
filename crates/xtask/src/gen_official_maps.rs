use std::fs;
use std::path::Path;

use core_sim::data::pure_int_json::parse_pure_int_json;
use core_sim::maps::{
    BfsMapFairnessValidator, MapResourceNodeKind, OfficialMapBuilder, OfficialMapData,
    OfficialMapId,
};

pub fn run(workspace_root: &Path, self_test: bool) -> Result<String, String> {
    if self_test {
        return run_self_tests();
    }

    let maps_dir = workspace_root.join("data").join("maps");
    fs::create_dir_all(&maps_dir)
        .map_err(|e| format!("failed to create '{}': {e}", maps_dir.display()))?;

    let mut summaries = Vec::new();
    for map_id in OfficialMapId::all() {
        let map = OfficialMapBuilder::build(map_id);
        let report = BfsMapFairnessValidator::validate(&map)
            .map_err(|e| format!("map '{}' failed BFS fairness validation: {e:?}", map.map_id))?;

        let json_str = map
            .to_pure_int_json_string()
            .map_err(|e| format!("failed to serialize '{}': {e:?}", map.map_id))?;

        // Validate pure-integer JSON & full roundtrip + hash verification before writing
        let _ = parse_pure_int_json(&json_str).map_err(|e| {
            format!(
                "generated JSON for '{}' failed PureIntJson check: {e:?}",
                map.map_id
            )
        })?;
        let roundtrip = OfficialMapData::from_json_str(&json_str)
            .map_err(|e| format!("roundtrip load of '{}' failed: {e:?}", map.map_id))?;
        if roundtrip.canonical_hash_sha256 != map.canonical_hash_sha256
            || roundtrip.tiles != map.tiles
        {
            return Err(format!("roundtrip parity mismatch for '{}'", map.map_id));
        }

        let out_path = maps_dir.join(format!("{}.json", map_id.slug()));
        fs::write(&out_path, json_str.as_bytes())
            .map_err(|e| format!("failed to write '{}': {e}", out_path.display()))?;

        let preset_summary: Vec<String> = report
            .preset_reports
            .iter()
            .map(|pr| {
                format!(
                    "{}(path_delta={},res_delta_bps={})",
                    pr.preset_id, pr.max_path_delta_tiles, pr.resource_value_delta_bps
                )
            })
            .collect();

        summaries.push(format!(
            "{}.json[{}x{},presets=[{}],sha256={}]",
            map_id.slug(),
            map.width,
            map.height,
            preset_summary.join(","),
            map.canonical_hash_sha256
        ));
    }

    Ok(format!(
        "generated and BFS-verified 4 official maps in data/maps/: {}",
        summaries.join("; ")
    ))
}

fn run_self_tests() -> Result<String, String> {
    for map_id in OfficialMapId::all() {
        let map = OfficialMapBuilder::build(map_id);
        let _ = BfsMapFairnessValidator::validate(&map).map_err(|e| {
            format!(
                "clean official map '{}' failed validation: {e:?}",
                map.map_id
            )
        })?;
    }

    // Falsification probe: move one HomeSupply node far across the map to break BFS path & Voronoi fairness
    let mut rigged = OfficialMapBuilder::build(OfficialMapId::ScorchedWadi);
    for node in &mut rigged.resource_nodes {
        if node.kind == MapResourceNodeKind::HomeSupply && node.tile_x < 64 {
            node.tile_x = 115;
            node.tile_y = 100;
            break;
        }
    }
    if BfsMapFairnessValidator::validate(&rigged).is_ok() {
        return Err(
            "gen-official-maps self-test FAILED to reject asymmetric rigged map".to_string(),
        );
    }

    Ok("all 4 official maps pass BFS fairness and rigged asymmetric probe rejected".to_string())
}
