use core::cell::Cell;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;

use core_sim::{
    AircraftFlightState, AirfieldFsmArena, AirfieldPadState, AltitudeBand, ArmorClass,
    BalanceMatrix, BallisticsArena384, BuildingUpgradeFlags, CANONICAL_SOUTH_FACING_CDEG,
    CloakMode, CommandHeader, CommandOpcode, EntityKind, EntityState, EntityStatusFlags,
    FireWeaponParams, INVALID_ENTITY_ID, MAX_ACTIVE_PROJECTILES, NativeWeaponSlot, NavDomain,
    PerPlayerGhostMap, PlayerSensorContext, PowerGridTier, SensorGrid4Hz, SensorMask,
    SnapshotReader, SnapshotWriter, SocketTables, SparseSet, SplitSubHasher, SplitSubHashes,
    TILE_SIZE_CM, TerrainGrid, TileCoverKind, TilePacked4B, VisibilityGateVerdict,
    WeaponDamageType, WeaponSlotFlags, apply_gated_attack_order_to_selection,
    can_weapon_engage_entity, can_weapon_intercept_ordnance, gate_player_command,
    pack_lz4_snapshot_into, step_visibility_target_locks, unpack_lz4_snapshot_into,
};

thread_local! {
    static M02B_SCOPE_DEPTH: Cell<u32> = const { Cell::new(0) };
    static M02B_THREAD_ALLOC_CALLS: Cell<u64> = const { Cell::new(0) };
    static M02B_THREAD_REALLOC_CALLS: Cell<u64> = const { Cell::new(0) };
}

struct CountingAllocator;

impl CountingAllocator {
    const fn new() -> Self {
        Self
    }

    fn begin_zero_alloc_scope(&self) {
        M02B_THREAD_ALLOC_CALLS.with(|c| c.set(0));
        M02B_THREAD_REALLOC_CALLS.with(|c| c.set(0));
        M02B_SCOPE_DEPTH.with(|d| d.set(d.get().saturating_add(1)));
    }

