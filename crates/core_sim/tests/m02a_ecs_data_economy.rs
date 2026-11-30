#[path = "common/counting_alloc.rs"]
mod counting_alloc;

use std::sync::Mutex;

use counting_alloc::CountingAllocator;

use core_sim::world::economy_production::{
    BRIDGE_REPAIR_DURATION_TICKS, TunnelPlacementError, validate_hfs_tunnel_bore_placement,
};
use core_sim::{
    AltitudeBand, ArmorClass, BalanceMatrix, BridgeAxis, BuildLineKind,
    CANONICAL_SOUTH_FACING_CDEG, CommandHeader, CommandOpcode, CoverState, EconomyProductionSystem,
    EntityKind, EntityState, EntityStatusFlags, FactionRegistry, FactionRegistryError, ImpactArc,
    MatchEndReason, MatchOutcome, NativeWeaponSlot, NavDomain, OffsetCm3, PowerGridTier,
    ProductionCategory, STALEMATE_QUIET_THRESHOLD_TICKS, STALEMATE_WARNING_COUNTDOWN_TICKS,
    SnapshotReader, SnapshotWriter, SocketProfileKind, SocketTables, SparseSet, SplitSubHasher,
    StructureRuntimeSpec, TILE_SIZE_CM, TerrainGrid, TilePacked4B, UnitRuntimeSpec, VeterancyRank,
    WeaponDamageType, pack_lz4_snapshot_into, prototype_hash_id_from_str, unpack_lz4_snapshot_into,
};

#[global_allocator]
static M02A_ALLOC_GATE: CountingAllocator = CountingAllocator::new();

static ALLOC_TEST_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn sparse_set_entity_sorted_order_and_weapons_veterancy() {
    let _guard = ALLOC_TEST_LOCK.lock().expect("alloc lock");
    let mut set: SparseSet<EntityState> = SparseSet::new(64, 512);

    M02A_ALLOC_GATE.reset();

    for &eid in &[42_u32, 7, 19, 3, 256, 12] {
        let ent = EntityState {
            entity_id: eid,
            kind: EntityKind::Unit,
            hp_current: 300,
            hp_max_base: 300,
            hp_max_effective: 300,
            squad_alive: 5,
            squad_max: 5,
            base_cost_credits: 400,
            native_weapon_count: 2,
            native_weapons: [
                NativeWeaponSlot {
                    active: true,
                    damage_type: WeaponDamageType::AtgmTopAttack,
                    base_damage_hp: 72,
                    base_cooldown_ticks: 40,
                    cooldown_remaining_ticks: 0,
                    range_cm: 2_400,
                    ..NativeWeaponSlot::default()
                },
                NativeWeaponSlot {
                    active: true,
                    damage_type: WeaponDamageType::FlakSamAa,
                    base_damage_hp: 38,
                    base_cooldown_ticks: 20,
                    cooldown_remaining_ticks: 0,
                    range_cm: 2_400,
                    ..NativeWeaponSlot::default()
                },
            ],
            ..EntityState::default()
        };
        assert!(set.insert(eid, ent).expect("insert").is_none());
    }

    assert_eq!(set.ids_slice(), &[3, 7, 12, 19, 42, 256]);
    assert!(set.remove(19).is_some());
    assert_eq!(set.ids_slice(), &[3, 7, 12, 42, 256]);
    assert_eq!(
        M02A_ALLOC_GATE.total_alloc_ops(),
        0,
        "SparseSet insert/remove must perform 0 heap allocations"
    );

    // Squad alive scaling + 4-rank veterancy (1.0x / 2.5x / 5.0x cost killed) + 6-port Fireport Proxy
    let squad = set.get_mut(7).expect("entity 7");
    squad.hp_current = 120; // 120 / 300 of 5 models -> ceil(600/300) = 2 alive
    squad.recompute_squad_alive();
    assert_eq!(squad.squad_alive, 2);

    squad.hp_current = squad.hp_max_effective;
    assert_eq!(squad.veterancy_rank, VeterancyRank::Rookie);
    assert!(squad.award_combat_xp(400)); // 1.0x of $400 -> Veteran
    assert_eq!(squad.veterancy_rank, VeterancyRank::Veteran);
    assert_eq!(squad.hp_max_effective, 330); // +10% HP
    assert!(squad.award_combat_xp(600)); // total 1000 = 2.5x -> Elite
    assert_eq!(squad.veterancy_rank, VeterancyRank::Elite);
    assert!(squad.award_combat_xp(1000)); // total 2000 = 5.0x -> Heroic
    assert_eq!(squad.veterancy_rank, VeterancyRank::Heroic);
    assert_eq!(squad.hp_max_effective, 375); // +25% HP

    let mut bunker = EntityState {
        entity_id: 99,
        kind: EntityKind::Structure,
        fireport_proxy: core_sim::FireportProxyState::with_capacity(6),
        ..EntityState::default()
    };
    for p in 0..6_u32 {
        assert!(bunker.fireport_proxy.try_embark(
            100 + p,
            NativeWeaponSlot {
                active: true,
                damage_type: WeaponDamageType::SmallArmsMg,
                base_damage_hp: 15,
                base_cooldown_ticks: 10,
                range_cm: 1_800,
                ..NativeWeaponSlot::default()
            },
            OffsetCm3::new(0, 260, 180),
        ));
    }
    assert!(!bunker.fireport_proxy.try_embark(
        199,
        NativeWeaponSlot::default(),
        OffsetCm3::default()
    ));
    let mut out_ids = [0_u32; 6];
    assert_eq!(bunker.fireport_proxy.evacuate_all(&mut out_ids), 6);
    assert_eq!(out_ids, [100, 101, 102, 103, 104, 105]);
}

