#include "iron_horizon/data/balance_matrix.hpp"

#include <algorithm>

namespace iron_horizon::sim {

BalanceMatrix::BalanceMatrix() noexcept {
    // Initialize to canonical SPEC.md Section 5 v4.0 defaults.
    matrix_bps_ = {{
        {{15000, 8000, 3000, 6500, 3000, 6000, 3000}},   // SmallArms_MG
        {{10500, 14500, 5000, 11500, 6000, 8000, 4000}}, // AutoCannon_CIWS
        {{5500, 13000, 15500, 3500, 12500, 11500, 9500}},// AT_Kinetic_AP
        {{4000, 12000, 12500, 5000, 12500, 10500, 9500}},// ATGM_TopAttack
        {{4500, 10500, 3500, 16500, 4500, 5000, 3500}},  // Flak_SAM_AA
        {{14500, 10500, 9500, 3000, 11000, 16000, 16500}},// Artillery_HE_Siege
        {{16500, 11000, 7000, 3000, 8000, 15000, 13000}},// Thermobaric_Hazmat
        {{11000, 7500, 14500, 6000, 12500, 13000, 12000}} // Helion_Arc_Energy
    }};
}

bool BalanceMatrix::ParseArmorClass(std::string_view name, ArmorClass& out) noexcept {
    if (name == "Infantry_Unarmored") { out = ArmorClass::InfantryUnarmored; return true; }
    if (name == "Light_Vehicle_Drone") { out = ArmorClass::LightVehicleDrone; return true; }
    if (name == "Heavy_Armor") { out = ArmorClass::HeavyArmor; return true; }
    if (name == "Aircraft_Light_Air") { out = ArmorClass::AircraftLightAir; return true; }
    if (name == "Naval_Hull") { out = ArmorClass::NavalHull; return true; }
    if (name == "Structure_Light") { out = ArmorClass::StructureLight; return true; }
    if (name == "Structure_Reinforced") { out = ArmorClass::StructureReinforced; return true; }
    return false;
}

bool BalanceMatrix::ParseDamageType(std::string_view name, DamageType& out) noexcept {
    if (name == "SmallArms_MG") { out = DamageType::SmallArmsMg; return true; }
    if (name == "AutoCannon_CIWS") { out = DamageType::AutoCannonCiws; return true; }
    if (name == "AT_Kinetic_AP") { out = DamageType::AtKineticAp; return true; }
    if (name == "ATGM_TopAttack") { out = DamageType::AtgmTopAttack; return true; }
    if (name == "Flak_SAM_AA") { out = DamageType::FlakSamAa; return true; }
    if (name == "Artillery_HE_Siege") { out = DamageType::ArtilleryHeSiege; return true; }
    if (name == "Thermobaric_Hazmat") { out = DamageType::ThermobaricHazmat; return true; }
    if (name == "Helion_Arc_Energy") { out = DamageType::HelionArcEnergy; return true; }
    return false;
}

bool BalanceMatrix::LoadFromJsonText(std::string_view json_text, std::string& error_out) noexcept {
    const JsonParseResult parsed = PureIntJson::Parse(json_text);
    if (!parsed.ok) {
        error_out = parsed.error;
        return false;
    }
    return LoadFromJson(parsed.root, error_out);
}

bool BalanceMatrix::LoadFromJson(const JsonValue& root, std::string& error_out) noexcept {
    if (!root.IsObject()) {
        error_out = "balance_matrix root must be JSON object";
        return false;
    }
    const JsonValue* ver = root.Find("schema_version");
    if (ver == nullptr || !ver->IsInt64() || ver->AsInt64() != 4) {
        error_out = "balance_matrix schema_version must be 4";
        return false;
    }

    if (const JsonValue* clamp = root.Find("global_multiplier_clamp_bps");
        clamp != nullptr && clamp->IsArray() && clamp->AsArray().size() == 2U) {
        clamp_min_bps_ = static_cast<int32_t>(clamp->AsArray()[0].AsInt64(2500));
        clamp_max_bps_ = static_cast<int32_t>(clamp->AsArray()[1].AsInt64(22500));
        if (clamp_min_bps_ <= 0 || clamp_max_bps_ < clamp_min_bps_) {
            error_out = "invalid global_multiplier_clamp_bps";
            return false;
        }
    }

    if (const JsonValue* dir = root.Find("directional_armor_bps");
        dir != nullptr && dir->IsObject()) {
        if (const JsonValue* v = dir->Find("front"); v != nullptr && v->IsInt64()) {
            directional_bps_[0] = static_cast<int32_t>(v->AsInt64());
        }
        if (const JsonValue* v = dir->Find("side"); v != nullptr && v->IsInt64()) {
            directional_bps_[1] = static_cast<int32_t>(v->AsInt64());
        }
        if (const JsonValue* v = dir->Find("rear"); v != nullptr && v->IsInt64()) {
            directional_bps_[2] = static_cast<int32_t>(v->AsInt64());
        }
        if (const JsonValue* v = dir->Find("top_attack"); v != nullptr && v->IsInt64()) {
            directional_bps_[3] = static_cast<int32_t>(v->AsInt64());
        }
    }

    if (const JsonValue* cov = root.Find("cover_state_bps"); cov != nullptr && cov->IsObject()) {
        if (const JsonValue* v = cov->Find("rubble_dr"); v != nullptr && v->IsInt64()) {
            rubble_dr_bps_ = static_cast<int32_t>(v->AsInt64());
        }
        if (const JsonValue* v = cov->Find("garrison_dr"); v != nullptr && v->IsInt64()) {
            garrison_dr_bps_ = static_cast<int32_t>(v->AsInt64());
        }
        if (const JsonValue* v = cov->Find("clears_cover_active_only_bonus");
            v != nullptr && v->IsInt64()) {
            clears_cover_bonus_bps_ = static_cast<int32_t>(v->AsInt64());
        }
    }

    if (const JsonValue* emp = root.Find("emp_rules_ticks"); emp != nullptr && emp->IsObject()) {
        if (const JsonValue* v = emp->Find("disable_min_ticks"); v != nullptr && v->IsInt64()) {
            emp_disable_min_ticks_ = static_cast<uint16_t>(std::clamp<int64_t>(v->AsInt64(), 1, 1000));
        }
        if (const JsonValue* v = emp->Find("disable_max_ticks"); v != nullptr && v->IsInt64()) {
            emp_disable_max_ticks_ = static_cast<uint16_t>(std::clamp<int64_t>(v->AsInt64(), 1, 1000));
        }
        if (const JsonValue* v = emp->Find("grace_period_ticks"); v != nullptr && v->IsInt64()) {
            emp_grace_period_ticks_ = static_cast<uint16_t>(std::clamp<int64_t>(v->AsInt64(), 0, 5000));
        }
    }

    const JsonValue* armors = root.Find("armor_classes");
    if (armors == nullptr || !armors->IsArray() || armors->AsArray().size() != kArmorCount) {
        error_out = "armor_classes must contain exactly 7 entries";
        return false;
    }
    std::array<ArmorClass, kArmorCount> col_map{};
    for (size_t c = 0; c < kArmorCount; ++c) {
        if (!armors->AsArray()[c].IsString() ||
            !ParseArmorClass(armors->AsArray()[c].AsString(), col_map[c])) {
            error_out = "invalid armor class entry in balance_matrix";
            return false;
        }
    }

    const JsonValue* mat = root.Find("damage_matrix_bps");
    if (mat == nullptr || !mat->IsObject() || mat->AsObject().size() != kDamageCount) {
        error_out = "damage_matrix_bps must contain exactly 8 damage types";
        return false;
    }

    for (const auto& [k, row_val] : mat->AsObject()) {
        DamageType dt{};
        if (!ParseDamageType(k, dt)) {
            error_out = "unknown damage type in balance_matrix: " + k;
            return false;
        }
        if (!row_val.IsArray() || row_val.AsArray().size() != kArmorCount) {
            error_out = "damage_matrix row must have 7 integer entries: " + k;
            return false;
        }
        for (size_t c = 0; c < kArmorCount; ++c) {
            if (!row_val.AsArray()[c].IsInt64()) {
                error_out = "non-integer matrix entry in row: " + k;
                return false;
            }
            const int32_t bps = static_cast<int32_t>(row_val.AsArray()[c].AsInt64());
            matrix_bps_[static_cast<size_t>(dt)][static_cast<size_t>(col_map[c])] = bps;
        }
    }
    return true;
}

uint16_t BalanceMatrix::ClampEmpTicks(uint16_t raw_ticks) const noexcept {
    if (raw_ticks == 0U) {
        return 0U;
    }
    return std::clamp<uint16_t>(raw_ticks, emp_disable_min_ticks_, emp_disable_max_ticks_);
}

int32_t BalanceMatrix::ComputeFinalDamage(const DamageEvalParams& params) const noexcept {
    if (params.base_damage <= 0) {
        return 0;
    }

    // Friendly fire rules (SPEC.md Section 4.5):
    // 0% direct weapons; 25% allied splash on Artillery_HE_Siege / Thermobaric_Hazmat;
    // 50% self-damage on Superweapons / SelfDetonate / Overcharge.
    int64_t mult_bps = MatrixBps(params.damage_type, params.armor_class);

    // Directional armor multiplier applies to ground vehicles/ships (not infantry/structures).
    if (params.armor_class == ArmorClass::HeavyArmor ||
        params.armor_class == ArmorClass::LightVehicleDrone ||
        params.armor_class == ArmorClass::NavalHull) {
        const ImpactArc effective_arc =
            (params.damage_type == DamageType::AtgmTopAttack) ? ImpactArc::TopAttack
                                                              : params.impact_arc;
        mult_bps = (mult_bps * DirectionalBps(effective_arc)) / 10000LL;
    }

    // Cover state DR vs ClearsCover active-only bonus.
    if (params.cover_state != ActiveCoverState::None) {
        if (params.clears_cover) {
            mult_bps = (mult_bps * clears_cover_bonus_bps_) / 10000LL;
        } else {
            const int32_t dr = (params.cover_state == ActiveCoverState::Garrison)
                                   ? garrison_dr_bps_
                                   : rubble_dr_bps_;
            mult_bps = (mult_bps * (10000LL - dr)) / 10000LL;
        }
    }

    // Attacker bonuses (veterancy + doctrine + ambush + target mark).
    mult_bps = (mult_bps * std::max<int32_t>(1000, params.attacker_bonus_bps)) / 10000LL;

    // Shield aura splash reduction.
    if (params.shield_reduction_bps > 0) {
        const int32_t keep = std::clamp<int32_t>(10000 - params.shield_reduction_bps, 1000, 10000);
        mult_bps = (mult_bps * keep) / 10000LL;
    }

    // Global multiplier clamp [2500, 22500] bps.
    mult_bps = std::clamp<int64_t>(mult_bps, clamp_min_bps_, clamp_max_bps_);

    int64_t dmg = (static_cast<int64_t>(params.base_damage) * mult_bps) / 10000LL;
    if (params.is_self_damage) {
        dmg = (dmg * 5000LL) / 10000LL;
    } else if (params.is_allied_splash) {
        if (params.damage_type == DamageType::ArtilleryHeSiege ||
            params.damage_type == DamageType::ThermobaricHazmat) {
            dmg = (dmg * 2500LL) / 10000LL;
        } else {
            dmg = 0;
        }
    }

    if (dmg <= 0 && !params.is_allied_splash) {
        return 1;
    }
    return static_cast<int32_t>(dmg);
}

}  // namespace iron_horizon::sim
