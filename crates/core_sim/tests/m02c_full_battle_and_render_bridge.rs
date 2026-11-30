mod common;

use std::time::Instant;

use common::counting_alloc::CountingAllocator;
use core_sim::{
    AircraftFlightState, ArmorClass, BalanceMatrix, BallisticsTickReport, CommandHeader,
    CommandOpcode, EntityKind, EntityState, EntityStatusFlags, FOW_R8_UNEXPLORED, FOW_R8_VISIBLE,
    FactionRegistry, FireWeaponParams, INVALID_ENTITY_ID, LockstepCommandView, MatchEndReason,
    MatchOutcome, PassabilityBits, PowerGridTier, ProductionCategory, RenderEntityFlags,
    RenderFrameArena, ScenarioObjectiveView, SimWorld, SimulationWorld, SocketTables, TILE_SIZE_CM,
    prototype_hash_id_from_str,
};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

const BALANCE_JSON: &str = include_str!("../../../data/balance_matrix.json");
const SOCKETS_JSON: &str = include_str!("../../../data/sockets_m02_tables.json");
const MINI_FACTIONS_JSON: &str = include_str!("../../../data/factions/vertical_slice_mini.json");

fn build_mini_world(
    map_w: u16,
    map_h: u16,
    seed: u64,
    enable_stalemate: bool,
) -> (SimWorld, FactionRegistry) {
    let balance = BalanceMatrix::from_json_str(BALANCE_JSON).expect("valid balance_matrix.json");
    let sockets = SocketTables::from_json_str(SOCKETS_JSON).expect("valid sockets_m02_tables.json");
    let mut registry = FactionRegistry::new();
    let loaded = registry
        .load_json_str(MINI_FACTIONS_JSON, true)
        .expect("valid vertical_slice_mini.json with all 5 counter pillars");
    assert_eq!(loaded, 2);

    let mut world = SimWorld::new(map_w, map_h, seed, enable_stalemate, balance, sockets);
    world
        .register_faction_registry(&registry)
        .expect("TraitRegistry & Economy registration succeeds");
    world.set_player_default_airdrop_infantry(0, prototype_hash_id_from_str("atc_sentinel_squad"));
    world.set_player_default_airdrop_infantry(1, prototype_hash_id_from_str("vid_shock_guards"));

    world.economy.configure_player(
        0,
        0,
        10_000,
        prototype_hash_id_from_str("atc_command_hq"),
        prototype_hash_id_from_str("atc_command_mcr"),
    );
    world.economy.configure_player(
        1,
        1,
        10_000,
        prototype_hash_id_from_str("vid_command_hq"),
        prototype_hash_id_from_str("vid_command_mcr"),
    );

    (world, registry)
}

#[test]
fn visibility_gate_and_ghost_footprint() {
    let _guard = ALLOC.lock_test_window();
    let (mut world, _) = build_mini_world(64, 64, 0xA11C_E001, false);

    let p0_hq = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 4, 4)
        .unwrap();
    let _p1_hq = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 52, 52)
        .unwrap();
    let p0_tank = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_vanguard_mbt"),
            3_000,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let p1_hidden_tank = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_mbt"),
            15_000,
            15_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let p1_refinery = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_supply_refinery"), 36, 36)
        .unwrap();

    world.refresh_sensors_now();

    // 1. Attacking unscouted enemy unit or unscouted enemy structure outside (Visual | Radar) is rejected as NoOp.
    let sel_tank = [p0_tank];
    for hidden_target in [p1_hidden_tank, p1_refinery] {
        let cmd = LockstepCommandView {
            hdr: CommandHeader {
                turn_id: 0,
                player_slot: 0,
                opcode: CommandOpcode::AttackEntity,
                target_entity_id: hidden_target,
                sel_count: 1,
                ..CommandHeader::default()
            },
            unit_ids: &sel_tank,
        };
        world.step_tick(&[cmd]);
        let tank_ent = world.entities.get(p0_tank).unwrap();
        assert_eq!(tank_ent.explicit_target_entity_id, INVALID_ENTITY_ID);
        assert_eq!(tank_ent.ghost_target_entity_id, INVALID_ENTITY_ID);
    }

    // Spawn hidden enemy projectile deep inside fog and verify extract_render_state leaks 0 hidden entities/projectiles/inspector data.
    let power_tiers_norm = [PowerGridTier::Normal; 8];
    let mut rep = BallisticsTickReport::default();
    assert!(world.ballistics.fire_weapon(
        FireWeaponParams {
            shooter_id: p1_hidden_tank,
            weapon_slot_index: 0,
            target_entity_id: INVALID_ENTITY_ID,
            target_x_cm: 14_400,
            target_y_cm: 14_400,
            target_z_cm: 0,
            is_attack_ground: true,
            is_superweapon_or_self_detonate: false,
        },
        &power_tiers_norm,
        &world.terrain,
        &world.sensors,
        &world.balance,
        &mut world.entities,
        &mut rep,
    ));

    let mut arena = RenderFrameArena::new(64, 64);
    arena.with_buffer(|buf| {
        world.extract_render_state(0, buf, p1_hidden_tank);
        assert_eq!(buf.hud.selected_entity.entity_id, INVALID_ENTITY_ID);
        assert_eq!(buf.projectile_count, 0);
        for ent in buf.entities.iter().take(buf.visible_entity_count as usize) {
            assert_ne!(ent.entity_id, p1_hidden_tank);
            assert_ne!(ent.entity_id, p1_refinery);
        }
    });

    // 2. Scout p1_refinery briefly with a Rover -> Frozen Ghost captured -> move scout away -> P1 sells refinery in fog.
    let scout = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_hound_ew_rover"),
            36 * TILE_SIZE_CM,
            34 * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.refresh_sensors_now();

    // Move scout back to base and refresh sensors so tile (36,36) returns to Explored Shroud (not live Visual).
    if let Some(s_mut) = world.entities.get_mut(scout) {
        s_mut.pos_x_cm = 1_800;
        s_mut.pos_y_cm = 1_800;
    }
    world.refresh_sensors_now();

    // P1 sells the scouted refinery in fog.
    let sell_cmd = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 2,
            player_slot: 1,
            opcode: CommandOpcode::SellStructure,
            primary_id: p1_refinery,
            target_entity_id: p1_refinery,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[sell_cmd]);
    assert!(world.entities.get(p1_refinery).is_none());

    // P0 STILL sees the Frozen Ghost in Shroud (zero fog leak that P1 sold it!)
    arena.with_buffer(|buf| {
        world.extract_render_state(0, buf, p0_hq);
        let ghost_found = (0..(buf.visible_entity_count as usize)).any(|i| {
            buf.entities[i].entity_id == p1_refinery
                && (buf.entities[i].flags & RenderEntityFlags::FROZEN_GHOST) != 0
        });
        assert!(
            ghost_found,
            "Frozen Ghost must persist until Visual re-scouts tile"
        );
        assert_eq!(buf.hud.selected_entity.entity_id, p0_hq);
    });

    // Attacking the Frozen Ghost routes to CmdAttackGhostFootprint (marching toward footprint without leaking sale).
    let atk_ghost_cmd = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 3,
            player_slot: 0,
            opcode: CommandOpcode::AttackEntity,
            target_entity_id: p1_refinery,
            sel_count: 1,
            ..CommandHeader::default()
        },
        unit_ids: &sel_tank,
    };
    world.step_tick(&[atk_ghost_cmd]);
    let tank_after = world.entities.get(p0_tank).unwrap();
    assert_eq!(tank_after.ghost_target_entity_id, p1_refinery);
    assert_eq!(tank_after.explicit_target_entity_id, INVALID_ENTITY_ID);
}

