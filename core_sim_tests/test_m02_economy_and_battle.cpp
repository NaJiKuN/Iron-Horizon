#include <gtest/gtest.h>

#include <chrono>
#include <iomanip>
#include <iostream>
#include <string>
#include <vector>

#include "iron_horizon/world/sim_world.hpp"
#include "m02_test_helpers.hpp"

namespace iron_horizon::sim {
namespace {

TEST(M02EconomyAndBattle, EconomyScaffoldHarvesterTunnel) {
    SimWorld world;
    ASSERT_TRUE(world.Initialize(64U, 64U, 0x99887766ULL));
    test_helpers::MakeFlatPassableMap(world.Terrain());
    std::string err;
    ASSERT_TRUE(test_helpers::LoadVerticalSliceData(world, err)) << err;

    // Load pure-JSON tunnel hub + forward outlet + cyber unit (proving zero hardcoded factions!).
    const std::string tunnel_pack = R"({
        "schema_version": 4,
        "factions": [{
            "id": "hfs_ext",
            "buildings": [
                {
                    "id": "hfs_tunnel_hub",
                    "archetype_bucket_id": 300,
                    "cost": 1000, "build_ticks": 160, "max_hp": 1500,
                    "armor_class": "Structure_Reinforced", "footprint_w": 2, "footprint_h": 2,
                    "build_radius_tiles": 10, "sight_range_cm": 3000,
                    "traits": { "tunnel_network": { "is_hub": true, "drill_ticks": 280, "min_enemy_hq_dist_cm": 3000, "max_weight_slots": 12, "exit_throttle_ticks": 12 } }
                },
                {
                    "id": "hfs_tunnel_outlet",
                    "archetype_bucket_id": 301,
                    "cost": 600, "build_ticks": 280, "max_hp": 900,
                    "armor_class": "Structure_Reinforced", "footprint_w": 2, "footprint_h": 2,
                    "sight_range_cm": 2400, "prerequisites": ["hfs_tunnel_hub"],
                    "traits": { "tunnel_network": { "is_hub": false, "drill_ticks": 280, "min_enemy_hq_dist_cm": 3000, "max_weight_slots": 12, "exit_throttle_ticks": 12 } }
                }
            ],
            "units": [
                {
                    "id": "ext_cyber_hacker",
                    "archetype_bucket_id": 302,
                    "cost": 800, "build_ticks": 120, "max_hp": 200,
                    "armor_class": "Infantry_Unarmored", "sight_range_cm": 2400,
                    "traits": { "cyber_override": { "duration_ticks": 160, "range_cm": 2100, "cooldown_ticks": 300 } }
                }
            ]
        }]
    })";
    ASSERT_TRUE(world.LoadFactionPackJson(tunnel_pack, err)) << err;

    world.ConfigurePlayer(0U, HashId32("atc"), 0U, 5000);
    world.ConfigurePlayer(1U, HashId32("vid"), 0U, 5000);
    world.AddSupplyNode(TileCoord{18, 12}, 1200);
    world.AddSupplyNode(TileCoord{24, 12}, 30000);
    world.RebuildNavigationGraph();

    // 1. Place-First Auto-Scaffold: 15% immediate down-payment, 15% initial HP, cancel 80% refund.
    world.SpawnEntity(0U, HashId32("atc_command_hq"), TerrainGrid::TileCenterWorld(10, 10), false,
                      TileCoord{10, 10});
    world.SpawnEntity(0U, HashId32("atc_power_plant"), TerrainGrid::TileCenterWorld(10, 14), false,
                      TileCoord{10, 14});
    world.RefreshSensorsNow();

    const int32_t cash_before_scaf = world.Economy().Player(0U).cash;
    CommandHeader place_bar{};
    place_bar.player_slot = 0U;
    place_bar.opcode = CommandOpcode::PlaceScaffold;
    place_bar.primary_id = HashId32("atc_infantry_barracks");  // cost = 650 -> 15% = 97
    place_bar.target_x_cm = 14 * 300;
    place_bar.target_y_cm = 10 * 300;
    LockstepCommandView place_view{place_bar, {}};
    world.StepTick(std::span<const LockstepCommandView>(&place_view, 1U));

    uint32_t bar_id = 0U;
    for (const Entity& e : world.Entities().Dense()) {
        if (e.def_hash == HashId32("atc_infantry_barracks")) {
            bar_id = e.entity_id;
            break;
        }
    }
    ASSERT_NE(bar_id, 0U);
    EXPECT_TRUE(world.Entities().Find(bar_id)->scaffold_active);
    EXPECT_LT(world.Economy().Player(0U).cash, cash_before_scaf);