    fn end_zero_alloc_scope(&self) -> (u64, u64) {
        M02B_SCOPE_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
        (
            M02B_THREAD_ALLOC_CALLS.with(Cell::get),
            M02B_THREAD_REALLOC_CALLS.with(Cell::get),
        )
    }
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = M02B_SCOPE_DEPTH.try_with(|depth| {
            if depth.get() > 0 {
                let _ = M02B_THREAD_ALLOC_CALLS.try_with(|c| c.set(c.get().saturating_add(1)));
            }
        });
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = M02B_SCOPE_DEPTH.try_with(|depth| {
            if depth.get() > 0 {
                let _ = M02B_THREAD_REALLOC_CALLS.try_with(|c| c.set(c.get().saturating_add(1)));
            }
        });
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static M02B_ALLOC_GATE: CountingAllocator = CountingAllocator::new();
static M02B_TEST_LOCK: Mutex<()> = Mutex::new(());

fn default_two_player_contexts() -> [PlayerSensorContext; 8] {
    let mut ctx = [PlayerSensorContext::default(); 8];
    ctx[0] = PlayerSensorContext {
        active: true,
        team_id: 0,
        power_tier: PowerGridTier::Normal,
        has_active_radar_provider: true,
        global_revealed: false,
    };
    ctx[1] = PlayerSensorContext {
        active: true,
        team_id: 1,
        power_tier: PowerGridTier::Normal,
        has_active_radar_provider: true,
        global_revealed: false,
    };
    ctx
}

#[test]
fn sensor_grid_4hz_stealth_power_occlusion_and_frozen_ghosts() {
    let _lock = M02B_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut terrain = TerrainGrid::new_flat_dry(64, 64, 0, 0);
    let mut entities: SparseSet<EntityState> = SparseSet::new(128, 512);
    let mut sensors = SensorGrid4Hz::new(64, 64, 512);
    let mut ghosts = PerPlayerGhostMap::new();
    let mut player_ctx = default_two_player_contexts();
    let player_teams = [0_u8, 1, 2, 3, 4, 5, 6, 7];
    let player_active = [true, true, false, false, false, false, false, false];

    // 1. High-ground (+15% sight / +10% weapon range) & cliff/smoke occlusion:
    assert_eq!(
        SensorGrid4Hz::apply_high_ground_sight_bonus_cm(2_000, 2, 0),
        2_300
    );
    assert_eq!(
        SensorGrid4Hz::apply_high_ground_weapon_range_cm(3_000, 2, 0, NavDomain::Ground),
        3_300
    );

    // Place an actual cliff wall at x = 6, y = 8..=12 (elevation 2 vs observer elevation 0 at tile (10, 10)).
    for cy in 8..=12_u16 {
        terrain.set_tile(6, cy, TilePacked4B::impassable_cliff(2, 0), 0);
    }
    // Use Smoke Cloud occlusion directly on SensorGrid4Hz at tile (15, 10) = (4650, 3150):
    assert!(sensors.spawn_smoke_cloud(4_650, 3_150, 350, 40));

    // Player 0 scout at tile (10, 10) -> (3150, 3150), sight 3000 cm (10 tiles), radar 4500 cm (15 tiles).
    entities
        .insert(
            1,
            EntityState {
                entity_id: 1,
                owner_slot: 0,
                team_id: 0,
                kind: EntityKind::Unit,
                hp_current: 300,
                hp_max_base: 300,
                hp_max_effective: 300,
                pos_x_cm: 3_150,
                pos_y_cm: 3_150,
                sight_radius_cm: 3_000,
                radar_radius_cm: 4_500,
                ..EntityState::default()
            },
        )
        .unwrap();

    // Enemy structure at tile (12, 10) -> (3900, 3300) inside Visual sight of scout 1!
    entities
        .insert(
            20,
            EntityState {
                entity_id: 20,
                prototype_hash_id: 0xABCD_0001,
                archetype_id: 7,
                owner_slot: 1,
                team_id: 1,
                kind: EntityKind::Structure,
                armor_class: ArmorClass::StructureReinforced,
                hp_current: 2_400,
                hp_max_base: 2_400,
                hp_max_effective: 2_400,
                pos_x_cm: 3_900,
                pos_y_cm: 3_300,
                footprint_x0: 12,
                footprint_y0: 10,
                footprint_w: 2,
                footprint_h: 2,
                ..EntityState::default()
            },
        )
        .unwrap();

    // Enemy mobile tank hidden behind smoke at tile (18, 10) -> (5550, 3150) (within Radar 4500? 5550-3150=2400 <= 4500,
    // so Visual is blocked by smoke at (15,10) while Radar sees it unless LowPower or EW_Jam!).
    entities
        .insert(
            21,
            EntityState {
                entity_id: 21,
                owner_slot: 1,
                team_id: 1,
                kind: EntityKind::Unit,
                hp_current: 720,
                hp_max_base: 720,
                hp_max_effective: 720,
                pos_x_cm: 5_550,
                pos_y_cm: 3_150,
                ..EntityState::default()
            },
        )
        .unwrap();

    assert!(sensors.step_tick(0, false, &terrain, &mut entities, &player_ctx));
    ghosts.sync_visual_only(0, &player_teams, &player_active, &sensors, &entities);

    // Tile (4, 10) behind cliff wall x = 6 has NO Visual, ONLY Radar; tile (18, 10) behind smoke at (15, 10) also has NO Visual, ONLY Radar!
    assert!(!sensors.is_tile_visually_seen(0, 4, 10));
    assert_ne!(sensors.tile_mask(0, 4, 10) & SensorMask::RADAR, 0);
    assert!(!sensors.is_tile_visually_seen(0, 18, 10));
    assert_ne!(sensors.tile_mask(0, 18, 10) & SensorMask::RADAR, 0);
    assert!(sensors.is_entity_visible_visual_or_radar(0, 21));

    // LowPower shuts off Radar completely (`SPEC.md` §4.1)!
    player_ctx[0].power_tier = PowerGridTier::LowPower;
    assert!(sensors.step_tick(5, false, &terrain, &mut entities, &player_ctx));
    assert_eq!(sensors.tile_mask(0, 18, 10) & SensorMask::RADAR, 0);
    assert!(!sensors.is_entity_visible_visual_or_radar(0, 21));

    // Attacking hidden mobile unit 21 outside `(Visual | Radar)` MUST become `NoOp`!
    let atk_hidden_mobile = CommandHeader {
        turn_id: 3,
        player_slot: 0,
        opcode: CommandOpcode::AttackEntity,
        target_entity_id: 21,
        sel_count: 1,
        ..CommandHeader::default()
    };
    let v_mobile = gate_player_command(
        atk_hidden_mobile,
        &player_teams,
        &sensors,
        &ghosts,
        &entities,
    );
    assert_eq!(
        v_mobile.header().opcode,
        CommandOpcode::NoOp,
        "AttackEntity on hidden mobile unit must be rejected as NoOp"
    );

    // 2. Frozen Ghost Zero-Leak Proof:
    // Structure 20 WAS scouted at tick 0 -> `ghosts` holds a FrozenGhostRecord for player 0.
    assert_eq!(ghosts.active_ghost_count(0), 1);
    // Pull scout 1 far away to (15000, 15000) so structure 20 leaves both Visual (3000 cm) and Radar (4500 cm)!
    entities.get_mut(1).unwrap().pos_x_cm = 15_000;
    entities.get_mut(1).unwrap().pos_y_cm = 15_000;
    player_ctx[0].power_tier = PowerGridTier::Normal;
    assert!(sensors.step_tick(10, false, &terrain, &mut entities, &player_ctx));
    ghosts.sync_visual_only(10, &player_teams, &player_active, &sensors, &entities);
    assert!(!sensors.is_entity_visible_visual_or_radar(0, 20));
    assert_eq!(ghosts.active_ghost_count(0), 1);

    // Gate AttackEntity(20) while structure 20 is STILL ALIVE in fog:
    let atk_ghost_cmd = CommandHeader {
        turn_id: 6,
        player_slot: 0,
        opcode: CommandOpcode::AttackEntity,
        target_entity_id: 20,
        sel_count: 1,
        ..CommandHeader::default()
    };
    let verdict_when_alive =
        gate_player_command(atk_ghost_cmd, &player_teams, &sensors, &ghosts, &entities);

    // Now Enemy Player 1 SECRETLY SELLS/DESTROYS structure 20 inside Fog-of-War!
    entities.remove(20);
    assert!(sensors.step_tick(15, false, &terrain, &mut entities, &player_ctx));
    ghosts.sync_visual_only(15, &player_teams, &player_active, &sensors, &entities);
    assert_eq!(
        ghosts.active_ghost_count(0),
        1,
        "Frozen Ghost MUST NOT vanish in Fog-of-War before Visual re-scouts the footprint!"
    );

    let verdict_when_sold_in_fog =
        gate_player_command(atk_ghost_cmd, &player_teams, &sensors, &ghosts, &entities);
    assert_eq!(
        verdict_when_alive, verdict_when_sold_in_fog,
        "Zero-Leak Invariant: Command gate output MUST be 100% bit-identical whether ghost structure is alive or sold in fog!"
    );
    assert!(matches!(
        verdict_when_sold_in_fog,
        VisibilityGateVerdict::RewrittenToGhostFootprint { .. }
    ));
    assert_eq!(
        verdict_when_sold_in_fog.header().opcode,
        CommandOpcode::AttackGhostFootprint
    );

    apply_gated_attack_order_to_selection(verdict_when_sold_in_fog.header(), &[1], &mut entities);
    assert_eq!(entities.get(1).unwrap().ghost_target_entity_id, 20);

    // Move scout 1 back to (3150, 3150) so live Visual observes the empty footprint -> ghost clears & unit order clears!
    entities.get_mut(1).unwrap().pos_x_cm = 3_150;
    entities.get_mut(1).unwrap().pos_y_cm = 3_150;
    assert!(sensors.step_tick(20, false, &terrain, &mut entities, &player_ctx));
    ghosts.sync_visual_only(20, &player_teams, &player_active, &sensors, &entities);
    step_visibility_target_locks(&sensors, &ghosts, &mut entities);
    assert_eq!(ghosts.active_ghost_count(0), 0);
    assert_eq!(
        entities.get(1).unwrap().ghost_target_entity_id,
        INVALID_ENTITY_ID
    );

    // 3. Precision Stealth rules (`Infiltrator` mobile cloak, `Chameleon <= 50%`, `60t`/`40t` fire reveal, `<= 750 cm` proximity, `Sensor_Mast_Extension`):
    entities
        .insert(
            30,
            EntityState {
                entity_id: 30,
                owner_slot: 1,
                team_id: 1,
                kind: EntityKind::Unit,
                hp_current: 200,
                hp_max_base: 200,
                hp_max_effective: 200,
                pos_x_cm: 4_500, // 1350 cm away from scout 1 (> 750 cm proximity, inside scout 3000 cm sight)
                pos_y_cm: 3_150,
                base_speed_cm_per_sec: 500,
                current_speed_cm_per_sec: 500, // Moving at 100% speed -> Infiltrator stays cloaked!
                cloak_mode: CloakMode::MobileCloak,
                has_ghost_frequency_doctrine: true,
                ..EntityState::default()
            },
        )
        .unwrap();
    entities
        .insert(
            31,
            EntityState {
                entity_id: 31,
                owner_slot: 1,
                team_id: 1,
                kind: EntityKind::Unit,
                hp_current: 800,
                hp_max_base: 800,
                hp_max_effective: 800,
                pos_x_cm: 4_500,
                pos_y_cm: 3_450,
                base_speed_cm_per_sec: 800,
                current_speed_cm_per_sec: 600, // 75% speed > 50% -> Chameleon breaks cloak!
                cloak_mode: CloakMode::ChameleonHalfSpeed,
                ..EntityState::default()
            },
        )
        .unwrap();

    assert!(sensors.step_tick(25, true, &terrain, &mut entities, &player_ctx));
    assert!(
        !sensors.is_entity_visible_visual_or_radar(0, 30),
        "Moving Infiltrator outside 2.5t proximity & without detector must stay unrevealed"
    );
    assert!(
        sensors.is_entity_visible_visual_or_radar(0, 31),
        "Chameleon moving at > 50% speed must be uncloaked and visible"
    );

    // Slow Chameleon 31 to <= 50% speed (400 <= 400) -> cloaks!
    entities.get_mut(31).unwrap().current_speed_cm_per_sec = 400;
    assert!(sensors.step_tick(30, true, &terrain, &mut entities, &player_ctx));
    assert!(!sensors.is_entity_visible_visual_or_radar(0, 31));

    // Firing reveals Infiltrator 30 (with Ghost_Frequency) for exactly 40 ticks (vs 60 ticks on Chameleon 31)!
    entities
        .get_mut(30)
        .unwrap()
        .trigger_weapon_fire_stealth_reveal();
    entities
        .get_mut(31)
        .unwrap()
        .trigger_weapon_fire_stealth_reveal();
    assert_eq!(entities.get(30).unwrap().stealth_fire_reveal_ticks, 40);
    assert_eq!(entities.get(31).unwrap().stealth_fire_reveal_ticks, 60);

    // Clear fire reveal timers and test `<= 2.5` tiles (`750 cm`) proximity reveal & `Sensor_Mast_Extension` (`Detect(8t)` = `2400 cm`):
    entities.get_mut(30).unwrap().stealth_fire_reveal_ticks = 0;
    entities.get_mut(30).unwrap().pos_x_cm = 3_850; // 700 cm <= 750 cm from scout 1!
    assert!(sensors.step_tick(35, true, &terrain, &mut entities, &player_ctx));
    assert!(
        sensors.is_entity_visible_visual_or_radar(0, 30),
        "Enemy within <= 2.5 tiles (750 cm) must auto-reveal cloaked unit"
    );

    entities.get_mut(30).unwrap().pos_x_cm = 5_100; // 1950 cm away (> 750 cm, <= 2400 cm)
    assert!(sensors.step_tick(40, true, &terrain, &mut entities, &player_ctx));
    assert!(!sensors.is_entity_visible_visual_or_radar(0, 30));

    // Upgrade scout/HQ with Sensor_Mast_Extension -> grants `Detect(8t)` (`2400 cm`)!
    entities.get_mut(1).unwrap().upgrade_flags |= BuildingUpgradeFlags::SENSOR_MAST_EXTENSION;
    assert!(sensors.step_tick(45, true, &terrain, &mut entities, &player_ctx));
    assert!(
        sensors.is_entity_visible_visual_or_radar(0, 30),
        "Sensor_Mast_Extension must reveal stealthed enemy within 8 tiles (2400 cm)"
    );
}

#[test]
fn ballistics_384_overkill_avoidance_aps_ciws_emcon_and_blind_splash() {
    let _lock = M02B_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut terrain = TerrainGrid::new_flat_dry(64, 64, 0, 0);
    let balance = BalanceMatrix::canonical_v42();
    let mut entities: SparseSet<EntityState> = SparseSet::new(1024, 2048);
    let mut sensors = SensorGrid4Hz::new(64, 64, 2048);
    let mut ballistics = BallisticsArena384::new();
    let power_tiers = [PowerGridTier::Normal; 8];
    let mut player_ctx = default_two_player_contexts();
    player_ctx[0].global_revealed = true;
    player_ctx[1].global_revealed = true;

    // 1. Overkill Avoidance (`in_flight_projected_damage`) + Zero Cumulative Drift under APS/CIWS/Cover changes:
    // Spawn 6 Player-0 ATGM launchers targeting 3 low-HP Player-1 light vehicles (each 180 HP; each ATGM deals 100 * 1.20 * 1.25 = 150 dmg,
    // so 2 missiles = 300 >= 180 HP dooms Target 101 -> launchers 3 & 4 automatically switch to Target 102, and 5 & 6 switch to Target 103!).
    for idx in 0..6_u32 {
        let lid = 10 + idx;
        entities
            .insert(
                lid,
                EntityState {
                    entity_id: lid,
                    owner_slot: 0,
                    team_id: 0,
                    kind: EntityKind::Unit,
                    hp_current: 240,
                    hp_max_base: 240,
                    hp_max_effective: 240,
                    pos_x_cm: 1_500,
                    pos_y_cm: 1_500 + (idx as i32) * 80,
                    sight_radius_cm: 4_500,
                    native_weapon_count: 1,
                    native_weapons: [
                        NativeWeaponSlot {
                            active: true,
                            damage_type: WeaponDamageType::AtgmTopAttack,
                            base_damage_hp: 100,
                            base_cooldown_ticks: 40,
                            range_cm: 3_600,
                            projectile_speed_cm_per_sec: 1_800,
                            flags: WeaponSlotFlags::CAN_TARGET_GROUND,
                            ..NativeWeaponSlot::default()
                        },
                        NativeWeaponSlot::default(),
                    ],
                    ..EntityState::default()
                },
            )
            .unwrap();
    }

    for tidx in 0..3_u32 {
        let tid = 101 + tidx;
        entities
            .insert(
                tid,
                EntityState {
                    entity_id: tid,
                    owner_slot: 1,
                    team_id: 1,
                    kind: EntityKind::Unit,
                    armor_class: ArmorClass::LightVehicleDrone,
                    hp_current: 180,
                    hp_max_base: 180,
                    hp_max_effective: 180,
                    pos_x_cm: 3_600,
                    pos_y_cm: 1_500 + (tidx as i32) * 150,
                    // Give Target 101 APS (`100t` CD) and change Target 102's tile to Rubble mid-flight
                    // to prove zero cumulative drift on `in_flight_projected_damage`!
                    aps_cooldown_max_ticks: if tid == 101 { 100 } else { 0 },
                    ..EntityState::default()
                },
            )
            .unwrap();
    }

    sensors.recompute_all_now(0, &terrain, entities.as_slice(), &player_ctx);

    let mut chosen_targets = [0_u32; 6];
    let mut fire_rep = Default::default();
    for idx in 0..6_u32 {
        let lid = 10 + idx;
        let shooter = entities.get(lid).copied().unwrap();
        let auto_tid = BallisticsArena384::select_autonomous_target(
            &shooter,
            &shooter.native_weapons[0],
            &terrain,
            &sensors,
            &balance,
            &entities,
        )
        .expect("autonomous target");
        chosen_targets[idx as usize] = auto_tid;
        assert!(ballistics.fire_weapon(
            FireWeaponParams {
                shooter_id: lid,
                weapon_slot_index: 0,
                target_entity_id: auto_tid,
                target_x_cm: 0,
                target_y_cm: 0,
                target_z_cm: 0,
                is_attack_ground: false,
                is_superweapon_or_self_detonate: false,
            },
            &power_tiers,
            &terrain,
            &sensors,
            &balance,
            &mut entities,
            &mut fire_rep,
        ));
    }

    // Verify salvos distributed evenly across all 3 targets (2 shots each) instead of all 6 overkilling 101!
    assert_eq!(chosen_targets.iter().filter(|&&t| t == 101).count(), 2);
    assert_eq!(chosen_targets.iter().filter(|&&t| t == 102).count(), 2);
    assert_eq!(chosen_targets.iter().filter(|&&t| t == 103).count(), 2);

    // Mid-flight: promote Target 102's tile cover to Rubble (changing actual impact damage vs launch reservation!)
    // and place an enemy CIWS turret near Target 103 to shoot down incoming ordnance!
    let t102_tile = terrain.world_cm_to_clamped_tile(3_600, 1_650);
    let mut r_tile = terrain.tile_at(t102_tile.x, t102_tile.y);
    r_tile.set_cover_kind(TileCoverKind::Rubble);
    terrain.set_tile(t102_tile.x, t102_tile.y, r_tile, 1);

    entities
        .insert(
            150,
            EntityState {
                entity_id: 150,
                owner_slot: 1,
                team_id: 1,
                kind: EntityKind::Structure,
                hp_current: 1_000,
                hp_max_base: 1_000,
                hp_max_effective: 1_000,
                pos_x_cm: 3_400,
                pos_y_cm: 1_800,
                native_weapon_count: 1,
                native_weapons: [
                    NativeWeaponSlot {
                        active: true,
                        damage_type: WeaponDamageType::AutoCannonCiws,
                        base_damage_hp: 70,
                        base_cooldown_ticks: 5,
                        range_cm: 2_400,
                        flags: WeaponSlotFlags::IS_CIWS | WeaponSlotFlags::CAN_TARGET_LOW_ALT,
                        ..NativeWeaponSlot::default()
                    },
                    NativeWeaponSlot::default(),
                ],
                ..EntityState::default()
            },
        )
        .unwrap();

    let mut total_aps = 0_u32;
    let mut total_ciws = 0_u32;
    for _ in 0..40_u32 {
        let rep = ballistics.step_tick(&power_tiers, &terrain, &balance, &mut entities);
        total_aps += rep.aps_interceptions;
        total_ciws += rep.ciws_interceptions;
    }
    assert!(
        total_aps >= 1,
        "Target 101 APS must deterministically block 1 incoming missile"
    );
    assert!(
        total_ciws >= 1,
        "CIWS turret 150 must deterministically intercept incoming ordnance"
    );
    assert_eq!(ballistics.active_projectile_count(), 0);

    // Zero Cumulative Drift Proof: EVERY surviving target MUST have `in_flight_projected_damage == 0`!
    for tid in [101_u32, 102, 103] {
        if let Some(t) = entities.get(tid) {
            assert_eq!(
                t.in_flight_projected_damage, 0,
                "Target {tid} must have exact 0 residual in_flight_projected_damage after all missiles resolve"
            );
        }
    }

    // 2. `EMCON > 2.5t` (`> 750 cm`) `ARM` deflection + `AttackGround` 100% blind splash on stealthed unit:
    entities
        .insert(
            200,
            EntityState {
                entity_id: 200,
                owner_slot: 0,
                team_id: 0,
                kind: EntityKind::Unit,
                altitude_band: AltitudeBand::HighAlt,
                domain: NavDomain::Air,
                hp_current: 440,
                hp_max_base: 440,
                hp_max_effective: 440,
                pos_x_cm: 6_000,
                pos_y_cm: 6_000,
                pos_z_cm: 900,
                native_weapon_count: 2,
                native_weapons: [
                    NativeWeaponSlot {
                        active: true,
                        damage_type: WeaponDamageType::AtgmTopAttack,
                        base_damage_hp: 200,
                        base_cooldown_ticks: 20,
                        range_cm: 4_500,
                        projectile_speed_cm_per_sec: 2_400,
                        flags: WeaponSlotFlags::CAN_TARGET_GROUND
                            | WeaponSlotFlags::IS_ANTI_RADIATION_ARM,
                        ..NativeWeaponSlot::default()
                    },
                    NativeWeaponSlot {
                        active: true,
                        damage_type: WeaponDamageType::ArtilleryHeSiege,
                        base_damage_hp: 100,
                        base_cooldown_ticks: 20,
                        range_cm: 6_000,
                        splash_radius_cm: 450,
                        projectile_speed_cm_per_sec: 3_000,
                        flags: WeaponSlotFlags::CAN_TARGET_GROUND
                            | WeaponSlotFlags::IS_BALLISTIC_ARC,
                        ..NativeWeaponSlot::default()
                    },
                ],
                ..EntityState::default()
            },
        )
        .unwrap();

    // Enemy SAM EMCON site at (9000, 6000) -> 3000 cm (> 750 cm) away!
    entities
        .insert(
            201,
            EntityState {
                entity_id: 201,
                owner_slot: 1,
                team_id: 1,
                kind: EntityKind::Structure,
                armor_class: ArmorClass::StructureReinforced,
                hp_current: 1_200,
                hp_max_base: 1_200,
                hp_max_effective: 1_200,
                pos_x_cm: 9_000,
                pos_y_cm: 6_000,
                ..EntityState::default()
            },
        )
        .unwrap();

    // Enemy stealthed Infiltrator at (8000, 8000) + allied unit at (8100, 8000) inside 450 cm artillery splash!
    entities
        .insert(
            202,
            EntityState {
                entity_id: 202,
                owner_slot: 1,
                team_id: 1,
                kind: EntityKind::Unit,
                armor_class: ArmorClass::InfantryUnarmored,
                hp_current: 200,
                hp_max_base: 200,
                hp_max_effective: 200,
                pos_x_cm: 8_000,
                pos_y_cm: 8_000,
                cloak_mode: CloakMode::MobileCloak,
                status_flags: EntityStatusFlags::STEALTHED,
                ..EntityState::default()
            },
        )
        .unwrap();
    entities
        .insert(
            203,
            EntityState {
                entity_id: 203,
                owner_slot: 0,
                team_id: 0,
                kind: EntityKind::Unit,
                armor_class: ArmorClass::InfantryUnarmored,
                hp_current: 200,
                hp_max_base: 200,
                hp_max_effective: 200,
                pos_x_cm: 8_100,
                pos_y_cm: 8_000,
                ..EntityState::default()
            },
        )
        .unwrap();

    sensors.recompute_all_now(10, &terrain, entities.as_slice(), &player_ctx);

    // Fire ARM at SAM 201 and AttackGround BallisticArc at (8000, 8000):
    assert!(ballistics.fire_weapon(
        FireWeaponParams {
            shooter_id: 200,
            weapon_slot_index: 0,
            target_entity_id: 201,
            target_x_cm: 9_000,
            target_y_cm: 6_000,
            target_z_cm: 0,
            is_attack_ground: false,
            is_superweapon_or_self_detonate: false,
        },
        &power_tiers,
        &terrain,
        &sensors,
        &balance,
        &mut entities,
        &mut fire_rep,
    ));
    assert!(entities.get(201).unwrap().in_flight_projected_damage > 0);

    // Activate EMCON on SAM 201 while ARM is > 750 cm away -> deflects with 0 damage & 0 reservation leak!
    entities.get_mut(201).unwrap().status_flags |= EntityStatusFlags::EMCON_ACTIVE;

    assert!(ballistics.fire_weapon(
        FireWeaponParams {
            shooter_id: 200,
            weapon_slot_index: 1,
            target_entity_id: INVALID_ENTITY_ID,
            target_x_cm: 8_000,
            target_y_cm: 8_000,
            target_z_cm: 0,
            is_attack_ground: true,
            is_superweapon_or_self_detonate: false,
        },
        &power_tiers,
        &terrain,
        &sensors,
        &balance,
        &mut entities,
        &mut fire_rep,
    ));

    let mut emcon_deflections = 0_u32;
    for _ in 0..35_u32 {
        let rep = ballistics.step_tick(&power_tiers, &terrain, &balance, &mut entities);
        emcon_deflections += rep.emcon_arm_deflections;
    }
    assert_eq!(emcon_deflections, 1);
    assert_eq!(entities.get(201).unwrap().hp_current, 1_200);
    assert_eq!(entities.get(201).unwrap().in_flight_projected_damage, 0);

    // Stealthed Infiltrator 202 took 100% Artillery_HE_Siege vs Infantry_Unarmored (100 * 1.45 = 145 dmg -> 55 HP left),
    // while allied squad 203 took 25% friendly splash (25 * 1.45 = 36 dmg -> 164 HP left)!
    assert_eq!(entities.get(202).unwrap().hp_current, 55);
    assert_eq!(entities.get(203).unwrap().hp_current, 164);

    // 3. Overflow `Delayed-Tick Hitscan` beyond `384` active projectiles (`0` dropped damage!):
    entities
        .insert(
            300,
            EntityState {
                entity_id: 300,
                owner_slot: 1,
                team_id: 1,
                kind: EntityKind::Structure,
                armor_class: ArmorClass::StructureReinforced,
                hp_current: 50_000,
                hp_max_base: 50_000,
                hp_max_effective: 50_000,
                pos_x_cm: 12_000,
                pos_y_cm: 12_000,
                ..EntityState::default()
            },
        )
        .unwrap();
    for i in 0..420_u32 {
        let sid = 400 + i;
        entities
            .insert(
                sid,
                EntityState {
                    entity_id: sid,
                    owner_slot: 0,
                    team_id: 0,
                    kind: EntityKind::Unit,
                    hp_current: 100,
                    hp_max_base: 100,
                    hp_max_effective: 100,
                    pos_x_cm: 10_500,
                    pos_y_cm: 12_000,
                    native_weapon_count: 1,
                    native_weapons: [
                        NativeWeaponSlot {
                            active: true,
                            damage_type: WeaponDamageType::AtKineticAp,
                            base_damage_hp: 10,
                            base_cooldown_ticks: 20,
                            range_cm: 3_000,
                            projectile_speed_cm_per_sec: 1_500,
                            flags: WeaponSlotFlags::CAN_TARGET_GROUND,
                            ..NativeWeaponSlot::default()
                        },
                        NativeWeaponSlot::default(),
                    ],
                    ..EntityState::default()
                },
            )
            .unwrap();
    }
    sensors.recompute_all_now(20, &terrain, entities.as_slice(), &player_ctx);
    for i in 0..420_u32 {
        assert!(ballistics.fire_weapon(
            FireWeaponParams {
                shooter_id: 400 + i,
                weapon_slot_index: 0,
                target_entity_id: 300,
                target_x_cm: 12_000,
                target_y_cm: 12_000,
                target_z_cm: 0,
                is_attack_ground: false,
                is_superweapon_or_self_detonate: false,
            },
            &power_tiers,
            &terrain,
            &sensors,
            &balance,
            &mut entities,
            &mut fire_rep,
        ));
    }
    assert_eq!(ballistics.active_projectile_count(), MAX_ACTIVE_PROJECTILES);
    assert_eq!(
        ballistics.active_overflow_count(),
        420 - MAX_ACTIVE_PROJECTILES
    );

    for _ in 0..30_u32 {
        ballistics.step_tick(&power_tiers, &terrain, &balance, &mut entities);
    }
    assert_eq!(ballistics.active_projectile_count(), 0);
    assert_eq!(ballistics.active_overflow_count(), 0);
    // 420 shots * (10 * 9500 / 10000 = 9 dmg each) = 3780 exact damage (`0` dropped damage & `0` residual reservation)!
    assert_eq!(entities.get(300).unwrap().hp_current, 50_000 - 420 * 9);
    assert_eq!(entities.get(300).unwrap().in_flight_projected_damage, 0);
}

#[test]
fn airfield_4pad_forward_taxi_low_alt_pad_free_altitude_aa_and_orphan_loiter() {
    let _lock = M02B_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sockets =
        SocketTables::from_json_str(include_str!("../../../data/sockets_m02_tables.json"))
            .expect("sockets_m02_tables.json");
    let af_spec = &sockets.airfield;
    let mut entities: SparseSet<EntityState> = SparseSet::new(64, 256);
    let mut airfields = AirfieldFsmArena::new();

    // 1. Altitude AA Matrix verification:
    let ciws_weapon = NativeWeaponSlot {
        active: true,
        damage_type: WeaponDamageType::AutoCannonCiws,
        base_damage_hp: 25,
        range_cm: 3_000,
        flags: WeaponSlotFlags::IS_CIWS | WeaponSlotFlags::CAN_TARGET_LOW_ALT,
        ..NativeWeaponSlot::default()
    };
    let sam_weapon = NativeWeaponSlot {
        active: true,
        damage_type: WeaponDamageType::FlakSamAa,
        base_damage_hp: 65,
        range_cm: 4_200,
        flags: WeaponSlotFlags::CAN_TARGET_LOW_ALT | WeaponSlotFlags::CAN_TARGET_HIGH_ALT,
        ..NativeWeaponSlot::default()
    };
    let low_alt_dummy = EntityState {
        altitude_band: AltitudeBand::LowAlt,
        ..EntityState::default()
    };
    let high_alt_dummy = EntityState {
        altitude_band: AltitudeBand::HighAlt,
        ..EntityState::default()
    };
    assert!(can_weapon_engage_entity(&ciws_weapon, &low_alt_dummy));
    assert!(
        !can_weapon_engage_entity(&ciws_weapon, &high_alt_dummy),
        "CIWS must NEVER directly target High-Alt Strike Jet airframes"
    );
    assert!(can_weapon_intercept_ordnance(&ciws_weapon, true));
    assert!(can_weapon_engage_entity(&sam_weapon, &low_alt_dummy));
    assert!(can_weapon_engage_entity(&sam_weapon, &high_alt_dummy));

    // 2. Spawn Tactical Airfield (eid 1) at (3000, 3000) + friendly Command HQ (eid 2) at (1200, 1200):
    entities
        .insert(
            1,
            EntityState {
                entity_id: 1,
                owner_slot: 0,
                team_id: 0,
                kind: EntityKind::Structure,
                hp_current: 2_000,
                hp_max_base: 2_000,
                hp_max_effective: 2_000,
                pos_x_cm: 3_000,
                pos_y_cm: 3_000,
                hull_yaw_cdeg: CANONICAL_SOUTH_FACING_CDEG,
                footprint_w: 4,
                footprint_h: 4,
                ..EntityState::default()
            },
        )
        .unwrap();
    entities
        .insert(
            2,
            EntityState {
                entity_id: 2,
                owner_slot: 0,
                team_id: 0,
                kind: EntityKind::Structure,
                hp_current: 3_500,
                hp_max_base: 3_500,
                hp_max_effective: 3_500,
                pos_x_cm: 1_200,
                pos_y_cm: 1_200,
                footprint_w: 4,
                footprint_h: 4,
                ..EntityState::default()
            },
        )
        .unwrap();
    assert!(airfields.register_airfield(1, 0, 0));
    assert_eq!(airfields.free_pad_count(1), 4);

    // 3. Spawn 2 `Low-Alt` Gunships (eids 10, 11) -> MUST launch pad-free without consuming any of the 4 pads!
    for gid in [10_u32, 11] {
        entities
            .insert(
                gid,
                EntityState {
                    entity_id: gid,
                    owner_slot: 0,
                    team_id: 0,
                    kind: EntityKind::Unit,
                    domain: NavDomain::Air,
                    altitude_band: AltitudeBand::LowAlt,
                    hp_current: 400, // damaged to verify 900cm Airfield aura passive repair
                    hp_max_base: 520,
                    hp_max_effective: 520,
                    pos_x_cm: 3_000,
                    pos_y_cm: 3_300,
                    base_speed_cm_per_sec: 1_500,
                    ..EntityState::default()
                },
            )
            .unwrap();
        assert!(airfields.register_aircraft(
            gid,
            1,
            AltitudeBand::LowAlt,
            3_000,
            3_400,
            af_spec,
            &mut entities,
        ));
    }
    assert_eq!(
        airfields.free_pad_count(1),
        4,
        "Low-Alt Gunships must NOT occupy or reserve any of the 4 Strike Jet pads!"
    );

    // 4. Spawn 4 `High-Alt` Strike Jets (eids 20..=23) -> fills all 4 pads (`0` free pads left; 5th jet rejected):
    for jid in 20..=23_u32 {
        entities
            .insert(
                jid,
                EntityState {
                    entity_id: jid,
                    owner_slot: 0,
                    team_id: 0,
                    kind: EntityKind::Unit,
                    domain: NavDomain::Air,
                    altitude_band: AltitudeBand::HighAlt,
                    hp_current: 440,
                    hp_max_base: 440,
                    hp_max_effective: 440,
                    base_speed_cm_per_sec: 2_700,
                    ammo_current: 2,
                    ammo_max: 2,
                    ..EntityState::default()
                },
            )
            .unwrap();
        assert!(airfields.register_aircraft(
            jid,
            1,
            AltitudeBand::HighAlt,
            9_000,
            9_000,
            af_spec,
            &mut entities,
        ));
    }
    assert_eq!(airfields.free_pad_count(1), 0);

    // Order all 4 Strike Jets on a Southward sortie and verify STRICTLY FORWARD taxi & takeoff (`Δy >= 0` every tick)!
    for jid in 20..=23_u32 {
        assert!(airfields.order_sortie(jid, 3_000, 9_500));
    }
    let mut prev_y = [0_i32; 4];
    for i in 0..4_u32 {
        prev_y[i as usize] = entities.get(20 + i).unwrap().pos_y_cm;
    }

    for _ in 0..60_u32 {
        airfields.step_tick(af_spec, &mut entities);
        for i in 0..4_u32 {
            let jid = 20 + i;
            let st = airfields.aircraft_record(jid).unwrap().state;
            let cur_y = entities.get(jid).unwrap().pos_y_cm;
            if matches!(
                st,
                AircraftFlightState::TaxiToRunway | AircraftFlightState::TakeoffRoll
            ) {
                assert!(
                    cur_y >= prev_y[i as usize],
                    "Pad {i} Strike Jet MUST taxi/takeoff strictly forward (+Y South, Δy >= 0), got {cur_y} < {}",
                    prev_y[i as usize]
                );
            }
            prev_y[i as usize] = cur_y;
        }
    }

    // All 4 Strike Jets are now `AirborneSortie` at `z = 900`, and Gunship 10 repaired inside 900cm aura!
    for jid in 20..=23_u32 {
        assert_eq!(
            airfields.aircraft_record(jid).unwrap().state,
            AircraftFlightState::AirborneSortie
        );
        assert_eq!(entities.get(jid).unwrap().pos_z_cm, 900);
    }
    assert!(entities.get(10).unwrap().hp_current > 400);

    // 5. Destroy Airfield 1 while all 4 Strike Jets are airborne -> transitions cleanly to `OrphanLoiter` over HQ (eid 2)!
    entities.get_mut(1).unwrap().hp_current = 0;
    // Drain Jet 20's ammo (`0`) and damage it (`300 HP`) to verify OrphanLoiter does NOT crash OR reload/repair without a pad:
    entities.get_mut(20).unwrap().ammo_current = 0;
    entities.get_mut(20).unwrap().hp_current = 300;

    for _ in 0..25_u32 {
        airfields.step_tick(af_spec, &mut entities);
    }
    for jid in 20..=23_u32 {
        let rec = airfields.aircraft_record(jid).unwrap();
        assert_eq!(rec.state, AircraftFlightState::OrphanLoiter);
        assert_eq!(rec.loiter_anchor_entity_id, 2);
        assert!(entities.get(jid).unwrap().hp_current > 0);
    }
    assert_eq!(entities.get(20).unwrap().ammo_current, 0);
    assert_eq!(entities.get(20).unwrap().hp_current, 300);

    // Construct a replacement Airfield (eid 3) -> all 4 OrphanLoiter jets deterministically rebind!
    entities
        .insert(
            3,
            EntityState {
                entity_id: 3,
                owner_slot: 0,
                team_id: 0,
                kind: EntityKind::Structure,
                hp_current: 2_000,
                hp_max_base: 2_000,
                hp_max_effective: 2_000,
                pos_x_cm: 2_400,
                pos_y_cm: 2_400,
                hull_yaw_cdeg: CANONICAL_SOUTH_FACING_CDEG,
                footprint_w: 4,
                footprint_h: 4,
                ..EntityState::default()
            },
        )
        .unwrap();
    assert!(airfields.register_airfield(3, 0, 0));
    airfields.step_tick(af_spec, &mut entities);

    assert_eq!(airfields.free_pad_count(3), 0);
    // Out-of-ammo Jet 20 immediately transitions to `ReturningToBase` on Airfield 3, while armed Jets 21..=23 resume `AirborneSortie`!
    assert_eq!(
        airfields.aircraft_record(20).unwrap().state,
        AircraftFlightState::ReturningToBase
    );
    assert_eq!(airfields.aircraft_record(20).unwrap().home_airfield_id, 3);
    assert_eq!(
        airfields.aircraft_record(21).unwrap().state,
        AircraftFlightState::AirborneSortie
    );

    // Let Jet 20 land and finish rearming on Airfield 3 -> returns to `ParkedReady` with full `2` ammo!
    for _ in 0..160_u32 {
        airfields.step_tick(af_spec, &mut entities);
    }
    assert_eq!(
        airfields.aircraft_record(20).unwrap().state,
        AircraftFlightState::ParkedReady
    );
    assert_eq!(entities.get(20).unwrap().ammo_current, 2);
    assert_eq!(
        airfields.airfield_record(3).unwrap().pad_states[0],
        AirfieldPadState::ParkedReady
    );
}

struct M02bSimHarness {
    terrain: TerrainGrid,
    balance: BalanceMatrix,
    sockets: SocketTables,
    entities: SparseSet<EntityState>,
    sensors: SensorGrid4Hz,
    ghosts: PerPlayerGhostMap,
    ballistics: BallisticsArena384,
    airfields: AirfieldFsmArena,
    player_ctx: [PlayerSensorContext; 8],
    power_tiers: [PowerGridTier; 8],
    player_teams: [u8; 8],
    player_active: [bool; 8],
}

impl M02bSimHarness {
    fn new_seeded_battle() -> Self {
        let terrain = TerrainGrid::new_flat_dry(64, 64, 0, 0);
        let balance = BalanceMatrix::canonical_v42();
        let sockets =
            SocketTables::from_json_str(include_str!("../../../data/sockets_m02_tables.json"))
                .unwrap();
        let mut entities = SparseSet::new(128, 512);
        let mut sensors = SensorGrid4Hz::new(64, 64, 512);
        let mut ghosts = PerPlayerGhostMap::new();
        let ballistics = BallisticsArena384::new();
        let mut airfields = AirfieldFsmArena::new();
        let player_ctx = default_two_player_contexts();
        let power_tiers = [PowerGridTier::Normal; 8];
        let player_teams = [0_u8, 1, 2, 3, 4, 5, 6, 7];
        let player_active = [true, true, false, false, false, false, false, false];

        // Player 0 Airfield + Strike Jet + 4 MBTs vs Player 1 Bunker + 4 MBTs
        entities
            .insert(
                1,
                EntityState {
                    entity_id: 1,
                    owner_slot: 0,
                    team_id: 0,
                    kind: EntityKind::Structure,
                    hp_current: 2_000,
                    hp_max_base: 2_000,
                    hp_max_effective: 2_000,
                    pos_x_cm: 2_400,
                    pos_y_cm: 2_400,
                    hull_yaw_cdeg: CANONICAL_SOUTH_FACING_CDEG,
                    sight_radius_cm: 3_600,
                    footprint_x0: 6,
                    footprint_y0: 6,
                    footprint_w: 4,
                    footprint_h: 4,
                    ..EntityState::default()
                },
            )
            .unwrap();
        airfields.register_airfield(1, 0, 0);

        entities
            .insert(
                2,
                EntityState {
                    entity_id: 2,
                    owner_slot: 0,
                    team_id: 0,
                    kind: EntityKind::Unit,
                    domain: NavDomain::Air,
                    altitude_band: AltitudeBand::HighAlt,
                    hp_current: 440,
                    hp_max_base: 440,
                    hp_max_effective: 440,
                    base_speed_cm_per_sec: 2_700,
                    sight_radius_cm: 3_600,
                    ammo_current: 2,
                    ammo_max: 2,
                    ..EntityState::default()
                },
            )
            .unwrap();
        airfields.register_aircraft(
            2,
            1,
            AltitudeBand::HighAlt,
            6_000,
            6_000,
            &sockets.airfield,
            &mut entities,
        );
        airfields.order_sortie(2, 6_000, 6_000);

        for k in 0..4_u32 {
            entities
                .insert(
                    10 + k,
                    EntityState {
                        entity_id: 10 + k,
                        owner_slot: 0,
                        team_id: 0,
                        kind: EntityKind::Unit,
                        armor_class: ArmorClass::HeavyArmor,
                        hp_current: 720,
                        hp_max_base: 720,
                        hp_max_effective: 720,
                        pos_x_cm: 4_800,
                        pos_y_cm: 4_800 + (k as i32) * 180,
                        sight_radius_cm: 3_000,
                        aps_cooldown_max_ticks: 100,
                        native_weapon_count: 1,
                        native_weapons: [
                            NativeWeaponSlot {
                                active: true,
                                damage_type: WeaponDamageType::AtKineticAp,
                                base_damage_hp: 90,
                                base_cooldown_ticks: 35,
                                range_cm: 2_700,
                                projectile_speed_cm_per_sec: 2_400,
                                flags: WeaponSlotFlags::CAN_TARGET_GROUND,
                                ..NativeWeaponSlot::default()
                            },
                            NativeWeaponSlot::default(),
                        ],
                        ..EntityState::default()
                    },
                )
                .unwrap();

            entities
                .insert(
                    50 + k,
                    EntityState {
                        entity_id: 50 + k,
                        owner_slot: 1,
                        team_id: 1,
                        kind: EntityKind::Unit,
                        armor_class: ArmorClass::HeavyArmor,
                        hp_current: 720,
                        hp_max_base: 720,
                        hp_max_effective: 720,
                        pos_x_cm: 6_600,
                        pos_y_cm: 4_800 + (k as i32) * 180,
                        sight_radius_cm: 3_000,
                        aps_cooldown_max_ticks: 100,
                        native_weapon_count: 1,
                        native_weapons: [
                            NativeWeaponSlot {
                                active: true,
                                damage_type: WeaponDamageType::AtKineticAp,
                                base_damage_hp: 90,
                                base_cooldown_ticks: 35,
                                range_cm: 2_700,
                                projectile_speed_cm_per_sec: 2_400,
                                flags: WeaponSlotFlags::CAN_TARGET_GROUND,
                                ..NativeWeaponSlot::default()
                            },
                            NativeWeaponSlot::default(),
                        ],
                        ..EntityState::default()
                    },
                )
                .unwrap();
        }

        entities
            .insert(
                80,
                EntityState {
                    entity_id: 80,
                    owner_slot: 1,
                    team_id: 1,
                    kind: EntityKind::Structure,
                    armor_class: ArmorClass::StructureReinforced,
                    hp_current: 1_800,
                    hp_max_base: 1_800,
                    hp_max_effective: 1_800,
                    pos_x_cm: 6_900,
                    pos_y_cm: 5_100,
                    footprint_x0: (6_900 / TILE_SIZE_CM) as u16,
                    footprint_y0: (5_100 / TILE_SIZE_CM) as u16,
                    footprint_w: 2,
                    footprint_h: 2,
                    sight_radius_cm: 2_700,
                    ..EntityState::default()
                },
            )
            .unwrap();

        sensors.step_tick(0, true, &terrain, &mut entities, &player_ctx);
        ghosts.sync_visual_only(0, &player_teams, &player_active, &sensors, &entities);

        Self {
            terrain,
            balance,
            sockets,
            entities,
            sensors,
            ghosts,
            ballistics,
            airfields,
            player_ctx,
            power_tiers,
            player_teams,
            player_active,
        }
    }