#[test]
fn extract_render_state_zero_heap_alloc() {
    let _guard = ALLOC.lock_test_window();
    let (mut world, _) = build_mini_world(64, 64, 0xB22C_E002, true);

    let p0_hq = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 4, 4)
        .unwrap();
    let _p0_pwr = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_fusion_plant"), 10, 4)
        .unwrap();
    let p0_wf = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_war_factory"), 10, 10)
        .unwrap();
    let _p1_hq = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 48, 48)
        .unwrap();

    // Mark an enemy superweapon structure so hud.superweapons[] is populated too.
    let sw_hash = prototype_hash_id_from_str("vid_tremor_siege_salvo");
    let mut sw_spec = world
        .economy
        .find_structure_spec(prototype_hash_id_from_str("vid_command_hq"))
        .unwrap();
    sw_spec.prototype_hash_id = sw_hash;
    sw_spec.is_hq = false;
    sw_spec.is_superweapon = true;
    world.economy.register_structure_spec(sw_spec);
    let _p1_sw = world.spawn_starting_structure(1, sw_hash, 42, 48).unwrap();

    let p0_tank = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_vanguard_mbt"),
            4_200,
            4_200,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let _p1_front_tank = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_mbt"),
            5_700,
            4_200,
            INVALID_ENTITY_ID,
        )
        .unwrap();

    // Grant XP point, unlock + cast AirborneDrop (sets Bit5: DiscontinuousTeleport + spawns VFX/Audio!),
    // enqueue unit in War Factory, set rally point, issue Move order + TacticalPing, and configure ScenarioHudState.
    world.economy.players[0].commander_xp_points = 3;
    world.scenario_hud.active_scenario_hash = 0x1234_5678;
    world.scenario_hud.objective_count = 1;
    world.scenario_hud.objectives[0] = ScenarioObjectiveView {
        objective_hash_id: 0xABCD_0001,
        state: 1,
        is_bonus: 0,
        progress_current: 2,
        progress_target: 5,
        reserved: 0,
    };

    let sel_tank = [p0_tank];
    let setup_cmds = [
        LockstepCommandView {
            hdr: CommandHeader {
                turn_id: 0,
                player_slot: 0,
                opcode: CommandOpcode::UnlockGeneralPower,
                primary_id: 4, // AirborneDrop
                ..CommandHeader::default()
            },
            unit_ids: &[],
        },
        LockstepCommandView {
            hdr: CommandHeader {
                turn_id: 0,
                player_slot: 0,
                opcode: CommandOpcode::CastGeneralPower,
                primary_id: 4,
                target_x_cm: 3_600,
                target_y_cm: 3_600,
                ..CommandHeader::default()
            },
            unit_ids: &[],
        },
        LockstepCommandView {
            hdr: CommandHeader {
                turn_id: 0,
                player_slot: 0,
                opcode: CommandOpcode::EnqueueOrCancelUnit,
                primary_id: prototype_hash_id_from_str("atc_vanguard_mbt"),
                target_entity_id: p0_wf,
                ..CommandHeader::default()
            },
            unit_ids: &[],
        },
        LockstepCommandView {
            hdr: CommandHeader {
                turn_id: 0,
                player_slot: 0,
                opcode: CommandOpcode::SetRallyPoint,
                flags: 2, // per-building override
                primary_id: p0_wf,
                target_x_cm: 5_100,
                target_y_cm: 5_100,
                ..CommandHeader::default()
            },
            unit_ids: &[],
        },
        LockstepCommandView {
            hdr: CommandHeader {
                turn_id: 0,
                player_slot: 0,
                opcode: CommandOpcode::Move,
                target_x_cm: 5_100,
                target_y_cm: 4_200,
                sel_count: 1,
                ..CommandHeader::default()
            },
            unit_ids: &sel_tank,
        },
        LockstepCommandView {
            hdr: CommandHeader {
                turn_id: 0,
                player_slot: 0,
                opcode: CommandOpcode::TacticalPing,
                flags: 1,
                target_x_cm: 4_800,
                target_y_cm: 4_800,
                ..CommandHeader::default()
            },
            unit_ids: &[],
        },
    ];
    world.step_tick(&setup_cmds);

    // Spawn a visible projectile in P0's sight so projectiles[] slice is also > 0 on the capture tick.
    if let Some(t_mut) = world.entities.get_mut(p0_tank) {
        t_mut.native_weapons[0].cooldown_remaining_ticks = 0;
    }
    let power_tiers_norm = [PowerGridTier::Normal; 8];
    let mut rep = BallisticsTickReport::default();
    assert!(world.ballistics.fire_weapon(
        FireWeaponParams {
            shooter_id: p0_tank,
            weapon_slot_index: 0,
            target_entity_id: INVALID_ENTITY_ID,
            target_x_cm: 5_700,
            target_y_cm: 4_200,
            target_z_cm: 0,
            is_attack_ground: true,
            is_superweapon_or_self_detonate: false,
        },
        &power_tiers_norm,
        &world.terrain,
        &world.sensors,
        &world.balance,
        &mut world.entities,
        &mut rep,
    ));

    let mut prev_arena = RenderFrameArena::new(64, 64);
    let mut curr_arena = RenderFrameArena::new(64, 64);
    let mut dirty_chunks = [0_u32; 64];

    // Measure 100 consecutive swaps + extract_render_state + copy_dirty_chunks under CountingAllocator!
    ALLOC.reset();
    for iter in 0..100_u32 {
        core::mem::swap(&mut prev_arena, &mut curr_arena);
        curr_arena.with_buffer(|buf| {
            world.extract_render_state(0, buf, p0_tank);
            if iter == 99 {
                assert_eq!(buf.fow_width, 64);
                assert_eq!(buf.fow_height, 64);
                assert!(buf.visible_entity_count >= 5 && buf.visible_entity_count <= 1024);
                assert!(buf.projectile_count >= 1 && buf.projectile_count <= 384);
                assert!(buf.radar_blip_count >= 5 && buf.radar_blip_count <= 600);
                assert!(buf.vfx_event_count >= 1 && buf.vfx_event_count <= 512);
                assert!(buf.audio_event_count >= 1 && buf.audio_event_count <= 128);
                assert!(buf.production_queue_count >= 1 && buf.production_queue_count <= 32);
                assert!(buf.tactical_ping_count >= 1 && buf.tactical_ping_count <= 16);
                assert!(buf.waypoint_segment_count >= 1 && buf.waypoint_segment_count <= 256);
                assert!(buf.rally_point_count >= 1 && buf.rally_point_count <= 32);

                // FoW grid has both Visible (255) around HQ and Unexplored (0) in far corner
                assert!(buf.fow_r8_grid.contains(&FOW_R8_VISIBLE));
                assert!(buf.fow_r8_grid.contains(&FOW_R8_UNEXPLORED));

                // Airborne drop squad has Bit5: DiscontinuousTeleport set
                let has_bit5 = (0..(buf.visible_entity_count as usize)).any(|k| {
                    (buf.entities[k].flags & RenderEntityFlags::DISCONTINUOUS_TELEPORT) != 0
                });
                assert!(
                    has_bit5,
                    "Airborne drop squad must carry Bit5: DiscontinuousTeleport"
                );

                // HUD + Superweapons + SelectedEntity + ScenarioHudState populated
                assert_ne!(buf.hud.unlocked_powers_mask & (1 << 4), 0);
                assert!(buf.hud.active_superweapon_count >= 1);
                assert_eq!(buf.hud.selected_entity.entity_id, p0_tank);
                assert_eq!(buf.scenario_hud.active_scenario_hash, 0x1234_5678);
                assert_eq!(buf.scenario_hud.objective_count, 1);
            }
        });
        let dirty_n = world.copy_dirty_chunks(&mut dirty_chunks, 0);
        assert!(dirty_n >= 1);
    }
    assert_eq!(
        ALLOC.alloc_calls(),
        0,
        "extract_render_state + copy_dirty_chunks must perform 0 alloc calls"
    );
    assert_eq!(
        ALLOC.realloc_calls(),
        0,
        "extract_render_state + copy_dirty_chunks must perform 0 realloc calls"
    );
    let _ = p0_hq;
}

