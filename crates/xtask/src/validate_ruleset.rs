use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use core_sim::data::balance_matrix::BalanceMatrix;
use core_sim::data::faction_registry::FactionRegistry;
use core_sim::data::pure_int_json::{PureIntJsonValue, parse_pure_int_json};
use core_sim::data::socket_tables::SocketTables;

const PURE_INT_UNIT_SUFFIXES: &[&str] = &["_bps", "_cm", "_cm_per_sec", "_ticks", "_px", "_cdeg"];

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
    let mut asset_manifest_doc: Option<PureIntJsonValue> = None;

    for (rel_path, full_path) in &json_files {
        let raw = fs::read_to_string(full_path)
            .map_err(|e| format!("failed to read {}: {e}", full_path.display()))?;
        if let Err(err) = validate_ruleset_json_document(rel_path, &raw) {
            errors.push(err);
            continue;
        }
        if matches!(
            rel_path.as_str(),
            "data/factions/atc.json" | "data/factions/vid.json" | "data/factions/hfs.json"
        ) {
            seen_canonical_factions.insert(rel_path.clone());
            if let Err(e) = full_faction_registry.load_json_str(&raw, true) {
                errors.push(format!(
                    "'{rel_path}' failed full-faction registry load: {e:?}"
                ));
            }
        } else if rel_path == "data/neutral_and_sub_entities.json" {
            seen_neutral_sub = true;
            if let Err(e) = full_faction_registry.load_neutral_and_sub_entities_str(&raw) {
                errors.push(format!(
                    "'{rel_path}' failed neutral/sub-entity registry load: {e:?}"
                ));
            }
        } else if rel_path == "data/general_powers.json" {
            seen_general_powers = true;
            if let Err(e) = full_faction_registry.load_general_powers_str(&raw) {
                errors.push(format!(
                    "'{rel_path}' failed general_powers registry load: {e:?}"
                ));
            }
        } else if rel_path == "data/asset_manifest.json"
            && let Ok(doc) = parse_pure_int_json(&raw)
        {
            asset_manifest_doc = Some(doc);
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

pub fn validate_ruleset_json_document(rel_path: &str, raw: &str) -> Result<(), String> {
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
    }

    Ok(())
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
    ];

    for (probe_name, rel_path, bad_json) in invalid_probes {
        if validate_ruleset_json_document(rel_path, bad_json).is_ok() {
            return Err(format!(
                "validate-ruleset self-test probe '{probe_name}' FAILED to reject `{bad_json}`"
            ));
        }
    }

    Ok(format!(
        "all {} synthetic float/schema/balance/counter-pillar violation probes deterministically rejected",
        invalid_probes.len()
    ))
}