    // Step until barracks completes.
    for (int i = 0; i < 220; ++i) {
        world.StepTick({});
    }
    ASSERT_NE(world.Entities().Find(bar_id), nullptr);
    EXPECT_FALSE(world.Entities().Find(bar_id)->scaffold_active);
    EXPECT_EQ(world.Entities().Find(bar_id)->build_progress_bps, 10000U);

    // 2. Hybrid Rally Point & Auto Round-Robin across 2 barracks.
    const uint32_t bar2 = world.SpawnEntity(0U, HashId32("atc_infantry_barracks"),
                                            TerrainGrid::TileCenterWorld(14, 14), false,
                                            TileCoord{14, 14});
    CommandHeader enq{};
    enq.player_slot = 0U;
    enq.opcode = CommandOpcode::EnqueueOrCancelUnit;
    enq.primary_id = HashId32("atc_sentinel_squad");
    enq.aux_x_cm = 2;
    LockstepCommandView enq_view{enq, {}};
    world.StepTick(std::span<const LockstepCommandView>(&enq_view, 1U));
    ASSERT_EQ(world.Economy().ProductionQueues().size(), 2U);
    EXPECT_EQ(world.Economy().ProductionQueues()[0].count, 1U);
    EXPECT_EQ(world.Economy().ProductionQueues()[1].count, 1U);
    (void)bar2;

    // 3. 2-Bay Harvester Docking & Auto-seek second supply node on depletion.
    world.SpawnEntity(0U, HashId32("atc_supply_refinery"), TerrainGrid::TileCenterWorld(14, 18),
                      false, TileCoord{14, 18});
    const uint32_t h1 = world.SpawnEntity(0U, HashId32("atc_mule_harvester"),
                                          TerrainGrid::TileCenterWorld(16, 12));
    const uint32_t h2 = world.SpawnEntity(0U, HashId32("atc_mule_harvester"),
                                          TerrainGrid::TileCenterWorld(17, 12));
    const uint32_t h3 = world.SpawnEntity(0U, HashId32("atc_mule_harvester"),
                                          TerrainGrid::TileCenterWorld(18, 14));
    (void)h1;
    (void)h2;
    (void)h3;
    const int32_t cash_before_harvest = world.Economy().Player(0U).cash;
    for (int i = 0; i < 400; ++i) {
        world.StepTick({});
    }
    EXPECT_GT(world.Economy().Player(0U).cash, cash_before_harvest + 600);
    // First $1,200 node must be depleted and second node tapped!
    EXPECT_EQ(world.Economy().SupplyNodes()[0].remaining_cash, 0);
    EXPECT_LT(world.Economy().SupplyNodes()[1].remaining_cash, 30000);

    // 4. HFS Tunnel Network: 12 weight-slots cap + 12t exit throttle + 14s forward drill scaffold.
    const uint32_t hub = world.SpawnEntity(0U, HashId32("hfs_tunnel_hub"),
                                           TerrainGrid::TileCenterWorld(8, 22), false,
                                           TileCoord{8, 22});
    const uint32_t outlet = world.SpawnEntity(0U, HashId32("hfs_tunnel_outlet"),
                                              TerrainGrid::TileCenterWorld(30, 22), false,
                                              TileCoord{30, 22});
    // Load 6 MBTs (weight 2 each = 12 weight-slots -> 7th must fail!).
    for (int i = 0; i < 6; ++i) {
        const uint32_t t = world.SpawnEntity(0U, HashId32("atc_vanguard_mbt"),
                                             TerrainGrid::TileCenterWorld(8, 24));
        EXPECT_TRUE(world.Economy().EnterTunnelNetwork(0U, t, hub, world.Entities(),
                                                       world.Registry()));
    }
    EXPECT_EQ(world.Economy().Player(0U).tunnel_weight_used, 12U);
    const uint32_t extra_tank = world.SpawnEntity(0U, HashId32("atc_vanguard_mbt"),
                                                  TerrainGrid::TileCenterWorld(8, 24));
    EXPECT_FALSE(world.Economy().EnterTunnelNetwork(0U, extra_tank, hub, world.Entities(),
                                                    world.Registry()));

    // Exit 1 unit from forward outlet -> enforces 12t exit throttle!
    EXPECT_TRUE(world.Economy().ExitTunnelNetwork(0U, outlet, world.Entities(), world.Registry()));
    EXPECT_FALSE(world.Economy().ExitTunnelNetwork(0U, outlet, world.Entities(), world.Registry()));
    for (int i = 0; i < 12; ++i) {
        world.StepTick({});
    }
    EXPECT_TRUE(world.Economy().ExitTunnelNetwork(0U, outlet, world.Entities(), world.Registry()));

