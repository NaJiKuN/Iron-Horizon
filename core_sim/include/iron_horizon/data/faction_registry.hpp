#pragma once

#include <array>
#include <cstdint>
#include <string>
#include <string_view>
#include <vector>

#include "iron_horizon/data/balance_matrix.hpp"
#include "iron_horizon/data/pure_int_json.hpp"
#include "iron_horizon/pathfinding/rvo_nonholonomic.hpp"
#include "iron_horizon/traits/trait_registry.hpp"

namespace iron_horizon::sim {

enum class AltitudeLayer : uint8_t {
    Ground = 0,
    LowAlt = 1,
    HighAlt = 2,
    Naval = 3,
};

enum class BallisticTier : uint8_t {
    Hitscan = 0,
    DirectApOccluded = 1,
    BallisticArc = 2,
};

enum class ProductionCategory : uint8_t {
    Infantry = 0,
    Vehicle = 1,
    Air = 2,
    Naval = 3,
    Count = 4,
};

struct WeaponDef {
    int32_t damage{0};
    DamageType damage_type{DamageType::SmallArmsMg};
    uint16_t reload_ticks{20U};
    int32_t range_cm{1800};
    int32_t splash_radius_cm{0};
    BallisticTier ballistic_tier{BallisticTier::Hitscan};
    int32_t projectile_speed_cm_per_sec{0};
    int32_t intercept_hp{0};
    uint8_t ammo_capacity{0U};  // 0 = unlimited; >0 = finite (e.g. Strike Jet ammo = 2 -> Auto-RTB)
    bool clears_cover{false};
    bool can_target_ground{true};
    bool can_target_low_air{false};
    bool can_target_high_air{false};
    bool is_energy_weapon{false};
    WeaponTraitBundle traits{};
};

struct EntityDef {
    static constexpr size_t kMaxNativeWeapons = 2U;

    std::string id{};
    std::string faction_id{};
    uint32_t hash_id{0U};
    uint32_t faction_hash{0U};
    uint16_t archetype_bucket_id{0U};
    bool is_structure{false};
    bool is_vital{false};
    bool is_refinery{false};
    bool is_airfield{false};
    bool is_late_econ{false};
    bool is_engineer{false};
    bool is_infiltrator{false};
    bool can_garrison{false};
    bool is_variant{false};
    std::string extends_id{};

    int32_t cost{0};
    uint16_t build_ticks{100U};
    int32_t max_hp{100};
    uint8_t squad_size{1U};
    ArmorClass armor_class{ArmorClass::InfantryUnarmored};
    int32_t power_delta{0};  // >0 produces power, <0 consumes power
    uint8_t build_radius_tiles{0U};
    uint8_t footprint_w{1U};
    uint8_t footprint_h{1U};
    uint8_t scaffold_line{0U};  // 0 = Base & Tech, 1 = Defenses & Strategic
    uint8_t airfield_pads{0U};
    uint8_t limit_per_player{0U};  // 0 = unlimited
    int32_t late_econ_income_per_sec{0};

    int32_t sight_range_cm{2400};
    int32_t radar_range_cm{0};

    AltitudeLayer altitude_layer{AltitudeLayer::Ground};
    LocomotionMode locomotion{LocomotionMode::Infantry};
    uint8_t passability_mask{kNavQueryGround};
    uint8_t clearance_tier{1U};
    uint8_t rvo_mass{2U};
    int32_t radius_cm{50};
    int32_t max_speed_cm_per_sec{450};
    int32_t accel_cm_per_sec2{1500};
    int16_t max_turn_cdeg_per_tick{1800};

    uint32_t produced_by_tag_hash{0U};
    uint32_t producer_tag_hash{0U};
    uint32_t free_harvester_hash{0U};
    ProductionCategory production_category{ProductionCategory::Infantry};
    std::vector<uint32_t> prerequisite_hashes{};

