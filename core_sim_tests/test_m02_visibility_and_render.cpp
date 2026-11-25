#include <gtest/gtest.h>

#include <atomic>
#include <cstdlib>
#include <new>
#include <string>
#include <vector>

#include "iron_horizon/world/sim_world.hpp"
#include "m02_test_helpers.hpp"

namespace {

std::atomic<bool> g_track_heap_allocs{false};
std::atomic<uint64_t> g_heap_alloc_count{0U};

}  // namespace

void* operator new(std::size_t sz) {
    if (g_track_heap_allocs.load(std::memory_order_relaxed)) {
        g_heap_alloc_count.fetch_add(1U, std::memory_order_relaxed);
    }
    void* p = std::malloc(sz == 0U ? 1U : sz);
    if (p == nullptr) {
        throw std::bad_alloc();
    }
    return p;
}

void* operator new[](std::size_t sz) {
    if (g_track_heap_allocs.load(std::memory_order_relaxed)) {
        g_heap_alloc_count.fetch_add(1U, std::memory_order_relaxed);
    }
    void* p = std::malloc(sz == 0U ? 1U : sz);
    if (p == nullptr) {
        throw std::bad_alloc();
    }
    return p;
}

void operator delete(void* p) noexcept {
    std::free(p);
}

void operator delete(void* p, std::size_t) noexcept {
    std::free(p);
}

void operator delete[](void* p) noexcept {
    std::free(p);
}

void operator delete[](void* p, std::size_t) noexcept {
    std::free(p);
}