#[test]
fn balance_matrix_and_sockets_m02_tables_spec_parity() {
    let bm_src = include_str!("../../../data/balance_matrix.json");
    let bm = BalanceMatrix::from_json_str(bm_src).expect("parse data/balance_matrix.json");
    assert_eq!(bm, BalanceMatrix::canonical_v42());

    // Rear AT_Kinetic_AP vs Heavy_Armor: 15500 * 15000 / 10000 = 23250 -> clamped to 22500!
    assert_eq!(
        bm.compute_effective_multiplier_bps(
            WeaponDamageType::AtKineticAp,
            ArmorClass::HeavyArmor,
            ImpactArc::Rear,
            CoverState::OpenGround,
            false,
            0,
        ),
        22_500
    );
    // SmallArms_MG vs Infantry in Garrison (50% DR): 15000 * 5000 / 10000 = 7500
    assert_eq!(
        bm.compute_effective_multiplier_bps(
            WeaponDamageType::SmallArmsMg,
            ArmorClass::InfantryUnarmored,
            ImpactArc::Front,
            CoverState::Garrison,
            false,
            0,
        ),
        7_500
    );
    // ClearsCover weapon (Thermobaric_Hazmat) vs Garrison gets 15000 bps active-cover bonus -> clamped to 22500,
    // while OpenGround gets NO ClearsCover bonus (16500 bps)!
    assert_eq!(
        bm.compute_effective_multiplier_bps(
            WeaponDamageType::ThermobaricHazmat,
            ArmorClass::InfantryUnarmored,
            ImpactArc::Front,
            CoverState::OpenGround,
            true,
            0,
        ),
        16_500
    );
    assert_eq!(
        bm.compute_effective_multiplier_bps(
            WeaponDamageType::ThermobaricHazmat,
            ArmorClass::InfantryUnarmored,
            ImpactArc::Front,
            CoverState::Garrison,
            true,
            0,
        ),
        22_500
    );

    let sock_src = include_str!("../../../data/sockets_m02_tables.json");
    let sockets =
        SocketTables::from_json_str(sock_src).expect("parse data/sockets_m02_tables.json");
    assert_eq!(sockets, SocketTables::canonical_v42());
    assert_eq!(sockets.south_forward_cdeg, CANONICAL_SOUTH_FACING_CDEG);
    assert_eq!(sockets.refinery.facing_cdeg, 9000);
    assert_eq!(sockets.airfield.heading_cdeg, 9000);
    assert_eq!(sockets.tunnel_node.allowed_entity_id, "hfs_tbm_tunnel_hub");
    assert_eq!(sockets.tunnel_node.max_bore_dist_cm, 14_400);
    assert!(sockets.tunnel_node.forbid_deep_naval_crossing);
    assert_eq!(
        sockets.profile_for_entity("hfs_tbm_tunnel_hub"),
        Some(SocketProfileKind::TunnelNetworkNode)
    );
    assert_eq!(sockets.profile_for_entity("hfs_strategy_center"), None);
    for pad in &sockets.airfield.pads {
        assert_eq!(pad.taxi_entry_cm.y_cm - pad.park_cm.y_cm, 100);
        assert!(pad.runway_end_cm.y_cm - pad.runway_start_cm.y_cm >= 600);
        assert_eq!(pad.runway_start_cm.x_cm, pad.runway_end_cm.x_cm);
    }
}

