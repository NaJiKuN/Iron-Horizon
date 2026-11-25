#include <gtest/gtest.h>

#include <string>

#include "iron_horizon/data/balance_matrix.hpp"
#include "iron_horizon/data/faction_registry.hpp"
#include "m02_test_helpers.hpp"

namespace iron_horizon::sim {
namespace {

TEST(M02RegistryAndBalance, LoadsVerticalSliceAndResolvesExtendsInheritance) {
    FactionRegistry reg;
    std::string err;
    const std::string json_text = test_helpers::ReadTextFile("data/factions/vertical_slice_mini.json");
    ASSERT_FALSE(json_text.empty());
    ASSERT_TRUE(reg.LoadPackJsonText(json_text, err)) << err;
    ASSERT_TRUE(reg.ValidateAll(err)) << err;

    // Verify 2 factions (8 buildings + 8 units + 1 variant each = 34 entities).
    EXPECT_EQ(reg.AllEntities().size(), 34U);
    EXPECT_EQ(reg.AllDoctrines().size(), 2U);
    EXPECT_EQ(reg.AllSubCommanders().size(), 2U);

    // Verify "extends" inheritance on atc_vanguard_prism_mbt.
    const EntityDef* base_mbt = reg.FindEntityByName("atc_vanguard_mbt");
    const EntityDef* prism_mbt = reg.FindEntityByName("atc_vanguard_prism_mbt");
    ASSERT_NE(base_mbt, nullptr);
    ASSERT_NE(prism_mbt, nullptr);
    EXPECT_TRUE(prism_mbt->is_variant);
    EXPECT_EQ(prism_mbt->max_hp, base_mbt->max_hp);
    EXPECT_EQ(prism_mbt->cost, 1250);
    ASSERT_EQ(prism_mbt->weapon_count, 1U);
    EXPECT_EQ(prism_mbt->weapons[0].damage_type, DamageType::HelionArcEnergy);
    EXPECT_TRUE(prism_mbt->weapons[0].traits.beam_cascade.enabled);
    EXPECT_EQ(prism_mbt->weapons[0].traits.beam_cascade.max_jumps, 1U);

    // Verify "extends" inheritance on vid_ursus_era_mbt (keeps weapon, adds ReactivePlating).
    const EntityDef* vid_mbt = reg.FindEntityByName("vid_ursus_mbt");
    const EntityDef* era_mbt = reg.FindEntityByName("vid_ursus_era_mbt");
    ASSERT_NE(vid_mbt, nullptr);
    ASSERT_NE(era_mbt, nullptr);
    EXPECT_EQ(era_mbt->max_hp, vid_mbt->max_hp);
    EXPECT_EQ(era_mbt->weapon_count, vid_mbt->weapon_count);
    EXPECT_TRUE(era_mbt->traits.reactive_plating.enabled);
    EXPECT_EQ(era_mbt->traits.reactive_plating.aps_cooldown_ticks, 100U);
}

TEST(M02RegistryAndBalance, RejectsOutOfBoundsSubCommanderAndMissingCounterFloor) {
    FactionRegistry reg;
    std::string err;
    const std::string bad_sc_json = R"({
        "schema_version": 4,
        "factions": [{
            "id": "bad_fac",
            "buildings": [{
                "id": "bad_hq",
                "cost": 2500, "build_ticks": 100, "max_hp": 2000,
                "armor_class": "Structure_Reinforced", "footprint_w": 2, "footprint_h": 2,
                "producer_tag": "barracks",
                "traits": { "detector": { "detect_range_cm": 2400 } }
            }],
            "units": [{
                "id": "bad_unit",
                "cost": 300, "build_ticks": 50, "max_hp": 200,
                "armor_class": "Infantry_Unarmored", "produced_by": "barracks",
                "weapons": [{
                    "damage": 20, "damage_type": "SmallArms_MG", "reload_ticks": 10,
                    "range_cm": 1800, "can_target_ground": true, "can_target_high_air": true
                }]
            }],
            "sub_commanders": [{
                "id": "broken_sc",
                "cost_mult_bps": 7000,
                "hp_mult_bps": 10000,
                "dps_mult_bps": 10000,
                "speed_mult_bps": 10000
            }]
        }]
    })";
    ASSERT_TRUE(reg.LoadPackJsonText(bad_sc_json, err)) << err;
    EXPECT_FALSE(reg.ValidateAll(err));
    EXPECT_NE(err.find("8500"), std::string::npos);
}

