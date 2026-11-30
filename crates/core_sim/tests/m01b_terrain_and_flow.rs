use core_sim::{
    CardinalDir, ChunkedHpaStar, HpaQueryResult, LazyFlowFieldCache, LocomotionMode, NavDomain,
    NavigationWorld, RvoAgentState, TargetTileResolution, TerrainGrid, TileCoord, TilePacked4B,
    resolve_destination_with_radial_fallback,
};

#[test]
fn lazy_flow_field_domain_isolation() {
    let mut grid = TerrainGrid::new_flat_dry(128, 128, 1, 0);
    grid.begin_mutation_batch();

    // Carve a vertical cliff wall at x = 20..=22 separating left plain (x < 20) from goal plain (x > 22),
    // with three distinct clearance apertures:
    //   1) y = 8: 1-tile infantry gap (Clearance 0 ONLY)
    //   2) y = 24..=25: 2-tile armor corridor (Clearance 1, blocks Clearance 2)
    //   3) y = 44..=49: 6-tile Colossus highway (Clearance 2)
    for y in 0..80_u16 {
        let in_gap_c0 = y == 8;
        let in_gap_c1 = (24..=25).contains(&y);
        let in_gap_c2 = (44..=49).contains(&y);
        if !(in_gap_c0 || in_gap_c1 || in_gap_c2) {
            for x in 20..=22_u16 {
                grid.set_tile(x, y, TilePacked4B::impassable_cliff(2, 1), 0);
            }
        }
    }

    // Carve a Deep Naval sea basin at y = 84..=108, x = 4..=60 with a 1-tile narrow canal vs wide channel
    // and a Shallow Amphibious beachhead at y = 81..=83, x = 30..=36 leading up to dry goal (32, 10)
    for y in 84..=108_u16 {
        for x in 4..=60_u16 {
            grid.set_tile(x, y, TilePacked4B::deep_naval_water(0, 2), 0);
        }
    }
    for y in 81..=83_u16 {
        for x in 30..=36_u16 {
            grid.set_tile(x, y, TilePacked4B::shallow_amphib_water(0, 2), 0);
        }
        // Ramp from elevation 0 beachhead up to elevation 1 dry continent at y = 80
        for x in 30..=36_u16 {
            grid.set_tile(x, 80, TilePacked4B::ramp(0, CardinalDir::North, 0), 0);
        }
    }
    // Cliff shoreline along rest of y = 80..=83 so only the amphibious beachhead connects sea to land
    for y in 80..=83_u16 {
        for x in 0..70_u16 {
            if !(30..=36).contains(&x) {
                grid.set_tile(x, y, TilePacked4B::impassable_cliff(1, 1), 0);
            }
        }
    }

    // Isolated plateau island at x = 100..=112, y = 100..=112 surrounded by impassable cliffs (ring width 10 > r=8)
    for y in 90..=122_u16 {
        for x in 90..=122_u16 {
            let inside_island = (102..=110).contains(&x) && (102..=110).contains(&y);
            if !inside_island {
                grid.set_tile(x, y, TilePacked4B::impassable_cliff(3, 1), 0);
            }
        }
    }

    grid.end_mutation_batch();

    let shared_goal = TileCoord::new(32, 10);
    let west_start = TileCoord::new(10, 10);
    let sea_start = TileCoord::new(12, 96);
    let naval_goal = TileCoord::new(52, 96);
    let isolated_goal = TileCoord::new(106, 106);

    assert_eq!(grid.clearance_at(NavDomain::Ground, 21, 8), 0);
    assert_eq!(grid.clearance_at(NavDomain::Ground, 21, 24), 1);
    assert_eq!(grid.clearance_at(NavDomain::Ground, 21, 46), 2);

    let mut cache = LazyFlowFieldCache::new(128, 128, 16);
    let mut hpa = ChunkedHpaStar::new(128, 128);
    let mut wp_buf = [TileCoord::new(0, 0); 64];

    // 1. O(1) domain_island_id pre-check rejects isolated cross-island targets AND naval->dry targets immediately
    let misses_before = cache.cache_misses();
    assert!(
        cache
            .get_or_build_for_source(&grid, NavDomain::Ground, 0, west_start, isolated_goal)
            .is_none()
    );
    assert!(
        cache
            .get_or_build_for_source(&grid, NavDomain::Naval, 1, sea_start, shared_goal)
            .is_none()
    );
    assert_eq!(cache.o1_island_rejections(), 2);
    assert_eq!(
        cache.cache_misses(),
        misses_before,
        "O(1) island rejection must NEVER allocate or build a flow-field"
    );

    assert_eq!(
        hpa.query_portal_corridor(
            &grid,
            NavDomain::Ground,
            0,
            west_start,
            isolated_goal,
            &mut wp_buf
        ),
        HpaQueryResult::UnreachableIsland
    );
    assert_eq!(hpa.o1_island_rejections(), 1);
    // Air units bypass surface island isolation
    assert_eq!(
        hpa.query_portal_corridor(
            &grid,
            NavDomain::Air,
            0,
            west_start,
            isolated_goal,
            &mut wp_buf
        ),
        HpaQueryResult::AirDirect { waypoint_count: 1 }
    );

    // 2. Domain & Clearance Isolation on the EXACT same destination tile `shared_goal` (32, 10)
    let digest_infantry = cache
        .get_or_build_for_source(&grid, NavDomain::Ground, 0, west_start, shared_goal)
        .expect("infantry flow")
        .digest_xxh64();
    let digest_tank = cache
        .get_or_build_for_source(&grid, NavDomain::Ground, 1, west_start, shared_goal)
        .expect("tank flow")
        .digest_xxh64();
    let digest_colossus = cache
        .get_or_build_for_source(&grid, NavDomain::Ground, 2, west_start, shared_goal)
        .expect("colossus flow")
        .digest_xxh64();
    let digest_amphib = cache
        .get_or_build_for_source(&grid, NavDomain::Amphibious, 1, sea_start, shared_goal)
        .expect("amphib flow")
        .digest_xxh64();
    let digest_naval = cache
        .get_or_build_for_source(&grid, NavDomain::Naval, 1, sea_start, naval_goal)
        .expect("naval flow")
        .digest_xxh64();

    assert_ne!(digest_infantry, digest_tank);
    assert_ne!(digest_tank, digest_colossus);
    assert_ne!(digest_infantry, digest_colossus);
    assert_ne!(digest_amphib, digest_tank);
    assert_ne!(digest_naval, digest_amphib);

    // Verify infantry uses the nearby y=8 1-tile gap, tank routes down to y=24..25, and Colossus routes down to y=44..49
    {
        let f_inf = cache
            .get_or_build_for_source(&grid, NavDomain::Ground, 0, west_start, shared_goal)
            .unwrap();
        assert!(f_inf.cost_at(21, 8) < u32::MAX);
        assert!(f_inf.cost_at(10, 10) < 35_000);
    }
    {
        let f_tank = cache
            .get_or_build_for_source(&grid, NavDomain::Ground, 1, west_start, shared_goal)
            .unwrap();
        assert_eq!(
            f_tank.cost_at(21, 8),
            u32::MAX,
            "Clearance 1 tank blocked from 1-tile gap"
        );
        assert!(f_tank.cost_at(21, 24) < u32::MAX);
    }
    {
        let f_col = cache
            .get_or_build_for_source(&grid, NavDomain::Ground, 2, west_start, shared_goal)
            .unwrap();
        assert_eq!(f_col.cost_at(21, 8), u32::MAX);
        assert_eq!(
            f_col.cost_at(21, 24),
            u32::MAX,
            "Clearance 2 Colossus blocked from 2-tile gap"
        );
        assert!(f_col.cost_at(21, 46) < u32::MAX);
    }

    // 3. Warm cache == Cold rebuilt cache bit-identity
    let hits_before = cache.cache_hits();
    let warm_tank_digest = cache
        .get_or_build_for_source(&grid, NavDomain::Ground, 1, west_start, shared_goal)
        .unwrap()
        .digest_xxh64();
    assert_eq!(cache.cache_hits(), hits_before + 1);
    assert_eq!(warm_tank_digest, digest_tank);

    let mut fresh_cold_cache = LazyFlowFieldCache::new(128, 128, 4);
    let cold_tank_digest = fresh_cold_cache
        .get_or_build_for_source(&grid, NavDomain::Ground, 1, west_start, shared_goal)
        .unwrap()
        .digest_xxh64();
    assert_eq!(warm_tank_digest, cold_tank_digest);

    // 4. Bounded radial fallback (1 <= r <= 8) with deterministic (dist_sq_cm ASC, tile_y ASC, tile_x ASC) tie-break
    let cliff_click = TileCoord::new(21, 14);
    let snapped = resolve_destination_with_radial_fallback(
        &grid,
        NavDomain::Ground,
        1,
        west_start,
        cliff_click.center_x_cm() - 40, // Slightly closer to x=19 (west side, same island as west_start!)
        cliff_click.center_y_cm(),
    );
    match snapped {
        TargetTileResolution::SnappedRadial { tile, ring_radius } => {
            assert!((1..=8).contains(&ring_radius));
            assert!(grid.are_tiles_on_same_island(NavDomain::Ground, west_start, tile));
            assert!(grid.is_tile_passable_for(tile.x, tile.y, NavDomain::Ground, 1));
            assert!(
                tile.x < 20,
                "must snap onto west_start's side of the wall, got {tile:?}"
            );
        }
        other => panic!("expected SnappedRadial, got {other:?}"),
    }

    // Clicking deep inside the >8-tile-isolated island returns UnreachableIsolated
    let isolated_res = resolve_destination_with_radial_fallback(
        &grid,
        NavDomain::Ground,
        0,
        west_start,
        isolated_goal.center_x_cm(),
        isolated_goal.center_y_cm(),
    );
    assert_eq!(isolated_res, TargetTileResolution::UnreachableIsolated);

    // Exact tie-break probe: block single tile (50, 50) and click its exact center (15150, 15150):
    //The 4 cardinal neighbors (50,49), (49,50), (51,50), (50,51) all have dist_sq = 300^2 = 90000;
    //`(dist_sq ASC, tile_y ASC, tile_x ASC)` MUST pick `(50, 49)`!
    grid.set_tile(50, 50, TilePacked4B::impassable_cliff(1, 0), 1);
    let tie_res = resolve_destination_with_radial_fallback(
        &grid,
        NavDomain::Ground,
        0,
        TileCoord::new(45, 45),
        TileCoord::new(50, 50).center_x_cm(),
        TileCoord::new(50, 50).center_y_cm(),
    );
    assert_eq!(
        tie_res,
        TargetTileResolution::SnappedRadial {
            tile: TileCoord::new(50, 49),
            ring_radius: 1,
        }
    );

    // 5. Heading-change 1-unit tie-break epsilon prevents open-ground zig-zag stair-stepping
    let open_grid = TerrainGrid::new_flat_dry(64, 64, 1, 0);
    let mut open_cache = LazyFlowFieldCache::new(64, 64, 4);
    let open_goal = TileCoord::new(4, 4);
    let open_field = open_cache
        .get_or_build_stateless(&open_grid, NavDomain::Ground, 0, open_goal)
        .expect("open field");

    let mut cur = TileCoord::new(18, 8); // dx = -14, dy = -4 -> 4 diagonal steps + 10 cardinal steps
    let mut prev_dir: u8 = 0xFF;
    let mut direction_changes: u32 = 0;
    let mut steps: u32 = 0;
    while cur != open_goal && steps < 32 {
        let d = open_field.dir_at(cur.x, cur.y);
        assert!(d < 8, "valid flow direction expected at {cur:?}");
        if prev_dir != 0xFF && d != prev_dir {
            direction_changes += 1;
        }
        prev_dir = d;
        cur = open_field.next_tile_from(cur.x, cur.y).expect("next tile");
        steps += 1;
    }
    assert_eq!(cur, open_goal);
    assert_eq!(steps, 14, "exact 14 octile steps from (18,8) to (4,4)");
    assert!(
        direction_changes <= 1,
        "heading-change tie-break must eliminate stair-stepping (<= 1 turn, saw {direction_changes})"
    );
}

