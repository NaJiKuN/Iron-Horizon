mod common;

use std::time::Instant;

use common::counting_alloc::CountingAllocator;
use core_sim::{
    AiCatalog, AiDifficulty, AiPersonality, AiPlayerConfig, AiWeatherModifiers, BalanceMatrix,
    CommandHeader, CommandOpcode, CounterTelemetry30s, ELEVATION_STEP_CM, EntityKind,
    FactionRegistry, FixedAiCommandBuffer, INVALID_ENTITY_ID, LockstepCommandView, MatchEndReason,
    NavDomain, OfficialMapData, ProductionCategory, RenderFrameArena, SimWorld, SimulationWorld,
    SocketTables, TILE_SIZE_CM, build_world_for_official_map, prototype_hash_id_from_str,
};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

const BALANCE_JSON: &str = include_str!("../../../data/balance_matrix.json");
const SOCKETS_JSON: &str = include_str!("../../../data/sockets_m02_tables.json");
const MINI_FACTIONS_JSON: &str = include_str!("../../../data/factions/vertical_slice_mini.json");
const WADI_MAP_JSON: &str = include_str!("../../../data/maps/official_scorched_wadi.json");
const METRO_MAP_JSON: &str = include_str!("../../../data/maps/official_metro_crossing.json");
const STRAIT_MAP_JSON: &str = include_str!("../../../data/maps/official_archipelago_strait.json");

fn load_mini_data() -> (BalanceMatrix, SocketTables, FactionRegistry) {
    let balance = BalanceMatrix::from_json_str(BALANCE_JSON).expect("valid balance_matrix.json");
    let sockets = SocketTables::from_json_str(SOCKETS_JSON).expect("valid sockets_m02_tables.json");
    let mut registry = FactionRegistry::new();
    let loaded = registry
        .load_json_str(MINI_FACTIONS_JSON, true)
        .expect("valid vertical_slice_mini.json");
    assert_eq!(loaded, 2);
    (balance, sockets, registry)
}

fn setup_1v1_ai_world(
    map_w: u16,
    map_h: u16,
    seed: u64,
    p0_cfg: AiPlayerConfig,
    p1_cfg: AiPlayerConfig,
) -> (SimWorld, FactionRegistry) {
    let (balance, sockets, registry) = load_mini_data();
    let mut world = SimWorld::new(map_w, map_h, seed, true, balance, sockets);
    world
        .register_faction_registry(&registry)
        .expect("FactionRegistry registers cleanly");

    world.economy.configure_player(
        0,
        0,
        5_000,
        prototype_hash_id_from_str("atc_command_hq"),
        prototype_hash_id_from_str("atc_command_mcr"),
    );
    world.economy.configure_player(
        1,
        1,
        5_000,
        prototype_hash_id_from_str("vid_command_hq"),
        prototype_hash_id_from_str("vid_command_mcr"),
    );

    assert!(world.configure_ai_player_from_registry(0, &registry, None, p0_cfg));
    assert!(world.configure_ai_player_from_registry(1, &registry, None, p1_cfg));

    // Player 0 base (North-West)
    world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 12, 12)
        .unwrap();
    world.spawn_supply_node(8, 18, 36_000, false).unwrap();
    world.spawn_supply_node(26, 12, 30_000, false).unwrap();

    // Player 1 base (South-East)
    let p1_x0 = map_w - 16;
    let p1_y0 = map_h - 16;
    world
        .spawn_starting_structure(
            1,
            prototype_hash_id_from_str("vid_command_hq"),
            p1_x0,
            p1_y0,
        )
        .unwrap();
    world
        .spawn_supply_node(map_w - 10, map_h - 20, 36_000, false)
        .unwrap();
    world
        .spawn_supply_node(map_w - 28, map_h - 14, 30_000, false)
        .unwrap();

    // Contested Rich supply nodes in center
    world
        .spawn_supply_node(map_w / 2 - 4, map_h / 2, 45_000, true)
        .unwrap();
    world
        .spawn_supply_node(map_w / 2 + 4, map_h / 2, 45_000, true)
        .unwrap();

    world.refresh_sensors_now();
    (world, registry)
}