    // 5. Engineer $500/12s Bridge repair + v1.1 CyberOverride JSON trait hook!
    world.Terrain().ConfigureBridgeTile(40, 40, 3U, true, 1U, false);
    EXPECT_FALSE(world.Terrain().IsBridgeIntact(3U));
    const uint32_t sapper = world.SpawnEntity(0U, HashId32("atc_field_sapper"),
                                              TerrainGrid::TileCenterWorld(39, 40));
    EXPECT_TRUE(world.Economy().StartBridgeRepair(0U, sapper, 3U, world.Entities(),
                                                  world.Registry(), world.Terrain()));
    for (int i = 0; i < 245; ++i) {
        world.StepTick({});
    }
    EXPECT_TRUE(world.Terrain().IsBridgeIntact(3U));

    const uint32_t hacker = world.SpawnEntity(0U, HashId32("ext_cyber_hacker"),
                                              TerrainGrid::TileCenterWorld(50, 50));
    const uint32_t enemy_tank = world.SpawnEntity(1U, HashId32("vid_ursus_mbt"),
                                                  TerrainGrid::TileCenterWorld(52, 50));
    world.RefreshSensorsNow();
    const uint32_t h_arr[1] = {hacker};
    CommandHeader cyber{};
    cyber.player_slot = 0U;
    cyber.opcode = CommandOpcode::UseUnitAbility;
    cyber.target_entity_id = enemy_tank;
    cyber.sel_count = 1U;
    LockstepCommandView cyber_view{cyber, h_arr};
    world.StepTick(std::span<const LockstepCommandView>(&cyber_view, 1U));
    EXPECT_EQ(world.Entities().Find(enemy_tank)->owner_slot, 0U);
    for (int i = 0; i < 161; ++i) {
        world.StepTick({});
    }
    EXPECT_EQ(world.Entities().Find(enemy_tank)->owner_slot, 1U);
}

void SetupAtcVsVidBattle(SimWorld& world) {
    ASSERT_TRUE(world.Initialize(128U, 128U, 0xA1B2C3D4E5F60718ULL));
    test_helpers::MakeFlatPassableMap(world.Terrain());
    std::string err;
    ASSERT_TRUE(test_helpers::LoadVerticalSliceData(world, err)) << err;
    world.ConfigurePlayer(0U, HashId32("atc"), HashId32("atc_sterling_helion_def"), 6000);
    world.ConfigurePlayer(1U, HashId32("vid"), HashId32("vid_kozlov_heavy_air"), 6000);
    world.AddSupplyNode(TileCoord{18, 20}, 36000);
    world.AddSupplyNode(TileCoord{108, 108}, 36000);

    // ATC Base (top-left)
    world.SpawnEntity(0U, HashId32("atc_command_hq"), TerrainGrid::TileCenterWorld(12, 12), false,
                      TileCoord{12, 12});
    world.SpawnEntity(0U, HashId32("atc_power_plant"), TerrainGrid::TileCenterWorld(16, 12), false,
                      TileCoord{16, 12});
    world.SpawnEntity(0U, HashId32("atc_supply_refinery"), TerrainGrid::TileCenterWorld(12, 18),
                      false, TileCoord{12, 18});
    world.SpawnEntity(0U, HashId32("atc_infantry_barracks"), TerrainGrid::TileCenterWorld(18, 16),
                      false, TileCoord{18, 16});
    world.SpawnEntity(0U, HashId32("atc_war_factory"), TerrainGrid::TileCenterWorld(22, 16), false,
                      TileCoord{22, 16});
    world.SpawnEntity(0U, HashId32("atc_mule_harvester"), TerrainGrid::TileCenterWorld(15, 20));
    for (int i = 0; i < 12; ++i) {
        world.SpawnEntity(0U, HashId32("atc_vanguard_mbt"),
                          TerrainGrid::TileCenterWorld(28 + (i % 4) * 2, 28 + (i / 4) * 2));
        world.SpawnEntity(0U, HashId32("atc_sentinel_squad"),
                          TerrainGrid::TileCenterWorld(28 + (i % 4) * 2, 36 + (i / 4) * 2));
    }

    // VID Base (bottom-right)
    world.SpawnEntity(1U, HashId32("vid_command_hq"), TerrainGrid::TileCenterWorld(112, 112), false,
                      TileCoord{112, 112});
    world.SpawnEntity(1U, HashId32("vid_power_plant"), TerrainGrid::TileCenterWorld(108, 112),
                      false, TileCoord{108, 112});
    world.SpawnEntity(1U, HashId32("vid_supply_refinery"), TerrainGrid::TileCenterWorld(112, 106),
                      false, TileCoord{112, 106});
    world.SpawnEntity(1U, HashId32("vid_infantry_barracks"), TerrainGrid::TileCenterWorld(104, 108),
                      false, TileCoord{104, 108});
    world.SpawnEntity(1U, HashId32("vid_war_factory"), TerrainGrid::TileCenterWorld(100, 108),
                      false, TileCoord{100, 108});
    world.SpawnEntity(1U, HashId32("vid_titan_ore_crawler"),
                      TerrainGrid::TileCenterWorld(108, 104));
    for (int i = 0; i < 12; ++i) {
        world.SpawnEntity(1U, HashId32("vid_ursus_mbt"),
                          TerrainGrid::TileCenterWorld(88 + (i % 4) * 2, 88 + (i / 4) * 2));
        world.SpawnEntity(1U, HashId32("vid_shock_guards"),
                          TerrainGrid::TileCenterWorld(88 + (i % 4) * 2, 80 + (i / 4) * 2));
    }

    world.RebuildNavigationGraph();
    world.RefreshSensorsNow();
}

