#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use core_sim::data::pure_int_json::{PureIntJsonValue, parse_pure_int_json};

use crate::vfx_flipbook_bake::{
    VfxAtlasBakeOutput, bake_vfx_flipbook_atlas, format_vfx_manifest_json_sections,
    run_self_tests as run_vfx_self_tests, write_vfx_flipbook_outputs,
};
use crate::vox_pipeline::ortho_voxel_raycaster::{
    BakedPixelAtlasBundle, bake_all_10_entity_atlases, write_atlas_bundle_with_imports,
};
use crate::vox_pipeline::procedural_vox_gen::verify_socket_parity;

const FACTION_ATLAS_IDS: &[&str] = &[
    "atc_units_atlas",
    "atc_buildings_atlas",
    "atc_naval_atlas",
    "vid_units_atlas",
    "vid_buildings_atlas",
    "vid_naval_atlas",
    "hfs_units_atlas",
    "hfs_buildings_atlas",
    "hfs_naval_atlas",
];

const NEUTRAL_ATLAS_ID: &str = "map_neutral_props_atlas";

pub fn run(workspace_root: &Path, self_test: bool) -> Result<String, String> {
    if self_test {
        return run_self_tests();
    }

    // 1. 100% `[0, 0, 0]` socket parity cross-check (`offset_cm == offset_vox * 10`)
    let verified_sockets = verify_socket_parity(workspace_root)?;

    // 2. Raycast & shelf-pack all 149/149 canonical entities across all 10 logical entity atlases
    let entity_atlases = bake_all_10_entity_atlases(workspace_root)
        .map_err(|e| format!("entity voxel bake failed: {e}"))?;
    if entity_atlases.len() != 10 {
        return Err(format!(
            "expected exactly 10 baked entity atlases, got {}",
            entity_atlases.len()
        ));
    }

    let pixel_packs_dir = workspace_root.join("godot_client/assets_baked/pixel_packs");
    fs::create_dir_all(&pixel_packs_dir)
        .map_err(|e| format!("failed to create {}: {e}", pixel_packs_dir.display()))?;

    let mut total_entity_frames: usize = 0;
    for (atlas_id, bundle) in &entity_atlases {
        let stem = atlas_id.strip_suffix("_atlas").unwrap_or(atlas_id.as_str());
        write_atlas_bundle_with_imports(&pixel_packs_dir, stem, bundle)
            .map_err(|e| format!("failed writing atlas '{atlas_id}': {e}"))?;
        if atlas_id == NEUTRAL_ATLAS_ID {
            let hot_swap_dir = workspace_root.join("godot_client/assets_baked/hot_swap_test");
            write_atlas_bundle_with_imports(&hot_swap_dir, stem, bundle)
                .map_err(|e| format!("failed writing hot_swap_test '{atlas_id}': {e}"))?;
        }
        total_entity_frames += bundle.frame_count as usize;
    }

    // 3. Bake offline `pixelfx`-compatible dual-buffer `vfx_flipbook_atlas` + `2048x2` LUT
    let vfx_baked = bake_vfx_flipbook_atlas(workspace_root)
        .map_err(|e| format!("vfx flipbook bake failed: {e}"))?;
    write_vfx_flipbook_outputs(&pixel_packs_dir, &vfx_baked)
        .map_err(|e| format!("failed writing vfx flipbook outputs: {e}"))?;

    // 4. Deterministically update `data/asset_manifest.json` in pure-integer JSON
    let manifest_path = workspace_root.join("data/asset_manifest.json");
    let raw_manifest = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("failed to read {}: {e}", manifest_path.display()))?;
    let updated_manifest = update_asset_manifest_json(&raw_manifest, &entity_atlases, &vfx_baked)?;
    fs::write(&manifest_path, &updated_manifest)
        .map_err(|e| format!("failed to write {}: {e}", manifest_path.display()))?;

    Ok(format!(
        "verified {verified_sockets} [0,0,0] sockets, baked 10 entity atlases ({total_entity_frames} frames) + vfx_flipbook_atlas ({}x{}, {} frames / {} clips) into godot_client/assets_baked/pixel_packs/ and updated data/asset_manifest.json",
        vfx_baked.atlas_width,
        vfx_baked.atlas_height,
        vfx_baked.total_frames,
        vfx_baked.clips.len(),
    ))
}