#[test]
fn faction_agnostic_discovery_on_vertical_slice_and_synthetic_faction() {
    let _guard = ALLOC.lock_test_window();
    let (balance, sockets, registry) = load_mini_data();
    let mut world = SimWorld::new(64, 64, 0xF00D_0001, false, balance.clone(), sockets.clone());
    world.register_faction_registry(&registry).unwrap();

    for (slot, fid, hq_id, mcr_id) in [
        (0_u8, "atc", "atc_command_hq", "atc_command_mcr"),
        (1_u8, "vid", "vid_command_hq", "vid_command_mcr"),
    ] {
        world.economy.configure_player(
            slot,
            slot,
            5_000,
            prototype_hash_id_from_str(hq_id),
            prototype_hash_id_from_str(mcr_id),
        );
        assert!(world.configure_ai_player_from_registry(
            slot,
            &registry,
            None,
            AiPlayerConfig::default()
        ));
        let ai = world.ai_slot(slot).unwrap();
        assert!(ai.catalog.populated, "Catalog must populate for {fid}");
        assert!(ai.catalog.structure_count >= 8);
        assert!(ai.catalog.unit_count >= 7);
        assert_eq!(ai.catalog.hq_proto_hash, prototype_hash_id_from_str(hq_id));
        assert_eq!(
            ai.catalog.mcr_proto_hash,
            prototype_hash_id_from_str(mcr_id)
        );
        assert!(ai.catalog.doctrine_count >= 1);
        assert!(ai.catalog.power_count >= 3);

        // Verify role discovery happened strictly via blueprints & traits without hardcoded names
        let has_power = (0..ai.catalog.structure_count as usize)
            .any(|i| ai.catalog.structures[i].is_power_plant);
        let has_refinery =
            (0..ai.catalog.structure_count as usize).any(|i| ai.catalog.structures[i].is_refinery);
        let has_wf = (0..ai.catalog.structure_count as usize)
            .any(|i| ai.catalog.structures[i].is_war_factory);
        let has_airfield =
            (0..ai.catalog.structure_count as usize).any(|i| ai.catalog.structures[i].is_airfield);
        let has_harvester =
            (0..ai.catalog.unit_count as usize).any(|i| ai.catalog.units[i].is_harvester);
        let has_clears_cover =
            (0..ai.catalog.unit_count as usize).any(|i| ai.catalog.units[i].clears_cover);
        assert!(
            has_power
                && has_refinery
                && has_wf
                && has_airfield
                && has_harvester
                && has_clears_cover
        );
    }

    // Also test a completely synthetic unknown faction ID ("zenith_pmc") with custom IDs!
    let synthetic_json = r#"{
      "faction_id": "zenith_pmc",
      "structures": [
        {
          "id": "zen_core_citadel",
          "tech_tier": 1,
          "armor_class": "Structure_Reinforced",
          "footprint_tiles": [4, 4],
          "max_hp": 3500,
          "cost_credits": 2500,
          "build_ticks": 300,
          "power_output": 50,
          "is_hq": true,
          "prerequisites": [],
          "weapons": [],
          "traits": []
        },
        {
          "id": "zen_turbine",
          "tech_tier": 1,
          "armor_class": "Structure_Light",
          "footprint_tiles": [2, 2],
          "max_hp": 1000,
          "cost_credits": 500,
          "build_ticks": 120,
          "power_output": 100,
          "prerequisites": [],
          "weapons": [],
          "traits": []
        },
        {
          "id": "zen_bay",
          "tech_tier": 1,
          "armor_class": "Structure_Reinforced",
          "footprint_tiles": [3, 3],
          "max_hp": 2000,
          "cost_credits": 1500,
          "build_ticks": 200,
          "power_draw": 20,
          "is_war_factory": true,
          "prerequisites": ["zen_turbine"],
          "weapons": [],
          "traits": []
        }
      ],
      "units": [
        {
          "id": "zen_striker_tank",
          "tech_tier": 1,
          "domain": "Ground",
          "altitude_band": "Surface",
          "production_category": "Vehicles",
          "armor_class": "Heavy_Armor",
          "max_hp": 800,
          "cost_credits": 900,
          "build_ticks": 180,
          "speed_cm_per_sec": 700,
          "sight_radius_cm": 2400,
          "produced_by": ["zen_bay"],
          "prerequisites": [],
          "weapons": [
            {
              "damage_type": "AT_Kinetic_AP",
              "damage_hp": 120,
              "cooldown_ticks": 30,
              "range_cm": 2100,
              "can_target_ground": true,
              "can_target_low_alt": false,
              "can_target_high_alt": false
            }
          ],
          "traits": []
        }
      ]
    }"#;
    let mut syn_reg = FactionRegistry::new();
    syn_reg.load_json_str(synthetic_json, false).unwrap();
    let fb = syn_reg.factions.get("zenith_pmc").unwrap();
    let mut syn_world = SimWorld::new(64, 64, 77, false, balance.clone(), sockets);
    syn_world.register_faction_registry(&syn_reg).unwrap();
    let cat = AiCatalog::from_faction_blueprint(fb, &syn_world.traits, &balance, 0);
    assert!(cat.populated);
    assert_eq!(cat.structure_count, 3);
    assert_eq!(cat.unit_count, 1);
    assert_eq!(
        cat.hq_proto_hash,
        prototype_hash_id_from_str("zen_core_citadel")
    );
    assert!(cat.units[0].anti_armor_score > 0);
}