    fn step_one_tick(&mut self, tick: u32) {
        if self.sensors.step_tick(
            tick,
            false,
            &self.terrain,
            &mut self.entities,
            &self.player_ctx,
        ) {
            self.ghosts.sync_visual_only(
                tick,
                &self.player_teams,
                &self.player_active,
                &self.sensors,
                &self.entities,
            );
        }
        step_visibility_target_locks(&self.sensors, &self.ghosts, &mut self.entities);
        self.airfields
            .step_tick(&self.sockets.airfield, &mut self.entities);

        // Autonomous target acquisition & firing across all live units:
        let mut fire_rep = Default::default();
        let len = self.entities.len();
        let mut idx: u32 = 0;
        while idx < len {
            let uid = self.entities.ids_slice()[idx as usize];
            let ent = self.entities.as_slice()[idx as usize];
            if ent.hp_current > 0
                && ent.native_weapon_count > 0
                && ent.native_weapons[0].active
                && ent.native_weapons[0].cooldown_remaining_ticks == 0
                && let Some(tid) = BallisticsArena384::select_autonomous_target(
                    &ent,
                    &ent.native_weapons[0],
                    &self.terrain,
                    &self.sensors,
                    &self.balance,
                    &self.entities,
                )
            {
                self.ballistics.fire_weapon(
                    FireWeaponParams {
                        shooter_id: uid,
                        weapon_slot_index: 0,
                        target_entity_id: tid,
                        target_x_cm: 0,
                        target_y_cm: 0,
                        target_z_cm: 0,
                        is_attack_ground: false,
                        is_superweapon_or_self_detonate: false,
                    },
                    &self.power_tiers,
                    &self.terrain,
                    &self.sensors,
                    &self.balance,
                    &mut self.entities,
                    &mut fire_rep,
                );
            }
            idx += 1;
        }

        self.ballistics.step_tick(
            &self.power_tiers,
            &self.terrain,
            &self.balance,
            &mut self.entities,
        );
    }