    uint8_t weapon_count{0U};
    std::array<WeaponDef, kMaxNativeWeapons> weapons{};
    EntityTraitBundle traits{};
};

struct DoctrineDef {
    std::string id{};
    std::string faction_id{};
    uint32_t hash_id{0U};
    uint32_t faction_hash{0U};
    int32_t cost{1200};
    uint16_t research_ticks{600U};
    int32_t dps_mult_bps{10000};
    int32_t hp_mult_bps{10000};
    int32_t speed_mult_bps{10000};
    uint16_t fire_reveal_ticks_override{0U};  // e.g. 40t for Ghost_Frequency
    int32_t tunnel_heal_bonus_bps{0};
};

struct SubCommanderDef {
    std::string id{};
    std::string faction_id{};
    uint32_t hash_id{0U};
    uint32_t faction_hash{0U};
    int32_t cost_mult_bps{10000};   // Strictly validated within [8500, 11500]
    int32_t hp_mult_bps{10000};     // Strictly validated within [8500, 11500]
    int32_t dps_mult_bps{10000};    // Strictly validated within [8500, 11500]
    int32_t speed_mult_bps{10000};  // Strictly validated within [8500, 11500]
};

struct GeneralPowerDef {
    std::string id{};
    uint32_t hash_id{0U};
    GeneralPowerTrait trait{};
};

// Pure-integer deterministic FactionRegistry (zero std::unordered_map, zero hardcoded factions).
// Resolves "extends" variant inheritance, validates Tech Tree prerequisites/produced_by,
// validates Sub-Commander [8500, 11500] bps bounds, and verifies Baseline Counter Floor.
class FactionRegistry {
public:
    static constexpr int32_t kSubCommanderMinBps = 8500;
    static constexpr int32_t kSubCommanderMaxBps = 11500;

    FactionRegistry() noexcept = default;

    void Clear() noexcept;

    bool LoadPackJsonText(std::string_view json_text, std::string& error_out) noexcept;
    bool LoadPackJson(const JsonValue& root, std::string& error_out) noexcept;

    // Validates Tech Tree prerequisites, produced_by tags, Sub-Commander bounds,
    // and Baseline Counter Floor (each faction has Infantry, Heavy Armor, Air, and Detector counters).
    bool ValidateAll(std::string& error_out) const noexcept;

    const EntityDef* FindEntity(uint32_t hash_id) const noexcept;
    const EntityDef* FindEntityByName(std::string_view id) const noexcept {
        return FindEntity(HashId32(id));
    }

    const DoctrineDef* FindDoctrine(uint32_t hash_id) const noexcept;
    const SubCommanderDef* FindSubCommander(uint32_t hash_id) const noexcept;
    const GeneralPowerDef* FindGeneralPower(uint32_t hash_id) const noexcept;

    const std::vector<EntityDef>& AllEntities() const noexcept { return entities_; }
    const std::vector<DoctrineDef>& AllDoctrines() const noexcept { return doctrines_; }
    const std::vector<SubCommanderDef>& AllSubCommanders() const noexcept {
        return sub_commanders_;
    }
    const std::vector<GeneralPowerDef>& AllGeneralPowers() const noexcept {
        return general_powers_;
    }

    void RegisterGeneralPower(const GeneralPowerDef& gp) noexcept;

private:
    static bool ParseWeaponDef(const JsonValue& obj, WeaponDef& out,
                               std::string& error_out) noexcept;
    static bool ApplyEntityFields(const JsonValue& obj, EntityDef& out, bool is_override,
                                  std::string& error_out) noexcept;

    void SortIndices() noexcept;

    // Sorted strictly by hash_id ASC for O(log N) deterministic binary search.
    std::vector<EntityDef> entities_{};
    std::vector<DoctrineDef> doctrines_{};
    std::vector<SubCommanderDef> sub_commanders_{};
    std::vector<GeneralPowerDef> general_powers_{};
};

}  // namespace iron_horizon::sim
