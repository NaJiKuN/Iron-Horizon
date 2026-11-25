#include <gtest/gtest.h>

#include "iron_horizon/pathfinding/chunked_hpa.hpp"
#include "iron_horizon/pathfinding/lazy_flow_field.hpp"
#include "iron_horizon/pathfinding/terrain_grid.hpp"

namespace iron_horizon::sim {
namespace {

// Builds a 64x64 test arena with four distinct domain corridors leading to one coastal hub:
// - North water canal (Naval only)
// - Dense rubble/bunker shortcut (Infantry only)
// - 1-tile narrow canyon (Clearance 1 Tank & Infantry, impassable to Clearance 2 Colossus)
// - 3-tile wide highway (Clearance 2 Colossus, Tank, Infantry)
TerrainGrid MakeDomainIsolationMap() {
    TerrainGrid grid(64, 64);

    // Put a vertical cliff wall along x = 30 splitting West (x < 30) and East (x > 30).
    for (int32_t y = 0; y < 64; ++y) {
        TilePacked4B cliff{};
        cliff.SetElevation(2);
        cliff.SetPassabilityMask(0U);
        cliff.SetSlope(TileSlope::Cliff);
        grid.SetTile(30, y, cliff);
    }

    // 1. Naval canal spanning x = 4..60 at y = 6..10 (pure water, impassable to Ground).
    for (int32_t y = 6; y <= 10; ++y) {
        for (int32_t x = 4; x <= 60; ++x) {
            TilePacked4B water{};
            water.SetElevation(0);
            water.SetPassabilityMask(static_cast<uint8_t>(kPassNaval | kPassAmphibious));
            water.SetSlope(TileSlope::Flat);
            grid.SetTile(x, y, water);
        }
    }

    // 2. Infantry-only rubble/bunker alley cutting through x = 30 at y = 20.
    {
        TilePacked4B rubble{};
        rubble.SetElevation(0);
        rubble.SetPassabilityMask(0U);
        rubble.SetCover(TileCover::Rubble);
        rubble.SetSlope(TileSlope::Flat);
        grid.SetTile(30, 20, rubble);
    }

    // 3. 1-tile narrow ground canyon cutting through x = 30 at y = 32 (Clearance 1 only!).
    {
        TilePacked4B narrow{};
        narrow.SetElevation(0);
        narrow.SetPassabilityMask(static_cast<uint8_t>(kPassGround | kPassAmphibious));
        narrow.SetSlope(TileSlope::Flat);
        grid.SetTile(30, 32, narrow);
    }

    // 4. Wide 4-tile highway cutting through x = 30 at y = 48..51 (Clearance 2 passable!).
    for (int32_t y = 48; y <= 51; ++y) {
        TilePacked4B road{};
        road.SetElevation(0);
        road.SetPassabilityMask(static_cast<uint8_t>(kPassGround | kPassAmphibious | kPassBuildable));
        road.SetSlope(TileSlope::Flat);
        grid.SetTile(30, y, road);
    }

    // Shared coastal destination tile (48, 10) accessible by Naval (from canal) and Ground/Infantry
    // via bridge deck configured with water underneath!
    grid.ConfigureBridgeTile(48, 10, 1U, true, 0U, true);
    grid.ConfigureBridgeTile(49, 10, 1U, true, 0U, true);
    grid.ConfigureBridgeTile(48, 11, 1U, true, 0U, true);
    grid.ConfigureBridgeTile(49, 11, 1U, true, 0U, true);

    return grid;
}

TEST(PathfindingTest, LazyFlowFieldDomainIsolation) {
    TerrainGrid grid = MakeDomainIsolationMap();
    LazyFlowField cache(32U);

    // Exact same DestinationTile for all four unit domains!
    const TileCoord shared_dest{48, 10};

    const FlowFieldData& ship_ff = cache.GetOrBuild(grid, shared_dest, kNavQueryNaval, 1U);
    const FlowFieldData& inf_ff = cache.GetOrBuild(grid, shared_dest, kNavQueryInfantry, 1U);
    const FlowFieldData& tank_ff = cache.GetOrBuild(grid, shared_dest, kNavQueryGround, 1U);
    const FlowFieldData& colossus_ff = cache.GetOrBuild(grid, shared_dest, kNavQueryGround, 2U);

    // Must occupy 4 distinct cache slots with zero cross-domain contamination.
    EXPECT_EQ(cache.CacheSize(), 4U);
    EXPECT_EQ(cache.CacheMisses(), 4U);

    // 1. Ship can reach shared_dest via water (10, 8), while land tile (20, 32) is unreachable to Ship.
    EXPECT_NE(ship_ff.integration_cost[grid.TileIndex(10, 8)], LazyFlowField::kUnreachableCost);
    EXPECT_EQ(ship_ff.integration_cost[grid.TileIndex(20, 32)], LazyFlowField::kUnreachableCost);

    // 2. Infantry reaches through rubble shortcut at (30, 20), whereas Tank cannot enter (30, 20).
    EXPECT_NE(inf_ff.integration_cost[grid.TileIndex(30, 20)], LazyFlowField::kUnreachableCost);
    EXPECT_EQ(tank_ff.integration_cost[grid.TileIndex(30, 20)], LazyFlowField::kUnreachableCost);

    // 3. Clearance-1 Tank traverses narrow 1-tile canyon (30, 32), whereas Clearance-2 Colossus cannot!
    EXPECT_NE(tank_ff.integration_cost[grid.TileIndex(30, 32)], LazyFlowField::kUnreachableCost);
    EXPECT_EQ(colossus_ff.integration_cost[grid.TileIndex(30, 32)], LazyFlowField::kUnreachableCost);

    // 4. Clearance-2 Colossus routes through wide highway (30, 49) and reaches shared_dest!
    EXPECT_NE(colossus_ff.integration_cost[grid.TileIndex(30, 49)], LazyFlowField::kUnreachableCost);
    EXPECT_NE(colossus_ff.integration_cost[grid.TileIndex(20, 49)], LazyFlowField::kUnreachableCost);
    // Colossus cost from (25, 32) must be strictly larger than Tank cost because Colossus detours to y=48..51.
    EXPECT_GT(colossus_ff.integration_cost[grid.TileIndex(25, 32)],
              tank_ff.integration_cost[grid.TileIndex(25, 32)]);

    // 5. Warm cache hit == Cold pure rebuilt flow field BIT-FOR-BIT for every domain!
    const FlowFieldData& warm_colossus = cache.GetOrBuild(grid, shared_dest, kNavQueryGround, 2U);
    EXPECT_EQ(cache.CacheHits(), 1U);
    const FlowFieldData cold_colossus =
        LazyFlowField::BuildPure(grid, shared_dest, kNavQueryGround, 2U);
    EXPECT_EQ(warm_colossus.integration_cost, cold_colossus.integration_cost);
    EXPECT_EQ(warm_colossus.directions, cold_colossus.directions);

    // 6. Mutating terrain bumps ChunkTerrainVersion and invalidates stale cached entries automatically.
    grid.AddBuildingFootprint(30, 48, 2, 4);
    const FlowFieldData& colossus_blocked =
        cache.GetOrBuild(grid, shared_dest, kNavQueryGround, 2U);
    EXPECT_EQ(cache.CacheMisses(), 5U);
    EXPECT_EQ(colossus_blocked.integration_cost[grid.TileIndex(20, 49)],
              LazyFlowField::kUnreachableCost);
}

TEST(PathfindingTest, ChunkedHpaStarBridgeAndClearance) {
    TerrainGrid grid(64, 64);

    // Split map with water river at x = 31..32, bridged by Bridge #2 at y = 24..25.
    for (int32_t y = 0; y < 64; ++y) {
        for (int32_t x = 31; x <= 32; ++x) {
            TilePacked4B w{};
            w.SetPassabilityMask(static_cast<uint8_t>(kPassNaval | kPassAmphibious));
            grid.SetTile(x, y, w);
        }
    }
    for (int32_t y = 24; y <= 25; ++y) {
        for (int32_t x = 31; x <= 32; ++x) {
            grid.ConfigureBridgeTile(x, y, 2U, true, 0U, true);
        }
    }

    ChunkedHpaStar hpa;
    const HpaPathResult intact_path = hpa.FindPath(grid, {5, 5}, {55, 55}, kNavQueryGround, 1U);
    ASSERT_TRUE(intact_path.reachable);
    EXPECT_GE(intact_path.chunk_corridor.size(), 3U);

    // Destroy bridge -> ground path becomes unreachable while naval remains reachable!
    ASSERT_TRUE(grid.SetBridgeIntact(2U, false));
    EXPECT_FALSE(hpa.IsReachable(grid, {5, 5}, {55, 55}, kNavQueryGround, 1U));
    EXPECT_TRUE(hpa.IsReachable(grid, {31, 4}, {31, 60}, kNavQueryNaval, 1U));

    // Repair bridge -> ground path becomes reachable again immediately.
    ASSERT_TRUE(grid.SetBridgeIntact(2U, true));
    EXPECT_TRUE(hpa.IsReachable(grid, {5, 5}, {55, 55}, kNavQueryGround, 1U));
}

}  // namespace
}  // namespace iron_horizon::sim