#[test]
fn faction_registry_extends_emp_subcommander_and_5_pillars() {
    let valid_json = r#"{
        "schema_version": 4,
        "factions": [{
            "faction_id": "atc",
            "structures": [
                { "id": "atc_command_hq", "tech_tier": 1, "armor_class": "Structure_Reinforced", "footprint_tiles": [3, 3], "max_hp": 3500, "cost_credits": 2500, "build_ticks": 200, "is_hq": true, "build_radius_tiles": 12 },
                { "id": "atc_power_plant", "tech_tier": 1, "armor_class": "Structure_Light", "footprint_tiles": [2, 2], "max_hp": 900, "cost_credits": 600, "build_ticks": 100, "power_output": 100 },
                { "id": "atc_infantry_barracks", "tech_tier": 1, "armor_class": "Structure_Light", "footprint_tiles": [2, 2], "max_hp": 1200, "cost_credits": 700, "build_ticks": 120, "build_radius_tiles": 5 },
                { "id": "atc_war_factory", "tech_tier": 1, "armor_class": "Structure_Reinforced", "footprint_tiles": [3, 3], "max_hp": 2400, "cost_credits": 2000, "build_ticks": 200, "is_war_factory": true, "build_radius_tiles": 5 },
                { "id": "atc_point_defense_turret", "tech_tier": 1, "armor_class": "Structure_Reinforced", "build_line": "Defenses_And_Strategic", "footprint_tiles": [1, 1], "max_hp": 1150, "cost_credits": 800, "build_ticks": 120, "stealth_detect_radius_cm": 2700, "weapons": [{ "damage_type": "AutoCannon_CIWS", "damage_hp": 25, "cooldown_ticks": 10, "range_cm": 3000, "can_target_ground": true, "can_target_low_alt": true, "is_ciws": true }] }
            ],
            "units": [
                { "id": "atc_rifle_squad", "tech_tier": 1, "domain": "Ground", "production_category": "Infantry", "armor_class": "Infantry_Unarmored", "max_hp": 300, "cost_credits": 250, "build_ticks": 100, "speed_cm_per_sec": 450, "squad_max": 5, "produced_by": ["atc_infantry_barracks"], "weapons": [{ "damage_type": "SmallArms_MG", "damage_hp": 15, "cooldown_ticks": 10, "range_cm": 1800 }] },
                { "id": "atc_atgm_team", "tech_tier": 1, "domain": "Ground", "production_category": "Infantry", "armor_class": "Infantry_Unarmored", "max_hp": 240, "cost_credits": 400, "build_ticks": 140, "speed_cm_per_sec": 420, "squad_max": 4, "produced_by": ["atc_infantry_barracks"], "weapons": [
                    { "damage_type": "ATGM_TopAttack", "damage_hp": 72, "cooldown_ticks": 40, "range_cm": 2400 },
                    { "damage_type": "Flak_SAM_AA", "damage_hp": 38, "cooldown_ticks": 20, "range_cm": 2700, "can_target_ground": false, "can_target_low_alt": true, "can_target_high_alt": true }
                ] },
                { "id": "atc_recon_rover", "tech_tier": 1, "domain": "Ground", "production_category": "Vehicles", "armor_class": "Light_Vehicle_Drone", "max_hp": 340, "cost_credits": 550, "build_ticks": 160, "speed_cm_per_sec": 1350, "stealth_detect_radius_cm": 3000, "produced_by": ["atc_war_factory"], "weapons": [{ "damage_type": "AutoCannon_CIWS", "damage_hp": 32, "cooldown_ticks": 20, "range_cm": 2100, "emp_pulse_disable_ticks": 60 }] },
                { "id": "atc_siege_artillery", "tech_tier": 2, "domain": "Ground", "production_category": "Vehicles", "armor_class": "Light_Vehicle_Drone", "max_hp": 380, "cost_credits": 1350, "build_ticks": 260, "speed_cm_per_sec": 660, "produced_by": ["atc_war_factory"], "weapons": [{ "damage_type": "Artillery_HE_Siege", "damage_hp": 170, "cooldown_ticks": 40, "range_cm": 6000, "splash_radius_cm": 450, "clears_cover": true }] },
                { "id": "atc_recon_rover_mk2", "extends": "atc_recon_rover", "cost_credits": 600, "max_hp": 390 }
            ],
            "sub_commanders": [
                { "id": "atc_spearhead", "cost_bps": 9500, "hp_bps": 10500, "damage_bps": 11000, "speed_bps": 10000, "build_time_bps": 10000, "disabled_units": [] }
            ]
        }]
    }"#;

    let mut reg = FactionRegistry::new();
    assert_eq!(
        reg.load_json_str(valid_json, true).expect("valid faction"),
        1
    );
    let child = &reg.factions["atc"].units["atc_recon_rover_mk2"];
    assert_eq!(child.produced_by, vec![String::from("atc_war_factory")]);
    assert_eq!(child.stealth_detect_radius_cm, 3_000);
    assert_eq!(child.max_hp, 390);
    assert_eq!(child.cost_credits, 600);

    // Reject EmpPulse > 80 ticks
    let bad_emp = valid_json.replace(
        "\"emp_pulse_disable_ticks\": 60",
        "\"emp_pulse_disable_ticks\": 95",
    );
    let mut reg_emp = FactionRegistry::new();
    assert!(matches!(
        reg_emp.load_json_str(&bad_emp, true),
        Err(FactionRegistryError::EmpPulseOutOfBounds { ticks: 95, .. })
    ));

    // Reject Sub-Commander deleting the sole ClearsCover counter pillar
    let bad_sub = valid_json.replace(
        "\"disabled_units\": []",
        "\"disabled_units\": [\"atc_siege_artillery\"]",
    );
    let mut reg_sub = FactionRegistry::new();
    assert!(matches!(
        reg_sub.load_json_str(&bad_sub, true),
        Err(FactionRegistryError::MissingBaselineCounterPillar { .. })
    ));
}

