#pragma once

#include <array>
#include <cstdint>
#include <string>
#include <string_view>

#include "iron_horizon/data/pure_int_json.hpp"

namespace iron_horizon::sim {

enum class ArmorClass : uint8_t {
    InfantryUnarmored = 0,
    LightVehicleDrone = 1,
    HeavyArmor = 2,
    AircraftLightAir = 3,
    NavalHull = 4,
    StructureLight = 5,
    StructureReinforced = 6,
    Count = 7,
};

enum class DamageType : uint8_t {
    SmallArmsMg = 0,
    AutoCannonCiws = 1,
    AtKineticAp = 2,
    AtgmTopAttack = 3,
    FlakSamAa = 4,
    ArtilleryHeSiege = 5,
    ThermobaricHazmat = 6,
    HelionArcEnergy = 7,
    Count = 8,
};

enum class ImpactArc : uint8_t {
    Front = 0,
    Side = 1,
    Rear = 2,
    TopAttack = 3,
};

enum class ActiveCoverState : uint8_t {
    None = 0,
    Rubble = 1,
    Garrison = 2,
};

struct DamageEvalParams {
    int32_t base_damage{0};
    DamageType damage_type{DamageType::SmallArmsMg};
    ArmorClass armor_class{ArmorClass::InfantryUnarmored};
    ImpactArc impact_arc{ImpactArc::Front};
    ActiveCoverState cover_state{ActiveCoverState::None};
    bool clears_cover{false};
    int32_t attacker_bonus_bps{10000};  // Veterancy / Doctrine / Ambush / TargetMark combined
    int32_t shield_reduction_bps{0};    // e.g. 2500 = -25% splash from ShieldAura
    bool is_allied_splash{false};       // 25% FF on Artillery/Thermobaric; 0% direct
    bool is_self_damage{false};         // 50% self-damage on SW / SelfDetonate / Overcharge
};

// Canonical v4.0 7x8 pure-integer BalanceMatrix with global [2500, 22500] bps clamp.
class BalanceMatrix {
public:
    static constexpr size_t kArmorCount = static_cast<size_t>(ArmorClass::Count);
    static constexpr size_t kDamageCount = static_cast<size_t>(DamageType::Count);

    BalanceMatrix() noexcept;

    bool LoadFromJsonText(std::string_view json_text, std::string& error_out) noexcept;
    bool LoadFromJson(const JsonValue& root, std::string& error_out) noexcept;

    static bool ParseArmorClass(std::string_view name, ArmorClass& out) noexcept;
    static bool ParseDamageType(std::string_view name, DamageType& out) noexcept;

    int32_t MatrixBps(DamageType dt, ArmorClass ac) const noexcept {
        return matrix_bps_[static_cast<size_t>(dt)][static_cast<size_t>(ac)];
    }

    int32_t ClampMinBps() const noexcept { return clamp_min_bps_; }
    int32_t ClampMaxBps() const noexcept { return clamp_max_bps_; }
    int32_t DirectionalBps(ImpactArc arc) const noexcept {
        return directional_bps_[static_cast<size_t>(arc)];
    }
    int32_t RubbleDrBps() const noexcept { return rubble_dr_bps_; }
    int32_t GarrisonDrBps() const noexcept { return garrison_dr_bps_; }
    int32_t ClearsCoverBonusBps() const noexcept { return clears_cover_bonus_bps_; }
    uint16_t EmpDisableMinTicks() const noexcept { return emp_disable_min_ticks_; }
    uint16_t EmpDisableMaxTicks() const noexcept { return emp_disable_max_ticks_; }
    uint16_t EmpGracePeriodTicks() const noexcept { return emp_grace_period_ticks_; }

    // Pure-integer deterministic damage computation with global multiplier clamping.
    int32_t ComputeFinalDamage(const DamageEvalParams& params) const noexcept;

    // Clamps an incoming EMP duration into [disable_min_ticks, disable_max_ticks].
    uint16_t ClampEmpTicks(uint16_t raw_ticks) const noexcept;

private:
    int32_t clamp_min_bps_{2500};
    int32_t clamp_max_bps_{22500};
    std::array<int32_t, 4> directional_bps_{10000, 12500, 15000, 12500};
    int32_t rubble_dr_bps_{3500};
    int32_t garrison_dr_bps_{5000};
    int32_t clears_cover_bonus_bps_{15000};
    uint16_t emp_disable_min_ticks_{50U};
    uint16_t emp_disable_max_ticks_{80U};
    uint16_t emp_grace_period_ticks_{180U};
    std::array<std::array<int32_t, kArmorCount>, kDamageCount> matrix_bps_{};
};

}  // namespace iron_horizon::sim