#[test]
fn two_tier_power_and_stealth_rules() {
    let _guard = ALLOC.lock_test_window();
    let (mut world, _) = build_mini_world(64, 64, 0xC33C_E003, false);

    // Register a Chameleon <=50% speed rig purely via JSON to verify crawl-cloak vs mobile-cloak.
    let chameleon_json = r#"{
        "faction_id": "hfs",
        "structures": [
            { "id": "hfs_war_factory", "armor_class": "Structure_Reinforced", "footprint_tiles": [3, 3] }
        ],
        "units": [
            {
                "id": "hfs_chameleon_rig",
                "domain": "Ground",
                "altitude_band": "Surface",
                "production_category": "Vehicles",
                "armor_class": "Light_Vehicle_Drone",
                "max_hp": 400,
                "cost_credits": 600,
                "build_ticks": 120,
                "speed_cm_per_sec": 800,
                "sight_radius_cm": 2400,
                "squad_max": 1,
                "rvo_mass": 2,
                "clearance_tier": 1,
                "produced_by": ["hfs_war_factory"],
                "weapons": [{ "damage_type": "AutoCannon_CIWS", "damage_hp": 25, "cooldown_ticks": 20, "range_cm": 1800, "can_target_ground": true }],
                "traits": ["CloakCrawl50Pct"]
            }
        ]
    }"#;
    let mut hfs_reg = FactionRegistry::new();
    hfs_reg.load_json_str(chameleon_json, false).unwrap();
    world.register_faction_registry(&hfs_reg).unwrap();

    // P0: 1 Power Plant (+100, HQ not spawned so exact power is controlled) + 4 Laser CIWS turrets (4 * 35 = 140 draw -> LowPower!).
    let p0_plant = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_fusion_plant"), 6, 6)
        .unwrap();
    let p0_wf = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_war_factory"), 10, 6)
        .unwrap();
    let p0_ciws = world
        .spawn_starting_structure(
            0,
            prototype_hash_id_from_str("atc_laser_ciws_turret"),
            14,
            6,
        )
        .unwrap();
    let _p0_hub = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_drone_ew_hub"), 16, 6)
        .unwrap();
    // Total draw = 30 (WF) + 35 (CIWS) + 40 (Hub) = 105 > 100 produced -> LowPower!
    let _p1_hq = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 52, 52)
        .unwrap();
    let _p1_target = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_mbt"),
            14 * TILE_SIZE_CM + 900,
            6 * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        )
        .unwrap();

    world.step_tick(&[]);
    assert_eq!(world.economy.players[0].power_tier, PowerGridTier::LowPower);
    assert_eq!(
        world.economy.players[0].power_tier.production_speed_bps(),
        6_000
    ); // -40%
    // CIWS base cooldown is 8 -> 50% RoF under LowPower doubles cooldown to 16!
    let ciws_ent = world.entities.get(p0_ciws).unwrap();
    assert!(
        (15..=16).contains(&ciws_ent.native_weapons[0].cooldown_remaining_ticks),
        "expected LowPower 50% RoF doubled cooldown (15..=16), got {}",
        ciws_ent.native_weapons[0].cooldown_remaining_ticks
    );

    let mut arena = RenderFrameArena::new(64, 64);
    arena.with_buffer(|buf| {
        world.extract_render_state(0, buf, p0_ciws);
        let ciws_render = (0..(buf.visible_entity_count as usize))
            .map(|i| buf.entities[i])
            .find(|e| e.entity_id == p0_ciws)
            .unwrap();
        assert_ne!(ciws_render.flags & RenderEntityFlags::LOW_POWER_DIM, 0);
        assert_eq!(
            ciws_render.flags & RenderEntityFlags::TOTAL_BLACKOUT_DROOP,
            0
        );
    });

    // Destroy P0's Fusion Plant -> produced == 0, consumed > 0 -> TotalBlackout!
    let sell_plant = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 1,
            player_slot: 0,
            opcode: CommandOpcode::SellStructure,
            primary_id: p0_plant,
            target_entity_id: p0_plant,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    // Clear remaining cooldown first so CIWS would fire if online
    if let Some(c_mut) = world.entities.get_mut(p0_ciws) {
        c_mut.native_weapons[0].cooldown_remaining_ticks = 0;
    }
    world.step_tick(&[sell_plant]);
    assert_eq!(
        world.economy.players[0].power_tier,
        PowerGridTier::TotalBlackout
    );
    assert_eq!(
        world.economy.players[0].power_tier.production_speed_bps(),
        4_000
    ); // -60%
    // 0% energy RoF during TotalBlackout -> CIWS did NOT fire!
    assert_eq!(
        world.entities.get(p0_ciws).unwrap().native_weapons[0].cooldown_remaining_ticks,
        0
    );
    arena.with_buffer(|buf| {
        world.extract_render_state(0, buf, p0_ciws);
        let ciws_render = (0..(buf.visible_entity_count as usize))
            .map(|i| buf.entities[i])
            .find(|e| e.entity_id == p0_ciws)
            .unwrap();
        assert_ne!(
            ciws_render.flags & RenderEntityFlags::TOTAL_BLACKOUT_DROOP,
            0
        );
    });
    let _ = p0_wf;

    // Stealth rules:
    // 1. Mobile infiltrator (`vid_cipher_saboteur`) stays cloaked at 100% speed;
    // 2. Chameleon rig (`hfs_chameleon_rig`) cloaks at <=50% speed and uncloaks at >50% speed.
    let saboteur = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_cipher_saboteur"),
            9_000,
            9_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let cham = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("hfs_chameleon_rig"),
            9_600,
            9_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();

    if let Some(s_mut) = world.entities.get_mut(saboteur) {
        s_mut.current_speed_cm_per_sec = s_mut.base_speed_cm_per_sec; // 100% speed
    }
    if let Some(c_mut) = world.entities.get_mut(cham) {
        c_mut.current_speed_cm_per_sec = 350; // <= 50% of 800
    }
    assert!(
        world
            .entities
            .get(saboteur)
            .unwrap()
            .satisfies_intrinsic_cloak()
    );
    assert!(
        world
            .entities
            .get(cham)
            .unwrap()
            .satisfies_intrinsic_cloak()
    );

    // Push Chameleon above 50% speed -> uncloaks!
    if let Some(c_mut) = world.entities.get_mut(cham) {
        c_mut.current_speed_cm_per_sec = 600; // > 400 (50% of 800)
    }
    assert!(
        !world
            .entities
            .get(cham)
            .unwrap()
            .satisfies_intrinsic_cloak()
    );

    // Firing reveal: 60t baseline vs 40t under Ghost_Frequency doctrine.
    let p0_dummy = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_sentinel_squad"),
            9_200,
            9_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.refresh_sensors_now();
    let mut rev_default = 0_u16;
    for _ in 0..4 {
        world.step_tick(&[]);
        rev_default = world
            .entities
            .get(saboteur)
            .unwrap()
            .stealth_fire_reveal_ticks;
        if rev_default > 0 {
            break;
        }
    }
    assert!(
        (57..=60).contains(&rev_default),
        "expected ~60t fire reveal, got {rev_default}"
    );

    // Enable Ghost_Frequency on saboteur and verify 40t fire reveal
    if let Some(s_mut) = world.entities.get_mut(saboteur) {
        s_mut.has_ghost_frequency_doctrine = true;
        s_mut.stealth_fire_reveal_ticks = 0;
        s_mut.native_weapons[0].cooldown_remaining_ticks = 0;
    }
    let mut rev_ghost = 0_u16;
    for _ in 0..4 {
        world.step_tick(&[]);
        rev_ghost = world
            .entities
            .get(saboteur)
            .unwrap()
            .stealth_fire_reveal_ticks;
        if rev_ghost > 0 {
            break;
        }
    }
    assert!(
        (37..=40).contains(&rev_ghost),
        "expected ~40t Ghost_Frequency fire reveal, got {rev_ghost}"
    );
    let _ = world.entities.remove(p0_dummy);

    // Proximity <= 2.5t (<= 750 cm) reveals stealthed saboteur, and AttackGround damages unrevealed stealthed target!
    if let Some(s_mut) = world.entities.get_mut(saboteur) {
        s_mut.stealth_fire_reveal_ticks = 0;
        s_mut.status_flags |= EntityStatusFlags::STEALTHED;
        s_mut.current_speed_cm_per_sec = 0;
    }
    let prox_unit = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_sentinel_squad"),
            9_000 + 600, // 2.0 tiles <= 2.5t!
            9_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.refresh_sensors_now();
    assert!(world.sensors.is_entity_visible_visual_or_radar(0, saboteur));
    let _ = world.entities.remove(prox_unit);
    world.refresh_sensors_now();
    assert!(!world.sensors.is_entity_visible_visual_or_radar(0, saboteur));

    // Blind AttackGround ballistic splash damages the unrevealed stealthed saboteur!
    let p0_artillery_tank = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_vanguard_mbt"),
            7_500, // 5 tiles away (> 2.5t proximity reveal!)
            9_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.refresh_sensors_now();
    assert!(!world.sensors.is_entity_visible_visual_or_radar(0, saboteur));
    let hp_before = world.entities.get(saboteur).unwrap().hp_current;
    let power_tiers_norm = [PowerGridTier::Normal; 8];
    let mut rep = BallisticsTickReport::default();
    assert!(world.ballistics.fire_weapon(
        FireWeaponParams {
            shooter_id: p0_artillery_tank,
            weapon_slot_index: 0,
            target_entity_id: INVALID_ENTITY_ID,
            target_x_cm: 9_000,
            target_y_cm: 9_000,
            target_z_cm: 0,
            is_attack_ground: true,
            is_superweapon_or_self_detonate: false,
        },
        &power_tiers_norm,
        &world.terrain,
        &world.sensors,
        &world.balance,
        &mut world.entities,
        &mut rep,
    ));
    for _ in 0..15 {
        world.step_tick(&[]);
    }
    let hp_after = world
        .entities
        .get(saboteur)
        .map(|e| e.hp_current)
        .unwrap_or(0);
    assert!(
        hp_after < hp_before,
        "AttackGround must deal 100% splash damage to stealthed units (hp_before={hp_before}, hp_after={hp_after})"
    );
}