fn register_test_roster(
    econ: &mut EconomyProductionSystem,
) -> (u32, u32, u32, u32, u32, u32, u32, u32, u32, u32, u32) {
    let hq_h = prototype_hash_id_from_str("atc_command_hq");
    let pwr_h = prototype_hash_id_from_str("atc_power_plant");
    let ref_h = prototype_hash_id_from_str("atc_supply_refinery");
    let wf_h = prototype_hash_id_from_str("atc_war_factory");
    let tur_h = prototype_hash_id_from_str("atc_helion_turret");
    let late_h = prototype_hash_id_from_str("atc_orbital_uplink");
    let tun_h = prototype_hash_id_from_str("hfs_tbm_tunnel_hub");

    let mcr_h = prototype_hash_id_from_str("atc_mcr");
    let harv_h = prototype_hash_id_from_str("atc_harvester");
    let tank_h = prototype_hash_id_from_str("atc_guardian_mbt");
    let eng_h = prototype_hash_id_from_str("atc_combat_engineer");

    econ.register_structure_spec(StructureRuntimeSpec {
        prototype_hash_id: hq_h,
        armor_class: ArmorClass::StructureReinforced,
        build_line: BuildLineKind::BaseAndTech,
        footprint_w: 3,
        footprint_h: 3,
        max_hp: 3_500,
        cost_credits: 2_500,
        build_ticks: 200,
        power_output: 50,
        sight_radius_cm: 3_000,
        build_radius_tiles: 12,
        is_hq: true,
        ..StructureRuntimeSpec::default()
    });
    econ.register_structure_spec(StructureRuntimeSpec {
        prototype_hash_id: pwr_h,
        armor_class: ArmorClass::StructureLight,
        build_line: BuildLineKind::BaseAndTech,
        footprint_w: 2,
        footprint_h: 2,
        max_hp: 900,
        cost_credits: 600,
        build_ticks: 20,
        power_output: 100,
        sight_radius_cm: 1_800,
        ..StructureRuntimeSpec::default()
    });
    econ.register_structure_spec(StructureRuntimeSpec {
        prototype_hash_id: ref_h,
        armor_class: ArmorClass::StructureLight,
        build_line: BuildLineKind::BaseAndTech,
        footprint_w: 3,
        footprint_h: 3,
        max_hp: 1_500,
        cost_credits: 1_800,
        build_ticks: 40,
        power_draw: 40,
        sight_radius_cm: 2_400,
        build_radius_tiles: 5,
        is_refinery: true,
        ..StructureRuntimeSpec::default()
    });
    econ.register_structure_spec(StructureRuntimeSpec {
        prototype_hash_id: wf_h,
        armor_class: ArmorClass::StructureReinforced,
        build_line: BuildLineKind::BaseAndTech,
        footprint_w: 3,
        footprint_h: 3,
        max_hp: 2_400,
        cost_credits: 2_000,
        build_ticks: 40,
        power_draw: 60,
        sight_radius_cm: 2_400,
        build_radius_tiles: 5,
        is_war_factory: true,
        ..StructureRuntimeSpec::default()
    });
    econ.register_structure_spec(StructureRuntimeSpec {
        prototype_hash_id: tur_h,
        armor_class: ArmorClass::StructureReinforced,
        build_line: BuildLineKind::DefensesAndStrategic,
        footprint_w: 1,
        footprint_h: 1,
        max_hp: 1_000,
        cost_credits: 800,
        build_ticks: 20,
        power_draw: 80,
        is_energy_defense: true,
        ..StructureRuntimeSpec::default()
    });
    econ.register_structure_spec(StructureRuntimeSpec {
        prototype_hash_id: late_h,
        armor_class: ArmorClass::StructureLight,
        build_line: BuildLineKind::BaseAndTech,
        footprint_w: 2,
        footprint_h: 2,
        max_hp: 1_000,
        cost_credits: 1_500,
        build_ticks: 40,
        power_draw: 50,
        is_late_econ: true,
        ..StructureRuntimeSpec::default()
    });
    econ.register_structure_spec(StructureRuntimeSpec {
        prototype_hash_id: tun_h,
        armor_class: ArmorClass::StructureReinforced,
        build_line: BuildLineKind::DefensesAndStrategic,
        footprint_w: 2,
        footprint_h: 2,
        max_hp: 1_200,
        cost_credits: 900,
        build_ticks: 280,
        is_hfs_tunnel_hub: true,
        fireport_capacity: 4,
        ..StructureRuntimeSpec::default()
    });

    econ.register_unit_spec(UnitRuntimeSpec {
        prototype_hash_id: mcr_h,
        domain: NavDomain::Ground,
        altitude_band: AltitudeBand::Surface,
        production_category: ProductionCategory::Vehicles,
        armor_class: ArmorClass::HeavyArmor,
        max_hp: 2_200,
        cost_credits: 2_500,
        build_ticks: 30,
        speed_cm_per_sec: 540,
        rvo_mass: 8,
        clearance_tier: 1,
        is_mcr: true,
        producer_hashes: [wf_h, 0],
        ..UnitRuntimeSpec::default()
    });
    econ.register_unit_spec(UnitRuntimeSpec {
        prototype_hash_id: harv_h,
        domain: NavDomain::Ground,
        altitude_band: AltitudeBand::Surface,
        production_category: ProductionCategory::Vehicles,
        armor_class: ArmorClass::HeavyArmor,
        max_hp: 1_100,
        cost_credits: 1_000,
        build_ticks: 20,
        speed_cm_per_sec: 900,
        rvo_mass: 4,
        clearance_tier: 1,
        is_harvester: true,
        producer_hashes: [wf_h, 0],
        ..UnitRuntimeSpec::default()
    });
    econ.register_unit_spec(UnitRuntimeSpec {
        prototype_hash_id: tank_h,
        domain: NavDomain::Ground,
        altitude_band: AltitudeBand::Surface,
        production_category: ProductionCategory::Vehicles,
        armor_class: ArmorClass::HeavyArmor,
        max_hp: 720,
        cost_credits: 1_000,
        build_ticks: 20,
        speed_cm_per_sec: 900,
        sight_radius_cm: 2_700,
        rvo_mass: 4,
        clearance_tier: 1,
        producer_hashes: [wf_h, 0],
        ..UnitRuntimeSpec::default()
    });
    econ.register_unit_spec(UnitRuntimeSpec {
        prototype_hash_id: eng_h,
        domain: NavDomain::Ground,
        altitude_band: AltitudeBand::Surface,
        production_category: ProductionCategory::Infantry,
        armor_class: ArmorClass::InfantryUnarmored,
        max_hp: 150,
        cost_credits: 400,
        build_ticks: 20,
        speed_cm_per_sec: 450,
        rvo_mass: 1,
        clearance_tier: 0,
        is_engineer: true,
        producer_hashes: [wf_h, 0],
        ..UnitRuntimeSpec::default()
    });

    (
        hq_h, pwr_h, ref_h, wf_h, tur_h, late_h, tun_h, mcr_h, harv_h, tank_h, eng_h,
    )
}