    fn compute_hashes(&self, tick: u32) -> SplitSubHashes {
        let mut h = SplitSubHasher::new(tick);
        for ent in self.entities.as_slice() {
            ent.hash_into(&mut h.entities);
        }
        self.airfields.hash_into(&mut h.entities);
        self.ballistics.hash_into(&mut h.projectiles);
        self.sensors.hash_into(&mut h.sensors);
        self.ghosts.hash_into(&mut h.sensors);
        self.terrain.hash_into(&mut h.terrain);
        h.finish()
    }

    fn save_lz4(&self, tick: u32, raw_buf: &mut [u8], lz4_buf: &mut [u8]) -> usize {
        let mut w = SnapshotWriter::new(raw_buf);
        self.entities.write_snapshot(&mut w).unwrap();
        self.sensors.write_to_snapshot(&mut w).unwrap();
        self.ghosts.write_to_snapshot(&mut w).unwrap();
        self.ballistics.write_to_snapshot(&mut w).unwrap();
        self.airfields.write_to_snapshot(&mut w).unwrap();
        let raw_len = w.position() as usize;
        pack_lz4_snapshot_into(tick, 0, &raw_buf[..raw_len], lz4_buf).unwrap() as usize
    }

    fn load_lz4(&mut self, lz4_bytes: &[u8], raw_buf: &mut [u8]) -> u32 {
        let hdr = unpack_lz4_snapshot_into(lz4_bytes, raw_buf).unwrap();
        let mut r = SnapshotReader::new(&raw_buf[..hdr.uncompressed_len as usize]);
        self.entities.read_snapshot(&mut r).unwrap();
        self.sensors.read_from_snapshot(&mut r).unwrap();
        self.ghosts.read_from_snapshot(&mut r).unwrap();
        self.ballistics.read_from_snapshot(&mut r).unwrap();
        self.airfields.read_from_snapshot(&mut r).unwrap();
        hdr.tick
    }
}

#[test]
fn m02b_zero_alloc_step_tick_and_lz4_snapshot_bit_identity() {
    let _lock = M02B_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut continuous = M02bSimHarness::new_seeded_battle();
    let mut reloaded = M02bSimHarness::new_seeded_battle();
    let mut raw_scratch = vec![0_u8; 512 * 1024];
    let mut lz4_scratch = vec![0_u8; 512 * 1024];

    // Step ticks 1..=100 under strict `CountingAllocator` (`0` heap allocations!)
    M02B_ALLOC_GATE.begin_zero_alloc_scope();
    for tick in 1..=100_u32 {
        continuous.step_one_tick(tick);
    }
    let (alloc_100, realloc_100) = M02B_ALLOC_GATE.end_zero_alloc_scope();
    assert_eq!(
        (alloc_100, realloc_100),
        (0, 0),
        "M02b combat/sensor/ballistics/airfield ticks MUST perform 0 heap allocations!"
    );

    // Save mid-flight Lz4Snapshot at tick 100 (while projectiles, APS cooldowns, Strike Jet sortie, and ghosts are active)
    let packed_len = continuous.save_lz4(100, &mut raw_scratch, &mut lz4_scratch);

    M02B_ALLOC_GATE.begin_zero_alloc_scope();
    let restored_tick = reloaded.load_lz4(&lz4_scratch[..packed_len], &mut raw_scratch);
    assert_eq!(restored_tick, 100);
    for tick in 101..=200_u32 {
        continuous.step_one_tick(tick);
        reloaded.step_one_tick(tick);
    }
    let (alloc_200, realloc_200) = M02B_ALLOC_GATE.end_zero_alloc_scope();
    assert_eq!(
        (alloc_200, realloc_200),
        (0, 0),
        "Lz4Snapshot reload + ticks 101..=200 MUST perform 0 heap allocations!"
    );

    let h_cont = continuous.compute_hashes(200);
    let h_reld = reloaded.compute_hashes(200);
    assert_eq!(
        h_cont, h_reld,
        "Continuous 200-tick run and tick-100 Lz4Snapshot reload MUST produce bit-identical SplitSubHashes!"
    );

    // Sanity probe: prove CountingAllocator strictly catches heap allocations on the scoped thread.
    M02B_ALLOC_GATE.begin_zero_alloc_scope();
    let mut probe_vec = std::hint::black_box(Vec::<u8>::with_capacity(16));
    probe_vec.push(1);
    std::hint::black_box(probe_vec.as_ptr());
    drop(probe_vec);
    let (probe_allocs, _probe_reallocs) = M02B_ALLOC_GATE.end_zero_alloc_scope();
    assert!(
        probe_allocs > 0,
        "CountingAllocator sanity probe must catch Vec::<u8>::with_capacity(16) on scoped thread"
    );
}