#[test]
fn airfield_orphan_loiter_and_altitude_aa() {
    let _guard = ALLOC.lock_test_window();
    let (mut world, _) = build_mini_world(64, 64, 0xD44C_E004, false);

    let p0_hq = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 6, 6)
        .unwrap();
    let _p0_pwr = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_fusion_plant"), 12, 6)
        .unwrap();
    let p0_af = world
        .spawn_starting_structure(
            0,
            prototype_hash_id_from_str("atc_tactical_airfield"),
            16,
            6,
        )
        .unwrap();

    let _p1_hq = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 46, 46)
        .unwrap();
    let _p1_pwr = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_reactor_core"), 42, 46)
        .unwrap();
    let p1_af = world
        .spawn_starting_structure(
            1,
            prototype_hash_id_from_str("vid_tactical_airfield"),
            36,
            46,
        )
        .unwrap();

    // 1. Spawn 5 Low-Alt Gunships (`vid_bison_heavy_gunship`) -> must consume ZERO Strike Jet pads!
    for i in 0..5_i32 {
        let _g = world
            .spawn_unit(
                1,
                prototype_hash_id_from_str("vid_bison_heavy_gunship"),
                10_800 + i * 200,
                14_000,
                INVALID_ENTITY_ID,
            )
            .unwrap();
    }
    assert_eq!(
        world.airfields.free_pad_count(p1_af),
        4,
        "Low-Alt Gunships must operate pad-free without consuming the 4 Strike Jet pads"
    );

    // 2. Spawn High-Alt Strike Jet (`atc_talon_strike_jet`) -> consumes 1 pad and taxis strictly forward (dy >= 0 along +9000 cdeg South).
    let jet = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_talon_strike_jet"),
            16 * TILE_SIZE_CM + 600,
            6 * TILE_SIZE_CM + 600,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    assert_eq!(world.airfields.free_pad_count(p0_af), 3);

    let sel_jet = [jet];
    let sortie_cmd = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 0,
            player_slot: 0,
            opcode: CommandOpcode::Move,
            target_x_cm: 9_000,
            target_y_cm: 9_000,
            sel_count: 1,
            ..CommandHeader::default()
        },
        unit_ids: &sel_jet,
    };
    world.step_tick(&[sortie_cmd]);

    let mut prev_y = world.entities.get(jet).unwrap().pos_y_cm;
    let mut reached_airborne = false;
    for _ in 0..45 {
        let st = world.airfields.aircraft_record(jet).unwrap().state;
        if matches!(
            st,
            AircraftFlightState::TaxiToRunway | AircraftFlightState::TakeoffRoll
        ) {
            world.step_tick(&[]);
            let cur_y = world.entities.get(jet).unwrap().pos_y_cm;
            assert!(
                cur_y >= prev_y,
                "Airfield taxi/takeoff must move strictly forward (+Y South), prev_y={prev_y}, cur_y={cur_y}"
            );
            prev_y = cur_y;
        } else {
            world.step_tick(&[]);
            if world.airfields.aircraft_record(jet).unwrap().state
                == AircraftFlightState::AirborneSortie
            {
                reached_airborne = true;
                break;
            }
        }
    }
    assert!(reached_airborne);
    if let Some(j_mut) = world.entities.get_mut(jet) {
        j_mut.ammo_max = 20;
        j_mut.ammo_current = 20;
    }

    // 3. Altitude AA matrix:
    // Spawn an enemy CIWS turret right under the High-Alt Strike Jet -> CIWS must NEVER damage High-Alt jet hulls,
    // DOES intercept High-Alt missiles, while SAM (`vid_sam_emcon_site`) DOES hit High-Alt jet hulls!
    let jet_pos = (
        world.entities.get(jet).unwrap().pos_x_cm,
        world.entities.get(jet).unwrap().pos_y_cm,
    );
    let p1_ciws = world
        .spawn_starting_structure(
            1,
            prototype_hash_id_from_str("atc_laser_ciws_turret"),
            (jet_pos.0 / TILE_SIZE_CM) as u16,
            (jet_pos.1 / TILE_SIZE_CM) as u16,
        )
        .unwrap();
    let jet_hp_before_ciws = world.entities.get(jet).unwrap().hp_current;
    for _ in 0..10 {
        world.step_tick(&[]);
    }
    assert_eq!(
        world.entities.get(jet).unwrap().hp_current,
        jet_hp_before_ciws,
        "CIWS must not damage High-Alt Strike Jet airframes"
    );

    // Fire a High-Alt interceptable missile from the Strike Jet near enemy CIWS -> CIWS intercepts it!
    if let Some(j_mut) = world.entities.get_mut(jet) {
        j_mut.stance = core_sim::world::entity::UnitStance::HoldFire;
        j_mut.native_weapons[0].cooldown_remaining_ticks = 0;
        j_mut.native_weapons[0].projectile_speed_cm_per_sec = 800; // slow enough for CIWS to intercept mid-flight
        j_mut.ammo_max = 20;
        j_mut.ammo_current = 20;
    }
    let ciws_hp_pre = world.entities.get(p1_ciws).unwrap().hp_current;
    world.refresh_sensors_now();
    let power_tiers_norm = [PowerGridTier::Normal; 8];
    let mut rep = BallisticsTickReport::default();
    assert!(world.ballistics.fire_weapon(
        FireWeaponParams {
            shooter_id: jet,
            weapon_slot_index: 0,
            target_entity_id: p1_ciws,
            target_x_cm: jet_pos.0 + 600,
            target_y_cm: jet_pos.1 + 600,
            target_z_cm: 0,
            is_attack_ground: false,
            is_superweapon_or_self_detonate: false,
        },
        &power_tiers_norm,
        &world.terrain,
        &world.sensors,
        &world.balance,
        &mut world.entities,
        &mut rep,
    ));
    let mut intercepted = false;
    for _ in 0..25 {
        world.step_tick(&[]);
        if world.ballistics.active_projectile_count() == 0 {
            intercepted = true;
            break;
        }
    }
    assert!(intercepted, "CIWS must intercept High-Alt ordnance");
    assert_eq!(
        world.entities.get(p1_ciws).unwrap().hp_current,
        ciws_hp_pre,
        "CIWS must destroy incoming High-Alt missile before impact"
    );
    assert_eq!(
        world
            .entities
            .get(p1_ciws)
            .unwrap()
            .in_flight_projected_damage,
        0,
        "Intercepted missile must release its projected damage reservation cleanly"
    );

    // Spawn enemy SAM site in range of High-Alt Strike Jet -> SAM hits High-Alt jet!
    if let Some(j_mut) = world.entities.get_mut(jet) {
        j_mut.ammo_max = 20;
        j_mut.ammo_current = 20;
    }
    let jx = world.entities.get(jet).unwrap().pos_x_cm;
    let jy = world.entities.get(jet).unwrap().pos_y_cm;
    let _p1_reactor = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_reactor_core"), 52, 52)
        .unwrap();
    let _p1_sam = world
        .spawn_starting_structure(
            1,
            prototype_hash_id_from_str("vid_sam_emcon_site"),
            ((jx / TILE_SIZE_CM).clamp(2, 58)) as u16,
            (((jy / TILE_SIZE_CM) + 2).clamp(2, 58)) as u16,
        )
        .unwrap();
    let keep_over_sam = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 15,
            player_slot: 0,
            opcode: CommandOpcode::Move,
            target_x_cm: jx,
            target_y_cm: jy + 300,
            sel_count: 1,
            ..CommandHeader::default()
        },
        unit_ids: &sel_jet,
    };
    world.step_tick(&[keep_over_sam]);
    world.refresh_sensors_now();
    let jet_hp_pre_sam = world.entities.get(jet).unwrap().hp_current;
    for _ in 0..35 {
        world.step_tick(&[]);
    }
    assert!(
        world.entities.get(jet).unwrap().hp_current < jet_hp_pre_sam,
        "SAM site must engage and damage High-Alt Strike Jets"
    );

    // 4. Destroy P0's Tactical Airfield while Strike Jet is airborne -> transitions to OrphanLoiter over P0 HQ!
    let sell_af = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 20,
            player_slot: 0,
            opcode: CommandOpcode::SellStructure,
            primary_id: p0_af,
            target_entity_id: p0_af,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[sell_af]);
    let jet_rec = world.airfields.aircraft_record(jet).unwrap();
    assert_eq!(jet_rec.state, AircraftFlightState::OrphanLoiter);
    assert_eq!(jet_rec.loiter_anchor_entity_id, _p0_pwr);
    let _ = p0_hq;
}