void IssueBattleCommandsForTick(SimWorld& world, uint32_t tick) {
    if (tick == 10U) {
        // Order both armies to AttackMove toward the center (64, 64).
        std::vector<uint32_t> p0_units;
        std::vector<uint32_t> p1_units;
        for (const Entity& e : world.Entities().Dense()) {
            if (!e.is_structure && e.def_hash != HashId32("atc_mule_harvester") &&
                e.def_hash != HashId32("vid_titan_ore_crawler")) {
                if (e.owner_slot == 0U) {
                    p0_units.push_back(e.entity_id);
                } else {
                    p1_units.push_back(e.entity_id);
                }
            }
        }
        CommandHeader c0{};
        c0.turn_id = tick;
        c0.player_slot = 0U;
        c0.opcode = CommandOpcode::AttackMove;
        c0.target_x_cm = 64 * 300;
        c0.target_y_cm = 64 * 300;
        c0.sel_count = static_cast<uint16_t>(p0_units.size());

        CommandHeader c1{};
        c1.turn_id = tick;
        c1.player_slot = 1U;
        c1.opcode = CommandOpcode::AttackMove;
        c1.target_x_cm = 64 * 300;
        c1.target_y_cm = 64 * 300;
        c1.sel_count = static_cast<uint16_t>(p1_units.size());

        const LockstepCommandView cmds[2] = {{c0, p0_units}, {c1, p1_units}};
        world.StepTick(cmds);
        return;
    }
    if (tick == 200U || tick == 1200U) {
        CommandHeader prod0{};
        prod0.turn_id = tick;
        prod0.player_slot = 0U;
        prod0.opcode = CommandOpcode::EnqueueOrCancelUnit;
        prod0.primary_id = HashId32("atc_vanguard_mbt");
        prod0.aux_x_cm = 1;

        CommandHeader prod1{};
        prod1.turn_id = tick;
        prod1.player_slot = 1U;
        prod1.opcode = CommandOpcode::EnqueueOrCancelUnit;
        prod1.primary_id = HashId32("vid_ursus_mbt");
        prod1.aux_x_cm = 1;

        const LockstepCommandView cmds[2] = {{prod0, {}}, {prod1, {}}};
        world.StepTick(cmds);
        return;
    }
    world.StepTick({});
}

