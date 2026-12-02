use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use core_sim::data::balance_matrix::{ArmorClass, BalanceMatrix, WeaponDamageType};
use core_sim::data::faction_registry::FactionRegistry;
use core_sim::data::pure_int_json::{PureIntJsonValue, parse_pure_int_json};
use core_sim::data::socket_tables::SocketTables;
use core_sim::maps::{OfficialMapData, OfficialMapId};
use core_sim::pathfinding::tile_packed::PassabilityBits;
use core_sim::scenario::{
    ScenarioActionKind, ScenarioConditionKind, ScenarioDefinition, ScenarioTargetDomainKind,
    is_allowed_hud_control_id,
};

const CANONICAL_SCENARIO_IDS: &[&str] = &[
    "tutorial_00",
    "camp_atc_01",
    "camp_vid_01",
    "camp_hfs_01",
    "chal_air_bastion",
    "chal_iron_juggernaut",
    "chal_swarm_frontier",
];

const PURE_INT_UNIT_SUFFIXES: &[&str] = &["_bps", "_cm", "_cm_per_sec", "_ticks", "_px", "_cdeg"];

const ALLOWED_VFX_CATEGORIES: &[&str] = &[
    "explosions",
    "impacts",
    "projectiles",
    "lightning",
    "scifi",
    "fire",
    "water",
];

const ALLOWED_VFX_FRAME_SIZES_PX: &[i64] = &[32, 64, 96, 128, 192];

const REQUIRED_I18N_SECTIONS: &[&str] = &[
    "ui",
    "factions",
    "entities",
    "sub_commanders",
    "doctrines",
    "upgrades",
    "general_powers",
    "superweapons",
    "maps",
    "armor_classes",
    "damage_types",
    "scenarios",
];

const REQUIRED_I18N_UI_KEYS: &[&str] = &[
    // HUD keys (hud_controller.gd)
    "cash",
    "power",
    "cap",
    "xp",
    "missions",
    "codex",
    "map",
    "clarity",
    "drawer_open",
    "drawer_close",
    "lasso",
    "form",
    "deselect",
    "train_inf",
    "train_tank",
    "build_pwr",
    "build_ref",
    "build_bks",
    "build_fac",
    "build_tur",
    "pause_q",
    "rally",
    "ping",
    "mcr",
    "atk_move",
    "queue",
    "paused",
    "pings",
    "blips",
    "tick",
    "vis",
    "low_power",
    "blackout",
    "stalemate",
    "victory",
    "defeat",
    "draw",
    // Scenario UI keys (scenario_hud_overlay.gd)
    "missions_title",
    "cat_tutorial",
    "cat_campaign",
    "cat_challenge",
    "launch",
    "close",
    "objectives",
    "bonus",
    "active",
    "completed",
    "failed",
    "taccom",
    "victory_title",
    "defeat_title",
    "draw_title",
    "restart",
    "mission_select",
    "dismiss",
    "radial_hint",
    "map_label",
    "faction_label",
    "obj_count_label",
    // Codex UI keys (codex_controller.gd)
    "codex_btn",
    "codex_title",
    "tab_units",
    "tab_structures",
    "tab_matrix",
    "filter_all",
    "search_placeholder",
    "stats_header",
    "stats_hp",
    "stats_cost",
    "stats_build_time",
    "stats_power",
    "stats_speed",
    "stats_sight",
    "stats_armor",
    "stats_domain",
    "stats_tier",
    "stats_weapons",
    "stats_traits",
    "tech_header",
    "tech_produced_by",
    "tech_prereqs",
    "tech_extends",
    "tech_unlocks",
    "counter_header",
    "counter_strong_vs",
    "counter_weak_vs",
    "counter_tip_label",
    "matrix_title",
    "matrix_subtitle",
    "close_codex",
    "domain_ground",
    "domain_amphibious",
    "domain_naval",
    "domain_air",
    "HQ_badge",
];

pub fn run(
    workspace_root: &Path,
    self_test: bool,
    target_dir_override: Option<&str>,
) -> Result<String, String> {
    if self_test {
        return run_self_tests();
    }

    let data_dir: PathBuf = if let Some(custom) = target_dir_override {
        let p = Path::new(custom);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            workspace_root.join(p)
        }
    } else {
        workspace_root.join("data")
    };

    if !data_dir.is_dir() {
        return Err(format!(
            "ruleset directory '{}' does not exist",
            data_dir.display()
        ));
    }

    let mut json_files = Vec::new();
    collect_json_files(workspace_root, &data_dir, &mut json_files)?;
    if json_files.is_empty() {
        return Err(format!(
            "no JSON files found under '{}'",
            data_dir.display()
        ));
    }

    let mut errors = Vec::new();
    let mut full_faction_registry = FactionRegistry::new();
    let mut seen_canonical_factions = BTreeSet::new();
    let mut seen_neutral_sub = false;
    let mut seen_general_powers = false;
    let mut seen_balance_matrix = false;
    let mut asset_manifest_doc: Option<PureIntJsonValue> = None;
    let mut i18n_en_doc: Option<PureIntJsonValue> = None;
    let mut i18n_ar_doc: Option<PureIntJsonValue> = None;
    let mut maps_by_id: BTreeMap<String, OfficialMapData> = BTreeMap::new();
    let mut parsed_scenarios: Vec<(String, ScenarioDefinition)> = Vec::new();

    for (rel_path, full_path) in &json_files {
        let raw = fs::read_to_string(full_path)
            .map_err(|e| format!("failed to read {}: {e}", full_path.display()))?;
        let doc = match validate_ruleset_json_document(rel_path, &raw) {
            Ok(doc) => doc,
            Err(err) => {
                errors.push(err);
                continue;
            }
        };
        if matches!(
            rel_path.as_str(),
            "data/factions/atc.json" | "data/factions/vid.json" | "data/factions/hfs.json"
        ) {
            seen_canonical_factions.insert(rel_path.clone());
            if let Err(e) = full_faction_registry.load_json_value(&doc, true) {
                errors.push(format!(
                    "'{rel_path}' failed full-faction registry load: {e:?}"
                ));
            }
        } else if rel_path == "data/neutral_and_sub_entities.json" {
            seen_neutral_sub = true;
            if let Err(e) = full_faction_registry.load_neutral_and_sub_entities_value(&doc) {
                errors.push(format!(
                    "'{rel_path}' failed neutral/sub-entity registry load: {e:?}"
                ));
            }
        } else if rel_path == "data/general_powers.json" {
            seen_general_powers = true;
            if let Err(e) = full_faction_registry.load_general_powers_value(&doc) {
                errors.push(format!(
                    "'{rel_path}' failed general_powers registry load: {e:?}"
                ));
            }
        } else if rel_path == "data/balance_matrix.json" {
            seen_balance_matrix = true;
        } else if rel_path == "data/asset_manifest.json" {
            asset_manifest_doc = Some(doc);
        } else if rel_path == "data/i18n/en.json" {
            i18n_en_doc = Some(doc);
        } else if rel_path == "data/i18n/ar.json" {
            i18n_ar_doc = Some(doc);
        } else if rel_path.starts_with("data/maps/") {
            match OfficialMapData::from_json_value(&doc) {
                Ok(map) => {
                    maps_by_id.insert(map.map_id.clone(), map);
                }
                Err(e) => {
                    errors.push(format!("'{rel_path}' failed OfficialMapData parse: {e:?}"));
                }
            }
        } else if rel_path.starts_with("data/scenarios/")
            && let Ok(scen) = ScenarioDefinition::from_json_value(&doc)
        {
            parsed_scenarios.push((rel_path.clone(), scen));
        }
    }

    if seen_canonical_factions.len() == 3 {
        if seen_neutral_sub && seen_general_powers {
            if let Err(e) = full_faction_registry.validate_full_149_roster() {
                errors.push(format!(
                    "canonical 149-entity roster failed full validation: {e:?}"
                ));
            }
            if let Some(ref mdoc) = asset_manifest_doc
                && let Some(entries) = mdoc
                    .get_field("entities")
                    .and_then(PureIntJsonValue::as_object)
            {
                let mut expected_ids = BTreeSet::new();
                for fb in full_faction_registry.factions.values() {
                    for sid in fb.structures.keys() {
                        expected_ids.insert(sid.clone());
                    }
                    for uid in fb.units.keys() {
                        expected_ids.insert(uid.clone());
                    }
                }
                for nid in full_faction_registry.neutral_entities.keys() {
                    expected_ids.insert(nid.clone());
                }
                for eid in &expected_ids {
                    if !entries.contains_key(eid) {
                        errors.push(format!(
                            "data/asset_manifest.json missing canonical entity '{eid}'"
                        ));
                    }
                }
                for eid in entries.keys() {
                    if !expected_ids.contains(eid) {
                        errors.push(format!(
                            "data/asset_manifest.json contains non-canonical entity '{eid}'"
                        ));
                    }
                }
            }
        } else if let Err(e) = full_faction_registry.validate_full_roster_counts() {
            errors.push(format!(
                "canonical 3-faction roster failed 48-structure / 87-unit count check: {e:?}"
            ));
        }

        if seen_general_powers && !parsed_scenarios.is_empty() {
            let mut seen_scen_ids = BTreeSet::new();
            for (rel_path, scen) in &parsed_scenarios {
                if !seen_scen_ids.insert(scen.scenario_id.clone()) {
                    errors.push(format!(
                        "duplicate scenario_id '{}' in '{rel_path}'",
                        scen.scenario_id
                    ));
                }
                validate_scenario_cross_references(
                    rel_path,
                    scen,
                    &full_faction_registry,
                    &maps_by_id,
                    &mut errors,
                );
            }
            for req_id in CANONICAL_SCENARIO_IDS {
                if !seen_scen_ids.contains(*req_id) {
                    errors.push(format!(
                        "data/scenarios/ missing canonical M08 scenario '{req_id}'"
                    ));
                }
            }
        }

        match (&i18n_en_doc, &i18n_ar_doc) {
            (Some(en_doc), Some(ar_doc)) => {
                let map_ids: BTreeSet<String> = maps_by_id.keys().cloned().collect();
                let scen_refs: Vec<&ScenarioDefinition> =
                    parsed_scenarios.iter().map(|(_, s)| s).collect();
                validate_i18n_cross_references(
                    en_doc,
                    ar_doc,
                    &full_faction_registry,
                    seen_balance_matrix,
                    &map_ids,
                    &scen_refs,
                    &mut errors,
                );
            }
            (Some(_), None) => errors.push(String::from(
                "data/i18n/en.json is present but data/i18n/ar.json is missing",
            )),
            (None, Some(_)) => errors.push(String::from(
                "data/i18n/ar.json is present but data/i18n/en.json is missing",
            )),
            (None, None) if seen_neutral_sub && seen_general_powers => errors.push(String::from(
                "full ruleset data/ is missing required data/i18n/en.json and data/i18n/ar.json",
            )),
            (None, None) => {}
        }
    } else if i18n_en_doc.is_some() != i18n_ar_doc.is_some() {
        errors.push(String::from(
            "data/i18n/ must contain both en.json and ar.json with matching keys",
        ));
    } else if let (Some(en_doc), Some(ar_doc)) = (&i18n_en_doc, &i18n_ar_doc) {
        validate_i18n_key_parity(
            "data/i18n/en.json",
            en_doc,
            "data/i18n/ar.json",
            ar_doc,
            &mut errors,
        );
    }

    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }

    Ok(format!(
        "validated {} pure-integer ruleset JSON files under {}",
        json_files.len(),
        data_dir
            .strip_prefix(workspace_root)
            .unwrap_or(&data_dir)
            .display()
    ))
}