#[test]
fn economy_scaffold_harvester_tunnel_victory() {
    let _guard = ALLOC.lock_test_window();
    let (mut world, _) = build_mini_world(64, 64, 0xE55C_E005, true);

    // Register HFS Tunnel Hub via data JSON (0 hardcoded faction branches!)
    let hfs_tunnel_json = r#"{
        "faction_id": "hfs",
        "structures": [
            { "id": "hfs_command_hq", "armor_class": "Structure_Reinforced", "footprint_tiles": [4, 4], "power_output": 50, "is_hq": true },
            { "id": "hfs_tbm_tunnel_hub", "armor_class": "Structure_Reinforced", "build_line": "Defenses_And_Strategic", "footprint_tiles": [2, 2], "max_hp": 1800, "cost_credits": 800, "build_ticks": 160, "traits": ["TunnelNetwork"] }
        ],
        "units": [
            { "id": "hfs_raider_cell", "domain": "Ground", "altitude_band": "Surface", "production_category": "Infantry", "armor_class": "Infantry_Unarmored", "max_hp": 280, "cost_credits": 200, "build_ticks": 80, "speed_cm_per_sec": 480, "squad_max": 5, "rvo_mass": 1, "clearance_tier": 1, "produced_by": ["hfs_command_hq"], "weapons": [{ "damage_type": "SmallArms_MG", "damage_hp": 20, "cooldown_ticks": 14, "range_cm": 1500, "can_target_ground": true }] }
        ]
    }"#;
    let mut hfs_reg = FactionRegistry::new();
    hfs_reg.load_json_str(hfs_tunnel_json, false).unwrap();
    world.register_faction_registry(&hfs_reg).unwrap();

    // 1. 15% non-refundable scaffold down-payment + PauseProduction + UnlockGeneralPower + Hybrid SetRallyPoint
    let p0_hq = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 4, 4)
        .unwrap();
    let p0_pwr = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_fusion_plant"), 10, 4)
        .unwrap();
    let p0_ref = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_supply_refinery"), 4, 10)
        .unwrap();
    let p0_wf = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_war_factory"), 10, 10)
        .unwrap();
    let _p1_hq = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 50, 50)
        .unwrap();

    world.economy.players[0].credits = 5_000;
    world.economy.players[0].commander_xp_points = 2;

    // Place Barracks ($500 -> 15% down-payment = $75 immediate deduction)
    let place_barracks = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 0,
            player_slot: 0,
            opcode: CommandOpcode::PlaceScaffold,
            primary_id: prototype_hash_id_from_str("atc_infantry_barracks"),
            target_x_cm: 14 * TILE_SIZE_CM,
            target_y_cm: 4 * TILE_SIZE_CM,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[place_barracks]);
    assert!(world.economy.players[0].credits <= 4_925);
    let sc_eid = world.economy.players[0].scaffolds[0].entity_id;
    assert_ne!(sc_eid, INVALID_ENTITY_ID);

    // Cancel scaffold immediately -> 15% ($75) down-payment is strictly non-refundable!
    let cancel_sc = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 1,
            player_slot: 0,
            opcode: CommandOpcode::CancelScaffold,
            primary_id: sc_eid,
            target_entity_id: sc_eid,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[cancel_sc]);
    assert!(
        world.economy.players[0].credits <= 4_930,
        "15% scaffold down-payment must never be refunded on cancel"
    );

    // Enqueue unit + PauseProduction (28) + UnlockGeneralPower (29) + Hybrid SetRallyPoint (category vs per-building)
    let cmds = [
        LockstepCommandView {
            hdr: CommandHeader {
                turn_id: 2,
                player_slot: 0,
                opcode: CommandOpcode::EnqueueOrCancelUnit,
                primary_id: prototype_hash_id_from_str("atc_vanguard_mbt"),
                target_entity_id: p0_wf,
                ..CommandHeader::default()
            },
            unit_ids: &[],
        },
        LockstepCommandView {
            hdr: CommandHeader {
                turn_id: 2,
                player_slot: 0,
                opcode: CommandOpcode::PauseProduction,
                flags: 0, // toggle producer queue pause
                primary_id: p0_wf,
                ..CommandHeader::default()
            },
            unit_ids: &[],
        },
        LockstepCommandView {
            hdr: CommandHeader {
                turn_id: 2,
                player_slot: 0,
                opcode: CommandOpcode::UnlockGeneralPower,
                primary_id: 0,
                ..CommandHeader::default()
            },
            unit_ids: &[],
        },
        // Category-wide Vehicle rally
        LockstepCommandView {
            hdr: CommandHeader {
                turn_id: 2,
                player_slot: 0,
                opcode: CommandOpcode::SetRallyPoint,
                flags: 0,
                primary_id: ProductionCategory::Vehicles as u32,
                target_x_cm: 3_600,
                target_y_cm: 4_800,
                ..CommandHeader::default()
            },
            unit_ids: &[],
        },
        // Per-building War Factory override (`flags & 2 != 0`)
        LockstepCommandView {
            hdr: CommandHeader {
                turn_id: 2,
                player_slot: 0,
                opcode: CommandOpcode::SetRallyPoint,
                flags: 2,
                primary_id: p0_wf,
                target_x_cm: 4_500,
                target_y_cm: 5_400,
                ..CommandHeader::default()
            },
            unit_ids: &[],
        },
    ];
    world.step_tick(&cmds);
    assert_eq!(world.economy.players[0].unlocked_powers_mask & 1, 1);
    assert_eq!(
        world.economy.players[0].category_rally_x_cm[ProductionCategory::Vehicles as usize],
        3_600
    );
    assert!(world.economy.producer_queues[0].paused);
    assert!(world.economy.producer_queues[0].has_custom_rally);
    assert_eq!(world.economy.producer_queues[0].custom_rally_x_cm, 4_500);

    // 2. 2-bay Harvester docking without deadlock
    let _ore = world.spawn_supply_node(5, 16, 36_000, false).unwrap();
    let _h1 = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_mule_harvester"),
            5 * TILE_SIZE_CM,
            14 * TILE_SIZE_CM,
            p0_ref,
        )
        .unwrap();
    let _h2 = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_mule_harvester"),
            6 * TILE_SIZE_CM,
            14 * TILE_SIZE_CM,
            p0_ref,
        )
        .unwrap();
    let cash_pre_harvest = world.economy.players[0].credits;
    for _ in 0..320 {
        world.step_tick(&[]);
    }
    assert!(
        world.economy.players[0].credits >= cash_pre_harvest + 1_200,
        "Both harvesters must gather and dock across the 2 Refinery bays without deadlock"
    );

    // 3. HFS 14s (280t) forward tunnel drill + deep-water crossing rejection + 12-slot cap + 12t exit throttle + Bit5 on exit
    world.economy.configure_player(
        2,
        2,
        10_000,
        prototype_hash_id_from_str("hfs_command_hq"),
        prototype_hash_id_from_str("atc_command_mcr"),
    );
    let _p2_hq = world
        .spawn_starting_structure(2, prototype_hash_id_from_str("hfs_command_hq"), 4, 34)
        .unwrap();
    let hub_home = world
        .spawn_starting_structure(2, prototype_hash_id_from_str("hfs_tbm_tunnel_hub"), 9, 34)
        .unwrap();

    // Carve a full N-S Deep_Naval channel across x = 28..=29 separating West landmass from East landmass!
    for y in 0..64_u16 {
        for x in 28..=29_u16 {
            let mut t = world.terrain.tile_at(x, y);
            t.set_passability_mask(PassabilityBits::DEEP_NAVAL | PassabilityBits::AMPHIBIOUS);
            world.terrain.set_tile(x, y, t, world.tick);
        }
    }
    world.terrain.flush_dirty_islands();

    // Spotter on East side of deep water (x=33, y=34) gives live Visual, yet forward bore MUST reject crossing Deep_Naval!
    let east_spotter = world
        .spawn_unit(
            2,
            prototype_hash_id_from_str("hfs_raider_cell"),
            33 * TILE_SIZE_CM,
            34 * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    // Spotter on connected West landmass within <= 14400 cm (x=22, y=34) succeeds with 280-tick forward drill!
    let west_spotter = world
        .spawn_unit(
            2,
            prototype_hash_id_from_str("hfs_raider_cell"),
            22 * TILE_SIZE_CM,
            34 * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.refresh_sensors_now();

    let bad_bore = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 20,
            player_slot: 2,
            opcode: CommandOpcode::PlaceScaffold,
            primary_id: prototype_hash_id_from_str("hfs_tbm_tunnel_hub"),
            target_x_cm: 32 * TILE_SIZE_CM,
            target_y_cm: 34 * TILE_SIZE_CM,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[bad_bore]);
    assert!(
        !world.economy.players[2].scaffolds[1].active,
        "Forward HFS Tunnel Bore across Deep_Naval channel must be rejected"
    );

    let good_bore = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 21,
            player_slot: 2,
            opcode: CommandOpcode::PlaceScaffold,
            primary_id: prototype_hash_id_from_str("hfs_tbm_tunnel_hub"),
            target_x_cm: 21 * TILE_SIZE_CM,
            target_y_cm: 34 * TILE_SIZE_CM,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[good_bore]);
    assert!(world.economy.players[2].scaffolds[1].active);
    assert_eq!(
        world.economy.players[2].scaffolds[1].total_work_bps_ticks,
        280 * 10_000,
        "Forward HFS Tunnel Bore must use 280-tick (14.0s) drill duration"
    );
    let hub_fwd = world.economy.players[2].scaffolds[1].entity_id;
    for _ in 0..285 {
        world.step_tick(&[]);
    }
    assert!(
        world
            .entities
            .get(hub_fwd)
            .unwrap()
            .is_completed_structure()
    );
    let _ = (east_spotter, west_spotter);

    // Load 13 infantry (weight 1 each) into hub_home -> 12 succeed (`pocket_cap == 12`), 13th rejected!
    let mut raiders = [INVALID_ENTITY_ID; 13];
    for r_slot in &mut raiders {
        *r_slot = world
            .spawn_unit(
                2,
                prototype_hash_id_from_str("hfs_raider_cell"),
                9 * TILE_SIZE_CM,
                36 * TILE_SIZE_CM,
                INVALID_ENTITY_ID,
            )
            .unwrap();
    }
    let enter_cmd = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 30,
            player_slot: 2,
            opcode: CommandOpcode::InteractTarget,
            target_entity_id: hub_home,
            sel_count: 13,
            ..CommandHeader::default()
        },
        unit_ids: &raiders,
    };
    world.step_tick(&[enter_cmd]);
    assert_eq!(
        world.economy.logistics.tunnel_pockets[2].used_weight_slots,
        12
    );

    // Evacuate from hub_fwd -> 1st unit exits immediately with Bit5: DiscontinuousTeleport; 2nd immediate exit blocked by 12-tick throttle!
    let evac_cmd = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 31,
            player_slot: 2,
            opcode: CommandOpcode::Evacuate,
            primary_id: hub_fwd,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[evac_cmd]);
    assert_eq!(
        world.economy.logistics.tunnel_pockets[2].used_weight_slots,
        11
    );
    assert_ne!(
        world.entities.get(raiders[0]).unwrap().status_flags
            & EntityStatusFlags::DISCONTINUOUS_TELEPORT,
        0,
        "Unit emerging from HFS Tunnel must stamp Bit5: DiscontinuousTeleport"
    );
    // Immediate next-tick evacuate is throttled (`12t` exit throttle)
    world.step_tick(&[evac_cmd]);
    assert_eq!(
        world.economy.logistics.tunnel_pockets[2].used_weight_slots,
        11
    );

    // Eliminate P2 so remaining Victory/Stalemate checks test 1v1 cleanly
    let p2_surrender = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 33,
            player_slot: 2,
            opcode: CommandOpcode::Surrender,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[p2_surrender]);
    assert!(world.economy.players[2].eliminated);

    // 4. Victory/Defeat MCR recovery rule:
    // P0 loses HQ (`p0_hq`), while holding completed `atc_war_factory` + >= $2,500 -> P0 stays ALIVE!
    world.economy.players[0].credits = 3_000;
    let sell_hq = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 34,
            player_slot: 0,
            opcode: CommandOpcode::SellStructure,
            primary_id: p0_hq,
            target_entity_id: p0_hq,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    world.step_tick(&[sell_hq]);
    assert!(
        !world.economy.players[0].eliminated,
        "Player holding completed War Factory + >= $2,500 must survive HQ loss to build replacement MCR"
    );
    assert_eq!(
        world.economy.match_outcome_by_slot[0],
        MatchOutcome::Ongoing
    );

    // Unpause War Factory and enqueue replacement `atc_command_mcr`!
    let unpause_and_mcr = [
        LockstepCommandView {
            hdr: CommandHeader {
                turn_id: 35,
                player_slot: 0,
                opcode: CommandOpcode::PauseProduction,
                flags: 0,
                primary_id: p0_wf,
                ..CommandHeader::default()
            },
            unit_ids: &[],
        },
        LockstepCommandView {
            hdr: CommandHeader {
                turn_id: 35,
                player_slot: 0,
                opcode: CommandOpcode::EnqueueOrCancelUnit,
                primary_id: prototype_hash_id_from_str("atc_command_mcr"),
                target_entity_id: p0_wf,
                ..CommandHeader::default()
            },
            unit_ids: &[],
        },
    ];
    world.step_tick(&unpause_and_mcr);
    assert!(!world.economy.players[0].eliminated);

    // 5. Overkill Avoidance (`in_flight_projected_damage`):
    // 4 missile squads auto-acquiring 2 low-HP enemy rovers distribute salvos across BOTH targets instead of overkilling Rover A,
    // and APS interception cleans up `in_flight_projected_damage` with zero drift!
    let (mut ok_world, _) = build_mini_world(48, 48, 0x7777, false);
    let _ok_hq0 = ok_world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 4, 4)
        .unwrap();
    let _ok_hq1 = ok_world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 38, 38)
        .unwrap();
    let rover_a = ok_world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("atc_hound_ew_rover"),
            6_000,
            6_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let rover_b = ok_world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("atc_hound_ew_rover"),
            6_000,
            6_250,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    ok_world.entities.get_mut(rover_a).unwrap().hp_current = 90;
    ok_world.entities.get_mut(rover_b).unwrap().hp_current = 90;

    for k in 0..4_i32 {
        let _m = ok_world
            .spawn_unit(
                0,
                prototype_hash_id_from_str("atc_lancer_missile_squad"),
                4_500,
                5_900 + k * 90,
                INVALID_ENTITY_ID,
            )
            .unwrap();
    }
    ok_world.refresh_sensors_now();
    for _ in 0..4 {
        ok_world.step_tick(&[]);
    }
    let proj_a = ok_world
        .entities
        .get(rover_a)
        .unwrap()
        .in_flight_projected_damage;
    let proj_b = ok_world
        .entities
        .get(rover_b)
        .unwrap()
        .in_flight_projected_damage;
    assert!(
        proj_a > 0 && proj_b > 0,
        "Overkill Avoidance must distribute missiles across both adjacent live targets (proj_a={proj_a}, proj_b={proj_b})"
    );
    // Grant APS active cooldown max on rover_a mid-flight and run until all projectiles settle -> 0 drift!
    if let Some(ra) = ok_world.entities.get_mut(rover_a) {
        ra.aps_cooldown_max_ticks = 120;
        ra.aps_cooldown_remaining_ticks = 0;
    }
    for _ in 0..40 {
        ok_world.step_tick(&[]);
    }
    if let Some(ra) = ok_world.entities.get(rover_a) {
        assert_eq!(ra.in_flight_projected_damage, 0);
    }
    if let Some(rb) = ok_world.entities.get(rover_b) {
        assert_eq!(rb.in_flight_projected_damage, 0);
    }

    // 6. Deterministic Stalemate Detector (`6000t` quiet -> `2400t` `stalemate_warning_ticks` -> `DrawNoContest` / `StalemateDraw`):
    // Verify immune to 1-tick scaffold start-cancel griefing, Overcharge self-wear, and neutral prop hits!
    let (mut st_world, _) = build_mini_world(48, 48, 0x8888, true);
    let _st_hq0 = st_world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 4, 4)
        .unwrap();
    let st_pwr0 = st_world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_fusion_plant"), 10, 4)
        .unwrap();
    let _st_hq1 = st_world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 36, 36)
        .unwrap();

    // Insert a neutral prop and shoot it + enable Overcharge self-wear + perform 1-tick scaffold start/cancel!
    let neutral_prop_id = st_world.economy.allocate_entity_id();
    st_world
        .entities
        .insert(
            neutral_prop_id,
            EntityState {
                entity_id: neutral_prop_id,
                owner_slot: 255,
                team_id: 255,
                kind: EntityKind::NeutralGarrison,
                armor_class: ArmorClass::StructureLight,
                pos_x_cm: 6_000,
                pos_y_cm: 6_000,
                hp_current: 2_000,
                hp_max_base: 2_000,
                hp_max_effective: 2_000,
                build_progress_bps: 10_000,
                ..EntityState::default()
            },
        )
        .unwrap();

    let toggle_oc = LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 0,
            player_slot: 0,
            opcode: CommandOpcode::ToggleOvercharge,
            primary_id: st_pwr0,
            target_entity_id: st_pwr0,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    };
    st_world.step_tick(&[toggle_oc]);

    let st_shooter = st_world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_vanguard_mbt"),
            5_400,
            6_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    st_world.refresh_sensors_now();
    // Reset stalemate quiet ticks cleanly so we test from 0 with st_shooter already present!
    st_world.economy.stalemate.reset_on_qualifying_activity();

    // Step to tick 6,005 while grief-starting & canceling a scaffold mid-way AND damaging neutral prop
    for t in 1..=6_005_u32 {
        if t == 3_000 {
            let grief_start = LockstepCommandView {
                hdr: CommandHeader {
                    turn_id: t,
                    player_slot: 0,
                    opcode: CommandOpcode::PlaceScaffold,
                    primary_id: prototype_hash_id_from_str("atc_fusion_plant"),
                    target_x_cm: 14 * TILE_SIZE_CM,
                    target_y_cm: 4 * TILE_SIZE_CM,
                    ..CommandHeader::default()
                },
                unit_ids: &[],
            };
            st_world.step_tick(&[grief_start]);
        } else if t == 3_001 {
            let sc_id = st_world.economy.players[0].scaffolds[0].entity_id;
            let grief_cancel = LockstepCommandView {
                hdr: CommandHeader {
                    turn_id: t,
                    player_slot: 0,
                    opcode: CommandOpcode::CancelScaffold,
                    primary_id: sc_id,
                    target_entity_id: sc_id,
                    ..CommandHeader::default()
                },
                unit_ids: &[],
            };
            st_world.step_tick(&[grief_cancel]);
            // Hit neutral prop (must NOT reset stalemate!)
            let pwr_norm = [PowerGridTier::Normal; 8];
            let mut rep = BallisticsTickReport::default();
            let _ = st_world.ballistics.fire_weapon(
                FireWeaponParams {
                    shooter_id: st_shooter,
                    weapon_slot_index: 0,
                    target_entity_id: neutral_prop_id,
                    target_x_cm: 6_000,
                    target_y_cm: 6_000,
                    target_z_cm: 0,
                    is_attack_ground: false,
                    is_superweapon_or_self_detonate: false,
                },
                &pwr_norm,
                &st_world.terrain,
                &st_world.sensors,
                &st_world.balance,
                &mut st_world.entities,
                &mut rep,
            );
        } else {
            st_world.step_tick(&[]);
        }
    }

    let mut st_arena = RenderFrameArena::new(48, 48);
    st_arena.with_buffer(|buf| {
        st_world.extract_render_state(0, buf, INVALID_ENTITY_ID);
        assert!(
            buf.hud.stalemate_warning_ticks > 0 && buf.hud.stalemate_warning_ticks <= 2_400,
            "Stalemate countdown must be active in HUD despite start-cancel griefing, Overcharge wear, and neutral damage"
        );
    });

    // Spawn a real attacker near P1 HQ and deal opposing-team combat damage -> resets stalemate warning immediately to 0!
    let _ = st_world.rvo.remove_agent(st_shooter);
    let _ = st_world.entities.remove(st_shooter);
    let st_attacker = st_world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_sentinel_squad"),
            35 * TILE_SIZE_CM,
            36 * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    st_world.refresh_sensors_now();
    for _ in 0..8 {
        st_world.step_tick(&[]);
    }
    assert_eq!(st_world.economy.stalemate.stalemate_warning_ticks, 0);
    // Remove st_attacker so P0 & P1 sit completely quiet for the full 8,400-tick stalemate draw!
    let _ = st_world.rvo.remove_agent(st_attacker);
    let _ = st_world.entities.remove(st_attacker);

    // Now run full 6,000 + 2,400 = 8,400 quiet ticks -> ends match as DrawNoContest + StalemateDraw!
    for _ in 0..8_405 {
        st_world.step_tick(&[]);
        if st_world.economy.match_end_reason == MatchEndReason::StalemateDraw {
            break;
        }
    }
    assert_eq!(
        st_world.economy.match_end_reason,
        MatchEndReason::StalemateDraw
    );
    assert_eq!(
        st_world.economy.match_outcome_by_slot[0],
        MatchOutcome::DrawNoContest
    );
    let _ = p0_pwr;
}

