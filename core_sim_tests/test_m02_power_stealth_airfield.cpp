#include <gtest/gtest.h>

#include <string>
#include <vector>

#include "iron_horizon/world/sim_world.hpp"
#include "m02_test_helpers.hpp"

namespace iron_horizon::sim {
namespace {

TEST(M02PowerStealthAirfield, TwoTierPowerAndStealthRules) {
    SimWorld world;
    ASSERT_TRUE(world.Initialize(64U, 64U, 0x22223333ULL));
    test_helpers::MakeFlatPassableMap(world.Terrain());
    std::string err;
    ASSERT_TRUE(test_helpers::LoadVerticalSliceData(world, err)) << err;
    world.ConfigurePlayer(0U, HashId32("atc"));
    world.ConfigurePlayer(1U, HashId32("vid"));
    world.RebuildNavigationGraph();

    // Player 0: HQ (+20 power, radar 4800cm) + 1 CIWS (-25 power) => 20/25 = 80% -> Low Power (state 1).
    world.SpawnEntity(0U, HashId32("atc_command_hq"), TerrainGrid::TileCenterWorld(12, 12), false,
                      TileCoord{12, 12});
    const uint32_t ciws = world.SpawnEntity(0U, HashId32("atc_point_defense_ciws"),
                                            TerrainGrid::TileCenterWorld(16, 12), false,
                                            TileCoord{16, 12});
    // Enemy tank inside radar range (not visual) to verify RadarBlip suppression under LowPower.
    world.SpawnEntity(1U, HashId32("vid_ursus_mbt"), TerrainGrid::TileCenterWorld(25, 12));
    world.RefreshSensorsNow();
    world.StepTick({});

    EXPECT_EQ(world.Economy().Player(0U).power_state, 1U);  // Low Power (50..99%)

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

    world.ExtractRenderState(0U, frame);
    EXPECT_EQ(frame.hud.power_state, 1U);
    EXPECT_EQ(frame.radar_blip_count, 0U);  // Radar offline under Low Power!

    bool found_ciws_low = false;
    for (uint32_t i = 0U; i < frame.visible_entity_count; ++i) {
        if (frame.entities[i].entity_id == ciws) {
            found_ciws_low = true;
            EXPECT_NE(frame.entities[i].flags & kRenderFlagLowPowerDim, 0U);
            EXPECT_EQ(frame.entities[i].flags & kRenderFlagEmpDisabled, 0U);
            EXPECT_EQ(frame.entities[i].pitch_cdeg, 0);  // NO -15 deg droop under Low Power!
        }
    }
    EXPECT_TRUE(found_ciws_low);

    // Add 2 more CIWS (-75 total vs +20 produced => 26% < 50%) -> Total Blackout (state 2)!
    world.SpawnEntity(0U, HashId32("atc_point_defense_ciws"), TerrainGrid::TileCenterWorld(18, 12),
                      false, TileCoord{18, 12});
    world.SpawnEntity(0U, HashId32("atc_point_defense_ciws"), TerrainGrid::TileCenterWorld(20, 12),
                      false, TileCoord{20, 12});
    world.StepTick({});
    EXPECT_EQ(world.Economy().Player(0U).power_state, 2U);

    world.ExtractRenderState(0U, frame);
    bool found_ciws_blackout = false;
    for (uint32_t i = 0U; i < frame.visible_entity_count; ++i) {
        if (frame.entities[i].entity_id == ciws) {
            found_ciws_blackout = true;
            EXPECT_NE(frame.entities[i].flags & kRenderFlagEmpDisabled, 0U);
            EXPECT_EQ(frame.entities[i].pitch_cdeg, -1500);  // -15 deg droop under Total Blackout!
        }
    }
    EXPECT_TRUE(found_ciws_blackout);

    // Stealth rules: Specter Agent (mobile cloak) at (40, 40), enemy Ursus MBT at (45, 40) (5 tiles > 2.5t).
    const uint32_t specter = world.SpawnEntity(0U, HashId32("atc_specter_agent"),
                                               TerrainGrid::TileCenterWorld(40, 40));
    const uint32_t vid_tank = world.SpawnEntity(1U, HashId32("vid_ursus_mbt"),
                                                TerrainGrid::TileCenterWorld(45, 40));
    world.StepTick({});
    world.RefreshSensorsNow();
    EXPECT_TRUE(world.Entities().Find(specter)->is_cloaked);
    EXPECT_EQ(world.Sensors().QueryEntityVisibility(1U, *world.Entities().Find(specter),
                                                    world.Entities(), world.Registry(), 0U),
              VisibilityLevel::Hidden);

    // Move enemy tank within <= 2.5 tiles (2 tiles = 600 cm) -> proximity reveal!
    world.Entities().Find(vid_tank)->pos = TerrainGrid::TileCenterWorld(42, 40);
    world.RefreshSensorsNow();
    EXPECT_EQ(world.Sensors().QueryEntityVisibility(1U, *world.Entities().Find(specter),
                                                    world.Entities(), world.Registry(), 0U),
              VisibilityLevel::Visual);

    // Move tank back out to 6 tiles -> Specter cloaked again, then AttackGround MLRS blind splash hits it!
    world.Entities().Find(vid_tank)->pos = TerrainGrid::TileCenterWorld(46, 40);
    world.RefreshSensorsNow();
    EXPECT_EQ(world.Sensors().QueryEntityVisibility(1U, *world.Entities().Find(specter),
                                                    world.Entities(), world.Registry(), 0U),
              VisibilityLevel::Hidden);

    const uint32_t mlrs = world.SpawnEntity(1U, HashId32("vid_inferno_thermo_mlrs"),
                                            TerrainGrid::TileCenterWorld(50, 40));
    const int32_t specter_hp_before = world.Entities().Find(specter)->hp;
    const uint32_t mlrs_arr[1] = {mlrs};
    CommandHeader ag{};
    ag.player_slot = 1U;
    ag.opcode = CommandOpcode::AttackGround;
    ag.target_x_cm = 40 * 300 + 150;
    ag.target_y_cm = 40 * 300 + 150;
    ag.sel_count = 1U;
    LockstepCommandView ag_view{ag, mlrs_arr};
    world.StepTick(std::span<const LockstepCommandView>(&ag_view, 1U));
    for (int i = 0; i < 40; ++i) {
        world.StepTick({});
    }
    const Entity* sp_after = world.Entities().Find(specter);
    EXPECT_TRUE(sp_after == nullptr || sp_after->hp < specter_hp_before);
}

TEST(M02PowerStealthAirfield, AirfieldOrphanLoiterAndAltitudeAA) {
    SimWorld world;
    ASSERT_TRUE(world.Initialize(64U, 64U, 0x44445555ULL));
    test_helpers::MakeFlatPassableMap(world.Terrain());
    std::string err;
    ASSERT_TRUE(test_helpers::LoadVerticalSliceData(world, err)) << err;
    world.ConfigurePlayer(0U, HashId32("atc"));
    world.ConfigurePlayer(1U, HashId32("vid"));
    world.RebuildNavigationGraph();

    // Verify Altitude AA Matrix directly:
    const EntityDef* ciws_def = world.Registry().FindEntityByName("atc_point_defense_ciws");
    const EntityDef* sam_def = world.Registry().FindEntityByName("atc_sam_emcon_site");
    ASSERT_NE(ciws_def, nullptr);
    ASSERT_NE(sam_def, nullptr);
    EXPECT_FALSE(AirfieldFsm::CanWeaponTargetAltitude(ciws_def->weapons[0], AltitudeLayer::HighAlt));
    EXPECT_TRUE(AirfieldFsm::CanWeaponTargetAltitude(ciws_def->weapons[0], AltitudeLayer::LowAlt));
    EXPECT_TRUE(AirfieldFsm::CanWeaponTargetAltitude(sam_def->weapons[0], AltitudeLayer::HighAlt));
    EXPECT_TRUE(AirfieldFsm::CanWeaponTargetAltitude(sam_def->weapons[0], AltitudeLayer::LowAlt));

    // Spawn HQ + Power + Airfield + 4 Strike Jets bound to pads 0..3.
    world.SpawnEntity(0U, HashId32("atc_command_hq"), TerrainGrid::TileCenterWorld(10, 10), false,
                      TileCoord{10, 10});
    world.SpawnEntity(0U, HashId32("atc_power_plant"), TerrainGrid::TileCenterWorld(14, 10), false,
                      TileCoord{14, 10});
    const uint32_t af = world.SpawnEntity(0U, HashId32("atc_tactical_airfield"),
                                          TerrainGrid::TileCenterWorld(18, 10), false,
                                          TileCoord{18, 10});
    const uint32_t jet0 = world.SpawnEntity(0U, HashId32("atc_talon_strike_jet"),
                                            TerrainGrid::TileCenterWorld(18, 10));
    const uint32_t jet1 = world.SpawnEntity(0U, HashId32("atc_talon_strike_jet"),
                                            TerrainGrid::TileCenterWorld(18, 10));
    ASSERT_NE(world.Entities().Find(jet0), nullptr);
    ASSERT_NE(world.Entities().Find(jet1), nullptr);
    EXPECT_EQ(world.Entities().Find(jet0)->airfield_home_id, af);
    EXPECT_EQ(world.Entities().Find(jet0)->airfield_pad_index, 0U);
    EXPECT_EQ(world.Entities().Find(jet1)->airfield_pad_index, 1U);

    // Launch jet0 on sortie, then destroy its sole Airfield -> must enter OrphanLoiter!
    const uint32_t jet_arr[1] = {jet0};
    CommandHeader move_jet{};
    move_jet.player_slot = 0U;
    move_jet.opcode = CommandOpcode::Move;
    move_jet.target_x_cm = 30 * 300;
    move_jet.target_y_cm = 10 * 300;
    move_jet.sel_count = 1U;
    LockstepCommandView mv{move_jet, jet_arr};
    world.StepTick(std::span<const LockstepCommandView>(&mv, 1U));
    for (int i = 0; i < 25; ++i) {
        world.StepTick({});
    }
    EXPECT_EQ(world.Entities().Find(jet0)->airfield_state, AirfieldUnitState::Sortie);

    world.DestroyEntity(af);
    ASSERT_NE(world.Entities().Find(jet0), nullptr);
    EXPECT_EQ(world.Entities().Find(jet0)->airfield_state, AirfieldUnitState::OrphanLoiter);
    EXPECT_EQ(world.Entities().Find(jet0)->airfield_home_id, 0U);

    // Step 40 ticks in OrphanLoiter (orbits safely over HQ), then build new Airfield -> auto-rebinds!
    for (int i = 0; i < 40; ++i) {
        world.StepTick({});
    }
    EXPECT_TRUE(world.Entities().Find(jet0)->alive);
    const uint32_t af2 = world.SpawnEntity(0U, HashId32("atc_tactical_airfield"),
                                           TerrainGrid::TileCenterWorld(22, 10), false,
                                           TileCoord{22, 10});
    for (int i = 0; i < 10; ++i) {
        world.StepTick({});
    }
    EXPECT_EQ(world.Entities().Find(jet0)->airfield_home_id, af2);
    EXPECT_EQ(world.Entities().Find(jet0)->airfield_state, AirfieldUnitState::Returning);

    // Verify enemy CIWS NEVER damages HighAlt jet, whereas enemy SAM DOES!
    world.SpawnEntity(1U, HashId32("vid_power_plant"), TerrainGrid::TileCenterWorld(48, 48), false,
                      TileCoord{48, 48});
    world.SpawnEntity(1U, HashId32("vid_point_defense_ciws"), TerrainGrid::TileCenterWorld(45, 45),
                      false, TileCoord{45, 45});
    const uint32_t test_jet = world.SpawnEntity(0U, HashId32("atc_talon_strike_jet"),
                                                TerrainGrid::TileCenterWorld(44, 45));
    world.Entities().Find(test_jet)->airfield_state = AirfieldUnitState::Sortie;
    world.Entities().Find(test_jet)->stance = UnitStance::HoldFire;
    const int32_t hp_before_ciws = world.Entities().Find(test_jet)->hp;
    world.RefreshSensorsNow();
    for (int i = 0; i < 40; ++i) {
        world.StepTick({});
    }
    ASSERT_NE(world.Entities().Find(test_jet), nullptr);
    EXPECT_EQ(world.Entities().Find(test_jet)->hp, hp_before_ciws);

    // Now add SAM site -> damages HighAlt jet!
    world.SpawnEntity(1U, HashId32("vid_sam_emcon_site"), TerrainGrid::TileCenterWorld(46, 45),
                      false, TileCoord{46, 45});
    world.RefreshSensorsNow();
    for (int i = 0; i < 60; ++i) {
        world.StepTick({});
    }
    const Entity* tj_after = world.Entities().Find(test_jet);
    EXPECT_TRUE(tj_after == nullptr || tj_after->hp < hp_before_ciws);
}

}  // namespace
}  // namespace iron_horizon::sim