TEST(M02EconomyAndBattle, FullCombatSaveReload2000Ticks) {
    // 1. Continuous 2,000-tick ATC vs VID live battle.
    SimWorld continuous;
    SetupAtcVsVidBattle(continuous);
    for (uint32_t t = 0U; t < 2000U; ++t) {
        IssueBattleCommandsForTick(continuous, t);
    }
    const SplitSubHashes hash_continuous = continuous.ComputeHashes();

    // 2. Run 1,000 ticks -> WriteLz4Snapshot -> ReadLz4Snapshot into fresh world -> run 1,000 more ticks.
    SimWorld half_run;
    SetupAtcVsVidBattle(half_run);
    for (uint32_t t = 0U; t < 1000U; ++t) {
        IssueBattleCommandsForTick(half_run, t);
    }

    std::vector<uint8_t> snap(2U * 1024U * 1024U);
    const size_t written = half_run.WriteLz4Snapshot(snap);
    ASSERT_GT(written, 0U);

    SimWorld reloaded;
    ASSERT_TRUE(reloaded.Initialize(128U, 128U, 1ULL));
    std::string err;
    ASSERT_TRUE(test_helpers::LoadVerticalSliceData(reloaded, err)) << err;
    ASSERT_TRUE(reloaded.ReadLz4Snapshot(std::span<const uint8_t>(snap.data(), written)));
    EXPECT_EQ(reloaded.ComputeHashes(), half_run.ComputeHashes());

    for (uint32_t t = 1000U; t < 2000U; ++t) {
        IssueBattleCommandsForTick(reloaded, t);
    }
    const SplitSubHashes hash_reloaded = reloaded.ComputeHashes();

    EXPECT_EQ(hash_reloaded.world, hash_continuous.world);
    EXPECT_EQ(hash_reloaded.entities, hash_continuous.entities);
    EXPECT_EQ(hash_reloaded.economy, hash_continuous.economy);
    EXPECT_EQ(hash_reloaded.projectiles, hash_continuous.projectiles);
    EXPECT_EQ(hash_reloaded.sensors, hash_continuous.sensors);
    EXPECT_EQ(hash_reloaded.prng, hash_continuous.prng);
    EXPECT_EQ(hash_reloaded.terrain, hash_continuous.terrain);

    std::cout << "[M02_GOLDEN_2000T] world=0x" << std::hex << hash_continuous.world
              << " entities=0x" << hash_continuous.entities << " economy=0x"
              << hash_continuous.economy << " projectiles=0x" << hash_continuous.projectiles
              << " sensors=0x" << hash_continuous.sensors << " snap_bytes=" << std::dec << written
              << "\n";

    // 3. Full 600-entity SimWorld Release Performance Gate (<= 1.2 ms/tick)!
    SimWorld bench;
    ASSERT_TRUE(bench.Initialize(128U, 128U, 0x55AA55AAULL));
    test_helpers::MakeFlatPassableMap(bench.Terrain());
    ASSERT_TRUE(test_helpers::LoadVerticalSliceData(bench, err)) << err;
    bench.ConfigurePlayer(0U, HashId32("atc"));
    bench.ConfigurePlayer(1U, HashId32("vid"));
    bench.RebuildNavigationGraph();

    std::vector<uint32_t> team0;
    std::vector<uint32_t> team1;
    team0.reserve(300U);
    team1.reserve(300U);
    for (int32_t i = 0; i < 300; ++i) {
        const int32_t gx = 10 + (i % 30) * 2;
        const int32_t gy = 10 + (i / 30) * 2;
        team0.push_back(bench.SpawnEntity(0U, HashId32("atc_vanguard_mbt"),
                                          TerrainGrid::TileCenterWorld(gx, gy)));
        team1.push_back(bench.SpawnEntity(1U, HashId32("vid_ursus_mbt"),
                                          TerrainGrid::TileCenterWorld(gx, 95 + (i / 30) * 2)));
    }
    ASSERT_EQ(bench.Entities().Size(), 600U);
    bench.RefreshSensorsNow();

    // Give move goals to all 600 entities (chunked into <=200 unit selections per command).
    for (size_t off = 0U; off < 300U; off += 150U) {
        CommandHeader m0{};
        m0.player_slot = 0U;
        m0.opcode = CommandOpcode::AttackMove;
        m0.target_x_cm = 64 * 300;
        m0.target_y_cm = 60 * 300;
        m0.sel_count = 150U;
        CommandHeader m1{};
        m1.player_slot = 1U;
        m1.opcode = CommandOpcode::AttackMove;
        m1.target_x_cm = 64 * 300;
        m1.target_y_cm = 68 * 300;
        m1.sel_count = 150U;
        const LockstepCommandView cmds[2] = {
            {m0, std::span<const uint32_t>(team0.data() + off, 150U)},
            {m1, std::span<const uint32_t>(team1.data() + off, 150U)},
        };
        bench.StepTick(cmds);
    }

    // Warmup 10 ticks, then benchmark 200 ticks.
    for (int i = 0; i < 10; ++i) {
        bench.StepTick({});
    }
    const auto t0 = std::chrono::steady_clock::now();
    constexpr int kBenchTicks = 200;
    for (int i = 0; i < kBenchTicks; ++i) {
        bench.StepTick({});
    }
    const auto t1 = std::chrono::steady_clock::now();
    const double total_ms =
        std::chrono::duration<double, std::milli>(t1 - t0).count();
    const double ms_per_tick = total_ms / static_cast<double>(kBenchTicks);
    std::cout << "[M02_BENCH_600] 600 active SimWorld entities: " << std::fixed
              << std::setprecision(4) << ms_per_tick << " ms/tick (budget <= 1.2000 ms/tick)\n";
    EXPECT_LE(ms_per_tick, 1.2);
}

}  // namespace
}  // namespace iron_horizon::sim
