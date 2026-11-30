#[path = "common/counting_alloc.rs"]
mod counting_alloc;

use std::time::Instant;

use counting_alloc::CountingAllocator;

use core_sim::{
    BridgeAxis, CardinalDir, CommandHeader, CommandOpcode, LockstepCommandView, LocomotionMode,
    NavDomain, NavigationWorld, RvoAgentState, TerrainGrid, TileCoord, TilePacked4B,
};

#[global_allocator]
static SNAPSHOT_600_ALLOC_GATE: CountingAllocator = CountingAllocator::new();

fn build_600_entity_battlefield(seed: u64) -> NavigationWorld {
    let mut grid = TerrainGrid::new_flat_dry(128, 128, 1, 0);
    grid.begin_mutation_batch();

    // Central raised plateau (y = 52..=68, x = 44..=84) at Elevation 2 with 4 wide ramp approaches
    for y in 52..=68_u16 {
        for x in 44..=84_u16 {
            grid.set_tile(x, y, TilePacked4B::flat_dry_land(2, 1), 0);
        }
    }
    for x in 56..=72_u16 {
        grid.set_tile(x, 51, TilePacked4B::ramp(1, CardinalDir::South, 1), 0);
        grid.set_tile(x, 69, TilePacked4B::ramp(1, CardinalDir::North, 1), 0);
    }
    for y in 56..=64_u16 {
        grid.set_tile(43, y, TilePacked4B::ramp(1, CardinalDir::East, 1), 0);
        grid.set_tile(85, y, TilePacked4B::ramp(1, CardinalDir::West, 1), 0);
    }

    // Southern naval channel (y = 104..=118, x = 8..=120) with Shallow_Amphibious shore (y = 101..=103)
    // and a 2x2 North-South bridge at x = 62..=63
    for y in 104..=118_u16 {
        for x in 8..=120_u16 {
            grid.set_tile(x, y, TilePacked4B::deep_naval_water(0, 2), 0);
        }
    }
    for y in 101..=103_u16 {
        for x in 8..=120_u16 {
            grid.set_tile(x, y, TilePacked4B::shallow_amphib_water(0, 2), 0);
        }
    }
    for x in 8..=120_u16 {
        grid.set_tile(x, 100, TilePacked4B::ramp(0, CardinalDir::North, 0), 0);
    }
    grid.configure_bridge_span(
        0,
        62,
        104,
        2,
        2,
        1,
        0,
        BridgeAxis::NorthSouth,
        true,
        true,
        8_001,
        0,
    );

    grid.end_mutation_batch();

    let mut world = NavigationWorld::new(grid, seed, 96);

    // Spawn 600 moving RVO entities across 2 teams:
    //   - 220 InfantryHolonomic (mass=1, Clearance 0)
    //   - 100 WheeledSoftAckermann (mass=2, Clearance 1)
    //   - 120 TrackedVehicle MBTs & Colossi (mass=4 & mass=8, Clearance 1 & 2)
    //   - 60 HovercraftAmphibious (mass=2, Clearance 1)
    //   - 50 NavalSoftHydrodynamic ships in the southern channel (mass=4 & mass=8)
    //   - 50 AirborneCraft (Low-Alt 450cm & High-Alt 900cm)
    let mut eid: u32 = 1;

    // 440 Ground + 60 Amphibious = 500 land/amphibious agents arranged across West (slot 0) & East (slot 1)
    for i in 0..500_u32 {
        let slot = (i & 1) as u8;
        let local = i / 2; // 0..249 per team
        let col = (local % 10) as u16;
        let row = (local / 10) as u16; // 0..24
        let tx = if slot == 0 {
            6 + col * 2
        } else {
            102 + col * 2
        };
        let ty = 10 + row * 3;
        let tc = TileCoord::new(tx, ty);

        let (domain, locomotion, clearance_tier, rvo_mass, radius_cm, speed, turn_rate) = if i < 220
        {
            (
                NavDomain::Ground,
                LocomotionMode::InfantryHolonomic,
                0,
                1,
                45,
                450,
                2400,
            )
        } else if i < 320 {
            (
                NavDomain::Ground,
                LocomotionMode::WheeledSoftAckermann,
                1,
                2,
                95,
                1150,
                720,
            )
        } else if i < 410 {
            (
                NavDomain::Ground,
                LocomotionMode::TrackedVehicle,
                1,
                4,
                115,
                850,
                520,
            )
        } else if i < 440 {
            (
                NavDomain::Ground,
                LocomotionMode::TrackedVehicle,
                2,
                8,
                140,
                540,
                360,
            )
        } else {
            (
                NavDomain::Amphibious,
                LocomotionMode::HovercraftAmphibious,
                1,
                2,
                105,
                980,
                680,
            )
        };

        let init_goal = if slot == 0 {
            TileCoord::new(76, 20 + (row % 5) * 12)
        } else {
            TileCoord::new(50, 20 + (row % 5) * 12)
        };

        assert!(world.spawn_agent(RvoAgentState {
            entity_id: eid,
            owner_slot: slot,
            domain,
            locomotion,
            clearance_tier,
            rvo_mass,
            has_move_goal: 1,
            radius_cm,
            max_speed_cm_ps: speed,
            turn_rate_cdeg_pt: turn_rate,
            hull_yaw_cdeg: if slot == 0 { 0 } else { 18_000 },
            pos_x_cm: tc.center_x_cm(),
            pos_y_cm: tc.center_y_cm(),
            goal_x_cm: init_goal.center_x_cm(),
            goal_y_cm: init_goal.center_y_cm(),
            goal_tile: init_goal,
            ..RvoAgentState::default()
        }));
        eid += 1;
    }

    // 50 Naval ships in the southern deep channel (y = 106..=116)
    for n in 0..50_u32 {
        let slot = (n & 1) as u8;
        let local = n / 2; // 0..24
        let col = (local % 5) as u16;
        let row = (local / 5) as u16; // 0..4
        let tx = if slot == 0 {
            12 + col * 3
        } else {
            98 + col * 3
        };
        let ty = 106 + row * 2;
        let tc = TileCoord::new(tx, ty);
        let is_capital = n >= 40;
        let goal_tc = if slot == 0 {
            TileCoord::new(88, 110)
        } else {
            TileCoord::new(36, 112)
        };

        assert!(world.spawn_agent(RvoAgentState {
            entity_id: eid,
            owner_slot: slot,
            domain: NavDomain::Naval,
            locomotion: LocomotionMode::NavalSoftHydrodynamic,
            clearance_tier: if is_capital { 2 } else { 1 },
            rvo_mass: if is_capital { 8 } else { 4 },
            has_move_goal: 1,
            radius_cm: if is_capital { 145 } else { 110 },
            max_speed_cm_ps: if is_capital { 620 } else { 880 },
            turn_rate_cdeg_pt: if is_capital { 260 } else { 420 },
            hull_yaw_cdeg: if slot == 0 { 0 } else { 18_000 },
            pos_x_cm: tc.center_x_cm(),
            pos_y_cm: tc.center_y_cm(),
            goal_x_cm: goal_tc.center_x_cm(),
            goal_y_cm: goal_tc.center_y_cm(),
            goal_tile: goal_tc,
            ..RvoAgentState::default()
        }));
        eid += 1;
    }

    // 50 AirborneCraft (25 Low-Alt 450cm Gunships + 25 High-Alt 900cm Strike Jets)
    for a in 0..50_u32 {
        let slot = (a & 1) as u8;
        let local = a / 2;
        let tx = if slot == 0 {
            14 + ((local % 5) as u16) * 4
        } else {
            92 + ((local % 5) as u16) * 4
        };
        let ty = 18 + ((local / 5) as u16) * 14;
        let tc = TileCoord::new(tx, ty);
        let high_alt = a >= 25;
        let goal_tc = if slot == 0 {
            TileCoord::new(108, 92 - ((local % 4) as u16) * 16)
        } else {
            TileCoord::new(20, 24 + ((local % 4) as u16) * 16)
        };

        assert!(world.spawn_agent(RvoAgentState {
            entity_id: eid,
            owner_slot: slot,
            domain: NavDomain::Air,
            locomotion: LocomotionMode::AirborneCraft,
            clearance_tier: 0,
            rvo_mass: 2,
            has_move_goal: 1,
            radius_cm: 95,
            max_speed_cm_ps: if high_alt { 2200 } else { 1500 },
            cruise_alt_cm: if high_alt { 900 } else { 450 },
            turn_rate_cdeg_pt: if high_alt { 540 } else { 780 },
            hull_yaw_cdeg: if slot == 0 { 0 } else { 18_000 },
            pos_x_cm: tc.center_x_cm(),
            pos_y_cm: tc.center_y_cm(),
            goal_x_cm: goal_tc.center_x_cm(),
            goal_y_cm: goal_tc.center_y_cm(),
            goal_tile: goal_tc,
            ..RvoAgentState::default()
        }));
        eid += 1;
    }

    assert_eq!(world.rvo().agent_count(), 600);
    world
}