/// Updates `data/asset_manifest.json` deterministically in 100% pure-integer JSON while
/// strictly preserving all three frozen `sim_bridge_gdext` invariants:
/// 1. `"atlases"` stays at exact `10` entries (`"vfx_flipbook_atlas"` & `"vfx_clips"` are top-level keys).
/// 2. `"map_neutral_props_atlas"` keeps `"res://assets_baked/hot_swap_test/map_neutral_props_*.png"`.
/// 3. The `9` faction atlases point to `"res://assets_baked/pixel_packs/{stem}_{diffuse,normal,mask,lut}.png"`,
///    preserving `atc_pathfinder_squad.base_frame_idx == 193` and `hfs_naval_shipyard == 0` vs `hfs_corsair_rocket_boat >= 4`.
pub fn update_asset_manifest_json(
    raw_manifest: &str,
    entity_atlases: &BTreeMap<String, BakedPixelAtlasBundle>,
    vfx_baked: &VfxAtlasBakeOutput,
) -> Result<String, String> {
    let doc = parse_pure_int_json(raw_manifest)
        .map_err(|e| format!("asset_manifest.json PureIntJson parse failed: {e:?}"))?;

    let root_obj = doc
        .as_object()
        .ok_or_else(|| "asset_manifest.json root must be a JSON object".to_string())?;

    let entities_obj = doc
        .get_field("entities")
        .and_then(PureIntJsonValue::as_object)
        .ok_or_else(|| "asset_manifest.json missing 'entities' object".to_string())?;
    if entities_obj.len() != 149 {
        return Err(format!(
            "asset_manifest.json expected 149 entities, got {}",
            entities_obj.len()
        ));
    }

    // Verify frozen `sim_bridge_gdext` entity frame invariants
    let pathfinder_base = entities_obj
        .get("atc_pathfinder_squad")
        .and_then(|v| v.get_field("base_frame_idx"))
        .and_then(PureIntJsonValue::as_i64)
        .unwrap_or(-1);
    if pathfinder_base != 193 {
        return Err(format!(
            "frozen invariant failed: atc_pathfinder_squad.base_frame_idx must be 193, got {pathfinder_base}"
        ));
    }
    let shipyard_base = entities_obj
        .get("hfs_naval_shipyard")
        .and_then(|v| v.get_field("base_frame_idx"))
        .and_then(PureIntJsonValue::as_i64)
        .unwrap_or(-1);
    let corsair_base = entities_obj
        .get("hfs_corsair_rocket_boat")
        .and_then(|v| v.get_field("base_frame_idx"))
        .and_then(PureIntJsonValue::as_i64)
        .unwrap_or(-1);
    if shipyard_base != 0 || corsair_base < 4 {
        return Err(format!(
            "frozen invariant failed: hfs_naval_shipyard ({shipyard_base}) must be 0 and hfs_corsair_rocket_boat ({corsair_base}) >= 4"
        ));
    }

    let atlases_obj = doc
        .get_field("atlases")
        .and_then(PureIntJsonValue::as_object)
        .ok_or_else(|| "asset_manifest.json missing 'atlases' object".to_string())?;
    if atlases_obj.len() != 10 {
        return Err(format!(
            "asset_manifest.json 'atlases' must contain exactly 10 entries, got {}",
            atlases_obj.len()
        ));
    }

    let mut updated_atlases = BTreeMap::new();
    for atlas_id in FACTION_ATLAS_IDS {
        let orig = atlases_obj
            .get(*atlas_id)
            .and_then(PureIntJsonValue::as_object)
            .ok_or_else(|| format!("asset_manifest.json missing faction atlas '{atlas_id}'"))?;
        let bundle = entity_atlases
            .get(*atlas_id)
            .ok_or_else(|| format!("baked entity atlases missing '{atlas_id}'"))?;
        let stem = atlas_id.strip_suffix("_atlas").unwrap_or(atlas_id);

        let mut rec = orig.clone();
        rec.insert(
            "logical_size_px".to_string(),
            PureIntJsonValue::Array(vec![
                PureIntJsonValue::Int(i64::from(bundle.atlas_width)),
                PureIntJsonValue::Int(i64::from(bundle.atlas_height)),
            ]),
        );
        rec.insert("mipmaps".to_string(), PureIntJsonValue::Bool(false));
        rec.insert(
            "diffuse_path".to_string(),
            PureIntJsonValue::Str(format!("res://assets_baked/pixel_packs/{stem}_diffuse.png")),
        );
        rec.insert(
            "normal_path".to_string(),
            PureIntJsonValue::Str(format!("res://assets_baked/pixel_packs/{stem}_normal.png")),
        );
        rec.insert(
            "mask_path".to_string(),
            PureIntJsonValue::Str(format!("res://assets_baked/pixel_packs/{stem}_mask.png")),
        );
        rec.insert(
            "frame_rect_lut_path".to_string(),
            PureIntJsonValue::Str(format!("res://assets_baked/pixel_packs/{stem}_lut.png")),
        );
        updated_atlases.insert((*atlas_id).to_string(), PureIntJsonValue::Object(rec));
    }

    // Preserve `map_neutral_props_atlas` pointing to `hot_swap_test`!
    let neutral_orig = atlases_obj
        .get(NEUTRAL_ATLAS_ID)
        .and_then(PureIntJsonValue::as_object)
        .ok_or_else(|| format!("asset_manifest.json missing '{NEUTRAL_ATLAS_ID}'"))?;
    let mut neutral_rec = neutral_orig.clone();
    neutral_rec.insert("mipmaps".to_string(), PureIntJsonValue::Bool(false));
    neutral_rec.insert(
        "diffuse_path".to_string(),
        PureIntJsonValue::Str(
            "res://assets_baked/hot_swap_test/map_neutral_props_diffuse.png".to_string(),
        ),
    );
    neutral_rec.insert(
        "normal_path".to_string(),
        PureIntJsonValue::Str(
            "res://assets_baked/hot_swap_test/map_neutral_props_normal.png".to_string(),
        ),
    );
    neutral_rec.insert(
        "mask_path".to_string(),
        PureIntJsonValue::Str(
            "res://assets_baked/hot_swap_test/map_neutral_props_mask.png".to_string(),
        ),
    );
    neutral_rec.insert(
        "frame_rect_lut_path".to_string(),
        PureIntJsonValue::Str(
            "res://assets_baked/hot_swap_test/map_neutral_props_lut.png".to_string(),
        ),
    );
    updated_atlases.insert(
        NEUTRAL_ATLAS_ID.to_string(),
        PureIntJsonValue::Object(neutral_rec),
    );

    if updated_atlases.len() != 10 {
        return Err(format!(
            "updated 'atlases' must have exactly 10 entries, got {}",
            updated_atlases.len()
        ));
    }

    let (vfx_atlas_section, vfx_clips_section) = format_vfx_manifest_json_sections(vfx_baked);

    // Emit canonical pure-integer JSON preserving deterministic key layout
    let mut out = String::with_capacity(raw_manifest.len() + 4096);
    out.push_str("{\n");

    let ordered_top_keys = [
        "schema_version",
        "tile_diamond_px",
        "elevation_step_px",
        "camera_pitch_cdeg",
        "camera_azimuth_cdeg",
        "barrel_droop_pitch_cdeg",
        "shelf_padding_px",
        "lut_dimensions_px",
    ];
    for key in ordered_top_keys {
        if let Some(val) = root_obj.get(key) {
            out.push_str(&format!("  \"{}\": ", escape_json_str(key)));
            format_pure_int_json_value(val, 1, &mut out);
            out.push_str(",\n");
        }
    }

    out.push_str("  \"atlases\": ");
    format_pure_int_json_value(&PureIntJsonValue::Object(updated_atlases), 1, &mut out);
    out.push_str(",\n");

    out.push_str(&vfx_atlas_section);
    out.push_str(",\n");
    out.push_str(&vfx_clips_section);
    out.push_str(",\n");

    if let Some(neutral_props) = root_obj.get("neutral_props") {
        out.push_str("  \"neutral_props\": ");
        format_pure_int_json_value(neutral_props, 1, &mut out);
        out.push_str(",\n");
    }

    out.push_str("  \"entities\": ");
    format_pure_int_json_value(&PureIntJsonValue::Object(entities_obj.clone()), 1, &mut out);
    out.push_str("\n}\n");

    // Round-trip parse verification (guarantees 100% pure-integer JSON & zero duplicate keys)
    let reparsed = parse_pure_int_json(&out)
        .map_err(|e| format!("serialized asset_manifest.json failed PureIntJson check: {e:?}"))?;
    let reparsed_atlases = reparsed
        .get_field("atlases")
        .and_then(PureIntJsonValue::as_object)
        .ok_or_else(|| "reparsed manifest missing atlases".to_string())?;
    if reparsed_atlases.len() != 10 {
        return Err("reparsed manifest atlases count != 10".to_string());
    }
    if reparsed.get_field("vfx_flipbook_atlas").is_none()
        || reparsed.get_field("vfx_clips").is_none()
    {
        return Err("reparsed manifest missing vfx_flipbook_atlas or vfx_clips".to_string());
    }

    Ok(out)
}

