#include <gtest/gtest.h>

#include <vector>

#include "iron_horizon/pathfinding/terrain_grid.hpp"

namespace iron_horizon::sim {
namespace {

TEST(TerrainGridTest, TerrainBridgeAndDamFloodDeterminism) {
    TerrainGrid grid(128, 128);
    ASSERT_EQ(grid.Width(), 128U);
    ASSERT_EQ(grid.Height(), 128U);
    ASSERT_EQ(grid.ChunksX(), 8U);
    ASSERT_EQ(grid.ChunksY(), 8U);

    // 1. Carve a navigable river along x = 32..35 spanning y = 0..127.
    for (int32_t y = 0; y < 128; ++y) {
        for (int32_t x = 32; x <= 35; ++x) {
            TilePacked4B water{};
            water.SetElevation(0);
            water.SetPassabilityMask(static_cast<uint8_t>(kPassNaval | kPassAmphibious));
            water.SetSlope(TileSlope::Flat);
            grid.SetTile(x, y, water);
        }
    }

    // 2. Place dual-layer Bridge #1 across x = 32..35, y = 40..41 over navigable water.
    constexpr uint8_t kBridgeId = 1U;
    for (int32_t y = 40; y <= 41; ++y) {
        for (int32_t x = 32; x <= 35; ++x) {
            grid.ConfigureBridgeTile(x, y, kBridgeId, true, 0U, true);
        }
    }

    EXPECT_TRUE(grid.IsBridgeIntact(kBridgeId));
    EXPECT_TRUE(grid.IsTilePassable(33, 40, kNavQueryGround, 1U));
    EXPECT_TRUE(grid.IsTilePassable(33, 40, kNavQueryGround, 2U));
    EXPECT_TRUE(grid.IsTilePassable(33, 40, kNavQueryNaval, 1U));
    EXPECT_TRUE(grid.IsTilePassable(33, 40, kNavQueryAmphibious, 1U));
    EXPECT_FALSE(grid.At(33, 40).HasPassability(kPassBuildable));

    const uint32_t ver_before_destroy = grid.ChunkVersion(grid.ChunkIndexFromTile(33, 40));

    // Destroy Bridge #1: deck ground passability disappears while Naval & Amphibious stay passable!
    ASSERT_TRUE(grid.SetBridgeIntact(kBridgeId, false));
    EXPECT_FALSE(grid.IsBridgeIntact(kBridgeId));
    EXPECT_FALSE(grid.IsTilePassable(33, 40, kNavQueryGround, 1U));
    EXPECT_TRUE(grid.IsTilePassable(33, 40, kNavQueryNaval, 1U));
    EXPECT_TRUE(grid.IsTilePassable(33, 40, kNavQueryAmphibious, 1U));
    EXPECT_GT(grid.ChunkVersion(grid.ChunkIndexFromTile(33, 40)), ver_before_destroy);

    // Repair Bridge #1: deck ground passability returns cleanly.
    ASSERT_TRUE(grid.SetBridgeIntact(kBridgeId, true));
    EXPECT_TRUE(grid.IsBridgeIntact(kBridgeId));
    EXPECT_TRUE(grid.IsTilePassable(33, 40, kNavQueryGround, 1U));
    EXPECT_TRUE(grid.IsTilePassable(33, 40, kNavQueryNaval, 1U));

    // 3. Configure a multi-chunk Flood Basin (x = 50..125, y = 60..67) for deterministic BFS wave.
    for (int32_t y = 60; y <= 67; ++y) {
        for (int32_t x = 50; x <= 125; ++x) {
            TilePacked4B t = grid.At(x, y);
            t.SetFloodBasin(true);
            t.SetFlooded(false);
            grid.SetTile(x, y, t);
        }
    }
    const std::vector<TileCoord> breach_origins = {{50, 63}, {50, 64}};
    grid.BakeFloodBasinWaveSteps(breach_origins);

    // Verify BFS wave steps increment 1 chunk (16 tiles) per step.
    EXPECT_EQ(grid.At(50, 63).FloodWaveStep(), 1U);
    EXPECT_EQ(grid.At(66, 63).FloodWaveStep(), 2U);
    EXPECT_EQ(grid.At(82, 63).FloodWaveStep(), 3U);
    EXPECT_EQ(grid.At(114, 63).FloodWaveStep(), 5U);

    // Capture pre-breach map snapshot to verify 4-byte dam_breached_tick reconstruction.
    TerrainGrid fresh_grid(128, 128);
    ASSERT_TRUE(fresh_grid.LoadTiles(grid.Tiles()));

    // Trigger Dam Breach at tick 100 and advance 240 ticks deterministically.
    constexpr uint32_t kBreachTick = 100U;
    ASSERT_TRUE(grid.TriggerDamBreach(kBreachTick));
    EXPECT_EQ(grid.DamBreachedTick(), kBreachTick);
    static_assert(sizeof(grid.DamBreachedTick()) == 4U, "dam_breached_tick must be 4 bytes");

    size_t total_flooded_count = 0U;
    for (uint32_t tick = kBreachTick; tick <= kBreachTick + 240U; ++tick) {
        const auto newly = grid.StepDamFlood(tick);
        total_flooded_count += newly.size();

        if (tick == kBreachTick) {
            EXPECT_TRUE(grid.At(50, 63).IsFlooded());
            EXPECT_FALSE(grid.At(66, 63).IsFlooded());
            EXPECT_FALSE(grid.IsTilePassable(50, 63, kNavQueryGround, 1U));
            EXPECT_TRUE(grid.IsTilePassable(50, 63, kNavQueryAmphibious, 1U));
        }
        if (tick == kBreachTick + 15U) {
            EXPECT_TRUE(grid.At(66, 63).IsFlooded());
            EXPECT_FALSE(grid.At(82, 63).IsFlooded());
        }
        if (tick == kBreachTick + 45U) {
            // Reconstruct fresh_grid at midpoint solely from 4-byte dam_breached_tick!
            TerrainGrid mid_reconstructed(128, 128);
            ASSERT_TRUE(mid_reconstructed.LoadTiles(fresh_grid.Tiles()));
            mid_reconstructed.ReconstructFloodFromBreachTick(grid.DamBreachedTick(), tick);
            EXPECT_EQ(mid_reconstructed.Tiles().size(), grid.Tiles().size());
            for (size_t i = 0; i < grid.Tiles().size(); ++i) {
                ASSERT_EQ(mid_reconstructed.Tiles()[i], grid.Tiles()[i])
                    << "Flood reconstruction diverged at tile index " << i << " tick " << tick;
            }
        }
    }

    // All 76 * 8 = 608 basin tiles must be flooded by tick + 240 and converted to Shallow_Amphibious.
    EXPECT_EQ(total_flooded_count, 76U * 8U);
    EXPECT_TRUE(grid.At(125, 67).IsFlooded());
    EXPECT_FALSE(grid.At(125, 67).HasPassability(kPassGround));
    EXPECT_FALSE(grid.At(125, 67).HasPassability(kPassBuildable));
    EXPECT_TRUE(grid.At(125, 67).HasPassability(kPassAmphibious));

    // Final 4-byte dam_breached_tick reconstruction matches bit-for-bit.
    fresh_grid.ReconstructFloodFromBreachTick(grid.DamBreachedTick(), kBreachTick + 240U);
    for (size_t i = 0; i < grid.Tiles().size(); ++i) {
        ASSERT_EQ(fresh_grid.Tiles()[i], grid.Tiles()[i])
            << "Final flood reconstruction mismatch at tile " << i;
    }
}

}  // namespace
}  // namespace iron_horizon::sim
