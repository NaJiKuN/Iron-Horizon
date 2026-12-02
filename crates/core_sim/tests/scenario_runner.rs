mod common {
    pub mod counting_alloc;
}

use common::counting_alloc::CountingAllocator;
use core_sim::data::balance_matrix::BalanceMatrix;
use core_sim::data::faction_registry::{FactionRegistry, prototype_hash_id_from_str};
use core_sim::data::socket_tables::SocketTables;
use core_sim::maps::OfficialMapData;
use core_sim::pathfinding::terrain_grid::{ELEVATION_STEP_CM, TILE_SIZE_CM};
use core_sim::pathfinding::tile_packed::{NavDomain, TileCoord};
use core_sim::scenario::{ScenarioDefinition, boot_scenario_world, hud_control_hash_from_str};
use core_sim::serialization::lz4_snapshot::SnapshotWriter;
use core_sim::serialization::render_state_view::{RenderEntityFlags, RenderFrameArena};
use core_sim::world::economy_production::{MatchEndReason, MatchOutcome};
use core_sim::world::entity::EntityStatusFlags;
use core_sim::world::sim_world::{SimWorld, SimulationWorld};
use wire_protocol::{CommandHeader, CommandOpcode, LockstepCommandView};

#[global_allocator]
static TEST_ALLOCATOR: CountingAllocator = CountingAllocator::new();

const BALANCE_JSON: &str = include_str!("../../../data/balance_matrix.json");
const SOCKETS_JSON: &str = include_str!("../../../data/sockets_m02_tables.json");
const ATC_JSON: &str = include_str!("../../../data/factions/atc.json");
const VID_JSON: &str = include_str!("../../../data/factions/vid.json");
const HFS_JSON: &str = include_str!("../../../data/factions/hfs.json");
const NEUTRAL_JSON: &str = include_str!("../../../data/neutral_and_sub_entities.json");
const POWERS_JSON: &str = include_str!("../../../data/general_powers.json");

const MAP_WADI_JSON: &str = include_str!("../../../data/maps/official_scorched_wadi.json");
const MAP_METRO_JSON: &str = include_str!("../../../data/maps/official_metro_crossing.json");
const MAP_DAM_JSON: &str = include_str!("../../../data/maps/official_highland_hydro_dam.json");
const MAP_STRAIT_JSON: &str = include_str!("../../../data/maps/official_archipelago_strait.json");

const SCENARIO_JSONS: &[(&str, &str)] = &[
    (
        "tutorial_00",
        include_str!("../../../data/scenarios/tutorial_00.json"),
    ),
    (
        "camp_atc_01",
        include_str!("../../../data/scenarios/camp_atc_01.json"),
    ),
    (
        "camp_vid_01",
        include_str!("../../../data/scenarios/camp_vid_01.json"),
    ),
    (
        "camp_hfs_01",
        include_str!("../../../data/scenarios/camp_hfs_01.json"),
    ),
    (
        "chal_air_bastion",
        include_str!("../../../data/scenarios/chal_air_bastion.json"),
    ),
    (
        "chal_iron_juggernaut",
        include_str!("../../../data/scenarios/chal_iron_juggernaut.json"),
    ),
    (
        "chal_swarm_frontier",
        include_str!("../../../data/scenarios/chal_swarm_frontier.json"),
    ),
];

struct TestBundle {
    balance: BalanceMatrix,
    sockets: SocketTables,
    registry: FactionRegistry,
    maps: [OfficialMapData; 4],
}

fn load_bundle() -> TestBundle {
    let balance = BalanceMatrix::from_json_str(BALANCE_JSON).expect("balance_matrix.json");
    let sockets = SocketTables::from_json_str(SOCKETS_JSON).expect("sockets_m02_tables.json");
    let mut registry = FactionRegistry::new();
    registry
        .load_full_canonical_bundle(ATC_JSON, VID_JSON, HFS_JSON, NEUTRAL_JSON, POWERS_JSON)
        .expect("canonical 149-entity bundle");
    let maps = [
        OfficialMapData::from_json_str(MAP_WADI_JSON).expect("scorched_wadi"),
        OfficialMapData::from_json_str(MAP_METRO_JSON).expect("metro_crossing"),
        OfficialMapData::from_json_str(MAP_DAM_JSON).expect("highland_hydro_dam"),
        OfficialMapData::from_json_str(MAP_STRAIT_JSON).expect("archipelago_strait"),
    ];
    TestBundle {
        balance,
        sockets,
        registry,
        maps,
    }
}