#[test]
fn nonholonomic_reverse_gear_and_20t_stuck_nudge() {
    let mut grid = TerrainGrid::new_flat_dry(64, 64, 1, 0);
    let mut world = NavigationWorld::new(grid, 0xABCD_1234_5678_90EF, 8);

    // 1. Tracked vehicle engages 55% reverse gear on short rear-hemisphere move
    let tank_id = 1_u32;
    assert!(world.spawn_agent(RvoAgentState {
        entity_id: tank_id,
        owner_slot: 0,
        domain: NavDomain::Ground,
        locomotion: LocomotionMode::TrackedVehicle,
        clearance_tier: 1,
        rvo_mass: 4,
        radius_cm: 120,
        max_speed_cm_ps: 900,
        turn_rate_cdeg_pt: 450,
        hull_yaw_cdeg: 0, // Facing +X East
        pos_x_cm: 3000,
        pos_y_cm: 3000,
        ..RvoAgentState::default()
    }));
    // Order 600 cm directly behind (-X West)
    let _ = world.issue_move_order(tank_id, 2400, 3000);
    world.step_tick(&[]);
    let tank = world.rvo().agent_by_id(tank_id).unwrap();
    assert_eq!(
        tank.is_reversing, 1,
        "Tracked tank must engage reverse gear on close rear target"
    );
    assert!(tank.vel_x_cm_ps < 0, "Tank must reverse westward (-X)");
    assert!(
        tank.vel_x_cm_ps.abs() <= (900 * 56) / 100,
        "Reverse speed must obey 55% reverse gear cap, got {}",
        tank.vel_x_cm_ps
    );

    // 2. 20t stuck-nudge triggers when a stationary heavy Colossus plugs a 1-tile cliff corridor
    grid = TerrainGrid::new_flat_dry(64, 64, 1, 0);
    let mut stuck_world = NavigationWorld::new(grid, 0x7777_8888_9999_AAAA, 8);
    for x in 8..=13_u16 {
        stuck_world
            .terrain_mut()
            .set_tile(x, 9, TilePacked4B::impassable_cliff(2, 0), 0);
        stuck_world
            .terrain_mut()
            .set_tile(x, 11, TilePacked4B::impassable_cliff(2, 0), 0);
    }
    stuck_world
        .terrain_mut()
        .set_tile(9, 10, TilePacked4B::impassable_cliff(2, 0), 0);
    assert!(stuck_world.spawn_agent(RvoAgentState {
        entity_id: 10,
        owner_slot: 0,
        domain: NavDomain::Ground,
        locomotion: LocomotionMode::InfantryHolonomic,
        clearance_tier: 0,
        rvo_mass: 1,
        radius_cm: 75,
        max_speed_cm_ps: 450,
        turn_rate_cdeg_pt: 1800,
        pos_x_cm: TileCoord::new(10, 10).center_x_cm(),
        pos_y_cm: TileCoord::new(10, 10).center_y_cm(),
        goal_x_cm: TileCoord::new(15, 10).center_x_cm(),
        goal_y_cm: TileCoord::new(15, 10).center_y_cm(),
        goal_tile: TileCoord::new(15, 10),
        has_move_goal: 1,
        ..RvoAgentState::default()
    }));
    for (bid, by_off) in [(11_u32, -75_i32), (12_u32, 75_i32)] {
        assert!(stuck_world.spawn_agent(RvoAgentState {
            entity_id: bid,
            owner_slot: 1,
            domain: NavDomain::Ground,
            locomotion: LocomotionMode::TrackedVehicle,
            clearance_tier: 0,
            rvo_mass: 8,
            radius_cm: 130,
            max_speed_cm_ps: 0,
            turn_rate_cdeg_pt: 300,
            pos_x_cm: TileCoord::new(11, 10).center_x_cm() - 60,
            pos_y_cm: TileCoord::new(11, 10).center_y_cm() + by_off,
            has_move_goal: 0,
            ..RvoAgentState::default()
        }));
    }
    let mut saw_nudge = false;
    for _ in 0..45 {
        stuck_world.step_tick(&[]);
        if stuck_world
            .rvo()
            .agent_by_id(10)
            .unwrap()
            .nudge_ticks_remaining
            > 0
        {
            saw_nudge = true;
            break;
        }
    }
    assert!(
        saw_nudge,
        "20t stuck detector must activate lateral nudge recovery"
    );
}
