#[path = "common/counting_alloc.rs"]
mod counting_alloc;

use counting_alloc::CountingAllocator;

use core_sim::{
    BridgeAxis, CardinalDir, NavDomain, NavigationWorld, PassabilityBits, TerrainGrid, TileCoord,
    TilePacked4B,
};

#[global_allocator]
static BRIDGE_DAM_ALLOC_GATE: CountingAllocator = CountingAllocator::new();

#[test]
fn terrain_bridge_and_dam_flood_determinism() {
    let mut grid = TerrainGrid::new_flat_dry(128, 128, 1, 0);
    grid.begin_mutation_batch();

    // Split map North (y < 40) vs South (y > 41) with an East-West Deep Naval river at y = 40..=41
    for y in 40..=41_u16 {
        for x in 0..128_u16 {
            grid.set_tile(x, y, TilePacked4B::deep_naval_water(0, 2), 0);
        }
    }

    // Place a 2x2 North-South dual-layer bridge at x = 30..=31, y = 40..=41
    // (Deck elevation = 1 matching North/South banks; navigable Water elevation = 0 underneath!)
    grid.configure_bridge_span(
        0,
        30,
        40,
        2,
        2,
        1,
        0,
        BridgeAxis::NorthSouth,
        true,
        true,
        9_001,
        0,
    );

    // Configure TWO independent Hydro Dams feeding a winding >35-step flood basin valley (y = 70..=72, x = 10..=55)
    // that cuts across a North-South dry land isthmus at x = 25..=28!
    for y in 70..=72_u16 {
        for x in 10..=55_u16 {
            let mut basin_tile = TilePacked4B::flat_dry_land(0, 1);
            basin_tile.set_is_flood_basin(true);
            grid.set_tile(x, y, basin_tile, 0);
        }
    }
    // Ramps so dry units initially cross the dry basin before the dam is breached
    for x in 25..=28_u16 {
        let mut north_ramp = TilePacked4B::ramp(0, CardinalDir::North, 1);
        north_ramp.set_is_flood_basin(true);
        grid.set_tile(x, 69, north_ramp, 0);
        let mut south_ramp = TilePacked4B::ramp(0, CardinalDir::South, 1);
        south_ramp.set_is_flood_basin(true);
        grid.set_tile(x, 73, south_ramp, 0);
    }
    // Cliff walls on west/east of the basin so dry ground south of y=73 ONLY connects via the basin ramps!
    for y in 69..=73_u16 {
        for x in 0..128_u16 {
            if !(10..=55).contains(&x) {
                grid.set_tile(x, y, TilePacked4B::impassable_cliff(2, 1), 0);
            }
        }
    }

    assert!(grid.configure_hydro_dam(0, TileCoord::new(10, 71), 9_100));
    assert!(grid.configure_hydro_dam(1, TileCoord::new(55, 71), 9_101));

    grid.end_mutation_batch();

    let north_bank = TileCoord::new(30, 36);
    let south_bank = TileCoord::new(30, 46);
    let west_river = TileCoord::new(12, 40);
    let east_river = TileCoord::new(60, 40);
    let south_of_basin = TileCoord::new(26, 80);

    // 1. Intact Dual-Layer Bridge: BOTH Tank (Ground Clearance 1) on Deck AND Ship (Naval Clearance 1) under Water pass!
    assert!(grid.are_tiles_on_same_island(NavDomain::Ground, north_bank, south_bank));
    assert!(grid.are_tiles_on_same_island(NavDomain::Naval, west_river, east_river));
    assert!(grid.is_tile_passable_for(30, 40, NavDomain::Ground, 1));
    assert!(grid.is_tile_passable_for(30, 40, NavDomain::Naval, 1));
    assert!(grid.are_tiles_on_same_landmass(north_bank, south_bank));
    assert_eq!(
        grid.sample_surface_z_cm(30 * 300 + 150, 40 * 300 + 150, NavDomain::Ground),
        300
    );
    assert_eq!(
        grid.sample_surface_z_cm(30 * 300 + 150, 40 * 300 + 150, NavDomain::Naval),
        0
    );

    let mut world = NavigationWorld::new(grid, 0x2026_B01D_D4AA_0001, 8);
    let mut dirty_chunks = [0_u32; 128];
    let mut snap_buf = vec![0_u8; 512 * 1024];
    let mut world_reloaded = NavigationWorld::new(TerrainGrid::new_flat_dry(128, 128, 1, 0), 1, 8);

    // --- ZERO-ALLOCATION GATE FOR ALL DYNAMIC TERRAIN / BRIDGE / DAM MUTATIONS ---
    BRIDGE_DAM_ALLOC_GATE.reset();

    // Open-field 3x3 building placement & removal exercises O(perimeter) local-ring fast path with 0 allocs
    world.terrain_mut().set_footprint_ground_blocked(
        16,
        16,
        3,
        3,
        true,
        PassabilityBits::DRY_BUILDABLE_LAND,
        2,
    );
    assert_eq!(
        world.terrain().domain_island_id(NavDomain::Ground, 17, 17),
        0
    );
    assert!(world.terrain().are_tiles_on_same_island(
        NavDomain::Ground,
        TileCoord::new(15, 16),
        TileCoord::new(19, 16)
    ));
    world.terrain_mut().set_footprint_ground_blocked(
        16,
        16,
        3,
        3,
        false,
        PassabilityBits::DRY_BUILDABLE_LAND,
        3,
    );
    assert!(world.terrain().are_tiles_on_same_island(
        NavDomain::Ground,
        TileCoord::new(17, 17),
        north_bank
    ));

    // Destroy bridge 0: Ground splits into 2 islands & landmass splits across Deep_Naval river, while Naval stays connected!
    assert!(world.terrain_mut().set_bridge_intact(0, false, 5));
    assert!(
        !world
            .terrain()
            .are_tiles_on_same_island(NavDomain::Ground, north_bank, south_bank)
    );
    assert!(
        !world
            .terrain()
            .are_tiles_on_same_landmass(north_bank, south_bank)
    );
    assert!(
        world
            .terrain()
            .are_tiles_on_same_island(NavDomain::Naval, west_river, east_river)
    );

    // Repair bridge 0: Ground & Landmass reconnect immediately
    assert!(world.terrain_mut().set_bridge_intact(0, true, 8));
    assert!(
        world
            .terrain()
            .are_tiles_on_same_island(NavDomain::Ground, north_bank, south_bank)
    );
    assert!(
        world
            .terrain()
            .are_tiles_on_same_landmass(north_bank, south_bank)
    );

    // Before breaching Dam 0, Ground connects across the dry flood-basin ramps to south_of_basin
    assert!(world.terrain().are_tiles_on_same_island(
        NavDomain::Ground,
        south_bank,
        south_of_basin
    ));

    // Breach Dam 0 at tick 10 (46-tile basin -> max_wave_step > 40, proving full u16 BFS without 4-bit overflow!)
    // and Dam 1 at tick 16 (multi-dam convergence!)
    for _ in 0..10 {
        world.step_tick(&[]);
    }
    let tick0 = world.current_tick();
    assert!(world.terrain_mut().breach_hydro_dam(0, tick0));
    let dam0_max_step = world.dam_breach_states()[0].max_wave_step;
    assert!(
        dam0_max_step >= 40,
        "Dam 0 BFS wave must exceed 4-bit 15 limit (got {dam0_max_step})"
    );

    for _ in 0..6 {
        world.step_tick(&[]);
    }
    let tick1 = world.current_tick();
    assert!(world.terrain_mut().breach_hydro_dam(1, tick1));

    // Step mid-flood to tick 25, snapshot & reload mid-wave, and verify bit-identical flood completion!
    while world.current_tick() < 25 {
        world.step_tick(&[]);
    }
    let dirty_cnt = world.copy_dirty_chunks(&mut dirty_chunks, 5);
    assert!(dirty_cnt > 0);

    let snap_len = world.write_lz4_snapshot(&mut snap_buf);
    assert!(snap_len > 0 && (snap_len as usize) < 64 * 1024);
    assert!(world_reloaded.read_lz4_snapshot(&snap_buf[..snap_len as usize]));
    assert_eq!(world.compute_hashes(), world_reloaded.compute_hashes());

    // Advance both worlds to tick 80 so multi-dam flood wave finishes submerging the entire basin
    while world.current_tick() < 80 {
        world.step_tick(&[]);
        world_reloaded.step_tick(&[]);
    }

    let alloc_ops = BRIDGE_DAM_ALLOC_GATE.total_alloc_ops();
    assert_eq!(
        alloc_ops, 0,
        "All bridge/footprint/multi-dam BFS/snapshot mutations must run with 0 heap allocations, saw {alloc_ops}"
    );

    assert_eq!(
        world.compute_hashes(),
        world_reloaded.compute_hashes(),
        "Mid-flood Lz4Snapshot reload must converge bit-for-bit with continuous simulation"
    );

    // Verify full u16 step > 15 is preserved in TerrainGrid while TilePacked4B clamps visual step to 15
    let mid_step = world.terrain().flood_wave_step_at(32, 71);
    assert!(
        mid_step > 15,
        "Full u16 flood step must be > 15 without 4-bit wraparound, got {mid_step}"
    );
    let mid_tile = world.terrain().tile_at(32, 71);
    assert!(mid_tile.is_flooded());
    assert_eq!(mid_tile.visual_wave_step_clamped(), 15);
    assert_eq!(
        mid_tile.passability_mask(),
        PassabilityBits::SHALLOW_AMPHIBIOUS
    );

    // Flooded Shallow_Amphibious basin now severs pure Ground island while keeping Amphibious & Landmass (non-Deep_Naval) connected!
    assert!(!world.terrain().are_tiles_on_same_island(
        NavDomain::Ground,
        south_bank,
        south_of_basin
    ));
    assert!(world.terrain().are_tiles_on_same_island(
        NavDomain::Amphibious,
        south_bank,
        south_of_basin
    ));
    assert!(
        world
            .terrain()
            .are_tiles_on_same_landmass(south_bank, south_of_basin)
    );
}