fn map_for_id<'a>(maps: &'a [OfficialMapData; 4], map_id: &str) -> &'a OfficialMapData {
    maps.iter()
        .find(|m| m.map_id == map_id)
        .unwrap_or_else(|| panic!("unknown map_id '{map_id}'"))
}

fn find_entity_by_proto(world: &SimWorld, owner_slot: u8, proto_id: &str) -> Option<u32> {
    let h = prototype_hash_id_from_str(proto_id);
    world
        .entities
        .as_slice()
        .iter()
        .find(|e| e.owner_slot == owner_slot && e.hp_current > 0 && e.prototype_hash_id == h)
        .map(|e| e.entity_id)
}

fn find_completed_structure(world: &SimWorld, owner_slot: u8, proto_id: &str) -> Option<u32> {
    let h = prototype_hash_id_from_str(proto_id);
    world
        .entities
        .as_slice()
        .iter()
        .find(|e| {
            e.owner_slot == owner_slot
                && e.hp_current > 0
                && e.prototype_hash_id == h
                && e.is_completed_structure()
        })
        .map(|e| e.entity_id)
}

fn collect_combat_unit_ids(world: &SimWorld, owner_slot: u8) -> Vec<u32> {
    let sent = prototype_hash_id_from_str("atc_sentinel_squad");
    let mbt = prototype_hash_id_from_str("atc_vanguard_mbt");
    world
        .entities
        .as_slice()
        .iter()
        .filter(|e| {
            e.owner_slot == owner_slot
                && e.hp_current > 0
                && (e.prototype_hash_id == sent || e.prototype_hash_id == mbt)
        })
        .map(|e| e.entity_id)
        .collect()
}