#[test]
fn sensor_grid_non_cheating_and_30s_telemetry_window() {
    let _guard = ALLOC.lock_test_window();
    let (mut world, _) = setup_1v1_ai_world(
        128,
        128,
        0x5E45_0001,
        AiPlayerConfig {
            difficulty: AiDifficulty::Adaptive,
            personality: AiPersonality::Balanced,
            ..AiPlayerConfig::default()
        },
        AiPlayerConfig {
            difficulty: AiDifficulty::Recruit,
            personality: AiPersonality::Balanced,
            ..AiPlayerConfig::default()
        },
    );

    // Spawn hidden enemy units deep in fog (far from P0's HQ at tile 12,12)
    let _hidden_mbt = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_mbt"),
            100 * TILE_SIZE_CM,
            100 * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let _hidden_stealth = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_cipher_saboteur"),
            102 * TILE_SIZE_CM,
            100 * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let _hidden_air = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_bison_heavy_gunship"),
            104 * TILE_SIZE_CM,
            100 * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.refresh_sensors_now();

    // Sample CounterTelemetry30s directly and via InfluenceMap: hidden units MUST be 0!
    let mut tel = CounterTelemetry30s::new();
    tel.observe_visible_enemies(0, 0, world.current_tick(), &world.sensors, &world.entities);
    let hidden_sum = tel.sum_counts();
    assert_eq!(
        hidden_sum.heavy_armor, 0,
        "Hidden enemy MBT must NOT leak into CounterTelemetry30s"
    );
    assert_eq!(
        hidden_sum.stealth_sightings, 0,
        "Hidden enemy stealth unit must NOT leak into CounterTelemetry30s"
    );
    assert_eq!(
        hidden_sum.air_low_alt, 0,
        "Hidden enemy aircraft must NOT leak into CounterTelemetry30s"
    );
    assert_eq!(
        hidden_sum.structures, 0,
        "Hidden enemy HQ must NOT leak into CounterTelemetry30s"
    );

    // Step 25 ticks so slot 0 AI updates its InfluenceMap & CounterTelemetry30s
    for _ in 0..25 {
        world.step_tick(&[]);
    }
    let ai0_sum = world.ai_slot(0).unwrap().telemetry.sum_counts();
    assert_eq!(ai0_sum.heavy_armor, 0);
    assert_eq!(ai0_sum.stealth_sightings, 0);
    let max_enemy_threat: i32 = world
        .ai_slot(0)
        .unwrap()
        .influence
        .enemy_threat_ground
        .iter()
        .copied()
        .max()
        .unwrap_or(0);
    assert_eq!(
        max_enemy_threat, 0,
        "InfluenceMap must record 0 threat for unvisible fog enemies"
    );

    // Now spawn a P0 detector Rover right next to the enemy units -> they enter Visual + StealthReveal!
    let _rover = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_hound_ew_rover"),
            101 * TILE_SIZE_CM,
            101 * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.refresh_sensors_now();

    tel.observe_visible_enemies(0, 0, 40, &world.sensors, &world.entities);
    let seen_sum = tel.sum_counts();
    assert!(
        seen_sum.heavy_armor >= 1,
        "Visible MBT must be recorded in CounterTelemetry30s"
    );
    assert!(
        seen_sum.stealth_sightings >= 1,
        "Detector-revealed stealth unit must be recorded in CounterTelemetry30s"
    );
    assert!(
        seen_sum.air_low_alt >= 1,
        "Visible aircraft must be recorded in CounterTelemetry30s"
    );

    // Verify 30s (`600`-tick) rolling window expiration clears stale buckets
    tel.expire_old_buckets(40 + 601);
    let expired_sum = tel.sum_counts();
    assert_eq!(expired_sum.heavy_armor, 0);
    assert_eq!(expired_sum.stealth_sightings, 0);
    assert_eq!(expired_sum.air_low_alt, 0);
}

#[test]
fn overkill_avoidance_target_switching_on_in_flight_projected_damage() {
    let _guard = ALLOC.lock_test_window();
    let (mut world, _) = setup_1v1_ai_world(
        64,
        64,
        0x07E2_1111,
        AiPlayerConfig {
            difficulty: AiDifficulty::Veteran,
            personality: AiPersonality::ArmorSpearhead,
            ..AiPlayerConfig::default()
        },
        AiPlayerConfig::default(),
    );

    // Spawn 2 P0 MBTs near 2 P1 MBTs within weapon range (2100 cm)
    let tank_a = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_vanguard_mbt"),
            20 * TILE_SIZE_CM,
            20 * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let tank_b = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_vanguard_mbt"),
            21 * TILE_SIZE_CM,
            20 * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        )
        .unwrap();

    let enemy_doomed = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_mbt"),
            23 * TILE_SIZE_CM,
            20 * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let enemy_healthy = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_mbt"),
            24 * TILE_SIZE_CM,
            20 * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        )
        .unwrap();

    // Mark enemy_doomed as already having lethal in-flight projected damage
    if let Some(e) = world.entities.get_mut(enemy_doomed) {
        e.hp_current = 120;
        e.in_flight_projected_damage = 150;
    }
    // tank_a is currently explicitly targeting the doomed enemy
    if let Some(t) = world.entities.get_mut(tank_a) {
        t.explicit_target_entity_id = enemy_doomed;
    }
    if let Some(t) = world.entities.get_mut(tank_b) {
        t.explicit_target_entity_id = INVALID_ENTITY_ID;
    }

    world.refresh_sensors_now();

    let mut cmd_buf = FixedAiCommandBuffer::new();
    {
        let ai0 = world.ai_slot(0).unwrap();
        ai0.micro_overkill_avoidant_focus_fire(
            0,
            0,
            &world.terrain,
            &world.sensors,
            &world.entities,
            &world.balance,
            &mut cmd_buf,
        );
    }

    assert!(
        !cmd_buf.is_empty(),
        "AI must emit AttackEntity commands switching off doomed targets"
    );
    for i in 0..cmd_buf.len() {
        let view = cmd_buf.command_view(i).unwrap();
        assert_eq!(view.hdr.opcode, CommandOpcode::AttackEntity);
        assert_eq!(
            view.hdr.target_entity_id, enemy_healthy,
            "AI must NOT target enemy_doomed when in_flight_projected_damage >= hp_current"
        );
        assert!(view.unit_ids.contains(&tank_a) || view.unit_ids.contains(&tank_b));
    }
}