fn build_periodic_platoon_command<'a>(
    tick: u32,
    id_scratch: &'a mut [u32; 50],
) -> Option<LockstepCommandView<'a>> {
    // Issue rotating platoon Move orders every 100 ticks on even Lockstep ticks so units stay actively moving for all 2,000 ticks
    if !tick.is_multiple_of(100) || tick == 0 {
        return None;
    }
    let phase = (tick / 100) % 12;
    let slot = (phase & 1) as u8;
    let group = phase / 2; // 0..5

    let base_id = 1 + group * 80 + (slot as u32);
    let mut cnt: u32 = 0;
    let mut k: u32 = 0;
    while k < 40 && cnt < 50 {
        let uid = base_id + k * 2;
        if uid <= 500 {
            id_scratch[cnt as usize] = uid;
            cnt += 1;
        }
        k += 1;
    }

    let waypoints: [(u16, u16); 6] = [(64, 60), (32, 28), (96, 32), (64, 86), (28, 82), (96, 82)];
    let (wx, wy) = waypoints[((phase as usize) + (group as usize)) % 6];
    let target_tc = TileCoord::new(wx, wy);

    Some(LockstepCommandView {
        hdr: CommandHeader {
            turn_id: tick / 2,
            player_slot: slot,
            opcode: CommandOpcode::Move,
            sel_count: cnt as u16,
            target_x_cm: target_tc.center_x_cm(),
            target_y_cm: target_tc.center_y_cm(),
            ..CommandHeader::default()
        },
        unit_ids: &id_scratch[0..cnt as usize],
    })
}