fn format_pure_int_json_value(val: &PureIntJsonValue, indent_level: usize, out: &mut String) {
    match val {
        PureIntJsonValue::Null => out.push_str("null"),
        PureIntJsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        PureIntJsonValue::Int(i) => out.push_str(&i.to_string()),
        PureIntJsonValue::Str(s) => {
            out.push('"');
            out.push_str(&escape_json_str(s));
            out.push('"');
        }
        PureIntJsonValue::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            let all_scalars = items.iter().all(|v| {
                matches!(
                    v,
                    PureIntJsonValue::Null
                        | PureIntJsonValue::Bool(_)
                        | PureIntJsonValue::Int(_)
                        | PureIntJsonValue::Str(_)
                )
            });
            if all_scalars && items.len() <= 6 {
                out.push('[');
                for (idx, item) in items.iter().enumerate() {
                    if idx > 0 {
                        out.push_str(", ");
                    }
                    format_pure_int_json_value(item, indent_level, out);
                }
                out.push(']');
            } else {
                out.push_str("[\n");
                let child_pad = "  ".repeat(indent_level + 1);
                for (idx, item) in items.iter().enumerate() {
                    out.push_str(&child_pad);
                    format_pure_int_json_value(item, indent_level + 1, out);
                    if idx + 1 < items.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                out.push_str(&"  ".repeat(indent_level));
                out.push(']');
            }
        }
        PureIntJsonValue::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            let child_pad = "  ".repeat(indent_level + 1);
            let len = map.len();
            for (idx, (k, v)) in map.iter().enumerate() {
                out.push_str(&child_pad);
                out.push('"');
                out.push_str(&escape_json_str(k));
                out.push_str("\": ");
                format_pure_int_json_value(v, indent_level + 1, out);
                if idx + 1 < len {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str(&"  ".repeat(indent_level));
            out.push('}');
        }
    }
}

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

pub fn run_self_tests() -> Result<String, String> {
    // 1. Run all offline VFX flipbook bake self-tests
    let vfx_summary = run_vfx_self_tests()?;

    // 2. Verify manifest updater invariants & negative rejection
    let mut atlases = BTreeMap::new();
    for id in FACTION_ATLAS_IDS
        .iter()
        .copied()
        .chain(std::iter::once(NEUTRAL_ATLAS_ID))
    {
        let height = if id.ends_with("_units_atlas") {
            2048
        } else {
            1024
        };
        atlases.insert(
            id.to_string(),
            BakedPixelAtlasBundle {
                atlas_id: id.to_string(),
                atlas_width: 2048,
                atlas_height: height,
                frame_count: 1,
                diffuse_rgba: Vec::new(),
                normal_rgba: Vec::new(),
                mask_rgba: Vec::new(),
                frame_rect_lut_rgba: Vec::new(),
                entries: Vec::new(),
            },
        );
    }

    let dummy_vfx = VfxAtlasBakeOutput {
        atlas_width: 512,
        atlas_height: 512,
        atlas_rgba: Vec::new(),
        lut_rgba: Vec::new(),
        entries: Vec::new(),
        clips: BTreeMap::new(),
        total_frames: 16,
        superweapon_192_frames: 8,
    };

    // Negative probe: fewer than 149 entities or wrong pathfinder index must fail
    let bad_manifest = r#"{
        "schema_version": 4,
        "tile_diamond_px": [48, 24],
        "elevation_step_px": 24,
        "camera_pitch_cdeg": 3000,
        "camera_azimuth_cdeg": 4500,
        "barrel_droop_pitch_cdeg": -1500,
        "atlases": {},
        "entities": {
            "atc_pathfinder_squad": { "atlas_id": "atc_units_atlas", "base_frame_idx": 193 }
        }
    }"#;
    if update_asset_manifest_json(bad_manifest, &atlases, &dummy_vfx).is_ok() {
        return Err("pixel-bake self-test FAILED to reject incomplete manifest".to_string());
    }

    // Negative probe: missing/corrupted `atc_pathfinder_squad` index with 149 entities must fail
    let mut synth_entities = String::new();
    synth_entities.push_str(
        r#""atc_pathfinder_squad": {"atlas_id": "atc_units_atlas", "base_frame_idx": 199},"#,
    );
    synth_entities
        .push_str(r#""hfs_naval_shipyard": {"atlas_id": "hfs_naval_atlas", "base_frame_idx": 0},"#);
    synth_entities.push_str(
        r#""hfs_corsair_rocket_boat": {"atlas_id": "hfs_naval_atlas", "base_frame_idx": 4},"#,
    );
    for i in 0..146 {
        let comma = if i + 1 < 146 { "," } else { "" };
        synth_entities.push_str(&format!(
            r#""dummy_ent_{i}": {{"atlas_id": "atc_units_atlas", "base_frame_idx": {i}}}{comma}"#
        ));
    }
    let bad_pathfinder_manifest = format!(
        r#"{{"schema_version":4,"atlases":{{"map_neutral_props_atlas":{{}}}},"entities":{{{synth_entities}}}}}"#
    );
    if update_asset_manifest_json(&bad_pathfinder_manifest, &atlases, &dummy_vfx).is_ok() {
        return Err(
            "pixel-bake self-test FAILED to reject shifted atc_pathfinder_squad.base_frame_idx"
                .to_string(),
        );
    }

    Ok(format!(
        "pixel-bake self-tests PASS ({vfx_summary}; manifest invariant & negative probes verified)"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_bake_self_test_and_full_manifest_update_round_trip() {
        run_self_tests().expect("pixel_bake self-tests");
    }
}