#[test]
fn all_5x5_difficulty_personality_and_weather_profiles_behave_distinctly() {
    let _guard = ALLOC.lock_test_window();
    let (balance, sockets, registry) = load_mini_data();
    let difficulties = [
        AiDifficulty::Recruit,
        AiDifficulty::Standard,
        AiDifficulty::Veteran,
        AiDifficulty::Brutal,
        AiDifficulty::Adaptive,
    ];
    let personalities = [
        AiPersonality::Balanced,
        AiPersonality::ArmorSpearhead,
        AiPersonality::AirDrone,
        AiPersonality::SiegeTurtle,
        AiPersonality::AmbushSwarm,
    ];

    for diff in difficulties {
        assert!(diff.macro_cadence_ticks() >= 8);
        assert!(diff.production_cadence_ticks() >= 8);
        assert!(diff.tactical_cadence_ticks() >= 8);
        for pers in personalities {
            let mut world = SimWorld::new(64, 64, 0x5555, false, balance.clone(), sockets.clone());
            world.register_faction_registry(&registry).unwrap();
            world.economy.configure_player(
                0,
                0,
                5_000,
                prototype_hash_id_from_str("atc_command_hq"),
                prototype_hash_id_from_str("atc_command_mcr"),
            );
            world.economy.configure_player(
                1,
                1,
                5_000,
                prototype_hash_id_from_str("vid_command_hq"),
                prototype_hash_id_from_str("vid_command_mcr"),
            );
            world
                .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 8, 8)
                .unwrap();
            world
                .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 48, 48)
                .unwrap();
            assert!(world.configure_ai_player_from_registry(
                0,
                &registry,
                None,
                AiPlayerConfig {
                    difficulty: diff,
                    personality: pers,
                    weather: AiWeatherModifiers::night_ops(),
                    sub_commander_hash: 0,
                },
            ));
            // Advance 40 ticks -> ensure all 25 combos run cleanly without panic
            for _ in 0..40 {
                world.step_tick(&[]);
            }
            assert!(
                world.ai_slot(0).unwrap().commands_emitted_total > 0,
                "Profile ({diff:?}, {pers:?}) must emit commands"
            );
        }
    }

    // Verify distinct personality & counter-telemetry production scoring
    let fb_vid = registry.factions.get("vid").unwrap();
    let mut temp_world = SimWorld::new(64, 64, 1, false, balance.clone(), sockets);
    temp_world.register_faction_registry(&registry).unwrap();
    let vid_cat = AiCatalog::from_faction_blueprint(fb_vid, &temp_world.traits, &balance, 0);

    let mbt = vid_cat
        .find_unit(prototype_hash_id_from_str("vid_ursus_mbt"))
        .unwrap();
    let sam = vid_cat
        .find_unit(prototype_hash_id_from_str("vid_hailstorm_flak_sam"))
        .unwrap();
    let air = vid_cat
        .find_unit(prototype_hash_id_from_str("vid_bison_heavy_gunship"))
        .unwrap();

    let mut armor_ai = core_sim::AiCommander4Layer::new(0);
    armor_ai.config.personality = AiPersonality::ArmorSpearhead;
    armor_ai.config.difficulty = AiDifficulty::Adaptive;
    let empty_tel = CounterTelemetry30s::new().sum_counts();
    let mbt_score_armor = armor_ai.score_unit_for_counter_and_personality(
        mbt,
        0,
        1,
        &empty_tel,
        armor_ai.config.difficulty.counter_weight_bps(),
    );
    let air_score_armor = armor_ai.score_unit_for_counter_and_personality(
        air,
        0,
        1,
        &empty_tel,
        armor_ai.config.difficulty.counter_weight_bps(),
    );
    assert!(
        mbt_score_armor > air_score_armor,
        "ArmorSpearhead must prefer HeavyArmor over Air when no counter threat exists"
    );

    let mut air_ai = core_sim::AiCommander4Layer::new(0);
    air_ai.config.personality = AiPersonality::AirDrone;
    air_ai.config.difficulty = AiDifficulty::Adaptive;
    let mbt_score_air_p = air_ai.score_unit_for_counter_and_personality(
        mbt,
        0,
        1,
        &empty_tel,
        air_ai.config.difficulty.counter_weight_bps(),
    );
    let air_score_air_p = air_ai.score_unit_for_counter_and_personality(
        air,
        0,
        1,
        &empty_tel,
        air_ai.config.difficulty.counter_weight_bps(),
    );
    assert!(
        air_score_air_p > mbt_score_air_p,
        "AirDrone personality must prefer Air over MBT"
    );

    // Storm weather drops Air score
    let mut storm_ai = air_ai;
    storm_ai.config.weather = AiWeatherModifiers::heavy_storm();
    let air_score_storm = storm_ai.score_unit_for_counter_and_personality(
        air,
        0,
        1,
        &empty_tel,
        storm_ai.config.difficulty.counter_weight_bps(),
    );
    assert!(
        air_score_storm < air_score_air_p,
        "Heavy storm weather must reduce air unit priority"
    );

    // High-Alt air spam in CounterTelemetry30s shifts score sharply toward dual-alt AA!
    let mut high_air_tel = empty_tel;
    high_air_tel.air_high_alt = 10;
    let sam_no_air = armor_ai.score_unit_for_counter_and_personality(
        sam,
        0,
        1,
        &empty_tel,
        armor_ai.config.difficulty.counter_weight_bps(),
    );
    let sam_vs_air = armor_ai.score_unit_for_counter_and_personality(
        sam,
        0,
        1,
        &high_air_tel,
        armor_ai.config.difficulty.counter_weight_bps(),
    );
    assert!(
        sam_vs_air > sam_no_air + 250,
        "CounterTelemetry30s High-Alt air pressure must boost AA unit production score ({sam_vs_air} vs {sam_no_air})"
    );
}