fn map_tiles_share_ground_landmass_without_bridges(
    map: &OfficialMapData,
    sx: u16,
    sy: u16,
    dx: u16,
    dy: u16,
) -> bool {
    let w = map.width as usize;
    let h = map.height as usize;
    let is_ground = |x: usize, y: usize| -> bool {
        let t = map.tiles[y * w + x];
        !t.is_deep_naval_only() && (t.passability_mask() & PassabilityBits::GROUND) != 0
    };
    if !is_ground(sx as usize, sy as usize) || !is_ground(dx as usize, dy as usize) {
        return false;
    }
    if sx == dx && sy == dy {
        return true;
    }
    let mut visited = vec![false; w * h];
    let mut queue = VecDeque::new();
    let start_idx = (sy as usize) * w + (sx as usize);
    visited[start_idx] = true;
    queue.push_back((sx as usize, sy as usize));
    while let Some((cx, cy)) = queue.pop_front() {
        for (ox, oy) in [(-1_isize, 0_isize), (1, 0), (0, -1), (0, 1)] {
            let nx = cx as isize + ox;
            let ny = cy as isize + oy;
            if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                let (ux, uy) = (nx as usize, ny as usize);
                let idx = uy * w + ux;
                if !visited[idx] && is_ground(ux, uy) {
                    if ux == dx as usize && uy == dy as usize {
                        return true;
                    }
                    visited[idx] = true;
                    queue.push_back((ux, uy));
                }
            }
        }
    }
    false
}