#[test]
fn tutorial_00_end_to_end_victory_zero_alloc_and_snapshot_budget() {
    let _guard = TEST_ALLOCATOR.lock_test_window();
    let bundle = load_bundle();
    let scen = ScenarioDefinition::from_json_str(SCENARIO_JSONS[0].1).expect("tutorial_00 parse");
    let map = map_for_id(&bundle.maps, &scen.map_id);
    let mut world = boot_scenario_world(
        &scen,
        map,
        bundle.balance.clone(),
        bundle.sockets.clone(),
        &bundle.registry,
    )
    .expect("boot tutorial_00");

    assert!(
        !world.economy.stalemate.enabled,
        "StalemateDetector must default to disabled in scenarios"
    );
    assert!(world.economy.disable_auto_elimination);
    assert_eq!(
        world.economy.match_outcome_by_slot[0],
        MatchOutcome::Ongoing
    );

    // Pre-allocate RenderFrameArena once at match start (v4.2 contract).
    let mut arena = RenderFrameArena::new(map.width, map.height);
    arena.with_buffer(|buf| world.extract_render_state(0, buf, 0));

    // Tick 0 -> 2: welcome trigger activates btn_mcr & cue 101
    world.step_tick(&[]);
    world.step_tick(&[]);
    assert_eq!(
        world.scenario_hud.highlight_control_hash,
        hud_control_hash_from_str("btn_mcr")
    );
    assert_eq!(world.scenario.last_tac_com_cue_id, 101);

    // Locked prototype check: atc_orbital_uplink is locked in tutorial_00
    let lock_cmd = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: world.tick,
            player_slot: 0,
            opcode: CommandOpcode::PlaceScaffold,
            primary_id: prototype_hash_id_from_str("atc_orbital_uplink"),
            target_x_cm: 18 * TILE_SIZE_CM,
            target_y_cm: 14 * TILE_SIZE_CM,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[lock_cmd]);
    assert!(
        !world.economy.players[0].scaffolds[0].active,
        "locked_prototypes must prevent placing atc_orbital_uplink scaffold"
    );

    // Step 1: Deploy MCR -> HQ
    let mcr_id = find_entity_by_proto(&world, 0, "atc_command_mcr").expect("starting MCR");
    let deploy_cmd = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: world.tick,
            player_slot: 0,
            opcode: CommandOpcode::DeployOrPackMcr,
            primary_id: mcr_id,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[deploy_cmd]);
    for _ in 0..80 {
        if find_completed_structure(&world, 0, "atc_command_hq").is_some() {
            break;
        }
        world.step_tick(&[]);
    }
    assert!(
        find_completed_structure(&world, 0, "atc_command_hq").is_some(),
        "MCR must deploy into atc_command_hq"
    );
    assert_eq!(
        world
            .scenario
            .objective_view_by_id("obj_deploy_mcr")
            .expect("obj_deploy_mcr")
            .state,
        2
    );
    assert_eq!(
        world.scenario_hud.highlight_control_hash,
        hud_control_hash_from_str("btn_pwr")
    );

    // Step 2: Build Power Plant -> Refinery
    let pwr_cmd = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: world.tick,
            player_slot: 0,
            opcode: CommandOpcode::PlaceScaffold,
            primary_id: prototype_hash_id_from_str("atc_fusion_plant"),
            target_x_cm: 8 * TILE_SIZE_CM,
            target_y_cm: 14 * TILE_SIZE_CM,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[pwr_cmd]);
    for _ in 0..400 {
        if find_completed_structure(&world, 0, "atc_fusion_plant").is_some() {
            break;
        }
        world.step_tick(&[]);
    }
    assert_eq!(
        world
            .scenario
            .objective_view_by_id("obj_build_power")
            .expect("obj_build_power")
            .state,
        2
    );
    assert_eq!(
        world.scenario_hud.highlight_control_hash,
        hud_control_hash_from_str("btn_ref")
    );

    let ref_cmd = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: world.tick,
            player_slot: 0,
            opcode: CommandOpcode::PlaceScaffold,
            primary_id: prototype_hash_id_from_str("atc_supply_refinery"),
            target_x_cm: 14 * TILE_SIZE_CM,
            target_y_cm: 20 * TILE_SIZE_CM,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[ref_cmd]);
    for _ in 0..500 {
        if find_completed_structure(&world, 0, "atc_supply_refinery").is_some() {
            break;
        }
        world.step_tick(&[]);
    }
    assert_eq!(
        world
            .scenario
            .objective_view_by_id("obj_build_refinery")
            .expect("obj_build_refinery")
            .state,
        2
    );
    assert_eq!(
        world.scenario_hud.highlight_control_hash,
        hud_control_hash_from_str("btn_bks")
    );

    // Step 3: Build Barracks & train 2 Sentinel squads
    let bks_cmd = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: world.tick,
            player_slot: 0,
            opcode: CommandOpcode::PlaceScaffold,
            primary_id: prototype_hash_id_from_str("atc_infantry_barracks"),
            target_x_cm: 20 * TILE_SIZE_CM,
            target_y_cm: 14 * TILE_SIZE_CM,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[bks_cmd]);
    for _ in 0..400 {
        if find_completed_structure(&world, 0, "atc_infantry_barracks").is_some() {
            break;
        }
        world.step_tick(&[]);
    }
    let bks_id = find_completed_structure(&world, 0, "atc_infantry_barracks").expect("barracks");
    assert_eq!(
        world.scenario_hud.highlight_control_hash,
        hud_control_hash_from_str("btn_inf")
    );
    let q_inf = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: world.tick,
            player_slot: 0,
            opcode: CommandOpcode::EnqueueOrCancelUnit,
            primary_id: prototype_hash_id_from_str("atc_sentinel_squad"),
            target_entity_id: bks_id,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[q_inf, q_inf]);
    for _ in 0..500 {
        if world
            .scenario
            .objective_view_by_id("obj_train_infantry")
            .expect("obj_train_infantry")
            .state
            == 2
        {
            break;
        }
        world.step_tick(&[]);
    }
    assert_eq!(
        world
            .scenario
            .objective_view_by_id("obj_train_infantry")
            .expect("obj_train_infantry")
            .state,
        2
    );
    assert_eq!(
        world.scenario_hud.highlight_control_hash,
        hud_control_hash_from_str("btn_fac")
    );

    // Step 4: Build War Factory & train 2 Vanguard MBTs
    let fac_cmd = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: world.tick,
            player_slot: 0,
            opcode: CommandOpcode::PlaceScaffold,
            primary_id: prototype_hash_id_from_str("atc_war_factory"),
            target_x_cm: 20 * TILE_SIZE_CM,
            target_y_cm: 20 * TILE_SIZE_CM,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[fac_cmd]);
    for _ in 0..600 {
        if find_completed_structure(&world, 0, "atc_war_factory").is_some() {
            break;
        }
        world.step_tick(&[]);
    }
    let fac_id = find_completed_structure(&world, 0, "atc_war_factory").expect("war factory");
    assert_eq!(
        world.scenario_hud.highlight_control_hash,
        hud_control_hash_from_str("btn_mbt")
    );
    let q_mbt = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: world.tick,
            player_slot: 0,
            opcode: CommandOpcode::EnqueueOrCancelUnit,
            primary_id: prototype_hash_id_from_str("atc_vanguard_mbt"),
            target_entity_id: fac_id,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[q_mbt, q_mbt]);
    for _ in 0..900 {
        if world
            .scenario
            .objective_view_by_id("obj_train_vanguards")
            .expect("obj_train_vanguards")
            .state
            == 2
        {
            break;
        }
        world.step_tick(&[]);
    }
    assert_eq!(
        world
            .scenario
            .objective_view_by_id("obj_train_vanguards")
            .expect("obj_train_vanguards")
            .state,
        2
    );
    assert_eq!(
        world.scenario_hud.highlight_control_hash,
        hud_control_hash_from_str("pill_form")
    );

    // Step 5: DrawFormation -> staging waypoint (8400, 8400)
    let unit_ids = collect_combat_unit_ids(&world, 0);
    assert!(unit_ids.len() >= 4, "expected infantry + tanks ready");
    let form_cmd = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: world.tick,
            player_slot: 0,
            opcode: CommandOpcode::DrawFormation,
            target_x_cm: 8_400,
            target_y_cm: 8_400,
            aux_x_cm: 9_600,
            aux_y_cm: 8_400,
            ..CommandHeader::default()
        },
        unit_ids: &unit_ids,
    };
    world.step_tick(&[form_cmd]);
    for _ in 0..600 {
        if world
            .scenario
            .objective_view_by_id("obj_stage_assault")
            .expect("obj_stage_assault")
            .state
            == 2
        {
            break;
        }
        world.step_tick(&[]);
    }
    assert_eq!(
        world
            .scenario
            .objective_view_by_id("obj_stage_assault")
            .expect("obj_stage_assault")
            .state,
        2
    );
    assert_eq!(
        world.scenario_hud.highlight_control_hash,
        hud_control_hash_from_str("btn_amv")
    );
    assert_ne!(world.economy.players[0].unlocked_powers_mask & 1, 0);

    // Step 6: AttackMove toward outpost (12600, 12600), exercising zero-alloc CountingAllocator window
    let unit_ids = collect_combat_unit_ids(&world, 0);
    let amv_cmd = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: world.tick,
            player_slot: 0,
            opcode: CommandOpcode::AttackMove,
            target_x_cm: 12_600,
            target_y_cm: 12_600,
            ..CommandHeader::default()
        },
        unit_ids: &unit_ids,
    };
    world.step_tick(&[amv_cmd]);

    let mut saw_radial_hint = false;
    TEST_ALLOCATOR.begin_zero_alloc_scope();
    for _ in 0..1_200 {
        world.step_tick(&[]);
        arena.with_buffer(|buf| world.extract_render_state(0, buf, 0));
        if world.scenario_hud.highlight_control_hash == hud_control_hash_from_str("radial_wheel") {
            saw_radial_hint = true;
        }
        if world.economy.match_outcome_by_slot[0] == MatchOutcome::Victory {
            break;
        }
    }
    let (allocs, reallocs) = TEST_ALLOCATOR.end_zero_alloc_scope();
    assert_eq!(
        (allocs, reallocs),
        (0, 0),
        "Scenario step_tick + extract_render_state MUST perform 0 heap allocations"
    );

    assert!(
        saw_radial_hint,
        "expected radial_wheel highlight mid-assault"
    );
    assert_eq!(
        world.economy.match_outcome_by_slot[0],
        MatchOutcome::Victory
    );
    assert_eq!(
        world.economy.match_end_reason,
        MatchEndReason::ScenarioObjective
    );
    assert_eq!(world.scenario.last_tac_com_cue_id, 111);
    assert_eq!(world.scenario_hud.highlight_control_hash, 0);

    for oid in [
        "obj_deploy_mcr",
        "obj_build_power",
        "obj_build_refinery",
        "obj_train_infantry",
        "obj_train_vanguards",
        "obj_stage_assault",
        "obj_destroy_outpost",
    ] {
        assert_eq!(
            world
                .scenario
                .objective_view_by_id(oid)
                .unwrap_or_else(|| panic!("missing {oid}"))
                .state,
            2,
            "objective {oid} must reach Completed"
        );
    }

    // Verify dynamic ScenarioRunner snapshot overhead is strictly < 2048 bytes!
    let mut snap_buf = [0_u8; 4096];
    let mut sw = SnapshotWriter::new(&mut snap_buf);
    world
        .scenario
        .write_snapshot(&mut sw)
        .expect("scenario snapshot write");
    let scen_snap_bytes = sw.position();
    assert!(
        scen_snap_bytes > 0 && scen_snap_bytes < 2_048,
        "ScenarioRunner Lz4Snapshot dynamic overhead ({scen_snap_bytes} B) must be < 2048 B"
    );
}