#[test]
fn economy_scaffold_power_harvester_tunnel_bridge_zero_alloc() {
    let _guard = ALLOC_TEST_LOCK.lock().expect("alloc lock");
    let sockets = SocketTables::canonical_v42();
    let mut terrain = TerrainGrid::new_flat_dry(128, 128, 1, 0);
    // Deep naval river splitting East landmass (x >= 90) with a bridge at x=90..=91, y=20..=21
    terrain.begin_mutation_batch();
    for y in 0..128_u16 {
        terrain.set_tile(90, y, TilePacked4B::deep_naval_water(0, 2), 0);
        terrain.set_tile(91, y, TilePacked4B::deep_naval_water(0, 2), 0);
    }
    terrain.configure_bridge_span(
        0,
        90,
        20,
        2,
        2,
        1,
        0,
        BridgeAxis::EastWest,
        false,
        true,
        9_001,
        0,
    );
    terrain.end_mutation_batch();

    let mut entities: SparseSet<EntityState> = SparseSet::with_default_capacities();
    let mut econ = EconomyProductionSystem::new(true);
    let (hq_h, pwr_h, ref_h, wf_h, tur_h, _late_h, tun_h, mcr_h, harv_h, tank_h, eng_h) =
        register_test_roster(&mut econ);

    econ.configure_player(0, 0, 5_000, hq_h, mcr_h);
    econ.configure_player(1, 1, 5_000, hq_h, mcr_h);

    let _hq0 = econ
        .spawn_completed_structure(0, hq_h, 10, 10, 0, &mut entities, &mut terrain)
        .expect("hq0");
    let _hq1 = econ
        .spawn_completed_structure(1, hq_h, 60, 60, 0, &mut entities, &mut terrain)
        .expect("hq1");
    let wf0_a = econ
        .spawn_completed_structure(0, wf_h, 14, 10, 0, &mut entities, &mut terrain)
        .expect("wf0_a");
    let wf0_b = econ
        .spawn_completed_structure(0, wf_h, 18, 10, 0, &mut entities, &mut terrain)
        .expect("wf0_b");
    let ref0 = econ
        .spawn_completed_structure(0, ref_h, 10, 15, 0, &mut entities, &mut terrain)
        .expect("ref0");
    let tur0 = econ
        .spawn_completed_structure(0, tur_h, 13, 15, 0, &mut entities, &mut terrain)
        .expect("tur0");
    let pwr0 = econ
        .spawn_completed_structure(0, pwr_h, 10, 7, 0, &mut entities, &mut terrain)
        .expect("pwr0");

    let _node_std = econ
        .spawn_supply_node(10, 22, 6_000, false, &mut entities)
        .expect("std node");
    let _node_rich = econ
        .spawn_supply_node(14, 22, 6_000, true, &mut entities)
        .expect("rich node");
    for k in 0..4_i32 {
        econ.spawn_unit_direct(
            0,
            harv_h,
            (10 + k) * TILE_SIZE_CM + 150,
            19 * TILE_SIZE_CM + 150,
            ref0,
            &mut entities,
        )
        .expect("harvester");
    }

    // Begin strict zero-allocation section!
    M02A_ALLOC_GATE.reset();

    // 1. 15% non-refundable scaffold down-payment: Power Plant ($600 -> $90 down-payment; immediate cancel refunds $0!)
    econ.apply_command(
        &CommandHeader {
            player_slot: 0,
            opcode: CommandOpcode::PlaceScaffold,
            primary_id: pwr_h,
            target_x_cm: 13 * TILE_SIZE_CM + 150,
            target_y_cm: 7 * TILE_SIZE_CM + 150,
            ..CommandHeader::default()
        },
        1,
        &mut entities,
        &mut terrain,
        &sockets,
    )
    .expect("place scaffold");
    assert_eq!(econ.players[0].credits, 4_910);
    let sc_eid = econ.players[0].scaffolds[0].entity_id;
    econ.apply_command(
        &CommandHeader {
            player_slot: 0,
            opcode: CommandOpcode::CancelScaffold,
            primary_id: sc_eid,
            ..CommandHeader::default()
        },
        1,
        &mut entities,
        &mut terrain,
        &sockets,
    )
    .expect("cancel immediate scaffold");
    assert_eq!(
        econ.players[0].credits, 4_910,
        "15% down-payment must be strictly non-refundable"
    );

    // 2. Two-tier power: HQ (+50) + PowerPlant (+100) = 150 produced vs WF_A(60)+WF_B(60)+Ref(40)+Turret(80)=240 consumed -> LowPower!
    econ.step_tick(2, &mut entities, &mut terrain, &sockets);
    assert_eq!(econ.players[0].power_tier, PowerGridTier::LowPower);
    let tur_flags_low = entities.get(tur0).expect("turret").status_flags;
    assert_ne!(tur_flags_low & EntityStatusFlags::LOW_POWER_DIM, 0);
    assert_eq!(tur_flags_low & EntityStatusFlags::TOTAL_BLACKOUT_DROOP, 0);

    // Trigger 350t Infiltrator blackout -> TotalBlackout sets Bit4 (TOTAL_BLACKOUT_DROOP) & clears Bit3!
    econ.players[0].infiltrator_blackout_ticks = 2;
    econ.step_tick(3, &mut entities, &mut terrain, &sockets);
    assert_eq!(econ.players[0].power_tier, PowerGridTier::TotalBlackout);
    let tur_flags_bo = entities.get(tur0).expect("turret").status_flags;
    assert_ne!(tur_flags_bo & EntityStatusFlags::TOTAL_BLACKOUT_DROOP, 0);
    assert_eq!(tur_flags_bo & EntityStatusFlags::LOW_POWER_DIM, 0);
    econ.step_tick(4, &mut entities, &mut terrain, &sockets); // clears remaining 1 blackout tick

    // Overcharge (+35%) stops cleanly at 50% HP floor (450 HP on 900 HP Power Plant)
    entities.get_mut(pwr0).expect("pwr0").hp_current = 452;
    econ.apply_command(
        &CommandHeader {
            player_slot: 0,
            opcode: CommandOpcode::ToggleOvercharge,
            primary_id: pwr0,
            ..CommandHeader::default()
        },
        5,
        &mut entities,
        &mut terrain,
        &sockets,
    )
    .expect("toggle overcharge");
    for t in 5..20_u32 {
        econ.step_tick(t, &mut entities, &mut terrain, &sockets);
    }
    let pwr_ent = entities.get(pwr0).expect("pwr0");
    assert_eq!(pwr_ent.hp_current, 450);
    assert_eq!(
        pwr_ent.status_flags & EntityStatusFlags::OVERCHARGE_ACTIVE,
        0
    );

    // 3. Auto Round-Robin across WF_A and WF_B + PauseProduction (28) + UnlockGeneralPower (29) + Hybrid SetRallyPoint (20) + Fortified_Masonry upgrade
    econ.players[0].commander_xp_points = 3;
    econ.apply_command(
        &CommandHeader {
            player_slot: 0,
            opcode: CommandOpcode::UnlockGeneralPower,
            primary_id: 2, // Tier-2 power costs 2 XP
            ..CommandHeader::default()
        },
        20,
        &mut entities,
        &mut terrain,
        &sockets,
    )
    .expect("unlock power");
    assert_eq!(econ.players[0].commander_xp_points, 1);
    assert_eq!(econ.players[0].unlocked_powers_mask, 1 << 2);

    econ.apply_command(
        &CommandHeader {
            player_slot: 0,
            opcode: CommandOpcode::EnqueueOrCancelUnit,
            target_entity_id: tank_h,
            ..CommandHeader::default()
        },
        20,
        &mut entities,
        &mut terrain,
        &sockets,
    )
    .expect("enqueue tank 1");
    econ.apply_command(
        &CommandHeader {
            player_slot: 0,
            opcode: CommandOpcode::EnqueueOrCancelUnit,
            target_entity_id: tank_h,
            ..CommandHeader::default()
        },
        20,
        &mut entities,
        &mut terrain,
        &sockets,
    )
    .expect("enqueue tank 2");
    assert_eq!(econ.producer_queues[0].queue_len, 1);
    assert_eq!(econ.producer_queues[1].queue_len, 1);

    econ.apply_command(
        &CommandHeader {
            player_slot: 0,
            opcode: CommandOpcode::PauseProduction,
            primary_id: wf0_b,
            ..CommandHeader::default()
        },
        20,
        &mut entities,
        &mut terrain,
        &sockets,
    )
    .expect("pause wf0_b");
    assert!(econ.producer_queues[1].paused);

    // Category rally vs per-building override
    econ.apply_command(
        &CommandHeader {
            player_slot: 0,
            opcode: CommandOpcode::SetRallyPoint,
            flags: ProductionCategory::Vehicles as u16,
            target_x_cm: 6_000,
            target_y_cm: 6_000,
            ..CommandHeader::default()
        },
        20,
        &mut entities,
        &mut terrain,
        &sockets,
    )
    .expect("category rally");
    econ.apply_command(
        &CommandHeader {
            player_slot: 0,
            opcode: CommandOpcode::SetRallyPoint,
            flags: 2, // per-building override
            primary_id: wf0_a,
            target_x_cm: 7_500,
            target_y_cm: 8_100,
            ..CommandHeader::default()
        },
        20,
        &mut entities,
        &mut terrain,
        &sockets,
    )
    .expect("override rally");
    assert_eq!(
        econ.effective_rally_point_cm(0, wf0_a),
        Some((7_500, 8_100))
    );
    assert_eq!(
        econ.effective_rally_point_cm(0, wf0_b),
        Some((6_000, 6_000))
    );

    // Buy Fortified_Masonry (+25% HP) on WF_A (2400 -> 3000 HP) and repair destroyed bridge 0 ($500 / 240t)
    econ.apply_command(
        &CommandHeader {
            player_slot: 0,
            opcode: CommandOpcode::BuyBuildingUpgrade,
            flags: 1, // Fortified_Masonry
            primary_id: wf0_a,
            ..CommandHeader::default()
        },
        20,
        &mut entities,
        &mut terrain,
        &sockets,
    )
    .expect("buy fortified masonry");

    let eng_id = econ
        .spawn_unit_direct(
            0,
            eng_h,
            89 * TILE_SIZE_CM + 150,
            20 * TILE_SIZE_CM + 150,
            0,
            &mut entities,
        )
        .expect("spawn engineer");
    assert!(!terrain.bridge_spans()[0].is_intact());
    econ.apply_command(
        &CommandHeader {
            player_slot: 0,
            opcode: CommandOpcode::InteractTarget,
            flags: 8, // bridge repair
            primary_id: eng_id,
            target_entity_id: 0,
            ..CommandHeader::default()
        },
        20,
        &mut entities,
        &mut terrain,
        &sockets,
    )
    .expect("start bridge repair");

    // Step 320 ticks: 4 Harvesters gather & deposit without deadlock, Fortified_Masonry completes, and Bridge 0 repairs!
    let credits_before_harvest = econ.players[0].credits;
    for t in 21..(21 + BRIDGE_REPAIR_DURATION_TICKS as u32 + 80) {
        econ.step_tick(t, &mut entities, &mut terrain, &sockets);
    }
    assert!(terrain.bridge_spans()[0].is_intact());
    assert_eq!(entities.get(wf0_a).expect("wf0_a").hp_max_effective, 3_000);
    assert!(
        econ.players[0].credits > credits_before_harvest,
        "4 concurrent Harvesters must deposit ore into 2-bay Refinery without deadlock"
    );

    // 4. HFS Tunnel Bore validation (same landmass <= 14400 cm vs Deep_Naval crossing rejection) + 12-slot pocket + Bit5 exit!
    let scout = econ
        .spawn_unit_direct(
            0,
            tank_h,
            25 * TILE_SIZE_CM + 150,
            10 * TILE_SIZE_CM + 150,
            0,
            &mut entities,
        )
        .expect("scout");
    assert_eq!(
        validate_hfs_tunnel_bore_placement(0, 0, 24, 10, tun_h, &entities, &terrain, &sockets),
        Ok(())
    );
    // Destroy bridge 0 again so x >= 92 is isolated across the Deep_Naval river!
    terrain.set_bridge_intact(0, false, 400);
    let _far_scout = econ
        .spawn_unit_direct(
            0,
            tank_h,
            95 * TILE_SIZE_CM + 150,
            20 * TILE_SIZE_CM + 150,
            0,
            &mut entities,
        )
        .expect("far scout");
    assert_eq!(
        validate_hfs_tunnel_bore_placement(0, 0, 94, 20, tun_h, &entities, &terrain, &sockets),
        Err(TunnelPlacementError::DisconnectedLandmassOrDeepNavalCrossing)
    );
    // Too far (> 14400 cm = 48 tiles from HQ at tile 10,10): tile (70, 10) is 60 tiles = 18000 cm away
    let _mid_scout = econ
        .spawn_unit_direct(
            0,
            tank_h,
            70 * TILE_SIZE_CM + 150,
            10 * TILE_SIZE_CM + 150,
            0,
            &mut entities,
        )
        .expect("mid scout");
    assert_eq!(
        validate_hfs_tunnel_bore_placement(0, 0, 69, 10, tun_h, &entities, &terrain, &sockets),
        Err(TunnelPlacementError::ExceedsMaxBoreDistance)
    );

    let hub = econ
        .spawn_completed_structure(0, tun_h, 22, 12, 401, &mut entities, &mut terrain)
        .expect("tunnel hub");
    assert!(
        econ.logistics
            .enter_tunnel_pocket(0, scout, false, &mut entities, &sockets)
    );
    assert_ne!(
        entities.get(scout).expect("scout").status_flags
            & EntityStatusFlags::GARRISONED_OR_EMBARKED,
        0
    );
    let emerged = econ
        .logistics
        .exit_one_from_tunnel_hub(0, hub, false, &mut entities, &sockets)
        .expect("exit tunnel");
    assert_eq!(emerged, scout);
    assert_ne!(
        entities.get(scout).expect("scout").status_flags
            & EntityStatusFlags::DISCONTINUOUS_TELEPORT,
        0,
        "Tunnel emergence must stamp Bit5: DiscontinuousTeleport"
    );
    // Immediate second exit within 12t throttle must be rate-limited!
    assert!(
        econ.logistics
            .enter_tunnel_pocket(0, scout, false, &mut entities, &sockets)
    );
    assert_eq!(
        econ.logistics
            .exit_one_from_tunnel_hub(0, hub, false, &mut entities, &sockets),
        None
    );

    assert_eq!(
        M02A_ALLOC_GATE.total_alloc_ops(),
        0,
        "All EconomyProductionSystem commands, 4-harvester ticks, upgrades, bridge repairs, and tunnel ops must perform 0 heap allocations"
    );
}