namespace iron_horizon::sim {
namespace {

TEST(M02VisibilityAndRender, VisibilityGateAndGhostFootprint) {
    SimWorld world;
    ASSERT_TRUE(world.Initialize(64U, 64U, 0xCAFEBABEULL));
    test_helpers::MakeFlatPassableMap(world.Terrain());
    std::string err;
    ASSERT_TRUE(test_helpers::LoadVerticalSliceData(world, err)) << err;
    world.ConfigurePlayer(0U, HashId32("atc"));
    world.ConfigurePlayer(1U, HashId32("vid"));
    world.RebuildNavigationGraph();

    // Player 0 tank at (10, 10) tiles; Player 1 Power Plant far away in shroud at (48, 48) tiles.
    const uint32_t tank0 = world.SpawnEntity(0U, HashId32("atc_vanguard_mbt"),
                                             TerrainGrid::TileCenterWorld(10, 10));
    const uint32_t enemy_pp = world.SpawnEntity(1U, HashId32("vid_power_plant"),
                                                TerrainGrid::TileCenterWorld(48, 48), false,
                                                TileCoord{48, 48});
    ASSERT_NE(tank0, 0U);
    ASSERT_NE(enemy_pp, 0U);
    world.RefreshSensorsNow();

    // 1. P0 anti-maphack: AttackEntity targeting unseen shrouded enemy MUST be rejected as NoOp!
    const uint32_t units_arr[1] = {tank0};
    CommandHeader attack_shroud{};
    attack_shroud.player_slot = 0U;
    attack_shroud.opcode = CommandOpcode::AttackEntity;
    attack_shroud.target_entity_id = enemy_pp;
    attack_shroud.sel_count = 1U;
    LockstepCommandView cmd_view{attack_shroud, units_arr};

    const uint32_t prev_rejected = world.RejectedCommandCount();
    world.StepTick(std::span<const LockstepCommandView>(&cmd_view, 1U));
    EXPECT_EQ(world.RejectedCommandCount(), prev_rejected + 1U);
    ASSERT_NE(world.Entities().Find(tank0), nullptr);
    EXPECT_EQ(world.Entities().Find(tank0)->target_entity_id, 0U);

    // 2. Spawn a scout next to enemy_pp so Player 0 scouts it -> creates FrozenGhost.
    const uint32_t scout0 = world.SpawnEntity(0U, HashId32("atc_hound_ew_rover"),
                                              TerrainGrid::TileCenterWorld(46, 48));
    world.RefreshSensorsNow();
    EXPECT_EQ(world.Ghosts().GhostsFor(0U).size(), 1U);

    // AttackEntity now SUCCEEDS while enemy_pp is in live Visual.
    world.StepTick(std::span<const LockstepCommandView>(&cmd_view, 1U));
    EXPECT_EQ(world.Entities().Find(tank0)->target_entity_id, enemy_pp);

    // 3. Move scout away out of sight -> tile drops out of Visual; FrozenGhost persists.
    world.Entities().Find(scout0)->pos = TerrainGrid::TileCenterWorld(5, 5);
    world.RefreshSensorsNow();
    EXPECT_FALSE(world.Sensors().IsTileVisual(0U, 48, 48));
    ASSERT_EQ(world.Ghosts().GhostsFor(0U).size(), 1U);

    // Destroy enemy_pp while shrouded -> FrozenGhost MUST STILL PERSIST (zero FoW leak!).
    world.DestroyEntity(enemy_pp);
    world.RefreshSensorsNow();
    ASSERT_EQ(world.Ghosts().GhostsFor(0U).size(), 1U);

    // 4. Issue AttackGhostFootprint on the ghost's coordinates -> ACCEPTED without leaking destruction!
    const FrozenGhost ghost = world.Ghosts().GhostsFor(0U)[0];
    CommandHeader ghost_cmd{};
    ghost_cmd.player_slot = 0U;
    ghost_cmd.opcode = CommandOpcode::AttackGhostFootprint;
    ghost_cmd.target_x_cm = ghost.pos_x_cm;
    ghost_cmd.target_y_cm = ghost.pos_y_cm;
    ghost_cmd.sel_count = 1U;
    LockstepCommandView ghost_view{ghost_cmd, units_arr};

    const uint32_t rej_before_ghost = world.RejectedCommandCount();
    world.StepTick(std::span<const LockstepCommandView>(&ghost_view, 1U));
    EXPECT_EQ(world.RejectedCommandCount(), rej_before_ghost);
    EXPECT_TRUE(world.Entities().Find(tank0)->ghost_attack_active);

    // 5. Move scout back to live Visual over (48, 48) -> ghost clears & tank cancels ghost attack cleanly.
    world.Entities().Find(scout0)->pos = TerrainGrid::TileCenterWorld(47, 48);
    world.RefreshSensorsNow();
    EXPECT_TRUE(world.Ghosts().GhostsFor(0U).empty());
    world.StepTick({});
    EXPECT_FALSE(world.Entities().Find(tank0)->ghost_attack_active);
}

TEST(M02VisibilityAndRender, ExtractRenderStateZeroHeapAlloc) {
    SimWorld world;
    ASSERT_TRUE(world.Initialize(64U, 64U, 0x13572468ULL));
    test_helpers::MakeFlatPassableMap(world.Terrain());
    std::string err;
    ASSERT_TRUE(test_helpers::LoadVerticalSliceData(world, err)) << err;
    world.ConfigurePlayer(0U, HashId32("atc"));
    world.ConfigurePlayer(1U, HashId32("vid"));
    world.RebuildNavigationGraph();

    // Populate live world with friendly units, enemy units in Visual/Radar, and FrozenGhost.
    world.SpawnEntity(0U, HashId32("atc_command_hq"), TerrainGrid::TileCenterWorld(12, 12), false,
                      TileCoord{12, 12});
    world.SpawnEntity(0U, HashId32("atc_power_plant"), TerrainGrid::TileCenterWorld(16, 12), false,
                      TileCoord{16, 12});
    for (int32_t i = 0; i < 20; ++i) {
        world.SpawnEntity(0U, HashId32("atc_vanguard_mbt"),
                          TerrainGrid::TileCenterWorld(14 + (i % 5), 16 + (i / 5)));
        world.SpawnEntity(1U, HashId32("vid_ursus_mbt"),
                          TerrainGrid::TileCenterWorld(19 + (i % 5), 16 + (i / 5)));
    }
    world.SpawnEntity(1U, HashId32("vid_power_plant"), TerrainGrid::TileCenterWorld(25, 12), false,
                      TileCoord{25, 12});
    world.RefreshSensorsNow();
    for (int i = 0; i < 10; ++i) {
        world.StepTick({});
    }

    // Pre-allocate RenderFrameBuffer backing storage ONCE at match start.
    std::vector<RenderEntityPacked> ent_buf(1024U);
    std::vector<uint32_t> radar_buf(600U);
    std::vector<uint8_t> fow_buf(world.Terrain().TileCount());
    std::vector<SimVfxEvent> vfx_buf(512U);
    std::vector<SimAudioEvent> audio_buf(128U);

    RenderFrameBuffer frame{};
    frame.entities = ent_buf;
    frame.radar_blips = radar_buf;
    frame.fow_r8_grid = fow_buf;
    frame.vfx_events = vfx_buf;
    frame.audio_events = audio_buf;

    // Warm 1 call, then strictly verify 0 heap allocations across 100 consecutive ExtractRenderState calls!
    world.ExtractRenderState(0U, frame);
    EXPECT_GT(frame.visible_entity_count, 0U);

    g_heap_alloc_count.store(0U, std::memory_order_seq_cst);
    g_track_heap_allocs.store(true, std::memory_order_seq_cst);
    for (int i = 0; i < 100; ++i) {
        world.ExtractRenderState(0U, frame);
    }
    g_track_heap_allocs.store(false, std::memory_order_seq_cst);

    EXPECT_EQ(g_heap_alloc_count.load(std::memory_order_seq_cst), 0U);
}

}  // namespace
}  // namespace iron_horizon::sim