fn collect_json_files(
    root: &Path,
    dir: &Path,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("failed to read {}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            collect_json_files(root, &path, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("json") {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
    Ok(())
}

const FORBIDDEN_LEGACY_TRADEMARKS: &[&str] = &[
    "tiberium",
    "red alert",
    "command & conquer",
    "generals zero hour",
    "kirov",
    "scud storm",
    "particle cannon",
    "iron curtain",
    "chronosphere",
    "mammoth tank",
    "apocalypse tank",
    "overlord tank",
    "aurora bomber",
    "jarmen kell",
    "black lotus",
    "colonel burton",
    "brotherhood of nod",
    "global defense initiative",
];

fn scan_legacy_trademarks(rel_path: &str, raw: &str) -> Result<(), String> {
    let lower = raw.to_ascii_lowercase();
    for term in FORBIDDEN_LEGACY_TRADEMARKS {
        if lower.contains(term) {
            return Err(format!(
                "'{rel_path}' contains forbidden legacy trademark string '{term}'"
            ));
        }
    }
    Ok(())
}

pub fn validate_ruleset_json_document(
    rel_path: &str,
    raw: &str,
) -> Result<PureIntJsonValue, String> {
    scan_legacy_trademarks(rel_path, raw)?;

    let doc = parse_pure_int_json(raw).map_err(|e| {
        format!(
            "'{rel_path}' failed PureIntJson parse at byte {}: {:?}",
            e.byte_offset, e.kind
        )
    })?;

    validate_unit_suffixed_keys(rel_path, "$", &doc)?;

    if rel_path == "data/balance_matrix.json" {
        BalanceMatrix::from_json_value(&doc)
            .map_err(|e| format!("'{rel_path}' failed BalanceMatrix schema validation: {e:?}"))?;
    } else if rel_path == "data/sockets_m02_tables.json" {
        SocketTables::from_json_value(&doc)
            .map_err(|e| format!("'{rel_path}' failed SocketTables schema validation: {e:?}"))?;
    } else if rel_path == "data/neutral_and_sub_entities.json" {
        let mut reg = FactionRegistry::new();
        reg.load_neutral_and_sub_entities_value(&doc)
            .map_err(|e| format!("'{rel_path}' failed neutral/sub-entity validation: {e:?}"))?;
    } else if rel_path == "data/general_powers.json" {
        let mut reg = FactionRegistry::new();
        reg.load_general_powers_value(&doc)
            .map_err(|e| format!("'{rel_path}' failed general_powers validation: {e:?}"))?;
    } else if rel_path.starts_with("data/factions/") {
        let require_pillars = matches!(
            rel_path,
            "data/factions/atc.json" | "data/factions/vid.json" | "data/factions/hfs.json"
        ) || doc
            .get_field("require_counter_pillars")
            .and_then(PureIntJsonValue::as_bool)
            .unwrap_or(false);
        let mut reg = FactionRegistry::new();
        reg.load_json_value(&doc, require_pillars)
            .map_err(|e| format!("'{rel_path}' failed FactionRegistry validation: {e:?}"))?;
    } else if rel_path == "data/asset_manifest.json" {
        validate_asset_manifest_document(rel_path, &doc)?;
    } else if rel_path.starts_with("data/i18n/") {
        validate_i18n_document(rel_path, &doc)?;
    } else if rel_path.starts_with("data/scenarios/") {
        let scen = ScenarioDefinition::from_json_value(&doc)
            .map_err(|e| format!("'{rel_path}' failed ScenarioDefinition validation: {e:?}"))?;
        if OfficialMapId::from_slug(&scen.map_id).is_none() {
            return Err(format!(
                "'{rel_path}' references unknown official map_id '{}'",
                scen.map_id
            ));
        }
    }

    Ok(doc)
}

pub fn validate_asset_manifest_document(
    rel_path: &str,
    doc: &PureIntJsonValue,
) -> Result<(), String> {
    let atlases = doc
        .get_field("atlases")
        .and_then(PureIntJsonValue::as_object)
        .ok_or_else(|| format!("'{rel_path}' missing 'atlases' object"))?;
    if atlases.len() != 10 {
        return Err(format!(
            "'{rel_path}' 'atlases' must contain exactly 10 logical entity atlases, found {}",
            atlases.len()
        ));
    }
    if atlases.contains_key("vfx_flipbook_atlas") {
        return Err(format!(
            "'{rel_path}' must declare 'vfx_flipbook_atlas' as a top-level key, not inside 'atlases'"
        ));
    }

    let vfx_atlas = doc
        .get_field("vfx_flipbook_atlas")
        .and_then(PureIntJsonValue::as_object)
        .ok_or_else(|| format!("'{rel_path}' missing top-level 'vfx_flipbook_atlas' object"))?;

    if vfx_atlas.get("mipmaps").and_then(PureIntJsonValue::as_bool) != Some(false) {
        return Err(format!(
            "'{rel_path}' vfx_flipbook_atlas.mipmaps must be false"
        ));
    }

    let size_arr = vfx_atlas
        .get("logical_size_px")
        .and_then(PureIntJsonValue::as_array)
        .ok_or_else(|| format!("'{rel_path}' vfx_flipbook_atlas missing logical_size_px"))?;
    if size_arr.len() != 2 {
        return Err(format!(
            "'{rel_path}' vfx_flipbook_atlas.logical_size_px must be [w, h]"
        ));
    }
    let vw = size_arr[0].as_i64().unwrap_or(0);
    let vh = size_arr[1].as_i64().unwrap_or(0);
    if !(1..=2048).contains(&vw) || !(1..=2048).contains(&vh) {
        return Err(format!(
            "'{rel_path}' vfx_flipbook_atlas.logical_size_px [{vw}, {vh}] exceeds 2048x2048"
        ));
    }

    let lut_arr = vfx_atlas
        .get("lut_dimensions_px")
        .and_then(PureIntJsonValue::as_array)
        .ok_or_else(|| format!("'{rel_path}' vfx_flipbook_atlas missing lut_dimensions_px"))?;
    if lut_arr.len() != 2 || lut_arr[0].as_i64() != Some(2048) || lut_arr[1].as_i64() != Some(2) {
        return Err(format!(
            "'{rel_path}' vfx_flipbook_atlas.lut_dimensions_px must be [2048, 2]"
        ));
    }

    let total_frames = vfx_atlas
        .get("total_frames")
        .and_then(PureIntJsonValue::as_i64)
        .unwrap_or(0);
    if !(1..=2048).contains(&total_frames) {
        return Err(format!(
            "'{rel_path}' vfx_flipbook_atlas.total_frames={total_frames} must be in 1..=2048"
        ));
    }

    let super_192 = vfx_atlas
        .get("superweapon_192_frames")
        .and_then(PureIntJsonValue::as_i64)
        .unwrap_or(-1);
    if !(0..=30).contains(&super_192) {
        return Err(format!(
            "'{rel_path}' vfx_flipbook_atlas.superweapon_192_frames={super_192} must be in 0..=30"
        ));
    }

    let vfx_clips = doc
        .get_field("vfx_clips")
        .and_then(PureIntJsonValue::as_object)
        .ok_or_else(|| format!("'{rel_path}' missing top-level 'vfx_clips' object"))?;
    if vfx_clips.is_empty() {
        return Err(format!("'{rel_path}' vfx_clips must not be empty"));
    }

    let mut ranges: Vec<(String, i64, i64)> = Vec::with_capacity(vfx_clips.len());
    for (clip_id, cval) in vfx_clips {
        let Some(cobj) = cval.as_object() else {
            return Err(format!(
                "'{rel_path}' vfx_clips['{clip_id}'] must be an object"
            ));
        };
        let cat = cobj
            .get("category")
            .and_then(PureIntJsonValue::as_str)
            .unwrap_or("");
        if !ALLOWED_VFX_CATEGORIES.contains(&cat) {
            return Err(format!(
                "'{rel_path}' vfx_clips['{clip_id}'] uses disallowed category '{cat}'"
            ));
        }
        let buf = cobj
            .get("buffer_kind")
            .and_then(PureIntJsonValue::as_str)
            .unwrap_or("");
        if buf != "color" && buf != "light" {
            return Err(format!(
                "'{rel_path}' vfx_clips['{clip_id}'] invalid buffer_kind '{buf}'"
            ));
        }
        let base_idx = cobj
            .get("base_frame_idx")
            .and_then(PureIntJsonValue::as_i64)
            .unwrap_or(-1);
        let frame_count = cobj
            .get("frame_count")
            .and_then(PureIntJsonValue::as_i64)
            .unwrap_or(0);
        if base_idx < 0 || frame_count < 1 || base_idx + frame_count > 2048 {
            return Err(format!(
                "'{rel_path}' vfx_clips['{clip_id}'] frame range [{base_idx}..{}) exceeds 0..=2047 FP16 cap",
                base_idx + frame_count
            ));
        }
        let fs_arr = cobj
            .get("frame_size_px")
            .and_then(PureIntJsonValue::as_array)
            .ok_or_else(|| format!("'{rel_path}' vfx_clips['{clip_id}'] missing frame_size_px"))?;
        if fs_arr.len() != 2 {
            return Err(format!(
                "'{rel_path}' vfx_clips['{clip_id}'].frame_size_px must be [w, h]"
            ));
        }
        let fw = fs_arr[0].as_i64().unwrap_or(0);
        let fh = fs_arr[1].as_i64().unwrap_or(0);
        if fw != fh || !ALLOWED_VFX_FRAME_SIZES_PX.contains(&fw) {
            return Err(format!(
                "'{rel_path}' vfx_clips['{clip_id}'].frame_size_px [{fw}, {fh}] must be square in [32, 64, 96, 128, 192]"
            ));
        }
        let tpf = cobj
            .get("ticks_per_frame")
            .and_then(PureIntJsonValue::as_i64)
            .unwrap_or(0);
        let dur = cobj
            .get("total_duration_ticks")
            .and_then(PureIntJsonValue::as_i64)
            .unwrap_or(0);
        if tpf < 1 || dur != frame_count * tpf {
            return Err(format!(
                "'{rel_path}' vfx_clips['{clip_id}'] invalid ticks_per_frame={tpf} / total_duration_ticks={dur}"
            ));
        }
        ranges.push((clip_id.clone(), base_idx, base_idx + frame_count));
    }

    ranges.sort_by_key(|r| r.1);
    for pair in ranges.windows(2) {
        if pair[0].2 > pair[1].1 {
            return Err(format!(
                "'{rel_path}' overlapping VFX clip LUT ranges: '{}' [{}, {}) and '{}' [{}, {})",
                pair[0].0, pair[0].1, pair[0].2, pair[1].0, pair[1].1, pair[1].2
            ));
        }
    }

    Ok(())
}

pub fn validate_scenario_cross_references(
    rel_path: &str,
    scen: &ScenarioDefinition,
    registry: &FactionRegistry,
    maps_by_id: &BTreeMap<String, OfficialMapData>,
    errors: &mut Vec<String>,
) {
    if OfficialMapId::from_slug(&scen.map_id).is_none() {
        errors.push(format!(
            "'{rel_path}' references unknown OfficialMapId '{}'",
            scen.map_id
        ));
    }

    let map_opt = maps_by_id.get(&scen.map_id);
    if let Some(map) = map_opt
        && map.find_preset(&scen.spawn_preset).is_none()
    {
        errors.push(format!(
            "'{rel_path}' references unknown spawn_preset '{}' for map '{}'",
            scen.spawn_preset, scen.map_id
        ));
    }

    let check_sub = |fid: &str, sc_opt: Option<&String>, who: &str, errs: &mut Vec<String>| {
        let Some(fb) = registry.factions.get(fid) else {
            errs.push(format!(
                "'{rel_path}' {who} references unknown faction_id '{fid}'"
            ));
            return;
        };
        if let Some(sc_id) = sc_opt
            && fb.find_sub_commander(sc_id).is_none()
        {
            errs.push(format!(
                "'{rel_path}' {who} references unknown sub_commander_id '{sc_id}' for faction '{fid}'"
            ));
        }
    };

    if !registry.factions.is_empty() {
        check_sub(
            &scen.faction_id,
            scen.sub_commander_id.as_ref(),
            "top-level",
            errors,
        );
    }

    let has_structure = |id: &str| {
        registry
            .factions
            .values()
            .any(|fb| fb.structures.contains_key(id))
    };
    let has_unit = |id: &str| {
        registry
            .factions
            .values()
            .any(|fb| fb.units.contains_key(id))
    };
    let has_any_entity =
        |id: &str| has_structure(id) || has_unit(id) || registry.neutral_entities.contains_key(id);
    let has_doctrine = |id: &str| {
        registry
            .factions
            .values()
            .any(|fb| fb.doctrines.iter().any(|d| d.id == id))
    };

    let map_bounds = map_opt.map(|m| (m.width, m.height));

    for (pi, p) in scen.players.iter().enumerate() {
        if !registry.factions.is_empty() {
            check_sub(
                &p.faction_id,
                p.sub_commander_id.as_ref(),
                &format!("players[{pi}]"),
                errors,
            );
            for lock_id in &p.locked_prototypes {
                if !has_structure(lock_id) && !has_unit(lock_id) {
                    errors.push(format!(
                        "'{rel_path}' players[{pi}].locked_prototypes references unknown prototype '{lock_id}'"
                    ));
                }
            }
            for ss in &p.starting_structures {
                if !has_structure(&ss.building_id) {
                    errors.push(format!(
                        "'{rel_path}' players[{pi}].starting_structures references unknown building_id '{}'",
                        ss.building_id
                    ));
                }
                if let Some((mw, mh)) = map_bounds
                    && (ss.tile_x >= mw || ss.tile_y >= mh)
                {
                    errors.push(format!(
                        "'{rel_path}' starting structure '{}' at ({},{}) is outside map bounds ({mw}x{mh})",
                        ss.building_id, ss.tile_x, ss.tile_y
                    ));
                }
            }
            for su in &p.starting_units {
                if !has_unit(&su.unit_id) {
                    errors.push(format!(
                        "'{rel_path}' players[{pi}].starting_units references unknown unit_id '{}'",
                        su.unit_id
                    ));
                }
                if let Some((mw, mh)) = map_bounds
                    && (su.tile_x >= mw || su.tile_y >= mh)
                {
                    errors.push(format!(
                        "'{rel_path}' starting unit '{}' at ({},{}) is outside map bounds ({mw}x{mh})",
                        su.unit_id, su.tile_x, su.tile_y
                    ));
                }
            }
        }
    }

    if let Some(map) = map_opt {
        for bs in &scen.initial_bridge_states {
            if (bs.bridge_id as usize) >= map.bridges.len() {
                errors.push(format!(
                    "'{rel_path}' initial_bridge_states references out-of-range bridge_id {} on '{}'",
                    bs.bridge_id, map.map_id
                ));
            }
        }

        if !scen.tunnel_pairs.is_empty() {
            for (t_idx, tp) in scen.tunnel_pairs.iter().enumerate() {
                if tp.src_tile_x >= map.width
                    || tp.src_tile_y >= map.height
                    || tp.dst_tile_x >= map.width
                    || tp.dst_tile_y >= map.height
                {
                    errors.push(format!(
                        "'{rel_path}' tunnel_pairs[{t_idx}] coordinates out of bounds on '{}'",
                        map.map_id
                    ));
                    continue;
                }
                let src_idx =
                    (tp.src_tile_y as usize) * (map.width as usize) + (tp.src_tile_x as usize);
                let dst_idx =
                    (tp.dst_tile_y as usize) * (map.width as usize) + (tp.dst_tile_x as usize);
                let src_tile = map.tiles[src_idx];
                let dst_tile = map.tiles[dst_idx];
                if src_tile.is_deep_naval_only() || dst_tile.is_deep_naval_only() {
                    errors.push(format!(
                        "'{rel_path}' tunnel_pairs[{t_idx}] endpoints lie in Deep_Naval water"
                    ));
                    continue;
                }
                if !map_tiles_share_ground_landmass_without_bridges(
                    map,
                    tp.src_tile_x,
                    tp.src_tile_y,
                    tp.dst_tile_x,
                    tp.dst_tile_y,
                ) {
                    errors.push(format!(
                        "'{rel_path}' tunnel_pairs[{t_idx}] crosses water / bridge instead of connected Ground landmass"
                    ));
                }
            }
        }
    }

    let obj_ids: BTreeSet<&str> = scen.objectives.iter().map(|o| o.id.as_str()).collect();
    for trig in &scen.triggers {
        for cond in &trig.conditions {
            if !registry.factions.is_empty()
                && let Some(ref pid) = cond.prototype_id
                && !has_any_entity(pid)
            {
                errors.push(format!(
                    "'{rel_path}' trigger '{}' condition {:?} references unknown prototype '{pid}'",
                    trig.id, cond.kind
                ));
            }
            if !registry.factions.is_empty()
                && cond.kind == ScenarioConditionKind::DoctrineResearched
            {
                match cond.doctrine_id.as_deref() {
                    Some(did) if has_doctrine(did) => {}
                    other => errors.push(format!(
                        "'{rel_path}' trigger '{}' DoctrineResearched references unknown doctrine '{:?}'",
                        trig.id, other
                    )),
                }
            }
            if cond.kind == ScenarioConditionKind::BridgeOrDamStateChanged
                && let Some(map) = map_opt
            {
                match cond.target_domain_kind {
                    ScenarioTargetDomainKind::Bridge
                        if (cond.target_id as usize) >= map.bridges.len() =>
                    {
                        errors.push(format!(
                            "'{rel_path}' trigger '{}' references missing bridge_id {}",
                            trig.id, cond.target_id
                        ));
                    }
                    ScenarioTargetDomainKind::Dam
                        if (cond.target_id as usize) >= map.dams.len() =>
                    {
                        errors.push(format!(
                            "'{rel_path}' trigger '{}' references missing dam_id {}",
                            trig.id, cond.target_id
                        ));
                    }
                    _ => {}
                }
            }
        }

        for act in &trig.actions {
            match act.kind {
                ScenarioActionKind::SpawnUnits => {
                    if !registry.factions.is_empty()
                        && let Some(ref uid) = act.unit_id
                        && !has_unit(uid)
                        && !has_structure(uid)
                    {
                        errors.push(format!(
                            "'{rel_path}' trigger '{}' SpawnUnits references unknown prototype '{uid}'",
                            trig.id
                        ));
                    }
                    if let Some((mw, mh)) = map_bounds
                        && (act.tile_x >= mw || act.tile_y >= mh)
                    {
                        errors.push(format!(
                            "'{rel_path}' trigger '{}' SpawnUnits at ({},{}) outside map ({mw}x{mh})",
                            trig.id, act.tile_x, act.tile_y
                        ));
                    }
                }
                ScenarioActionKind::SetObjectiveState => {
                    if let Some(ref oid) = act.objective_id
                        && !obj_ids.contains(oid.as_str())
                    {
                        errors.push(format!(
                            "'{rel_path}' trigger '{}' SetObjectiveState references unknown objective_id '{oid}'",
                            trig.id
                        ));
                    }
                }
                ScenarioActionKind::GrantGeneralPower => {
                    if !registry.global_general_powers.is_empty()
                        && let Some(ref gpid) = act.general_power_id
                        && !registry.global_general_powers.contains_key(gpid)
                    {
                        errors.push(format!(
                            "'{rel_path}' trigger '{}' GrantGeneralPower references unknown general_power_id '{gpid}'",
                            trig.id
                        ));
                    }
                }
                ScenarioActionKind::HighlightHudControl => {
                    let cid = act.control_id.as_deref().unwrap_or("");
                    if !is_allowed_hud_control_id(cid) {
                        errors.push(format!(
                            "'{rel_path}' trigger '{}' HighlightHudControl uses disallowed control_id '{cid}'",
                            trig.id
                        ));
                    }
                }
                ScenarioActionKind::TriggerDamOrBridgeEvent => {
                    if let Some(map) = map_opt {
                        match act.target_domain_kind {
                            ScenarioTargetDomainKind::Bridge
                                if (act.target_id as usize) >= map.bridges.len() =>
                            {
                                errors.push(format!(
                                    "'{rel_path}' trigger '{}' TriggerDamOrBridgeEvent references missing bridge_id {}",
                                    trig.id, act.target_id
                                ));
                            }
                            ScenarioTargetDomainKind::Dam
                                if (act.target_id as usize) >= map.dams.len() =>
                            {
                                errors.push(format!(
                                    "'{rel_path}' trigger '{}' TriggerDamOrBridgeEvent references missing dam_id {}",
                                    trig.id, act.target_id
                                ));
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn validate_unit_suffixed_keys(
    rel_path: &str,
    json_path: &str,
    val: &PureIntJsonValue,
) -> Result<(), String> {
    match val {
        PureIntJsonValue::Object(map) => {
            for (k, child) in map {
                let child_path = format!("{json_path}.{k}");
                if PURE_INT_UNIT_SUFFIXES.iter().any(|suf| k.ends_with(suf))
                    && !contains_only_pure_integers(child)
                {
                    return Err(format!(
                        "'{rel_path}' key '{child_path}' carries integer-unit suffix but value is not pure integer(s)"
                    ));
                }
                validate_unit_suffixed_keys(rel_path, &child_path, child)?;
            }
        }
        PureIntJsonValue::Array(items) => {
            for (idx, item) in items.iter().enumerate() {
                let child_path = format!("{json_path}[{idx}]");
                validate_unit_suffixed_keys(rel_path, &child_path, item)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn contains_only_pure_integers(val: &PureIntJsonValue) -> bool {
    match val {
        PureIntJsonValue::Int(_) => true,
        PureIntJsonValue::Array(items) => items.iter().all(contains_only_pure_integers),
        PureIntJsonValue::Object(map) => map.values().all(contains_only_pure_integers),
        _ => false,
    }
}

fn contains_arabic_letter(s: &str) -> bool {
    s.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c))
}

fn validate_i18n_leaf_string(
    rel_path: &str,
    json_path: &str,
    val: &PureIntJsonValue,
    require_arabic: bool,
) -> Result<(), String> {
    let Some(s) = val.as_str() else {
        return Err(format!("'{rel_path}' key '{json_path}' must be a string"));
    };
    if s.trim().is_empty() {
        return Err(format!(
            "'{rel_path}' key '{json_path}' must not be an empty string"
        ));
    }
    if require_arabic && !contains_arabic_letter(s) {
        return Err(format!(
            "'{rel_path}' key '{json_path}' in Arabic locale must contain Arabic characters"
        ));
    }
    Ok(())
}

fn validate_i18n_object_entry(
    rel_path: &str,
    json_path: &str,
    val: &PureIntJsonValue,
    required_fields: &[&str],
    require_arabic: bool,
    arabic_exempt_field: Option<&str>,
) -> Result<(), String> {
    let Some(obj) = val.as_object() else {
        return Err(format!(
            "'{rel_path}' entry '{json_path}' must be an object"
        ));
    };
    for req in required_fields {
        if !obj.contains_key(*req) {
            return Err(format!(
                "'{rel_path}' entry '{json_path}' missing required field '{req}'"
            ));
        }
    }
    for (k, child) in obj {
        let child_path = format!("{json_path}.{k}");
        let need_ar = require_arabic && arabic_exempt_field != Some(k.as_str());
        validate_i18n_leaf_string(rel_path, &child_path, child, need_ar)?;
    }
    Ok(())
}

pub fn validate_i18n_document(rel_path: &str, doc: &PureIntJsonValue) -> Result<(), String> {
    let Some(root) = doc.as_object() else {
        return Err(format!("'{rel_path}' root must be a JSON object"));
    };

    let schema_ver = root
        .get("schema_version")
        .and_then(PureIntJsonValue::as_i64)
        .unwrap_or(0);
    if schema_ver < 1 {
        return Err(format!(
            "'{rel_path}' missing positive integer 'schema_version'"
        ));
    }

    let locale = root
        .get("locale")
        .and_then(PureIntJsonValue::as_str)
        .unwrap_or("");
    if locale.trim().is_empty() {
        return Err(format!("'{rel_path}' missing non-empty 'locale' string"));
    }
    if rel_path.ends_with("/en.json") && locale != "en" {
        return Err(format!(
            "'{rel_path}' must declare locale='en', got '{locale}'"
        ));
    }
    if rel_path.ends_with("/ar.json") && locale != "ar" {
        return Err(format!(
            "'{rel_path}' must declare locale='ar', got '{locale}'"
        ));
    }

    let direction = root
        .get("direction")
        .and_then(PureIntJsonValue::as_str)
        .unwrap_or("");
    let expected_dir = if locale == "ar" { "rtl" } else { "ltr" };
    if (direction != "ltr" && direction != "rtl")
        || ((locale == "en" || locale == "ar") && direction != expected_dir)
    {
        return Err(format!(
            "'{rel_path}' invalid direction '{direction}' for locale '{locale}'"
        ));
    }

    let require_arabic = locale == "ar";
    for section in REQUIRED_I18N_SECTIONS {
        let Some(sec_val) = root.get(*section) else {
            return Err(format!("'{rel_path}' missing required section '{section}'"));
        };
        let Some(sec_obj) = sec_val.as_object() else {
            return Err(format!(
                "'{rel_path}' section '{section}' must be an object"
            ));
        };
        if sec_obj.is_empty() {
            return Err(format!(
                "'{rel_path}' section '{section}' must not be empty"
            ));
        }

        for (entry_key, entry_val) in sec_obj {
            let entry_path = format!("$.{section}.{entry_key}");
            match *section {
                "ui" | "scenarios" => {
                    validate_i18n_leaf_string(rel_path, &entry_path, entry_val, require_arabic)?;
                }
                "factions" => {
                    validate_i18n_object_entry(
                        rel_path,
                        &entry_path,
                        entry_val,
                        &["name", "short", "summary"],
                        require_arabic,
                        Some("short"),
                    )?;
                }
                "entities" => {
                    validate_i18n_object_entry(
                        rel_path,
                        &entry_path,
                        entry_val,
                        &["name", "role", "counter_tip"],
                        require_arabic,
                        None,
                    )?;
                }
                "damage_types" => {
                    validate_i18n_object_entry(
                        rel_path,
                        &entry_path,
                        entry_val,
                        &["name", "counter_tip"],
                        require_arabic,
                        None,
                    )?;
                }
                "sub_commanders" | "doctrines" | "upgrades" | "general_powers" | "superweapons"
                | "maps" | "armor_classes" => {
                    validate_i18n_object_entry(
                        rel_path,
                        &entry_path,
                        entry_val,
                        &["name", "summary"],
                        require_arabic,
                        None,
                    )?;
                }
                _ => {}
            }
        }
    }

    Ok(())
}

pub fn validate_i18n_key_parity(
    en_path: &str,
    en_doc: &PureIntJsonValue,
    ar_path: &str,
    ar_doc: &PureIntJsonValue,
    errors: &mut Vec<String>,
) {
    fn walk(
        en_path: &str,
        ar_path: &str,
        json_path: &str,
        en_val: &PureIntJsonValue,
        ar_val: &PureIntJsonValue,
        errors: &mut Vec<String>,
    ) {
        match (en_val, ar_val) {
            (PureIntJsonValue::Object(en_map), PureIntJsonValue::Object(ar_map)) => {
                for k in en_map.keys() {
                    if !ar_map.contains_key(k) {
                        errors.push(format!(
                            "i18n key-parity mismatch: '{json_path}.{k}' exists in '{en_path}' but is missing from '{ar_path}'"
                        ));
                    }
                }
                for k in ar_map.keys() {
                    if !en_map.contains_key(k) {
                        errors.push(format!(
                            "i18n key-parity mismatch: '{json_path}.{k}' exists in '{ar_path}' but is missing from '{en_path}'"
                        ));
                    }
                }
                for (k, ev) in en_map {
                    if let Some(av) = ar_map.get(k) {
                        let child_path = format!("{json_path}.{k}");
                        walk(en_path, ar_path, &child_path, ev, av, errors);
                    }
                }
            }
            (PureIntJsonValue::Object(_), _) | (_, PureIntJsonValue::Object(_)) => {
                errors.push(format!(
                    "i18n structural parity mismatch at '{json_path}' between '{en_path}' and '{ar_path}'"
                ));
            }
            _ => {}
        }
    }

    walk(en_path, ar_path, "$", en_doc, ar_doc, errors);
}

fn check_i18n_section_exact_keys(
    section: &str,
    en_doc: &PureIntJsonValue,
    ar_doc: &PureIntJsonValue,
    expected: &BTreeSet<String>,
    allow_extra: bool,
    errors: &mut Vec<String>,
) {
    for (locale_label, doc) in [("en.json", en_doc), ("ar.json", ar_doc)] {
        let Some(obj) = doc.get_field(section).and_then(PureIntJsonValue::as_object) else {
            errors.push(format!(
                "data/i18n/{locale_label} missing object section '{section}'"
            ));
            continue;
        };
        for req in expected {
            if !obj.contains_key(req) {
                errors.push(format!(
                    "data/i18n/{locale_label} section '{section}' missing canonical key '{req}'"
                ));
            }
        }
        if !allow_extra {
            for actual in obj.keys() {
                if !expected.contains(actual) {
                    errors.push(format!(
                        "data/i18n/{locale_label} section '{section}' contains non-canonical key '{actual}'"
                    ));
                }
            }
        }
    }
}

pub fn validate_i18n_cross_references(
    en_doc: &PureIntJsonValue,
    ar_doc: &PureIntJsonValue,
    registry: &FactionRegistry,
    balance_matrix_present: bool,
    map_ids: &BTreeSet<String>,
    scenarios: &[&ScenarioDefinition],
    errors: &mut Vec<String>,
) {
    validate_i18n_key_parity(
        "data/i18n/en.json",
        en_doc,
        "data/i18n/ar.json",
        ar_doc,
        errors,
    );

    let required_ui: BTreeSet<String> = REQUIRED_I18N_UI_KEYS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    check_i18n_section_exact_keys("ui", en_doc, ar_doc, &required_ui, true, errors);

    if !registry.factions.is_empty() {
        let expected_factions: BTreeSet<String> = registry.factions.keys().cloned().collect();
        check_i18n_section_exact_keys(
            "factions",
            en_doc,
            ar_doc,
            &expected_factions,
            false,
            errors,
        );

        let mut expected_entities = BTreeSet::new();
        let mut expected_sub_commanders = BTreeSet::new();
        let mut expected_doctrines = BTreeSet::new();
        let mut expected_upgrades = BTreeSet::new();
        let mut expected_superweapons = BTreeSet::new();

        for fb in registry.factions.values() {
            for (sid, s) in &fb.structures {
                expected_entities.insert(sid.clone());
                if s.is_superweapon {
                    expected_superweapons.insert(sid.clone());
                }
            }
            for uid in fb.units.keys() {
                expected_entities.insert(uid.clone());
            }
            for sc in &fb.sub_commanders {
                expected_sub_commanders.insert(sc.id.clone());
            }
            for doc in &fb.doctrines {
                expected_doctrines.insert(doc.id.clone());
            }
            for up in &fb.building_upgrades {
                expected_upgrades.insert(up.id.clone());
            }
        }
        for nid in registry.neutral_entities.keys() {
            expected_entities.insert(nid.clone());
        }

        check_i18n_section_exact_keys(
            "entities",
            en_doc,
            ar_doc,
            &expected_entities,
            false,
            errors,
        );
        if !expected_sub_commanders.is_empty() {
            check_i18n_section_exact_keys(
                "sub_commanders",
                en_doc,
                ar_doc,
                &expected_sub_commanders,
                false,
                errors,
            );
        }
        if !expected_doctrines.is_empty() {
            check_i18n_section_exact_keys(
                "doctrines",
                en_doc,
                ar_doc,
                &expected_doctrines,
                false,
                errors,
            );
        }
        if !expected_upgrades.is_empty() {
            check_i18n_section_exact_keys(
                "upgrades",
                en_doc,
                ar_doc,
                &expected_upgrades,
                false,
                errors,
            );
        }
        if !expected_superweapons.is_empty() {
            check_i18n_section_exact_keys(
                "superweapons",
                en_doc,
                ar_doc,
                &expected_superweapons,
                false,
                errors,
            );
        }
    }

    if !registry.global_general_powers.is_empty() {
        let expected_gps: BTreeSet<String> =
            registry.global_general_powers.keys().cloned().collect();
        check_i18n_section_exact_keys(
            "general_powers",
            en_doc,
            ar_doc,
            &expected_gps,
            false,
            errors,
        );
    }

    if !map_ids.is_empty() {
        let mut expected_maps: BTreeSet<String> = map_ids.clone();
        if expected_maps.len() == OfficialMapId::all().len() {
            for m in OfficialMapId::all() {
                expected_maps.insert(m.slug().to_string());
            }
        }
        check_i18n_section_exact_keys("maps", en_doc, ar_doc, &expected_maps, false, errors);
    }

    if balance_matrix_present {
        let expected_armor: BTreeSet<String> = ArmorClass::ALL
            .iter()
            .map(|a| a.canonical_str().to_string())
            .collect();
        let expected_dmg: BTreeSet<String> = WeaponDamageType::ALL
            .iter()
            .map(|d| d.canonical_str().to_string())
            .collect();
        check_i18n_section_exact_keys(
            "armor_classes",
            en_doc,
            ar_doc,
            &expected_armor,
            false,
            errors,
        );
        check_i18n_section_exact_keys("damage_types", en_doc, ar_doc, &expected_dmg, false, errors);
    }

    if !scenarios.is_empty() {
        let mut expected_scen_keys = BTreeSet::new();
        for scen in scenarios {
            expected_scen_keys.insert(scen.title_key.clone());
            expected_scen_keys.insert(scen.briefing_key.clone());
            for obj in &scen.objectives {
                expected_scen_keys.insert(obj.title_key.clone());
            }
            for trig in &scen.triggers {
                for act in &trig.actions {
                    if act.kind == ScenarioActionKind::PlayTacComCue
                        && let Some(ref cue_key) = act.cue_key
                    {
                        expected_scen_keys.insert(cue_key.clone());
                    }
                }
            }
        }
        check_i18n_section_exact_keys(
            "scenarios",
            en_doc,
            ar_doc,
            &expected_scen_keys,
            false,
            errors,
        );
    }
}

fn run_self_tests() -> Result<String, String> {
    // 1. Valid canonical balance_matrix sample must pass
    let valid_matrix = r#"{
        "schema_version": 4,
        "tile_size_cm": 300,
        "elevation_step_cm": 300,
        "global_multiplier_clamp_bps": [2500, 22500],
        "directional_armor_bps": { "front": 10000, "side": 12500, "rear": 15000, "top_attack": 12500 },
        "cover_state_bps": { "rubble_dr": 3500, "garrison_dr": 5000, "clears_cover_active_only_bonus": 15000 },
        "emp_rules_ticks": { "disable_min_ticks": 50, "disable_max_ticks": 80, "grace_period_ticks": 180 },
        "armor_classes": [
            "Infantry_Unarmored", "Light_Vehicle_Drone", "Heavy_Armor",
            "Aircraft_Light_Air", "Naval_Hull", "Structure_Light", "Structure_Reinforced"
        ],
        "damage_matrix_bps": {
            "SmallArms_MG":       [15000,  8000,  3000,  6500,  3000,  6000,  3000],
            "AutoCannon_CIWS":    [10500, 14500,  5000, 11500,  6000,  8000,  4000],
            "AT_Kinetic_AP":      [ 5500, 13000, 15500,  3500, 12500, 11500,  9500],
            "ATGM_TopAttack":     [ 4000, 12000, 12500,  5000, 12500, 10500,  9500],
            "Flak_SAM_AA":        [ 4500, 10500,  3500, 16500,  4500,  5000,  3500],
            "Artillery_HE_Siege": [14500, 10500,  9500,  3000, 11000, 16000, 16500],
            "Thermobaric_Hazmat": [16500, 11000,  7000,  3000,  8000, 15000, 13000],
            "Helion_Arc_Energy":  [11000,  7500, 14500,  6000, 12500, 13000, 12000]
        }
    }"#;
    validate_ruleset_json_document("data/balance_matrix.json", valid_matrix)?;

    // 2. Valid synthetic faction with 5 Baseline Counter Pillars, extends, produced_by[], EmpPulse=60, SubCommander=10500 must pass
    let valid_faction = r#"{
        "faction_id": "atc",
        "structures": [
            { "id": "atc_command_hq", "armor_class": "Structure_Reinforced", "stealth_detect_radius_cm": 3000 },
            { "id": "atc_barracks", "armor_class": "Structure_Light" },
            { "id": "atc_war_factory", "armor_class": "Structure_Reinforced" }
        ],
        "units": [
            {
                "id": "atc_peacekeeper_squad",
                "armor_class": "Infantry_Unarmored",
                "produced_by": ["atc_barracks"],
                "weapons": [{ "damage_type": "SmallArms_MG", "damage_hp": 25, "can_target_ground": true }]
            },
            {
                "id": "atc_breacher_squad",
                "extends": "atc_peacekeeper_squad",
                "weapons": [{ "damage_type": "Thermobaric_Hazmat", "damage_hp": 45, "clears_cover": true, "can_target_ground": true }]
            },
            {
                "id": "atc_vanguard_mbt",
                "armor_class": "Heavy_Armor",
                "produced_by": ["atc_war_factory"],
                "stealth_detect_radius_cm": 2400,
                "weapons": [
                    { "damage_type": "AT_Kinetic_AP", "damage_hp": 120, "can_target_ground": true, "emp_pulse_disable_ticks": 60 },
                    { "damage_type": "Flak_SAM_AA", "damage_hp": 60, "can_target_ground": false, "can_target_low_alt": true, "can_target_high_alt": true }
                ]
            }
        ],
        "sub_commanders": [
            { "id": "atc_cmdr_aegis", "cost_bps": 9500, "hp_bps": 11000, "damage_bps": 10000, "speed_bps": 10000, "build_time_bps": 10000 }
        ]
    }"#;
    validate_ruleset_json_document("data/factions/atc.json", valid_faction)?;

    // 3. Reject synthetic float, schema, EmpPulse, Sub-Commander, structure armor, produced_by, extends, and Counter Pillar violations
    let invalid_probes: &[(&str, &str, &str)] = &[
        (
            "decimal_float",
            "data/synthetic_probe.json",
            r#"{"speed_cm_per_sec": 450.5}"#,
        ),
        (
            "zero_decimal_float",
            "data/synthetic_probe.json",
            r#"{"yaw_cdeg": 9000.0}"#,
        ),
        (
            "negative_decimal_float",
            "data/synthetic_probe.json",
            r#"{"offset_cm": [-200, -0.5, 0]}"#,
        ),
        (
            "scientific_lower_e",
            "data/synthetic_probe.json",
            r#"{"damage_bps": 1e4}"#,
        ),
        (
            "scientific_upper_e",
            "data/synthetic_probe.json",
            r#"{"cooldown_ticks": 2E2}"#,
        ),
        (
            "stringified_float_in_unit_field",
            "data/synthetic_probe.json",
            r#"{"range_cm": "1800.5"}"#,
        ),
        (
            "duplicate_key",
            "data/synthetic_probe.json",
            r#"{"cost": 500, "cost": 600}"#,
        ),
        (
            "emp_pulse_below_50",
            "data/factions/probe.json",
            r#"{
                "faction_id": "atc",
                "structures": [{"id": "atc_war_factory", "armor_class": "Structure_Reinforced"}],
                "units": [{"id": "atc_emp_buggy", "armor_class": "Light_Vehicle_Drone", "produced_by": ["atc_war_factory"], "weapons": [{"damage_type": "Helion_Arc_Energy", "emp_pulse_disable_ticks": 40}]}]
            }"#,
        ),
        (
            "emp_pulse_above_80",
            "data/factions/probe.json",
            r#"{
                "faction_id": "atc",
                "structures": [{"id": "atc_war_factory", "armor_class": "Structure_Reinforced"}],
                "units": [{"id": "atc_emp_buggy", "armor_class": "Light_Vehicle_Drone", "produced_by": ["atc_war_factory"], "weapons": [{"damage_type": "Helion_Arc_Energy", "emp_pulse_disable_ticks": 95}]}]
            }"#,
        ),
        (
            "subcommander_out_of_bounds_bps",
            "data/factions/probe.json",
            r#"{
                "faction_id": "atc",
                "structures": [{"id": "atc_war_factory", "armor_class": "Structure_Reinforced"}],
                "units": [],
                "sub_commanders": [{"id": "atc_bad_cmdr", "damage_bps": 12000}]
            }"#,
        ),
        (
            "structure_non_structure_armor",
            "data/factions/probe.json",
            r#"{
                "faction_id": "atc",
                "structures": [{"id": "atc_war_factory", "armor_class": "Heavy_Armor"}],
                "units": []
            }"#,
        ),
        (
            "unit_missing_produced_by_array",
            "data/factions/probe.json",
            r#"{
                "faction_id": "atc",
                "structures": [{"id": "atc_war_factory", "armor_class": "Structure_Reinforced"}],
                "units": [{"id": "atc_tank", "armor_class": "Heavy_Armor"}]
            }"#,
        ),
        (
            "missing_counter_pillar_high_alt_aa",
            "data/factions/atc.json",
            r#"{
                "faction_id": "atc",
                "structures": [
                    { "id": "atc_command_hq", "armor_class": "Structure_Reinforced", "stealth_detect_radius_cm": 3000 },
                    { "id": "atc_war_factory", "armor_class": "Structure_Reinforced" }
                ],
                "units": [
                    {
                        "id": "atc_tank",
                        "armor_class": "Heavy_Armor",
                        "produced_by": ["atc_war_factory"],
                        "stealth_detect_radius_cm": 2400,
                        "weapons": [
                            { "damage_type": "AT_Kinetic_AP", "clears_cover": true, "can_target_ground": true },
                            { "damage_type": "AutoCannon_CIWS", "can_target_ground": true, "can_target_low_alt": true, "can_target_high_alt": false }
                        ]
                    }
                ]
            }"#,
        ),
        (
            "neutral_missing_armor_class",
            "data/neutral_and_sub_entities.json",
            r#"{"entities": [{"id": "tech_oil_derrick"}]}"#,
        ),
        (
            "general_power_invalid_tier",
            "data/general_powers.json",
            r#"{"general_powers": [{"id": "Bad_Power", "tier": 9, "factions": ["atc"]}]}"#,
        ),
        (
            "legacy_trademark_string",
            "data/factions/probe.json",
            r#"{"faction_id": "atc", "structures": [{"id": "kirov_hangar", "armor_class": "Structure_Light"}], "units": []}"#,
        ),
        (
            "scenario_invalid_hud_control_id",
            "data/scenarios/probe.json",
            r#"{
                "schema_version": 1,
                "scenario_id": "probe_bad_ctrl",
                "category": "tutorial",
                "title_key": "T",
                "briefing_key": "B",
                "faction_id": "atc",
                "map_id": "official_scorched_wadi",
                "spawn_preset": "1v1",
                "seed": 1,
                "initial_camera_focus_cm": [4500, 4500],
                "players": [{"slot": 0, "team_id": 0, "faction_id": "atc"}],
                "objectives": [],
                "triggers": [{
                    "id": "t1",
                    "conditions": [{"kind": "TickReached", "tick": 1}],
                    "actions": [{"kind": "HighlightHudControl", "control_id": "btn_fake_cheat"}]
                }]
            }"#,
        ),
        (
            "scenario_unknown_official_map",
            "data/scenarios/probe.json",
            r#"{
                "schema_version": 1,
                "scenario_id": "probe_bad_map",
                "category": "campaign",
                "title_key": "T",
                "briefing_key": "B",
                "faction_id": "atc",
                "map_id": "official_nonexistent_island",
                "spawn_preset": "1v1",
                "seed": 1,
                "initial_camera_focus_cm": [4500, 4500],
                "players": [{"slot": 0, "team_id": 0, "faction_id": "atc"}],
                "objectives": [],
                "triggers": []
            }"#,
        ),
        (
            "vfx_clip_frame_idx_overflow",
            "data/asset_manifest.json",
            r#"{
                "atlases": {"1":{},"2":{},"3":{},"4":{},"5":{},"6":{},"7":{},"8":{},"9":{},"10":{}},
                "vfx_flipbook_atlas": {"logical_size_px":[512,512],"mipmaps":false,"lut_dimensions_px":[2048,2],"total_frames":4,"superweapon_192_frames":0},
                "vfx_clips": {"bad_clip":{"category":"explosions","buffer_kind":"light","base_frame_idx":2046,"frame_count":4,"frame_size_px":[64,64],"ticks_per_frame":2,"total_duration_ticks":8}}
            }"#,
        ),
        (
            "vfx_clip_oversized_256_px",
            "data/asset_manifest.json",
            r#"{
                "atlases": {"1":{},"2":{},"3":{},"4":{},"5":{},"6":{},"7":{},"8":{},"9":{},"10":{}},
                "vfx_flipbook_atlas": {"logical_size_px":[512,512],"mipmaps":false,"lut_dimensions_px":[2048,2],"total_frames":4,"superweapon_192_frames":0},
                "vfx_clips": {"bad_clip":{"category":"explosions","buffer_kind":"light","base_frame_idx":0,"frame_count":4,"frame_size_px":[256,256],"ticks_per_frame":2,"total_duration_ticks":8}}
            }"#,
        ),
        (
            "vfx_clip_forbidden_arcane_category",
            "data/asset_manifest.json",
            r#"{
                "atlases": {"1":{},"2":{},"3":{},"4":{},"5":{},"6":{},"7":{},"8":{},"9":{},"10":{}},
                "vfx_flipbook_atlas": {"logical_size_px":[512,512],"mipmaps":false,"lut_dimensions_px":[2048,2],"total_frames":4,"superweapon_192_frames":0},
                "vfx_clips": {"bad_clip":{"category":"arcane","buffer_kind":"light","base_frame_idx":0,"frame_count":4,"frame_size_px":[64,64],"ticks_per_frame":2,"total_duration_ticks":8}}
            }"#,
        ),
        (
            "vfx_atlas_mipmaps_true",
            "data/asset_manifest.json",
            r#"{
                "atlases": {"1":{},"2":{},"3":{},"4":{},"5":{},"6":{},"7":{},"8":{},"9":{},"10":{}},
                "vfx_flipbook_atlas": {"logical_size_px":[512,512],"mipmaps":true,"lut_dimensions_px":[2048,2],"total_frames":4,"superweapon_192_frames":0},
                "vfx_clips": {"ok_clip":{"category":"explosions","buffer_kind":"light","base_frame_idx":0,"frame_count":4,"frame_size_px":[64,64],"ticks_per_frame":2,"total_duration_ticks":8}}
            }"#,
        ),
        (
            "vfx_atlas_nested_inside_atlases_11",
            "data/asset_manifest.json",
            r#"{
                "atlases": {"1":{},"2":{},"3":{},"4":{},"5":{},"6":{},"7":{},"8":{},"9":{},"10":{},"vfx_flipbook_atlas":{}},
                "vfx_flipbook_atlas": {"logical_size_px":[512,512],"mipmaps":false,"lut_dimensions_px":[2048,2],"total_frames":4,"superweapon_192_frames":0},
                "vfx_clips": {"ok_clip":{"category":"explosions","buffer_kind":"light","base_frame_idx":0,"frame_count":4,"frame_size_px":[64,64],"ticks_per_frame":2,"total_duration_ticks":8}}
            }"#,
        ),
        (
            "i18n_unit_suffixed_key_foo_bps",
            "data/i18n/en.json",
            r#"{
                "schema_version": 1,
                "locale": "en",
                "direction": "ltr",
                "ui": {"cash": "CREDITS", "foo_bps": "100%"},
                "factions": {"atc": {"name": "ATC", "short": "ATC", "summary": "Summary"}},
                "entities": {"atc_command_hq": {"name": "HQ", "role": "HQ", "counter_tip": "Tip"}},
                "sub_commanders": {"sc": {"name": "SC", "summary": "S"}},
                "doctrines": {"doc": {"name": "D", "summary": "S"}},
                "upgrades": {"up": {"name": "U", "summary": "S"}},
                "general_powers": {"gp": {"name": "G", "summary": "S"}},
                "superweapons": {"sw": {"name": "SW", "summary": "S"}},
                "maps": {"m": {"name": "M", "summary": "S"}},
                "armor_classes": {"ac": {"name": "AC", "summary": "S"}},
                "damage_types": {"dt": {"name": "DT", "counter_tip": "T"}},
                "scenarios": {"T": "Title"}
            }"#,
        ),
        (
            "i18n_empty_string_value",
            "data/i18n/en.json",
            r#"{
                "schema_version": 1,
                "locale": "en",
                "direction": "ltr",
                "ui": {"cash": "   "},
                "factions": {"atc": {"name": "ATC", "short": "ATC", "summary": "Summary"}},
                "entities": {"atc_command_hq": {"name": "HQ", "role": "HQ", "counter_tip": "Tip"}},
                "sub_commanders": {"sc": {"name": "SC", "summary": "S"}},
                "doctrines": {"doc": {"name": "D", "summary": "S"}},
                "upgrades": {"up": {"name": "U", "summary": "S"}},
                "general_powers": {"gp": {"name": "G", "summary": "S"}},
                "superweapons": {"sw": {"name": "SW", "summary": "S"}},
                "maps": {"m": {"name": "M", "summary": "S"}},
                "armor_classes": {"ac": {"name": "AC", "summary": "S"}},
                "damage_types": {"dt": {"name": "DT", "counter_tip": "T"}},
                "scenarios": {"T": "Title"}
            }"#,
        ),
        (
            "i18n_arabic_missing_arabic_chars",
            "data/i18n/ar.json",
            r#"{
                "schema_version": 1,
                "locale": "ar",
                "direction": "rtl",
                "ui": {"cash": "CREDITS"},
                "factions": {"atc": {"name": "تحالف", "short": "ATC", "summary": "ملخص"}},
                "entities": {"atc_command_hq": {"name": "مقر", "role": "قيادة", "counter_tip": "نصيحة"}},
                "sub_commanders": {"sc": {"name": "قائد", "summary": "ملخص"}},
                "doctrines": {"doc": {"name": "عقيدة", "summary": "ملخص"}},
                "upgrades": {"up": {"name": "ترقية", "summary": "ملخص"}},
                "general_powers": {"gp": {"name": "قدرة", "summary": "ملخص"}},
                "superweapons": {"sw": {"name": "سلاح", "summary": "ملخص"}},
                "maps": {"m": {"name": "خريطة", "summary": "ملخص"}},
                "armor_classes": {"ac": {"name": "درع", "summary": "ملخص"}},
                "damage_types": {"dt": {"name": "سلاح", "counter_tip": "نصيحة"}},
                "scenarios": {"T": "عنوان"}
            }"#,
        ),
    ];

    for (probe_name, rel_path, bad_json) in invalid_probes {
        if validate_ruleset_json_document(rel_path, bad_json).is_ok() {
            return Err(format!(
                "validate-ruleset self-test probe '{probe_name}' FAILED to reject `{bad_json}`"
            ));
        }
    }

    // Cross-reference probe: dangling prototype / objective / general power inside scenario must fail
    let reg_probe = {
        let mut r = FactionRegistry::new();
        r.load_json_str(valid_faction, false)
            .map_err(|e| format!("probe faction load failed: {e:?}"))?;
        r.load_general_powers_str(
            r#"{"schema_version": 1, "max_xp_points": 10, "general_powers": [{"id": "Tactical_Recon_Sweep", "power_index": 0, "tier": 1, "factions": ["atc"]}]}"#,
        )
        .map_err(|e| format!("probe gp load failed: {e:?}"))?;
        r
    };
    let bad_scen = ScenarioDefinition::from_json_str(
        r#"{
            "schema_version": 1,
            "scenario_id": "probe_dangling_xref",
            "category": "challenge",
            "title_key": "T",
            "briefing_key": "B",
            "faction_id": "atc",
            "map_id": "official_scorched_wadi",
            "spawn_preset": "1v1",
            "seed": 1,
            "initial_camera_focus_cm": [4500, 4500],
            "players": [{"slot": 0, "team_id": 0, "faction_id": "atc"}],
            "objectives": [{"id": "obj_1", "title_key": "O1"}],
            "triggers": [{
                "id": "t1",
                "conditions": [{"kind": "EntityCountAtLeast", "player_slot": 0, "prototype_id": "atc_nonexistent_unit", "threshold": 1}],
                "actions": [{"kind": "GrantGeneralPower", "player_slot": 0, "general_power_id": "Nonexistent_Power"}]
            }]
        }"#,
    )
    .map_err(|e| format!("probe scenario parse failed: {e:?}"))?;
    let mut xref_errs = Vec::new();
    validate_scenario_cross_references(
        "data/scenarios/probe_dangling_xref.json",
        &bad_scen,
        &reg_probe,
        &BTreeMap::new(),
        &mut xref_errs,
    );
    if xref_errs.len() < 2 {
        return Err(String::from(
            "validate-ruleset self-test FAILED to reject dangling scenario cross-references",
        ));
    }

    // i18n probes: (a) key-parity mismatch and (b) missing canonical entity / scenario cue_key
    let ui_en_kv: String = REQUIRED_I18N_UI_KEYS
        .iter()
        .map(|k| format!("\"{k}\": \"V\""))
        .collect::<Vec<_>>()
        .join(", ");
    let ui_ar_kv: String = REQUIRED_I18N_UI_KEYS
        .iter()
        .map(|k| format!("\"{k}\": \"قيمة\""))
        .collect::<Vec<_>>()
        .join(", ");
    let valid_i18n_en = format!(
        r#"{{
            "schema_version": 1,
            "locale": "en",
            "direction": "ltr",
            "ui": {{{ui_en_kv}}},
            "factions": {{"atc": {{"name": "ATC", "short": "ATC", "summary": "Sum"}}}},
            "entities": {{
                "atc_command_hq": {{"name": "HQ", "role": "HQ", "counter_tip": "Tip"}},
                "atc_barracks": {{"name": "Bks", "role": "Prod", "counter_tip": "Tip"}},
                "atc_war_factory": {{"name": "WF", "role": "Prod", "counter_tip": "Tip"}},
                "atc_peacekeeper_squad": {{"name": "PK", "role": "Inf", "counter_tip": "Tip"}},
                "atc_breacher_squad": {{"name": "BR", "role": "Inf", "counter_tip": "Tip"}},
                "atc_vanguard_mbt": {{"name": "MBT", "role": "Tank", "counter_tip": "Tip"}}
            }},
            "sub_commanders": {{"atc_cmdr_aegis": {{"name": "Aegis", "summary": "Sum"}}}},
            "doctrines": {{"d": {{"name": "D", "summary": "S"}}}},
            "upgrades": {{"u": {{"name": "U", "summary": "S"}}}},
            "general_powers": {{"Tactical_Recon_Sweep": {{"name": "Recon", "summary": "Sum"}}}},
            "superweapons": {{"sw": {{"name": "SW", "summary": "S"}}}},
            "maps": {{"m": {{"name": "M", "summary": "S"}}}},
            "armor_classes": {{"ac": {{"name": "AC", "summary": "S"}}}},
            "damage_types": {{"dt": {{"name": "DT", "counter_tip": "T"}}}},
            "scenarios": {{"T": "Title", "B": "Brief", "O1": "Obj", "CUE_1": "Cue"}}
        }}"#
    );
    let mismatched_i18n_ar = format!(
        r#"{{
            "schema_version": 1,
            "locale": "ar",
            "direction": "rtl",
            "ui": {{{ui_ar_kv}}},
            "factions": {{"atc": {{"name": "تحالف", "short": "ATC", "summary": "ملخص"}}}},
            "entities": {{
                "atc_command_hq": {{"name": "مقر", "role": "مقر", "counter_tip": "نصيحة"}},
                "atc_barracks": {{"name": "ثكنة", "role": "إنتاج", "counter_tip": "نصيحة"}},
                "atc_war_factory": {{"name": "مصنع", "role": "إنتاج", "counter_tip": "نصيحة"}},
                "atc_peacekeeper_squad": {{"name": "حارس", "role": "مشاة", "counter_tip": "نصيحة"}},
                "atc_breacher_squad": {{"name": "مخترق", "role": "مشاة", "counter_tip": "نصيحة"}}
            }},
            "sub_commanders": {{"atc_cmdr_aegis": {{"name": "إيجيس", "summary": "ملخص"}}}},
            "doctrines": {{"d": {{"name": "عقيدة", "summary": "ملخص"}}}},
            "upgrades": {{"u": {{"name": "ترقية", "summary": "ملخص"}}}},
            "general_powers": {{"Tactical_Recon_Sweep": {{"name": "استطلاع", "summary": "ملخص"}}}},
            "superweapons": {{"sw": {{"name": "سلاح", "summary": "ملخص"}}}},
            "maps": {{"m": {{"name": "خريطة", "summary": "ملخص"}}}},
            "armor_classes": {{"ac": {{"name": "درع", "summary": "ملخص"}}}},
            "damage_types": {{"dt": {{"name": "سلاح", "counter_tip": "نصيحة"}}}},
            "scenarios": {{"T": "عنوان", "B": "إيجاز", "O1": "هدف"}}
        }}"#
    );
    let en_probe_doc = validate_ruleset_json_document("data/i18n/en.json", &valid_i18n_en)?;
    let ar_probe_doc = validate_ruleset_json_document("data/i18n/ar.json", &mismatched_i18n_ar)?;

    let mut parity_errs = Vec::new();
    validate_i18n_key_parity(
        "data/i18n/en.json",
        &en_probe_doc,
        "data/i18n/ar.json",
        &ar_probe_doc,
        &mut parity_errs,
    );
    if parity_errs.is_empty() {
        return Err(String::from(
            "validate-ruleset self-test FAILED to reject en/ar i18n key-parity mismatch",
        ));
    }

    let scen_cue_probe = ScenarioDefinition::from_json_str(
        r#"{
            "schema_version": 1,
            "scenario_id": "probe_i18n_missing_cue",
            "category": "tutorial",
            "title_key": "T",
            "briefing_key": "B",
            "faction_id": "atc",
            "map_id": "official_scorched_wadi",
            "spawn_preset": "1v1",
            "seed": 1,
            "initial_camera_focus_cm": [4500, 4500],
            "players": [{"slot": 0, "team_id": 0, "faction_id": "atc"}],
            "objectives": [{"id": "obj_1", "title_key": "O1"}],
            "triggers": [{
                "id": "t1",
                "conditions": [{"kind": "TickReached", "tick": 1}],
                "actions": [{"kind": "PlayTacComCue", "cue_key": "TACCOM_MISSING_CUE", "duration_ticks": 40}]
            }]
        }"#,
    )
    .map_err(|e| format!("probe i18n scenario parse failed: {e:?}"))?;
    let mut i18n_xref_errs = Vec::new();
    validate_i18n_cross_references(
        &en_probe_doc,
        &en_probe_doc,
        &reg_probe,
        false,
        &BTreeSet::new(),
        &[&scen_cue_probe],
        &mut i18n_xref_errs,
    );
    if !i18n_xref_errs
        .iter()
        .any(|e| e.contains("TACCOM_MISSING_CUE"))
    {
        return Err(String::from(
            "validate-ruleset self-test FAILED to reject missing scenario cue_key in i18n",
        ));
    }

    // Also prove missing canonical entity (ar_probe_doc missing atc_vanguard_mbt) fails cross-ref
    let mut i18n_entity_errs = Vec::new();
    validate_i18n_cross_references(
        &ar_probe_doc,
        &ar_probe_doc,
        &reg_probe,
        false,
        &BTreeSet::new(),
        &[],
        &mut i18n_entity_errs,
    );
    if !i18n_entity_errs
        .iter()
        .any(|e| e.contains("atc_vanguard_mbt"))
    {
        return Err(String::from(
            "validate-ruleset self-test FAILED to reject missing canonical entity in i18n",
        ));
    }

    Ok(format!(
        "all {} synthetic float/schema/balance/counter-pillar/scenario/i18n probes deterministically rejected",
        invalid_probes.len() + 4
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_test_probes_reject_all_synthetic_violations() {
        run_self_tests().expect("validate-ruleset self-tests must pass");
    }

    #[test]
    fn workspace_data_including_i18n_validates_cleanly() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("workspace root");
        let summary = run(root, false, None).expect("full data/ ruleset + i18n must validate");
        assert!(
            summary.contains("validated"),
            "unexpected summary: {summary}"
        );
    }
}