#[test]
fn mcr_survival_and_deterministic_stalemate_detector_with_snapshot_parity() {
    let _guard = ALLOC_TEST_LOCK.lock().expect("alloc lock");
    let sockets = SocketTables::canonical_v42();
    let mut terrain = TerrainGrid::new_flat_dry(128, 128, 1, 0);
    let mut entities: SparseSet<EntityState> = SparseSet::with_default_capacities();
    let mut econ = EconomyProductionSystem::new(true);
    let (hq_h, pwr_h, _ref_h, wf_h, _tur_h, late_h, _tun_h, mcr_h, _harv_h, _tank_h, _eng_h) =
        register_test_roster(&mut econ);

    econ.configure_player(0, 0, 2_600, hq_h, mcr_h);
    econ.configure_player(1, 1, 2_000, hq_h, mcr_h);

    let hq0 = econ
        .spawn_completed_structure(0, hq_h, 10, 10, 0, &mut entities, &mut terrain)
        .expect("hq0");
    let wf0 = econ
        .spawn_completed_structure(0, wf_h, 15, 10, 0, &mut entities, &mut terrain)
        .expect("wf0");
    let pwr0 = econ
        .spawn_completed_structure(0, pwr_h, 10, 15, 0, &mut entities, &mut terrain)
        .expect("pwr0");
    let _late0 = econ
        .spawn_completed_structure(0, late_h, 13, 15, 0, &mut entities, &mut terrain)
        .expect("late0");
    let _hq1 = econ
        .spawn_completed_structure(1, hq_h, 80, 80, 0, &mut entities, &mut terrain)
        .expect("hq1");

    // 1. MCR Recovery Survival Rule: destroy Player 0's HQ while holding completed War Factory + $2,600 (>= $2,500)!
    entities.remove(hq0);
    econ.step_tick(1, &mut entities, &mut terrain, &sockets);
    assert!(
        !econ.players[0].eliminated,
        "Player with WF + >= $2,500 must survive HQ loss"
    );
    assert_eq!(econ.match_outcome_by_slot[0], MatchOutcome::Ongoing);

    // Queue replacement MCR ($2,500): cash drops below $2,500 while streaming, yet mcr_in_wf_queue keeps Player 0 alive!
    econ.apply_command(
        &CommandHeader {
            player_slot: 0,
            opcode: CommandOpcode::EnqueueOrCancelUnit,
            primary_id: wf0,
            target_entity_id: mcr_h,
            ..CommandHeader::default()
        },
        2,
        &mut entities,
        &mut terrain,
        &sockets,
    )
    .expect("queue replacement MCR");
    for t in 2..60_u32 {
        econ.step_tick(t, &mut entities, &mut terrain, &sockets);
    }
    assert!(!econ.players[0].eliminated);
    let spawned_mcr_id = entities
        .as_slice()
        .iter()
        .find(|e| e.owner_slot == 0 && e.is_mcr_unit)
        .map(|e| e.entity_id)
        .expect("replacement MCR spawned");

    // Move MCR to clear ground and deploy into Command HQ
    if let Some(m) = entities.get_mut(spawned_mcr_id) {
        m.pos_x_cm = 24 * TILE_SIZE_CM + 150;
        m.pos_y_cm = 24 * TILE_SIZE_CM + 150;
    }
    econ.apply_command(
        &CommandHeader {
            player_slot: 0,
            opcode: CommandOpcode::DeployOrPackMcr,
            primary_id: spawned_mcr_id,
            ..CommandHeader::default()
        },
        61,
        &mut entities,
        &mut terrain,
        &sockets,
    )
    .expect("deploy MCR into HQ");

    // 2. Deterministic Stalemate Detector + Lz4Snapshot save/reload bit-identity!
    econ.stalemate.reset_on_qualifying_activity();
    econ.step_tick(62, &mut entities, &mut terrain, &sockets); // clears activity_this_tick -> quiet_ticks == 0

    // Attempt 1-tick scaffold start-and-cancel grief loop + Overcharge self-wear + allied/neutral combat damage + Late-Econ passive trickle:
    // NONE of these may reset quiet_ticks!
    econ.apply_command(
        &CommandHeader {
            player_slot: 0,
            opcode: CommandOpcode::ToggleOvercharge,
            primary_id: pwr0,
            ..CommandHeader::default()
        },
        63,
        &mut entities,
        &mut terrain,
        &sockets,
    )
    .expect("overcharge");

    for step in 0..STALEMATE_QUIET_THRESHOLD_TICKS {
        if step == 100 {
            econ.apply_command(
                &CommandHeader {
                    player_slot: 1,
                    opcode: CommandOpcode::PlaceScaffold,
                    primary_id: pwr_h,
                    target_x_cm: 84 * TILE_SIZE_CM + 150,
                    target_y_cm: 80 * TILE_SIZE_CM + 150,
                    ..CommandHeader::default()
                },
                63 + step,
                &mut entities,
                &mut terrain,
                &sockets,
            )
            .expect("grief place");
            let grief_sc = econ.players[1].scaffolds[0].entity_id;
            econ.apply_command(
                &CommandHeader {
                    player_slot: 1,
                    opcode: CommandOpcode::CancelScaffold,
                    primary_id: grief_sc,
                    ..CommandHeader::default()
                },
                63 + step,
                &mut entities,
                &mut terrain,
                &sockets,
            )
            .expect("grief cancel");
            // Friendly splash and neutral hit must NOT reset stalemate
            econ.stalemate
                .record_combat_damage(0, 0, 0, 0, EntityKind::Structure, 50);
            econ.stalemate
                .record_combat_damage(0, 0, 0xFF, 0xFF, EntityKind::NeutralGarrison, 100);
        }
        econ.step_tick(63 + step, &mut entities, &mut terrain, &sockets);
    }
    assert_eq!(econ.stalemate.quiet_ticks, STALEMATE_QUIET_THRESHOLD_TICKS);
    assert_eq!(
        econ.stalemate.stalemate_warning_ticks,
        STALEMATE_WARNING_COUNTDOWN_TICKS
    );

    // Save Lz4Snapshot midway through the visible stalemate countdown (after 400 countdown ticks),
    // reload into fresh structures with 0 heap allocations, and verify bit-exact parity through StalemateDraw!
    for s in 0..400_u32 {
        econ.step_tick(6_063 + s, &mut entities, &mut terrain, &sockets);
    }
    assert_eq!(
        econ.stalemate.stalemate_warning_ticks,
        STALEMATE_WARNING_COUNTDOWN_TICKS - 400
    );

    let mut raw_write = vec![0_u8; 256 * 1024];
    let mut lz4_buf = vec![0_u8; 256 * 1024];
    let mut raw_read = vec![0_u8; 256 * 1024];
    let mut entities_reloaded: SparseSet<EntityState> = SparseSet::with_default_capacities();
    let mut terrain_reloaded = TerrainGrid::new_flat_dry(128, 128, 1, 0);
    let mut econ_reloaded = EconomyProductionSystem::new(true);
    register_test_roster(&mut econ_reloaded);

    M02A_ALLOC_GATE.reset();
    let snap_len = {
        let mut sw = SnapshotWriter::new(&mut raw_write);
        terrain.write_snapshot(&mut sw).expect("write terrain");
        entities.write_snapshot(&mut sw).expect("write entities");
        econ.write_snapshot(&mut sw).expect("write econ");
        pack_lz4_snapshot_into(6_463, 0, sw.written_slice(), &mut lz4_buf).expect("pack lz4")
    };
    {
        let hdr = unpack_lz4_snapshot_into(&lz4_buf[0..snap_len as usize], &mut raw_read)
            .expect("unpack lz4");
        let mut sr = SnapshotReader::new(&raw_read[0..hdr.uncompressed_len as usize]);
        terrain_reloaded
            .read_snapshot(&mut sr)
            .expect("read terrain");
        entities_reloaded
            .read_snapshot(&mut sr)
            .expect("read entities");
        econ_reloaded.read_snapshot(&mut sr).expect("read econ");
    }

    // Advance remaining 2,000 countdown ticks on BOTH continuous and reloaded worlds
    for rem in 0..2_000_u32 {
        let t = 6_463 + rem;
        econ.step_tick(t, &mut entities, &mut terrain, &sockets);
        econ_reloaded.step_tick(t, &mut entities_reloaded, &mut terrain_reloaded, &sockets);
    }
    assert_eq!(
        M02A_ALLOC_GATE.total_alloc_ops(),
        0,
        "Lz4Snapshot pack/unpack + 2,000 stalemate ticks must perform 0 heap allocations"
    );

    assert_eq!(econ.match_end_reason, MatchEndReason::StalemateDraw);
    assert_eq!(econ.match_outcome_by_slot[0], MatchOutcome::DrawNoContest);
    assert_eq!(econ.match_outcome_by_slot[1], MatchOutcome::DrawNoContest);

    let hash_a = {
        let mut sh = SplitSubHasher::new(8_463);
        for e in entities.as_slice() {
            e.hash_into(&mut sh.entities);
        }
        econ.hash_into(&mut sh.economy);
        terrain.hash_into(&mut sh.terrain);
        sh.finish()
    };
    let hash_b = {
        let mut sh = SplitSubHasher::new(8_463);
        for e in entities_reloaded.as_slice() {
            e.hash_into(&mut sh.entities);
        }
        econ_reloaded.hash_into(&mut sh.economy);
        terrain_reloaded.hash_into(&mut sh.terrain);
        sh.finish()
    };
    assert_eq!(
        hash_a, hash_b,
        "Continuous vs Lz4Snapshot-reloaded SplitSubHashes must match bit-for-bit"
    );

    // Also verify qualifying opposing-team combat damage immediately cancels an active stalemate warning!
    let mut det = core_sim::StalemateDetector::new(true);
    for _ in 0..STALEMATE_QUIET_THRESHOLD_TICKS {
        assert!(!det.step_tick());
    }
    assert_eq!(
        det.stalemate_warning_ticks,
        STALEMATE_WARNING_COUNTDOWN_TICKS
    );
    det.record_combat_damage(0, 0, 1, 1, EntityKind::Unit, 45);
    assert!(!det.step_tick());
    assert_eq!(det.quiet_ticks, 0);
    assert_eq!(det.stalemate_warning_ticks, 0);
}