#[test]
fn snapshot_save_reload_bit_identity() {
    let seed = 0x4952_4F4E_485A_0600_u64;
    let mut world_continuous = build_600_entity_battlefield(seed);
    let mut world_reloaded = NavigationWorld::new(TerrainGrid::new_flat_dry(128, 128, 1, 0), 1, 96);

    // Pre-allocate snapshot byte buffer BEFORE zero-allocation gate begins
    let mut snapshot_buf = vec![0_u8; 768 * 1024];
    let mut id_scratch = [0_u32; 50];

    // Warm tick 0 initial flow-fields OR measure ALL 2,000 ticks from cold start!
    // Even from cold start at tick 0, LazyFlowFieldCache uses pre-allocated scratch buffers -> 0 heap allocations!
    SNAPSHOT_600_ALLOC_GATE.reset();
    let bench_start = Instant::now();

    for t in 0..1000_u32 {
        if let Some(cmd) = build_periodic_platoon_command(t, &mut id_scratch) {
            world_continuous.step_tick(&[cmd]);
        } else {
            world_continuous.step_tick(&[]);
        }
    }

    let tick_1000_hashes = world_continuous.compute_hashes();
    let snap_bytes_len = world_continuous.write_lz4_snapshot(&mut snapshot_buf);
    assert!(snap_bytes_len > 0, "Lz4Snapshot serialization must succeed");

    assert!(
        world_reloaded.read_lz4_snapshot(&snapshot_buf[..snap_bytes_len as usize]),
        "Lz4Snapshot reload must succeed"
    );
    assert_eq!(world_reloaded.current_tick(), 1000);
    assert_eq!(
        world_reloaded.compute_hashes(),
        tick_1000_hashes,
        "SplitSubHashes immediately after Lz4Snapshot reload at tick 1,000 must match bit-for-bit"
    );

    // Measure tick 1,000..2,000 continuous simulation timing cleanly & step reloaded world identically
    let post_1000_start = Instant::now();
    for t in 1000..2000_u32 {
        if let Some(cmd) = build_periodic_platoon_command(t, &mut id_scratch) {
            world_continuous.step_tick(&[cmd]);
        } else {
            world_continuous.step_tick(&[]);
        }
    }
    let post_1000_elapsed = post_1000_start.elapsed();

    for t in 1000..2000_u32 {
        if let Some(cmd) = build_periodic_platoon_command(t, &mut id_scratch) {
            world_reloaded.step_tick(&[cmd]);
        } else {
            world_reloaded.step_tick(&[]);
        }
    }

    let total_continuous_elapsed_us = bench_start.elapsed().as_micros() as u64;
    let alloc_ops = SNAPSHOT_600_ALLOC_GATE.total_alloc_ops();

    assert_eq!(
        alloc_ops, 0,
        "2,000 ticks of 600 RVO entities + Lz4Snapshot save/reload MUST perform 0 alloc/realloc calls, saw {alloc_ops}"
    );

    let hashes_cont_2000 = world_continuous.compute_hashes();
    let hashes_reload_2000 = world_reloaded.compute_hashes();
    assert_eq!(
        hashes_cont_2000, hashes_reload_2000,
        "Tick 2,000 SplitSubHashes must be 100% bit-identical between continuous warm-cache run and tick-1,000 cold-cache Lz4Snapshot reload"
    );

    let post_1000_total_us = post_1000_elapsed.as_micros() as u64;
    let avg_post1000_ns = (post_1000_elapsed.as_nanos() as u64) / 1000;
    let ms_whole = avg_post1000_ns / 1_000_000;
    let ms_micro_rem = (avg_post1000_ns % 1_000_000) / 100;
    println!(
        "M01b 600-entity benchmark: avg_step_tick={ms_whole}.{ms_micro_rem:04} ms ({avg_post1000_ns} ns/tick, 1000t_total={post_1000_total_us} us), lz4_snapshot_bytes={snap_bytes_len}, total_step_save_reload_us={total_continuous_elapsed_us}, alloc_ops={alloc_ops}, world_hash_t2000=0x{:016x}",
        hashes_cont_2000.world
    );

    assert!(
        avg_post1000_ns <= 3_000_000,
        "Average 600-entity step_tick ({ms_whole}.{ms_micro_rem:04} ms) exceeded 3.0 ms CI ceiling"
    );
}