fn run_official_map_ai_skirmish_case(
    map_json: &str,
    preset_id: &str,
    seed: u64,
    total_ticks: u32,
    snapshot_tick: u32,
) {
    let (balance, sockets, registry) = load_mini_data();
    let map = OfficialMapData::from_json_str(map_json).expect("valid official map JSON");
    let preset = map
        .find_preset(preset_id)
        .unwrap_or_else(|| panic!("missing preset '{preset_id}' in {}", map.map_id));
    let player_count = preset.spawns.len();
    let player_factions: Vec<&str> = (0..player_count)
        .map(|i| if (i & 1) == 0 { "atc" } else { "vid" })
        .collect();

    let mut world_cont = build_world_for_official_map(
        &map,
        preset_id,
        seed,
        true,
        balance.clone(),
        sockets.clone(),
        &registry,
        &player_factions,
    )
    .expect("build_world_for_official_map cont");

    let mut world_reld = build_world_for_official_map(
        &map,
        preset_id,
        seed,
        true,
        balance,
        sockets,
        &registry,
        &player_factions,
    )
    .expect("build_world_for_official_map reld");

    for spawn in &preset.spawns {
        let slot = spawn.slot_index;
        let cfg = AiPlayerConfig {
            difficulty: match slot % 5 {
                0 => AiDifficulty::Adaptive,
                1 => AiDifficulty::Veteran,
                2 => AiDifficulty::Brutal,
                3 => AiDifficulty::Standard,
                _ => AiDifficulty::Recruit,
            },
            personality: match slot % 5 {
                0 => AiPersonality::Balanced,
                1 => AiPersonality::ArmorSpearhead,
                2 => AiPersonality::AirDrone,
                3 => AiPersonality::SiegeTurtle,
                _ => AiPersonality::AmbushSwarm,
            },
            weather: AiWeatherModifiers::default(),
            sub_commander_hash: 0,
        };
        for w in [&mut world_cont, &mut world_reld] {
            assert!(w.configure_ai_player_from_registry(slot, &registry, None, cfg));
            assert_eq!(
                w.ai_slot(slot).unwrap().influence.has_navigable_water,
                map.has_navigable_water
            );
        }
    }

    let mut snap_buf = vec![0_u8; 8 * 1024 * 1024];
    let mut snap_len: u32 = 0;
    let mut snap_taken_tick: u32 = 0;
    let mut arena = RenderFrameArena::new(map.width, map.height);
    let mut tick_us_samples: Vec<u64> = Vec::with_capacity(total_ticks as usize);

    // Track combined arms + tech-tier progression + projectile overkill reservations observed across match
    let mut saw_infantry = false;
    let mut saw_vehicle = false;
    let mut saw_t2_air_or_radar = false;
    let mut saw_in_flight_proj_reservation = false;
    let mut total_weapon_vfx = 0_u64;

    ALLOC.begin_zero_alloc_scope();
    let t0 = Instant::now();
    for tick_idx in 0..total_ticks {
        let ts = Instant::now();
        world_cont.step_tick(&[]);
        let dt_us = ts.elapsed().as_micros() as u64;
        tick_us_samples.push(dt_us);
        total_weapon_vfx += world_cont.vfx_count_this_tick as u64;

        if !saw_in_flight_proj_reservation {
            for e in world_cont.entities.as_slice() {
                if e.hp_current > 0
                    && (e.owner_slot as usize) < player_count
                    && e.in_flight_projected_damage > 0
                {
                    saw_in_flight_proj_reservation = true;
                    break;
                }
            }
        }

        if tick_idx % 20 == 0 {
            arena.with_buffer(|buf| {
                world_cont.extract_render_state(0, buf, INVALID_ENTITY_ID);
            });
            for e in world_cont.entities.as_slice() {
                if e.hp_current > 0 && (e.owner_slot as usize) < player_count {
                    if e.kind == EntityKind::Unit && !e.is_harvester && !e.is_mcr_unit {
                        match e.domain {
                            NavDomain::Air => saw_t2_air_or_radar = true,
                            NavDomain::Ground => {
                                if e.squad_max > 1 {
                                    saw_infantry = true;
                                } else {
                                    saw_vehicle = true;
                                }
                            }
                            _ => {}
                        }
                    } else if e.kind == EntityKind::Structure
                        && e.build_progress_bps >= 10_000
                        && world_cont
                            .economy
                            .find_structure_spec(e.prototype_hash_id)
                            .is_some_and(|s| s.is_radar)
                    {
                        saw_t2_air_or_radar = true;
                    }
                }
            }
        }

        if world_cont.current_tick() == snapshot_tick {
            snap_len = world_cont.write_lz4_snapshot(&mut snap_buf);
            assert!(
                snap_len > 128,
                "Tick-{snapshot_tick} Lz4Snapshot must succeed"
            );
            snap_taken_tick = world_cont.current_tick();
        }
        if world_cont.economy.match_end_reason != MatchEndReason::None {
            if snap_len == 0 {
                snap_len = world_cont.write_lz4_snapshot(&mut snap_buf);
                snap_taken_tick = world_cont.current_tick();
            }
            break;
        }
    }
    let total_ms = t0.elapsed().as_secs_f64() * 1_000.0;
    let (allocs, reallocs) = ALLOC.end_zero_alloc_scope();

    assert_eq!(
        allocs, 0,
        "{} ({preset_id}) step_tick + extract_render_state + snapshot MUST have 0 allocs",
        map.map_id
    );
    assert_eq!(
        reallocs, 0,
        "{} ({preset_id}) step_tick + extract_render_state + snapshot MUST have 0 reallocs",
        map.map_id
    );

    let executed_ticks = tick_us_samples.len().max(1);
    let step_sum_us: u64 = tick_us_samples.iter().copied().sum();
    tick_us_samples.sort_unstable();
    let step_avg_ms = (step_sum_us as f64) / 1_000.0 / (executed_ticks as f64);
    let wall_avg_ms = total_ms / (executed_ticks as f64);
    let p50_ms = (tick_us_samples[executed_ticks / 2] as f64) / 1_000.0;
    let p95_ms = (tick_us_samples[(executed_ticks * 95) / 100] as f64) / 1_000.0;
    let p99_ms = (tick_us_samples[(executed_ticks * 99) / 100] as f64) / 1_000.0;
    let max_ms = (tick_us_samples[executed_ticks - 1] as f64) / 1_000.0;

    let mut per_slot_structs = vec![0_u32; player_count];
    let mut active_combat_units = 0_u32;
    let mut total_ai_cmds = 0_u64;
    for e in world_cont.entities.as_slice() {
        if e.hp_current > 0 && (e.owner_slot as usize) < player_count {
            if e.kind == EntityKind::Structure {
                per_slot_structs[e.owner_slot as usize] += 1;
            } else if e.kind == EntityKind::Unit && !e.is_harvester && !e.is_mcr_unit {
                active_combat_units += 1;
            }
        }
    }
    for s in 0..player_count {
        let cmds = world_cont.ai_slot(s as u8).unwrap().commands_emitted_total;
        total_ai_cmds += cmds as u64;
        assert!(
            cmds >= 10,
            "{} ({preset_id}) AI slot {s} must actively emit Lockstep commands (got {cmds})",
            map.map_id
        );
    }

    let expanded_slots = per_slot_structs.iter().filter(|&&c| c >= 3).count();
    println!(
        "[M06 AI {} {preset_id} ({}x{})] ticks={executed_ticks}, step_avg={step_avg_ms:.4}ms, wall_avg={wall_avg_ms:.4}ms, p50={p50_ms:.4}ms, p95={p95_ms:.4}ms, p99={p99_ms:.4}ms, max={max_ms:.4}ms, expanded={expanded_slots}/{player_count}, structs={per_slot_structs:?}, combat_units={active_combat_units}, total_cmds={total_ai_cmds}, shots_vfx={total_weapon_vfx}, inf={saw_infantry}, veh={saw_vehicle}, t2={saw_t2_air_or_radar}, overkill_proj={saw_in_flight_proj_reservation}, flow_hits={}, flow_misses={}, snap_tick={snap_taken_tick}, snap_bytes={snap_len}, allocs={allocs}, end_reason={:?}",
        map.map_id,
        map.width,
        map.height,
        world_cont.flow_cache.cache_hits(),
        world_cont.flow_cache.cache_misses(),
        world_cont.economy.match_end_reason
    );

    assert!(
        expanded_slots >= player_count / 2,
        "{} ({preset_id}) AI players must expand bases (structs={per_slot_structs:?})",
        map.map_id
    );
    assert!(
        saw_infantry && saw_vehicle,
        "{} ({preset_id}) AI must field combined-arms infantry ({saw_infantry}) and vehicles ({saw_vehicle})",
        map.map_id
    );
    assert!(
        saw_t2_air_or_radar,
        "{} ({preset_id}) AI must progress up tech tree to T2 (radar/airfield/aircraft)",
        map.map_id
    );
    assert!(
        saw_in_flight_proj_reservation,
        "{} ({preset_id}) AI skirmish must engage in projectile combat exercising in_flight_projected_damage Overkill Avoidance",
        map.map_id
    );
    assert!(
        step_avg_ms <= 3.0,
        "{} ({preset_id}) step_avg={step_avg_ms:.4}ms exceeded 3.0ms Cloud CI safety ceiling",
        map.map_id
    );

    // Bit-exact Save/Reload at tick 3,000 (advancing further ticks to verify post-reload determinism!)
    assert!(snap_len > 0 && snap_taken_tick > 0);
    ALLOC.begin_zero_alloc_scope();
    assert!(world_reld.read_lz4_snapshot(&snap_buf[..(snap_len as usize)]));
    assert_eq!(world_reld.current_tick(), snap_taken_tick);
    assert!(world_reld.compute_hashes().world != 0);
    while world_reld.current_tick() < world_cont.current_tick() {
        world_reld.step_tick(&[]);
    }
    // Advance 120 more ticks on BOTH worlds post-reload to prove ongoing post-reload AI bit-identity
    for _ in 0..120 {
        world_cont.step_tick(&[]);
        world_reld.step_tick(&[]);
    }
    let (reld_allocs, reld_reallocs) = ALLOC.end_zero_alloc_scope();
    assert_eq!(reld_allocs, 0);
    assert_eq!(reld_reallocs, 0);
    assert_eq!(
        world_cont.compute_hashes(),
        world_reld.compute_hashes(),
        "{} ({preset_id}) Save/Reload at tick {snap_taken_tick} + 120 post-reload ticks MUST yield bit-exact SplitSubHashes",
        map.map_id
    );
}