TEST(M02RegistryAndBalance, BalanceMatrixClampingCoverAndFriendlyFireRules) {
    BalanceMatrix bm;
    std::string err;
    const std::string json_text = test_helpers::ReadTextFile("data/balance_matrix.json");
    ASSERT_FALSE(json_text.empty());
    ASSERT_TRUE(bm.LoadFromJsonText(json_text, err)) << err;

    EXPECT_EQ(bm.ClampMinBps(), 2500);
    EXPECT_EQ(bm.ClampMaxBps(), 22500);
    EXPECT_EQ(bm.MatrixBps(DamageType::SmallArmsMg, ArmorClass::InfantryUnarmored), 15000);
    EXPECT_EQ(bm.MatrixBps(DamageType::SmallArmsMg, ArmorClass::HeavyArmor), 3000);
    EXPECT_EQ(bm.MatrixBps(DamageType::AtgmTopAttack, ArmorClass::HeavyArmor), 12500);

    // Global upper clamp at 22500 bps (225%): rear hit + massive bonus cannot exceed 2.25x base.
    DamageEvalParams high_p{};
    high_p.base_damage = 100;
    high_p.damage_type = DamageType::AtKineticAp;
    high_p.armor_class = ArmorClass::HeavyArmor;  // 12500 bps
    high_p.impact_arc = ImpactArc::Rear;          // 15000 bps
    high_p.attacker_bonus_bps = 18000;            // huge stack -> clamped to 22500 bps
    EXPECT_EQ(bm.ComputeFinalDamage(high_p), 225);

    // Cover DR & clears_cover bonus (+50% instead of cover DR).
    DamageEvalParams rubble_p{};
    rubble_p.base_damage = 100;
    rubble_p.damage_type = DamageType::SmallArmsMg;
    rubble_p.armor_class = ArmorClass::InfantryUnarmored;  // 15000 bps
    rubble_p.cover_state = ActiveCoverState::Rubble;       // -35% DR -> 65%
    rubble_p.clears_cover = false;
    EXPECT_EQ(bm.ComputeFinalDamage(rubble_p), 97);  // 100 * 15000 * 6500 / 1e8 = 97

    rubble_p.clears_cover = true;  // +50% clears_cover bonus -> 15000 * 15000 = 22500 bps
    EXPECT_EQ(bm.ComputeFinalDamage(rubble_p), 225);

    // Friendly fire rules: Artillery allied splash = 25%, SmallArms allied splash = 0%, SW self = 50%.
    DamageEvalParams ff_art{};
    ff_art.base_damage = 200;
    ff_art.damage_type = DamageType::ArtilleryHeSiege;
    ff_art.armor_class = ArmorClass::InfantryUnarmored;  // 14500 bps
    ff_art.is_allied_splash = true;
    EXPECT_EQ(bm.ComputeFinalDamage(ff_art), 72);  // 25% of (200 * 1.45) = 72

    ff_art.damage_type = DamageType::SmallArmsMg;
    EXPECT_EQ(bm.ComputeFinalDamage(ff_art), 0);

    DamageEvalParams sw_self{};
    sw_self.base_damage = 1000;
    sw_self.damage_type = DamageType::HelionArcEnergy;
    sw_self.armor_class = ArmorClass::StructureReinforced;  // 12000 bps
    sw_self.is_self_damage = true;
    EXPECT_EQ(bm.ComputeFinalDamage(sw_self), 600);  // 50% of (1000 * 1.20) = 600

    // EMP clamp [50, 80] ticks.
    EXPECT_EQ(bm.ClampEmpTicks(10U), 50U);
    EXPECT_EQ(bm.ClampEmpTicks(65U), 65U);
    EXPECT_EQ(bm.ClampEmpTicks(200U), 80U);
}

}  // namespace
}  // namespace iron_horizon::sim