#[test]
fn scenario_runner_exercises_all_10_conditions_and_9_actions() {
    let _guard = TEST_ALLOCATOR.lock_test_window();
    let bundle = load_bundle();
    let map = map_for_id(&bundle.maps, "official_highland_hydro_dam");

    // Probe a clean Victory flow covering all 10 conditions and 9 actions + elevated pos_z_cm + Bit5 + AI cadence + Stalemate opt-in.
    let probe_json = r#"{
        "schema_version": 1,
        "scenario_id": "probe_all_10_9",
        "category": "challenge",
        "title_key": "PROBE_T",
        "briefing_key": "PROBE_B",
        "faction_id": "atc",
        "map_id": "official_highland_hydro_dam",
        "spawn_preset": "1v1",
        "seed": 9999,
        "enable_stalemate_detector": true,
        "auto_elimination": false,
        "initial_camera_focus_cm": [7200, 7200],
        "initial_bridge_states": [
            { "bridge_id": 0, "intact": false }
        ],
        "players": [
            {
                "slot": 0,
                "team_id": 0,
                "faction_id": "atc",
                "starting_credits": 8000,
                "is_ai": false,
                "spawn_hq": true,
                "starting_structures": [
                    { "building_id": "atc_fusion_plant", "tile_x": 16, "tile_y": 28 },
                    { "building_id": "atc_war_factory", "tile_x": 28, "tile_y": 22 },
                    { "building_id": "atc_strategy_center", "tile_x": 28, "tile_y": 30 }
                ],
                "starting_units": [
                    { "unit_id": "atc_vanguard_mbt", "tile_x": 32, "tile_y": 34, "count": 1 }
                ]
            },
            {
                "slot": 1,
                "team_id": 1,
                "faction_id": "vid",
                "starting_credits": 0,
                "is_ai": true,
                "ai_difficulty": "Recruit",
                "ai_personality": "Balanced",
                "spawn_hq": false,
                "starting_structures": [
                    { "building_id": "vid_reactor_core", "tile_x": 54, "tile_y": 54 }
                ]
            }
        ],
        "objectives": [
            { "id": "obj_a", "title_key": "A", "initial_state": "Active", "progress_current": 0, "progress_target": 1 },
            { "id": "obj_b", "title_key": "B", "initial_state": "Hidden", "progress_current": 0, "progress_target": 1 }
        ],
        "triggers": [
            {
                "id": "t_tick_spawn_reveal_audio_hud_ai_power_bridge",
                "once": true,
                "conditions": [
                    { "kind": "TickReached", "tick": 1 },
                    { "kind": "EntityCountAtLeast", "player_slot": 0, "entity_kind": "Structure", "threshold": 4 },
                    { "kind": "CashReached", "player_slot": 0, "amount_credits": 8000 },
                    { "kind": "PowerStateEquals", "player_slot": 0, "power_state": "Normal" }
                ],
                "actions": [
                    {
                        "kind": "SpawnUnits",
                        "player_slot": 0,
                        "unit_id": "atc_sentinel_squad",
                        "tile_x": 2,
                        "tile_y": 2,
                        "count": 1,
                        "discontinuous_teleport": true
                    },
                    {
                        "kind": "RevealZone",
                        "player_slot": 0,
                        "center_x_cm": 16200,
                        "center_y_cm": 16200,
                        "radius_cm": 3000,
                        "duration_ticks": 600
                    },
                    {
                        "kind": "PlayTacComCue",
                        "player_slot": 0,
                        "cue_key": "TACCOM_PROBE",
                        "cue_id": 777,
                        "bus_id": 4
                    },
                    {
                        "kind": "HighlightHudControl",
                        "control_id": "btn_ping"
                    },
                    {
                        "kind": "GrantGeneralPower",
                        "player_slot": 0,
                        "general_power_id": "Field_Repair_Drones",
                        "xp_bonus": 2
                    },
                    {
                        "kind": "SetAiProfile",
                        "player_slot": 1,
                        "ai_difficulty": "Brutal",
                        "ai_personality": "ArmorSpearhead",
                        "enabled": true
                    }
                ]
            },
            {
                "id": "t_bridge_repair",
                "once": true,
                "conditions": [
                    { "kind": "TickReached", "tick": 3 }
                ],
                "actions": [
                    {
                        "kind": "TriggerDamOrBridgeEvent",
                        "target_kind": "Bridge",
                        "target_id": 0,
                        "event": "RepairBridge"
                    },
                    {
                        "kind": "TriggerDamOrBridgeEvent",
                        "target_kind": "Dam",
                        "target_id": 0,
                        "event": "BreachDam"
                    }
                ]
            },
            {
                "id": "t_area_doctrine_unit_bridge_dam",
                "once": true,
                "conditions": [
                    { "kind": "AreaEntered", "player_slot": 0, "center_x_cm": 750, "center_y_cm": 750, "radius_cm": 900, "min_count": 1 },
                    { "kind": "UnitTypeProduced", "player_slot": 0, "unit_id": "atc_sentinel_squad", "count": 1 },
                    { "kind": "DoctrineResearched", "player_slot": 0, "doctrine_id": "Optic_Overdrive" },
                    { "kind": "BridgeOrDamStateChanged", "target_kind": "Dam", "target_id": 0, "expected_state": "Breached" }
                ],
                "actions": [
                    { "kind": "SetObjectiveState", "objective_id": "obj_a", "state": "Completed", "progress_current": 1, "progress_target": 1 },
                    { "kind": "SetObjectiveState", "objective_id": "obj_b", "state": "Active", "progress_current": 0, "progress_target": 1 }
                ]
            },
            {
                "id": "t_enemy_structure_destroyed_win",
                "once": true,
                "conditions": [
                    { "kind": "BuildingDestroyedOrCaptured", "original_owner_slot": 1, "building_id": "vid_reactor_core" },
                    { "kind": "EntityCountBelow", "player_slot": 1, "entity_kind": "Structure", "threshold": 1 }
                ],
                "actions": [
                    { "kind": "SetObjectiveState", "objective_id": "obj_b", "state": "Completed", "progress_current": 1, "progress_target": 1 },
                    { "kind": "EndMatch", "player_slot": 0, "outcome": "Victory", "reason": "ScenarioObjective" }
                ]
            }
        ]
    }"#;

    let scen = ScenarioDefinition::from_json_str(probe_json).expect("probe scenario");
    let mut world = boot_scenario_world(
        &scen,
        map,
        bundle.balance.clone(),
        bundle.sockets.clone(),
        &bundle.registry,
    )
    .expect("boot probe scenario");
    assert!(
        world.economy.stalemate.enabled,
        "explicit enable_stalemate_detector=true must opt in cleanly"
    );

    let mut arena = RenderFrameArena::new(map.width, map.height);
    arena.with_buffer(|buf| world.extract_render_state(0, buf, 0));

    // Step through tick 2 -> first trigger fires at tick 1
    world.step_tick(&[]);
    world.step_tick(&[]);

    assert_eq!(world.scenario.last_tac_com_cue_id, 777);
    assert_eq!(
        world.scenario_hud.highlight_control_hash,
        hud_control_hash_from_str("btn_ping")
    );
    assert_ne!(world.economy.players[0].unlocked_powers_mask & (1 << 1), 0);
    assert_eq!(
        world.ai.slots[1].config.difficulty,
        core_sim::ai::AiDifficulty::Brutal
    );
    assert_eq!(
        world.ai.slots[1].config.personality,
        core_sim::ai::AiPersonality::ArmorSpearhead
    );

    // Check elevated tile pos_z_cm + Bit5 DiscontinuousTeleport on newly spawned squad at (2, 2)!
    let expected_elev_z = (world.terrain.tile_at(2, 2).base_elevation() as i32) * ELEVATION_STEP_CM;
    let squad = world
        .entities
        .as_slice()
        .iter()
        .find(|e| {
            e.owner_slot == 0
                && e.prototype_hash_id == prototype_hash_id_from_str("atc_sentinel_squad")
        })
        .expect("spawned squad");
    assert_eq!(squad.pos_z_cm, expected_elev_z);
    assert_ne!(
        squad.status_flags & EntityStatusFlags::DISCONTINUOUS_TELEPORT,
        0
    );
    let squad_id = squad.entity_id;
    let mut saw_teleport_flag = false;
    arena.with_buffer(|buf| {
        world.extract_render_state(0, buf, 0);
        if let Some(re) = buf.entities.iter().find(|re| re.entity_id == squad_id) {
            saw_teleport_flag = (re.flags & RenderEntityFlags::DISCONTINUOUS_TELEPORT) != 0;
        }
    });
    assert!(
        saw_teleport_flag,
        "RenderEntityPacked must surface Bit5 DiscontinuousTeleport"
    );

    // Enqueue 1 atc_sentinel_squad + start Optic_Overdrive doctrine
    let bks = find_completed_structure(&world, 0, "atc_war_factory").expect("wf");
    // Place barracks quickly or train atc_vanguard_mbt; wait: condition checks UnitTypeProduced(atc_sentinel_squad), so place barracks first!
    let place_bks = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: world.tick,
            player_slot: 0,
            opcode: CommandOpcode::PlaceScaffold,
            primary_id: prototype_hash_id_from_str("atc_infantry_barracks"),
            target_x_cm: 18 * TILE_SIZE_CM,
            target_y_cm: 22 * TILE_SIZE_CM,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    let doc_cmd = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: world.tick,
            player_slot: 0,
            opcode: CommandOpcode::ResearchDoctrine,
            primary_id: prototype_hash_id_from_str("Optic_Overdrive"),
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[place_bks, doc_cmd]);
    let _ = bks;

    for _ in 0..500 {
        if find_completed_structure(&world, 0, "atc_infantry_barracks").is_some() {
            break;
        }
        world.step_tick(&[]);
    }
    let bks_id = find_completed_structure(&world, 0, "atc_infantry_barracks").expect("bks");
    let train_sq = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: world.tick,
            player_slot: 0,
            opcode: CommandOpcode::EnqueueOrCancelUnit,
            primary_id: prototype_hash_id_from_str("atc_sentinel_squad"),
            target_entity_id: bks_id,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[train_sq]);
    for _ in 0..600 {
        if world
            .scenario
            .objective_view_by_id("obj_a")
            .expect("obj_a")
            .state
            == 2
        {
            break;
        }
        world.step_tick(&[]);
    }

    assert!(world.terrain.bridge_spans()[0].is_intact());
    assert_eq!(world.terrain.dam_breach_states()[0].is_breached, 1);
    assert_eq!(
        world
            .scenario
            .objective_view_by_id("obj_a")
            .expect("obj_a")
            .state,
        2,
        "obj_a requires AreaEntered + UnitTypeProduced + DoctrineResearched + BridgeOrDamStateChanged"
    );

    // Destroy enemy vid_reactor_core directly to exercise BuildingDestroyedOrCaptured + EntityCountBelow -> Victory!
    let reactor_id = find_entity_by_proto(&world, 1, "vid_reactor_core").expect("enemy reactor");
    if let Some(r_mut) = world.entities.get_mut(reactor_id) {
        r_mut.hp_current = 0;
    }
    world.step_tick(&[]);
    assert_eq!(
        world.economy.match_outcome_by_slot[0],
        MatchOutcome::Victory
    );
    assert_eq!(world.economy.match_outcome_by_slot[1], MatchOutcome::Defeat);
    assert_eq!(
        world
            .scenario
            .objective_view_by_id("obj_b")
            .expect("obj_b")
            .state,
        2
    );
}