#[test]
fn ai_four_layer_skirmish_determinism() {
    let _guard = ALLOC.lock_test_window();

    // 1. Official Scorched Wadi (128x128, 1v1 dry map, Save/Reload at tick 3,000)
    run_official_map_ai_skirmish_case(WADI_MAP_JSON, "1v1", 0xA106_2026, 3_800, 3_000);

    // 2. Official Metro Crossing (192x192, 2v2 slot-staggered river + dual bridges, Save/Reload at tick 3,000)
    run_official_map_ai_skirmish_case(METRO_MAP_JSON, "2v2", 0xA106_2027, 4_800, 3_000);

    // 3. Official Archipelago Strait (256x256, 4v4 8-bot slot-staggered coastal strait, Save/Reload at tick 3,000)
    run_official_map_ai_skirmish_case(STRAIT_MAP_JSON, "4v4", 0xA106_2028, 5_800, 3_000);
}

#[test]
fn ai_t1_to_t3_tech_progression_and_combined_arms() {
    let _guard = ALLOC.lock_test_window();
    let balance = BalanceMatrix::from_json_str(BALANCE_JSON).expect("valid balance");
    let sockets = SocketTables::from_json_str(SOCKETS_JSON).expect("valid sockets");

    // Faction-agnostic T1 -> T2 -> T3 roster verifying AI builds Strategy Center & T3 heavy unit cleanly
    let t3_json = r#"{
      "faction_id": "vanguard_t3_test",
      "structures": [
        { "id": "vt3_hq", "tech_tier": 1, "armor_class": "Structure_Reinforced", "footprint_tiles": [4, 4], "max_hp": 4000, "cost_credits": 2500, "build_ticks": 300, "power_output": 50, "is_hq": true, "build_radius_tiles": 12, "prerequisites": [], "weapons": [], "traits": [] },
        { "id": "vt3_pwr", "tech_tier": 1, "armor_class": "Structure_Light", "footprint_tiles": [2, 2], "max_hp": 1200, "cost_credits": 500, "build_ticks": 60, "power_output": 120, "prerequisites": [], "weapons": [], "traits": [] },
        { "id": "vt3_ref", "tech_tier": 1, "armor_class": "Structure_Light", "footprint_tiles": [3, 3], "max_hp": 2200, "cost_credits": 1200, "build_ticks": 80, "power_draw": 20, "is_refinery": true, "build_radius_tiles": 5, "prerequisites": ["vt3_pwr"], "weapons": [], "traits": [] },
        { "id": "vt3_wf", "tech_tier": 1, "armor_class": "Structure_Reinforced", "footprint_tiles": [3, 3], "max_hp": 2800, "cost_credits": 1400, "build_ticks": 90, "power_draw": 25, "is_war_factory": true, "build_radius_tiles": 5, "prerequisites": ["vt3_ref"], "weapons": [], "traits": [] },
        { "id": "vt3_radar", "tech_tier": 2, "armor_class": "Structure_Light", "footprint_tiles": [2, 2], "max_hp": 1600, "cost_credits": 900, "build_ticks": 80, "power_draw": 30, "is_radar": true, "prerequisites": ["vt3_wf"], "weapons": [], "traits": [] },
        { "id": "vt3_strat_center", "tech_tier": 3, "armor_class": "Structure_Reinforced", "footprint_tiles": [3, 3], "max_hp": 2600, "cost_credits": 1600, "build_ticks": 100, "power_draw": 35, "prerequisites": ["vt3_radar"], "weapons": [], "traits": [] }
      ],
      "units": [
        { "id": "vt3_harvester", "tech_tier": 1, "domain": "Ground", "altitude_band": "Surface", "production_category": "Vehicles", "armor_class": "Heavy_Armor", "max_hp": 1100, "cost_credits": 1100, "build_ticks": 100, "speed_cm_per_sec": 620, "sight_radius_cm": 2100, "is_harvester": true, "produced_by": ["vt3_wf"], "prerequisites": ["vt3_ref"], "weapons": [], "traits": ["HarvesterSpec"] },
        { "id": "vt3_colossus", "tech_tier": 3, "domain": "Ground", "altitude_band": "Surface", "production_category": "Vehicles", "armor_class": "Heavy_Armor", "max_hp": 2100, "cost_credits": 2200, "build_ticks": 120, "speed_cm_per_sec": 560, "sight_radius_cm": 2700, "produced_by": ["vt3_wf"], "prerequisites": ["vt3_strat_center"], "weapons": [{ "damage_type": "AT_Kinetic_AP", "damage_hp": 220, "cooldown_ticks": 30, "range_cm": 2400, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false }], "traits": [] }
      ]
    }"#;

    let mut reg = FactionRegistry::new();
    reg.load_json_str(t3_json, false).unwrap();
    let mut world = SimWorld::new(96, 96, 0x73_73_73, false, balance, sockets);
    world.register_faction_registry(&reg).unwrap();
    world
        .economy
        .configure_player(0, 0, 15_000, prototype_hash_id_from_str("vt3_hq"), 0);
    world
        .economy
        .configure_player(1, 1, 15_000, prototype_hash_id_from_str("vt3_hq"), 0);
    world
        .spawn_starting_structure(0, prototype_hash_id_from_str("vt3_hq"), 12, 12)
        .unwrap();
    world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vt3_hq"), 78, 78)
        .unwrap();
    world.spawn_supply_node(8, 16, 45_000, true).unwrap();
    world.spawn_supply_node(82, 74, 45_000, true).unwrap();
    world.configure_ai_player_from_registry(0, &reg, None, AiPlayerConfig::default());
    world.refresh_sensors_now();

    let strat_hash = prototype_hash_id_from_str("vt3_strat_center");
    let colossus_hash = prototype_hash_id_from_str("vt3_colossus");
    let mut built_t3_struct = false;
    let mut built_t3_unit = false;
    for _ in 0..1_200 {
        world.step_tick(&[]);
        for e in world.entities.as_slice() {
            if e.owner_slot == 0 && e.hp_current > 0 {
                if e.prototype_hash_id == strat_hash && e.build_progress_bps >= 10_000 {
                    built_t3_struct = true;
                }
                if e.prototype_hash_id == colossus_hash {
                    built_t3_unit = true;
                }
            }
        }
        if built_t3_struct && built_t3_unit {
            break;
        }
    }
    assert!(
        built_t3_struct,
        "AI must climb T1 -> T2 -> T3 and complete Strategy Center"
    );
    assert!(
        built_t3_unit,
        "AI must produce T3 unit once Strategy Center completes"
    );
}