#[test]
fn full_combat_save_reload_2000_ticks() {
    let _guard = ALLOC.lock_test_window();
    let (mut world_a, _) = build_mini_world(128, 128, 0x2026_0402_DEAD_BEEF, true);
    let (mut world_b, _) = build_mini_world(128, 128, 0x1111_2222_3333_4444, true);

    world_a.economy.players[0].credits = 25_000;
    world_a.economy.players[1].credits = 25_000;

    // Spawn ATC base (West) & VID base (East)
    let _atc_hq = world_a
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 8, 56)
        .unwrap();
    for p in 0..3_u16 {
        world_a
            .spawn_starting_structure(
                0,
                prototype_hash_id_from_str("atc_fusion_plant"),
                8 + p * 3,
                48,
            )
            .unwrap();
    }
    let atc_ref = world_a
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_supply_refinery"), 8, 64)
        .unwrap();
    let atc_bar = world_a
        .spawn_starting_structure(
            0,
            prototype_hash_id_from_str("atc_infantry_barracks"),
            14,
            56,
        )
        .unwrap();
    let atc_wf = world_a
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_war_factory"), 14, 62)
        .unwrap();
    let _atc_hub = world_a
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_drone_ew_hub"), 18, 56)
        .unwrap();
    let _atc_af = world_a
        .spawn_starting_structure(
            0,
            prototype_hash_id_from_str("atc_tactical_airfield"),
            8,
            40,
        )
        .unwrap();
    let _atc_ciws = world_a
        .spawn_starting_structure(
            0,
            prototype_hash_id_from_str("atc_laser_ciws_turret"),
            22,
            60,
        )
        .unwrap();

    let _vid_hq = world_a
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 112, 56)
        .unwrap();
    for p in 0..3_u16 {
        world_a
            .spawn_starting_structure(
                1,
                prototype_hash_id_from_str("vid_reactor_core"),
                110 + p * 3,
                48,
            )
            .unwrap();
    }
    let vid_ref = world_a
        .spawn_starting_structure(
            1,
            prototype_hash_id_from_str("vid_supply_refinery"),
            112,
            64,
        )
        .unwrap();
    let vid_bar = world_a
        .spawn_starting_structure(
            1,
            prototype_hash_id_from_str("vid_infantry_barracks"),
            106,
            56,
        )
        .unwrap();
    let vid_wf = world_a
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_war_factory"), 106, 62)
        .unwrap();
    let _vid_hub = world_a
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_drone_ew_hub"), 102, 56)
        .unwrap();
    let _vid_af = world_a
        .spawn_starting_structure(
            1,
            prototype_hash_id_from_str("vid_tactical_airfield"),
            112,
            40,
        )
        .unwrap();
    let _vid_sam = world_a
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_sam_emcon_site"), 98, 60)
        .unwrap();

    // Supply nodes + 2 harvesters per side
    world_a.spawn_supply_node(9, 72, 60_000, false).unwrap();
    world_a.spawn_supply_node(113, 72, 60_000, true).unwrap();
    for k in 0..2_i32 {
        world_a
            .spawn_unit(
                0,
                prototype_hash_id_from_str("atc_mule_harvester"),
                (9 + k) * TILE_SIZE_CM,
                70 * TILE_SIZE_CM,
                atc_ref,
            )
            .unwrap();
        world_a
            .spawn_unit(
                1,
                prototype_hash_id_from_str("vid_titan_ore_crawler"),
                (113 + k) * TILE_SIZE_CM,
                70 * TILE_SIZE_CM,
                vid_ref,
            )
            .unwrap();
    }

    // Air wings: 2 Strike Jets on ATC pads + 2 Gunships on VID
    let mut atc_army_ids = Vec::with_capacity(300);
    let mut vid_army_ids = Vec::with_capacity(300);
    for _ in 0..2 {
        let j = world_a
            .spawn_unit(
                0,
                prototype_hash_id_from_str("atc_talon_strike_jet"),
                10 * TILE_SIZE_CM,
                42 * TILE_SIZE_CM,
                INVALID_ENTITY_ID,
            )
            .unwrap();
        atc_army_ids.push(j);
        let g = world_a
            .spawn_unit(
                1,
                prototype_hash_id_from_str("vid_bison_heavy_gunship"),
                110 * TILE_SIZE_CM,
                44 * TILE_SIZE_CM,
                INVALID_ENTITY_ID,
            )
            .unwrap();
        vid_army_ids.push(g);
    }

    // Populate up to 600 total live entities across both armies!
    let atc_protos = [
        prototype_hash_id_from_str("atc_sentinel_squad"),
        prototype_hash_id_from_str("atc_lancer_missile_squad"),
        prototype_hash_id_from_str("atc_pathfinder_squad"),
        prototype_hash_id_from_str("atc_hound_ew_rover"),
        prototype_hash_id_from_str("atc_vanguard_mbt"),
    ];
    let vid_protos = [
        prototype_hash_id_from_str("vid_shock_guards"),
        prototype_hash_id_from_str("vid_pyro_assault_guards"),
        prototype_hash_id_from_str("vid_cipher_saboteur"),
        prototype_hash_id_from_str("vid_hailstorm_flak_sam"),
        prototype_hash_id_from_str("vid_ursus_mbt"),
    ];

    let mut spawn_idx: u32 = 0;
    while world_a.entities.len() < 600 {
        let row = (spawn_idx % 28) as i32;
        let col = (spawn_idx / 28) as i32;
        let p0_proto = atc_protos[(spawn_idx as usize) % atc_protos.len()];
        if let Some(u0) = world_a.spawn_unit(
            0,
            p0_proto,
            (26 + col * 2) * TILE_SIZE_CM,
            (24 + row * 3) * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        ) {
            atc_army_ids.push(u0);
        }
        if world_a.entities.len() >= 600 {
            break;
        }
        let p1_proto = vid_protos[(spawn_idx as usize) % vid_protos.len()];
        if let Some(u1) = world_a.spawn_unit(
            1,
            p1_proto,
            (100 - col * 2) * TILE_SIZE_CM,
            (24 + row * 3) * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        ) {
            vid_army_ids.push(u1);
        }
        spawn_idx += 1;
    }
    assert_eq!(
        world_a.entities.len(),
        600,
        "Benchmark must start with exact 600 live entities"
    );
    world_a.refresh_sensors_now();

    // Pre-allocate snapshot buffer (`2.5 MiB`) BEFORE resetting CountingAllocator!
    let mut snapshot_buf = vec![0_u8; 2_621_440];
    let mut snapshot_len: u32 = 0;

    // Issue opening production + multi-battalion AttackMove orders toward map center (19200, 19200)
    let atc_wave_a = &atc_army_ids[0..150.min(atc_army_ids.len())];
    let atc_wave_b = &atc_army_ids[150.min(atc_army_ids.len())..atc_army_ids.len().min(300)];
    let vid_wave_a = &vid_army_ids[0..150.min(vid_army_ids.len())];
    let vid_wave_b = &vid_army_ids[150.min(vid_army_ids.len())..vid_army_ids.len().min(300)];

    ALLOC.reset();
    let t_start = Instant::now();

    for tick_idx in 0..2_000_u32 {
        if tick_idx == 0 {
            let cmds = [
                LockstepCommandView {
                    hdr: CommandHeader {
                        turn_id: 0,
                        player_slot: 0,
                        opcode: CommandOpcode::AttackMove,
                        target_x_cm: 64 * TILE_SIZE_CM,
                        target_y_cm: 64 * TILE_SIZE_CM,
                        sel_count: atc_wave_a.len() as u16,
                        ..CommandHeader::default()
                    },
                    unit_ids: atc_wave_a,
                },
                LockstepCommandView {
                    hdr: CommandHeader {
                        turn_id: 0,
                        player_slot: 0,
                        opcode: CommandOpcode::AttackMove,
                        target_x_cm: 64 * TILE_SIZE_CM,
                        target_y_cm: 58 * TILE_SIZE_CM,
                        sel_count: atc_wave_b.len() as u16,
                        ..CommandHeader::default()
                    },
                    unit_ids: atc_wave_b,
                },
                LockstepCommandView {
                    hdr: CommandHeader {
                        turn_id: 0,
                        player_slot: 1,
                        opcode: CommandOpcode::AttackMove,
                        target_x_cm: 64 * TILE_SIZE_CM,
                        target_y_cm: 64 * TILE_SIZE_CM,
                        sel_count: vid_wave_a.len() as u16,
                        ..CommandHeader::default()
                    },
                    unit_ids: vid_wave_a,
                },
                LockstepCommandView {
                    hdr: CommandHeader {
                        turn_id: 0,
                        player_slot: 1,
                        opcode: CommandOpcode::AttackMove,
                        target_x_cm: 64 * TILE_SIZE_CM,
                        target_y_cm: 58 * TILE_SIZE_CM,
                        sel_count: vid_wave_b.len() as u16,
                        ..CommandHeader::default()
                    },
                    unit_ids: vid_wave_b,
                },
                LockstepCommandView {
                    hdr: CommandHeader {
                        turn_id: 0,
                        player_slot: 0,
                        opcode: CommandOpcode::EnqueueOrCancelUnit,
                        primary_id: prototype_hash_id_from_str("atc_sentinel_squad"),
                        target_entity_id: atc_bar,
                        ..CommandHeader::default()
                    },
                    unit_ids: &[],
                },
                LockstepCommandView {
                    hdr: CommandHeader {
                        turn_id: 0,
                        player_slot: 1,
                        opcode: CommandOpcode::EnqueueOrCancelUnit,
                        primary_id: prototype_hash_id_from_str("vid_shock_guards"),
                        target_entity_id: vid_bar,
                        ..CommandHeader::default()
                    },
                    unit_ids: &[],
                },
            ];
            world_a.step_tick(&cmds);
        } else if tick_idx == 1_200 {
            let mid_cmds = [
                LockstepCommandView {
                    hdr: CommandHeader {
                        turn_id: 600,
                        player_slot: 0,
                        opcode: CommandOpcode::EnqueueOrCancelUnit,
                        primary_id: prototype_hash_id_from_str("atc_vanguard_mbt"),
                        target_entity_id: atc_wf,
                        ..CommandHeader::default()
                    },
                    unit_ids: &[],
                },
                LockstepCommandView {
                    hdr: CommandHeader {
                        turn_id: 600,
                        player_slot: 1,
                        opcode: CommandOpcode::EnqueueOrCancelUnit,
                        primary_id: prototype_hash_id_from_str("vid_ursus_mbt"),
                        target_entity_id: vid_wf,
                        ..CommandHeader::default()
                    },
                    unit_ids: &[],
                },
            ];
            world_a.step_tick(&mid_cmds);
        } else {
            world_a.step_tick(&[]);
        }

        if world_a.current_tick() == 1_000 {
            snapshot_len = world_a.write_lz4_snapshot(&mut snapshot_buf);
            assert!(snapshot_len > 64, "Lz4Snapshot at tick 1000 must succeed");
        }
    }

    let elapsed_a = t_start.elapsed();
    let allocs_during_2000_ticks = ALLOC.alloc_calls();
    let reallocs_during_2000_ticks = ALLOC.realloc_calls();
    let avg_ms = (elapsed_a.as_secs_f64() * 1_000.0) / 2_000.0;

    println!(
        "[M02c Benchmark] 600-entity 2,000-tick battle: avg_tick={avg_ms:.4} ms (total={:.2} ms), snapshot_bytes={snapshot_len}, allocs={allocs_during_2000_ticks}, reallocs={reallocs_during_2000_ticks}, remaining_entities={}",
        elapsed_a.as_secs_f64() * 1_000.0,
        world_a.entities.len()
    );

    assert_eq!(
        allocs_during_2000_ticks, 0,
        "step_tick + write_lz4_snapshot across 2,000 combat ticks MUST perform 0 alloc calls"
    );
    assert_eq!(
        reallocs_during_2000_ticks, 0,
        "step_tick + write_lz4_snapshot across 2,000 combat ticks MUST perform 0 realloc calls"
    );
    assert!(
        avg_ms <= 3.0,
        "600-entity step_tick avg {avg_ms:.4} ms exceeded 3.0 ms CI ceiling"
    );

    // Reload tick-1000 Lz4Snapshot into fresh World B (`0` heap allocs!) and run ticks 1000..2000 with identical inputs!
    ALLOC.reset();
    assert!(world_b.read_lz4_snapshot(&snapshot_buf[..(snapshot_len as usize)]));
    assert_eq!(world_b.current_tick(), 1_000);

    for tick_idx in 1_000..2_000_u32 {
        if tick_idx == 1_200 {
            let mid_cmds = [
                LockstepCommandView {
                    hdr: CommandHeader {
                        turn_id: 600,
                        player_slot: 0,
                        opcode: CommandOpcode::EnqueueOrCancelUnit,
                        primary_id: prototype_hash_id_from_str("atc_vanguard_mbt"),
                        target_entity_id: atc_wf,
                        ..CommandHeader::default()
                    },
                    unit_ids: &[],
                },
                LockstepCommandView {
                    hdr: CommandHeader {
                        turn_id: 600,
                        player_slot: 1,
                        opcode: CommandOpcode::EnqueueOrCancelUnit,
                        primary_id: prototype_hash_id_from_str("vid_ursus_mbt"),
                        target_entity_id: vid_wf,
                        ..CommandHeader::default()
                    },
                    unit_ids: &[],
                },
            ];
            world_b.step_tick(&mid_cmds);
        } else {
            world_b.step_tick(&[]);
        }
    }
    assert_eq!(ALLOC.total_alloc_ops(), 0);
    assert_eq!(world_b.current_tick(), 2_000);

    let hashes_a = world_a.compute_hashes();
    let hashes_b = world_b.compute_hashes();
    assert_eq!(
        hashes_a, hashes_b,
        "Continuous 2000-tick run and tick-1000 Lz4Snapshot save/reload run MUST produce bit-identical SplitSubHashes!"
    );
}