#[test]
fn all_7_official_scenarios_1500_ticks_save_reload_determinism_and_zero_alloc() {
    let _guard = TEST_ALLOCATOR.lock_test_window();
    let bundle = load_bundle();

    for &(scen_name, scen_json) in SCENARIO_JSONS {
        let scen = ScenarioDefinition::from_json_str(scen_json)
            .unwrap_or_else(|e| panic!("failed parsing {scen_name}: {e:?}"));
        let map = map_for_id(&bundle.maps, &scen.map_id);

        let mut world_cont = boot_scenario_world(
            &scen,
            map,
            bundle.balance.clone(),
            bundle.sockets.clone(),
            &bundle.registry,
        )
        .unwrap_or_else(|e| panic!("failed booting {scen_name}: {e:?}"));

        // Verify camp_hfs_01 tunnel_pairs connect over Ground landmass with zero Deep_Naval crossing
        if !scen.tunnel_pairs.is_empty() {
            for tp in &scen.tunnel_pairs {
                let src = TileCoord::new(tp.src_tile_x, tp.src_tile_y);
                let dst = TileCoord::new(tp.dst_tile_x, tp.dst_tile_y);
                assert!(
                    !world_cont
                        .terrain
                        .tile_at(src.x, src.y)
                        .is_deep_naval_only()
                );
                assert!(
                    !world_cont
                        .terrain
                        .tile_at(dst.x, dst.y)
                        .is_deep_naval_only()
                );
                assert!(
                    world_cont
                        .terrain
                        .are_tiles_on_same_island(NavDomain::Ground, src, dst)
                );
                assert!(world_cont.terrain.are_tiles_on_same_landmass(src, dst));
            }
        }

        let mut arena = RenderFrameArena::new(map.width, map.height);

        // Step 0..750 with zero-alloc assertion window on ticks 100..250
        for t in 0..750_u32 {
            if t == 100 {
                TEST_ALLOCATOR.begin_zero_alloc_scope();
            }
            world_cont.step_tick(&[]);
            arena.with_buffer(|buf| world_cont.extract_render_state(0, buf, 0));
            if t == 250 {
                let (allocs, reallocs) = TEST_ALLOCATOR.end_zero_alloc_scope();
                assert_eq!(
                    (allocs, reallocs),
                    (0, 0),
                    "{scen_name} must perform 0 heap allocs in step_tick + extract_render_state"
                );
            }
        }

        // Save Lz4Snapshot at tick 750 into pre-allocated scratch buffer
        let mut snap_buf = vec![0_u8; 4 * 1024 * 1024];
        let snap_len = world_cont.write_lz4_snapshot(&mut snap_buf);
        assert!(snap_len > 0, "{scen_name} write_lz4_snapshot must succeed");

        let mut world_reloaded = boot_scenario_world(
            &scen,
            map,
            bundle.balance.clone(),
            bundle.sockets.clone(),
            &bundle.registry,
        )
        .unwrap_or_else(|e| panic!("failed booting reload world {scen_name}: {e:?}"));
        assert!(
            world_reloaded.read_lz4_snapshot(&snap_buf[..snap_len as usize]),
            "{scen_name} read_lz4_snapshot at tick 750 must match world hash"
        );
        assert_eq!(
            world_cont.compute_hashes(),
            world_reloaded.compute_hashes(),
            "{scen_name} immediate post-reload SplitSubHashes mismatch"
        );

        // Step BOTH continuous and reloaded worlds cleanly 750..1500+
        for _ in 0..755_u32 {
            world_cont.step_tick(&[]);
            world_reloaded.step_tick(&[]);
        }

        assert_eq!(
            world_cont.compute_hashes(),
            world_reloaded.compute_hashes(),
            "{scen_name} continuous vs tick-750-reloaded SplitSubHashes diverged at tick 1505"
        );
    }
}