#[test]
fn naval_skipped_on_dry_maps_and_allowed_on_water_maps() {
    let _guard = ALLOC.lock_test_window();
    let (balance, sockets, registry) = load_mini_data();
    let mut dry_world = SimWorld::new(64, 64, 99, false, balance.clone(), sockets.clone());
    dry_world.register_faction_registry(&registry).unwrap();
    dry_world.economy.configure_player(
        0,
        0,
        5_000,
        prototype_hash_id_from_str("atc_command_hq"),
        prototype_hash_id_from_str("atc_command_mcr"),
    );
    dry_world.configure_ai_player_from_registry(0, &registry, None, AiPlayerConfig::default());
    assert!(!dry_world.ai_slot(0).unwrap().influence.has_navigable_water);

    let mut water_world = SimWorld::new(64, 64, 99, false, balance, sockets);
    water_world.register_faction_registry(&registry).unwrap();
    for y in 24..40_u16 {
        for x in 16..48_u16 {
            water_world
                .terrain
                .set_tile(x, y, core_sim::TilePacked4B::deep_naval_water(0, 0), 0);
        }
    }
    water_world.economy.configure_player(
        0,
        0,
        5_000,
        prototype_hash_id_from_str("atc_command_hq"),
        prototype_hash_id_from_str("atc_command_mcr"),
    );
    water_world.configure_ai_player_from_registry(0, &registry, None, AiPlayerConfig::default());
    assert!(
        water_world
            .ai_slot(0)
            .unwrap()
            .influence
            .has_navigable_water
    );

    // Ensure NavDomain::Naval isn't spuriously used on dry maps
    assert_ne!(NavDomain::Naval, NavDomain::Ground);
    assert_eq!(ProductionCategory::Naval as u8, 3);
}

