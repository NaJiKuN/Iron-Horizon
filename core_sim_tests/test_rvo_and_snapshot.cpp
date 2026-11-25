#include <gtest/gtest.h>

#include <chrono>
#include <cstdint>
#include <iomanip>
#include <iostream>
#include <vector>

#include "iron_horizon/math/lut_trig.hpp"
#include "iron_horizon/serialization/lz4_snapshot.hpp"
#include "iron_horizon/world/nav_sim_world.hpp"

namespace iron_horizon::sim {
namespace {

NavAgentState MakeAgent(uint32_t id, uint8_t owner, LocomotionMode loco, uint8_t mass,
                        uint8_t nav_mask, uint8_t clearance, FixedVec2 pos, FixedVec2 goal) {
    NavAgentState a{};
    a.entity_id = id;
    a.owner_slot = owner;
    a.locomotion = loco;
    a.rvo_mass = mass;
    a.passability_mask = nav_mask;
    a.clearance_tier = clearance;
    a.pos = pos;
    a.goal_pos = goal;
    a.goal_tile = TerrainGrid::WorldToTile(goal);
    a.has_goal = true;
    a.yaw_cdeg = LutTrig::Atan2Cdeg(goal.y - pos.y, goal.x - pos.x);

    switch (loco) {
        case LocomotionMode::Infantry:
            a.radius = Fixed64::FromCm(45);
            a.max_speed = Fixed64::FromCm(450);
            a.accel = Fixed64::FromCm(1800);
            a.max_turn_cdeg_per_tick = 4500;
            break;
        case LocomotionMode::Tracked:
            a.radius = Fixed64::FromCm(110);
            a.max_speed = Fixed64::FromCm(900);
            a.accel = Fixed64::FromCm(1200);
            a.max_turn_cdeg_per_tick = 1100;
            break;
        case LocomotionMode::SoftAckermann:
            a.radius = Fixed64::FromCm(95);
            a.max_speed = Fixed64::FromCm(1350);
            a.accel = Fixed64::FromCm(1600);
            a.max_turn_cdeg_per_tick = 1400;
            break;
        case LocomotionMode::SoftHydrodynamic:
            a.radius = Fixed64::FromCm(160);
            a.max_speed = Fixed64::FromCm(750);
            a.accel = Fixed64::FromCm(450);
            a.max_turn_cdeg_per_tick = 500;
            break;
        case LocomotionMode::Hovercraft:
            a.radius = Fixed64::FromCm(115);
            a.max_speed = Fixed64::FromCm(1150);
            a.accel = Fixed64::FromCm(1100);
            a.max_turn_cdeg_per_tick = 1500;
            break;
    }
    return a;
}

TEST(NavSimDeterminismTest, MassWeightedRvoNonHolonomicAndStuckNudge) {
    // 1. Mass-weighting: light infantry (mass 1) yields strongly to heavy Colossus (mass 8).
    {
        NavSimWorld world(64, 64, 42ULL);
        const FixedVec2 p_light{Fixed64::FromMeters(30), Fixed64::FromMeters(30)};
        const FixedVec2 p_heavy{Fixed64::FromMeters(38), Fixed64::FromMeters(30)};
        world.SpawnAgent(MakeAgent(1U, 0U, LocomotionMode::Infantry, 1U, kNavQueryInfantry, 1U,
                                   p_light, FixedVec2{Fixed64::FromMeters(46), Fixed64::FromMeters(30)}));
        world.SpawnAgent(MakeAgent(2U, 1U, LocomotionMode::Tracked, 8U, kNavQueryGround, 1U,
                                   p_heavy, FixedVec2{Fixed64::FromMeters(22), Fixed64::FromMeters(30)}));

        Fixed64 max_light_dev = Fixed64::Zero();
        Fixed64 max_heavy_dev = Fixed64::Zero();
        for (int t = 0; t < 80; ++t) {
            world.StepTick({});
            const Fixed64 light_y_dev = Fixed64::Abs(world.Agents()[0].pos.y - Fixed64::FromMeters(30));
            const Fixed64 heavy_y_dev = Fixed64::Abs(world.Agents()[1].pos.y - Fixed64::FromMeters(30));
            max_light_dev = Fixed64::Max(max_light_dev, light_y_dev);
            max_heavy_dev = Fixed64::Max(max_heavy_dev, heavy_y_dev);
        }
        EXPECT_GT(max_light_dev, max_heavy_dev)
            << "Light infantry (mass 1) should deflect more than heavy Colossus (mass 8)";
    }

    // 2. Tracked 55% reverse maneuver on short rear goal (< 3 tiles behind).
    {
        NavSimWorld world(64, 64, 77ULL);
        NavAgentState tank = MakeAgent(10U, 0U, LocomotionMode::Tracked, 4U, kNavQueryGround, 1U,
                                       FixedVec2{Fixed64::FromMeters(30), Fixed64::FromMeters(30)},
                                       FixedVec2{Fixed64::FromMeters(24), Fixed64::FromMeters(30)});
        tank.yaw_cdeg = 0;  // Facing +X while goal is 6m directly behind (-X).
        world.SpawnAgent(tank);

        for (int t = 0; t < 15; ++t) {
            world.StepTick({});
        }
        const NavAgentState& after = world.Agents()[0];
        // Heading remains near +X (0 deg) while moving backward in -X at <= 55% max_speed!
        EXPECT_LT(after.vel.x.raw, 0LL);
        EXPECT_LE(Fixed64::Abs(after.vel.x).raw,
                  Fixed64::Mul(after.max_speed, Fixed64::FromBps(5600)).raw);
        EXPECT_LT(std::abs(after.yaw_cdeg), 1500);
    }

    // 3. 20-tick stuck-nudge recovery triggers cleanly when progress stalls < 0.35m over 20 ticks.
    {
        NavSimWorld world(64, 64, 99ULL);
        // Box an agent in a tight pocket against a cliff so it stalls for 20 ticks.
        for (int32_t y = 19; y <= 21; ++y) {
            TilePacked4B cliff{};
            cliff.SetSlope(TileSlope::Cliff);
            cliff.SetPassabilityMask(0U);
            world.Terrain().SetTile(21, y, cliff);
        }
        NavAgentState rover = MakeAgent(5U, 0U, LocomotionMode::SoftAckermann, 2U, kNavQueryGround,
                                        1U, TerrainGrid::TileCenterWorld(20, 20),
                                        TerrainGrid::TileCenterWorld(22, 20));
        // Force a direct blocked goal right against the wall to verify stuck detector triggers at 20t.
        rover.goal_pos = TerrainGrid::TileCenterWorld(21, 20);
        rover.goal_tile = {21, 20};
        world.SpawnAgent(rover);

        bool nudge_triggered = false;
        for (int t = 0; t < 50; ++t) {
            world.StepTick({});
            if (world.Agents()[0].nudge_ticks_remaining > 0U) {
                nudge_triggered = true;
                break;
            }
        }
        EXPECT_TRUE(nudge_triggered) << "20-tick stuck-nudge recovery did not trigger";
    }
}

TEST(NavSimDeterminismTest, SnapshotSaveReloadBitIdentity) {
    NavSimWorld world_continuous(128, 128, 0xC0FFEE1234567890ULL);

    // Build realistic tactical obstacles + bridge + flood basin on 128x128 map.
    for (int32_t y = 24; y < 104; ++y) {
        if (y >= 44 && y <= 52) {
            continue;  // Wide central pass
        }
        if (y >= 74 && y <= 82) {
            continue;  // Wide southern pass
        }
        TilePacked4B wall{};
        wall.SetElevation(1);
        wall.SetSlope(TileSlope::Cliff);
        wall.SetPassabilityMask(0U);
        world_continuous.Terrain().SetTile(64, y, wall);
    }

    // Flood basin along north edge (y = 4..11, x = 16..111) breached at tick 500.
    for (int32_t y = 4; y <= 11; ++y) {
        for (int32_t x = 16; x <= 111; ++x) {
            TilePacked4B t = world_continuous.Terrain().At(x, y);
            t.SetFloodBasin(true);
            world_continuous.Terrain().SetTile(x, y, t);
        }
    }
    const std::vector<TileCoord> dam_origins = {{16, 7}, {16, 8}};
    world_continuous.Terrain().BakeFloodBasinWaveSteps(dam_origins);

    // Spawn 600 active RVO navigating entities (300 West -> East, 300 East -> West)
    // across multiple locomotion modes and RVO mass classes (1, 2, 4, 8).
    constexpr uint32_t kNumEntities = 600U;
    const LocomotionMode modes[4] = {
        LocomotionMode::Infantry,
        LocomotionMode::Tracked,
        LocomotionMode::SoftAckermann,
        LocomotionMode::Hovercraft,
    };
    const uint8_t masses[4] = {1U, 4U, 2U, 8U};

    for (uint32_t i = 0; i < kNumEntities; ++i) {
        const bool west_team = (i < 300U);
        const uint32_t idx = west_team ? i : (i - 300U);
        const int32_t col = static_cast<int32_t>(idx % 12U);
        const int32_t row = static_cast<int32_t>(idx / 12U);

        const int32_t start_tx = west_team ? (8 + col * 2) : (118 - col * 2);
        const int32_t start_ty = 20 + row * 3;
        const int32_t goal_tx = west_team ? 114 : 12;
        const int32_t goal_ty = (idx % 2U == 0U) ? 48 : 78;

        const LocomotionMode loco = modes[i % 4U];
        const uint8_t mass = masses[i % 4U];
        const uint8_t mask = (loco == LocomotionMode::Infantry)
                                 ? kNavQueryInfantry
                                 : (loco == LocomotionMode::Hovercraft ? kNavQueryAmphibious
                                                                       : kNavQueryGround);
        const uint8_t clr = (mass == 8U) ? 2U : 1U;

        const uint32_t eid = world_continuous.SpawnAgent(
            MakeAgent(i + 1U, west_team ? 0U : 1U, loco, mass, mask, clr,
                      TerrainGrid::TileCenterWorld(start_tx, start_ty),
                      TerrainGrid::TileCenterWorld(goal_tx, goal_ty)));
        ASSERT_EQ(eid, i + 1U);
    }
    ASSERT_EQ(world_continuous.Agents().size(), kNumEntities);

    // Pre-allocate snapshot buffer and simulate ticks 0..999 while benchmarking step time.
    std::vector<uint8_t> snapshot_buf(512U * 1024U);
    size_t snapshot_bytes = 0U;

    const auto bench_start = std::chrono::steady_clock::now();

    for (uint32_t tick = 0; tick < 1000U; ++tick) {
        if (tick == 500U) {
            world_continuous.Terrain().TriggerDamBreach(tick);
        }
        world_continuous.StepTick({});
    }

    const SplitSubHashes hash_at_1000 = world_continuous.ComputeHashes();
    snapshot_bytes = world_continuous.WriteLz4Snapshot(snapshot_buf);
    ASSERT_GT(snapshot_bytes, Lz4Snapshot::kHeaderSize);

    // Continue continuous world for ticks 1000..1999.
    for (uint32_t tick = 1000U; tick < 2000U; ++tick) {
        world_continuous.StepTick({});
    }

    const auto bench_end = std::chrono::steady_clock::now();
    const double total_ms =
        std::chrono::duration<double, std::milli>(bench_end - bench_start).count();
    const double ms_per_tick = total_ms / 2000.0;

    // Reload snapshot into a fresh world (cold flow-field & HPA* caches) at tick 1000!
    NavSimWorld world_reloaded;
    ASSERT_TRUE(world_reloaded.ReadLz4Snapshot(
        std::span<const uint8_t>(snapshot_buf.data(), snapshot_bytes)));
    EXPECT_EQ(world_reloaded.CurrentTick(), 1000U);
    EXPECT_EQ(world_reloaded.ComputeHashes(), hash_at_1000);

    // Step reloaded world for ticks 1000..1999.
    for (uint32_t tick = 1000U; tick < 2000U; ++tick) {
        world_reloaded.StepTick({});
    }

    const SplitSubHashes final_continuous = world_continuous.ComputeHashes();
    const SplitSubHashes final_reloaded = world_reloaded.ComputeHashes();

    EXPECT_EQ(final_continuous.entities, final_reloaded.entities);
    EXPECT_EQ(final_continuous.economy, final_reloaded.economy);
    EXPECT_EQ(final_continuous.projectiles, final_reloaded.projectiles);
    EXPECT_EQ(final_continuous.sensors, final_reloaded.sensors);
    EXPECT_EQ(final_continuous.prng, final_reloaded.prng);
    EXPECT_EQ(final_continuous.terrain, final_reloaded.terrain);
    EXPECT_EQ(final_continuous.world, final_reloaded.world);

    // Emit machine-parsable golden hash and performance benchmark metrics for CI & docs/PROGRESS.md.
    std::cout << std::hex << std::setfill('0')
              << "GOLDEN_WORLD_HASH=0x" << std::setw(16) << final_continuous.world << "\n"
              << "GOLDEN_ENTITIES_HASH=0x" << std::setw(16) << final_continuous.entities << "\n"
              << "GOLDEN_TERRAIN_HASH=0x" << std::setw(16) << final_continuous.terrain << "\n"
              << "GOLDEN_PRNG_HASH=0x" << std::setw(16) << final_continuous.prng << "\n"
              << std::dec
              << "BENCH_600_ENTITIES_MS_PER_TICK=" << std::fixed << std::setprecision(4)
              << ms_per_tick << "\n"
              << "LZ4_SNAPSHOT_BYTES=" << snapshot_bytes << "\n";

#ifdef NDEBUG
    EXPECT_LE(ms_per_tick, 1.2)
        << "600-entity Release simulation exceeded 1.2 ms/tick budget: " << ms_per_tick << " ms/tick";
#endif
}

}  // namespace
}  // namespace iron_horizon::sim