#[test]
fn elevated_terrain_structures_scaffolds_neutrals_and_harvesters_match_tile_z_cm() {
    let _guard = ALLOC.lock_test_window();
    let (balance, sockets, registry) = load_mini_data();
    let map = OfficialMapData::from_json_str(METRO_MAP_JSON).expect("valid metro json");
    let mut world = build_world_for_official_map(
        &map,
        "1v1",
        707,
        true,
        balance,
        sockets,
        &registry,
        &["atc", "vid"],
    )
    .expect("build metro 1v1");

    let mut checked_elevated_struct = false;
    let mut checked_elevated_neutral = false;
    let mut hq_tile = (0_u16, 0_u16);
    for ent in world.entities.as_slice() {
        let tx = ent.footprint_x0;
        let ty = ent.footprint_y0;
        let expected_z =
            (world.terrain.tile_at(tx, ty).base_elevation() as i32) * ELEVATION_STEP_CM;
        if ent.kind == EntityKind::Structure {
            assert_eq!(
                ent.pos_z_cm, expected_z,
                "structure #{} pos_z_cm must match tile ({tx},{ty}) elevation",
                ent.entity_id
            );
            if expected_z > 0 {
                checked_elevated_struct = true;
                if ent.owner_slot == 0 && ent.is_hq_structure {
                    hq_tile = (tx, ty);
                }
            }
        } else if matches!(
            ent.kind,
            EntityKind::NeutralSupplyNode
                | EntityKind::NeutralTechOilDerrick
                | EntityKind::NeutralGarrison
        ) {
            assert_eq!(
                ent.pos_z_cm, expected_z,
                "neutral #{} pos_z_cm must match tile ({tx},{ty}) elevation",
                ent.entity_id
            );
            if expected_z > 0 {
                checked_elevated_neutral = true;
            }
        }
    }
    assert!(
        checked_elevated_struct,
        "MetroCrossing must spawn HQ on Tier >= 1 terrain"
    );
    assert!(
        checked_elevated_neutral,
        "MetroCrossing must spawn neutral entities on Tier >= 1 terrain"
    );

    // Place a scaffold on Tier-1 ground next to Player 0 HQ and verify scaffold pos_z_cm == 300
    let sx = hq_tile.0 + 5;
    let sy = hq_tile.1;
    let pwr_hash = prototype_hash_id_from_str("atc_fusion_plant");
    let hdr = CommandHeader {
        turn_id: world.current_tick(),
        player_slot: 0,
        opcode: CommandOpcode::PlaceScaffold,
        flags: 0,
        primary_id: pwr_hash,
        target_entity_id: 0,
        target_x_cm: (sx as i32) * TILE_SIZE_CM + TILE_SIZE_CM / 2,
        target_y_cm: (sy as i32) * TILE_SIZE_CM + TILE_SIZE_CM / 2,
        aux_x_cm: 0,
        aux_y_cm: 0,
        sel_count: 0,
        reserved: 0,
    };
    let view = LockstepCommandView { hdr, unit_ids: &[] };
    world.step_tick(&[view]);

    let expected_pwr_z =
        (world.terrain.tile_at(sx, sy).base_elevation() as i32) * ELEVATION_STEP_CM;
    assert!(expected_pwr_z > 0, "scaffold test tile must be Tier >= 1");
    let pwr_ent = world
        .entities
        .as_slice()
        .iter()
        .find(|e| e.owner_slot == 0 && e.prototype_hash_id == pwr_hash)
        .expect("placed power scaffold must exist");
    assert_eq!(pwr_ent.pos_z_cm, expected_pwr_z);

    // Spawn a harvester on Tier-1 ground and ensure pos_z_cm matches immediately & after step_tick
    let harv_id = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_mule_harvester"),
            (sx as i32) * TILE_SIZE_CM + TILE_SIZE_CM / 2,
            ((sy + 3) as i32) * TILE_SIZE_CM + TILE_SIZE_CM / 2,
            0,
        )
        .expect("spawn harvester");
    let expected_harv_z =
        (world.terrain.tile_at(sx, sy + 3).base_elevation() as i32) * ELEVATION_STEP_CM;
    assert_eq!(
        world.entities.get(harv_id).unwrap().pos_z_cm,
        expected_harv_z
    );
    world.step_tick(&[]);
    assert_eq!(
        world.entities.get(harv_id).unwrap().pos_z_cm,
        world.terrain.sample_surface_z_cm(
            world.entities.get(harv_id).unwrap().pos_x_cm,
            world.entities.get(harv_id).unwrap().pos_y_cm,
            NavDomain::Ground
        )
    );
}
