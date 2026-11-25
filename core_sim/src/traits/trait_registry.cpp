#include "iron_horizon/traits/trait_registry.hpp"

#include <algorithm>

namespace iron_horizon::sim {

namespace {

int32_t ReadI32(const JsonValue* obj, std::string_view key, int32_t fallback) noexcept {
    if (obj == nullptr || !obj->IsObject()) {
        return fallback;
    }
    const JsonValue* v = obj->Find(key);
    return (v != nullptr && v->IsInt64()) ? static_cast<int32_t>(v->AsInt64()) : fallback;
}

uint16_t ReadU16(const JsonValue* obj, std::string_view key, uint16_t fallback) noexcept {
    const int32_t raw = ReadI32(obj, key, static_cast<int32_t>(fallback));
    return static_cast<uint16_t>(std::clamp<int32_t>(raw, 0, 65535));
}

uint8_t ReadU8(const JsonValue* obj, std::string_view key, uint8_t fallback) noexcept {
    const int32_t raw = ReadI32(obj, key, static_cast<int32_t>(fallback));
    return static_cast<uint8_t>(std::clamp<int32_t>(raw, 0, 255));
}

bool ReadBool(const JsonValue* obj, std::string_view key, bool fallback) noexcept {
    if (obj == nullptr || !obj->IsObject()) {
        return fallback;
    }
    const JsonValue* v = obj->Find(key);
    return (v != nullptr && v->IsBool()) ? v->AsBool() : fallback;
}

uint32_t ReadHashId(const JsonValue* obj, std::string_view key, uint32_t fallback) noexcept {
    if (obj == nullptr || !obj->IsObject()) {
        return fallback;
    }
    const JsonValue* v = obj->Find(key);
    if (v != nullptr && v->IsString() && !v->AsString().empty()) {
        return HashId32(v->AsString());
    }
    return fallback;
}

}  // namespace

InfiltrateTag TraitRegistry::ParseInfiltrateTag(std::string_view name) noexcept {
    if (name == "Power") return InfiltrateTag::Power;
    if (name == "Refinery") return InfiltrateTag::Refinery;
    if (name == "Superweapon") return InfiltrateTag::Superweapon;
    if (name == "Production") return InfiltrateTag::Production;
    if (name == "StrategyCenter") return InfiltrateTag::StrategyCenter;
    return InfiltrateTag::None;
}

SuperweaponMode TraitRegistry::ParseSuperweaponMode(std::string_view name) noexcept {
    if (name == "SweepingBeam") return SuperweaponMode::SweepingBeam;
    if (name == "StaggeredSalvo") return SuperweaponMode::StaggeredSalvo;
    if (name == "SpawnLoiterers") return SuperweaponMode::SpawnLoiterers;
    return SuperweaponMode::None;
}

GeneralPowerMode TraitRegistry::ParseGeneralPowerMode(std::string_view name) noexcept {
    if (name == "ReconSweep") return GeneralPowerMode::ReconSweep;
    if (name == "FieldRepairDrones") return GeneralPowerMode::FieldRepairDrones;
    if (name == "GlideStrike") return GeneralPowerMode::GlideStrike;
    if (name == "ClusterMineDrop") return GeneralPowerMode::ClusterMineDrop;
    if (name == "TunnelAmbushPod") return GeneralPowerMode::TunnelAmbushPod;
    if (name == "AirborneDrop") return GeneralPowerMode::AirborneDrop;
    if (name == "BastionOverdrive") return GeneralPowerMode::BastionOverdrive;
    if (name == "EmpSwarmOverload") return GeneralPowerMode::EmpSwarmOverload;
    return GeneralPowerMode::None;
}

void TraitRegistry::MergeWeaponTraits(WeaponTraitBundle& b, const JsonValue* obj) noexcept {
    if (obj == nullptr || !obj->IsObject()) {
        return;
    }
    if (const JsonValue* t = obj->Find("beam_cascade"); t != nullptr && t->IsObject()) {
        b.beam_cascade.enabled = true;
        b.beam_cascade.max_jumps = ReadU8(t, "max_jumps", b.beam_cascade.max_jumps);
        b.beam_cascade.range_cm = ReadI32(t, "range_cm", b.beam_cascade.range_cm);
        b.beam_cascade.falloff_bps = ReadI32(t, "falloff_bps", b.beam_cascade.falloff_bps);
    }
    if (const JsonValue* t = obj->Find("chain_jump"); t != nullptr && t->IsObject()) {
        b.chain_jump.enabled = true;
        b.chain_jump.max_jumps = ReadU8(t, "max_jumps", b.chain_jump.max_jumps);
        b.chain_jump.range_cm = ReadI32(t, "range_cm", b.chain_jump.range_cm);
        b.chain_jump.falloff_bps = ReadI32(t, "falloff_bps", b.chain_jump.falloff_bps);
    }
    if (const JsonValue* t = obj->Find("self_detonate"); t != nullptr && t->IsObject()) {
        b.self_detonate.enabled = true;
        b.self_detonate.radius_cm = ReadI32(t, "radius_cm", b.self_detonate.radius_cm);
        b.self_detonate.damage = ReadI32(t, "damage", b.self_detonate.damage);
        b.self_detonate.self_damage_bps =
            ReadI32(t, "self_damage_bps", b.self_detonate.self_damage_bps);
        b.self_detonate.battery_ticks = ReadU16(t, "battery_ticks", b.self_detonate.battery_ticks);
        b.self_detonate.leaves_hazmat_ticks =
            ReadU16(t, "leaves_hazmat_ticks", b.self_detonate.leaves_hazmat_ticks);
    }
    if (const JsonValue* t = obj->Find("hazmat_zone"); t != nullptr && t->IsObject()) {
        b.hazmat_zone.enabled = true;
        b.hazmat_zone.radius_cm = ReadI32(t, "radius_cm", b.hazmat_zone.radius_cm);
        b.hazmat_zone.duration_ticks = ReadU16(t, "duration_ticks", b.hazmat_zone.duration_ticks);
        b.hazmat_zone.dps_per_tick = ReadI32(t, "dps_per_tick", b.hazmat_zone.dps_per_tick);
        b.hazmat_zone.clears_cover = ReadBool(t, "clears_cover", b.hazmat_zone.clears_cover);
    }
    if (const JsonValue* t = obj->Find("emp_pulse"); t != nullptr && t->IsObject()) {
        b.emp_pulse.enabled = true;
        b.emp_pulse.radius_cm = ReadI32(t, "radius_cm", b.emp_pulse.radius_cm);
        b.emp_pulse.disable_ticks = ReadU16(t, "disable_ticks", b.emp_pulse.disable_ticks);
    }
    if (const JsonValue* t = obj->Find("emp_slow"); t != nullptr && t->IsObject()) {
        b.emp_slow.enabled = true;
        b.emp_slow.duration_ticks = ReadU16(t, "duration_ticks", b.emp_slow.duration_ticks);
        b.emp_slow.speed_mult_bps = ReadI32(t, "speed_mult_bps", b.emp_slow.speed_mult_bps);
    }
    if (const JsonValue* t = obj->Find("intercept_ordnance"); t != nullptr && t->IsObject()) {
        b.intercept_ordnance.enabled = true;
        b.intercept_ordnance.range_cm = ReadI32(t, "range_cm", b.intercept_ordnance.range_cm);
        b.intercept_ordnance.dps_vs_ordnance =
            ReadI32(t, "dps_vs_ordnance", b.intercept_ordnance.dps_vs_ordnance);
        b.intercept_ordnance.cooldown_ticks =
            ReadU16(t, "cooldown_ticks", b.intercept_ordnance.cooldown_ticks);
    }
    if (const JsonValue* t = obj->Find("target_mark"); t != nullptr && t->IsObject()) {
        b.target_mark.enabled = true;
        b.target_mark.bonus_damage_bps =
            ReadI32(t, "bonus_damage_bps", b.target_mark.bonus_damage_bps);
        b.target_mark.duration_ticks = ReadU16(t, "duration_ticks", b.target_mark.duration_ticks);
    }
    if (const JsonValue* t = obj->Find("ambush_first_strike"); t != nullptr && t->IsObject()) {
        b.ambush_first_strike.enabled = true;
        b.ambush_first_strike.bonus_damage_bps =
            ReadI32(t, "bonus_damage_bps", b.ambush_first_strike.bonus_damage_bps);
    }
    if (const JsonValue* t = obj->Find("arm_homing"); t != nullptr && t->IsObject()) {
        b.arm_homing.enabled = true;
        b.arm_homing.emcon_deflect_min_dist_cm =
            ReadI32(t, "emcon_deflect_min_dist_cm", b.arm_homing.emcon_deflect_min_dist_cm);
        b.arm_homing.radar_emp_ticks = ReadU16(t, "radar_emp_ticks", b.arm_homing.radar_emp_ticks);
    }
}

void TraitRegistry::MergeEntityTraits(EntityTraitBundle& b, const JsonValue* obj) noexcept {
    if (obj == nullptr || !obj->IsObject()) {
        return;
    }
    if (const JsonValue* t = obj->Find("cloak_rule"); t != nullptr && t->IsObject()) {
        b.cloak.enabled = true;
        b.cloak.optical_stealth = ReadBool(t, "optical_stealth", b.cloak.optical_stealth);
        b.cloak.radar_stealth = ReadBool(t, "radar_stealth", b.cloak.radar_stealth);
        b.cloak.cloak_while_moving = ReadBool(t, "cloak_while_moving", b.cloak.cloak_while_moving);
        b.cloak.max_cloak_speed_bps =
            ReadI32(t, "max_cloak_speed_bps", b.cloak.max_cloak_speed_bps);
        b.cloak.fire_reveal_ticks = ReadU16(t, "fire_reveal_ticks", b.cloak.fire_reveal_ticks);
        b.cloak.proximity_reveal_cm =
            ReadI32(t, "proximity_reveal_cm", b.cloak.proximity_reveal_cm);
    }
    if (const JsonValue* t = obj->Find("detector"); t != nullptr && t->IsObject()) {
        b.detector.enabled = true;
        b.detector.detect_range_cm = ReadI32(t, "detect_range_cm", b.detector.detect_range_cm);
    }
    if (const JsonValue* t = obj->Find("ew_jam"); t != nullptr && t->IsObject()) {
        b.ew_jam.enabled = true;
        b.ew_jam.jam_radius_cm = ReadI32(t, "jam_radius_cm", b.ew_jam.jam_radius_cm);
    }
    if (const JsonValue* t = obj->Find("transport_fireport"); t != nullptr && t->IsObject()) {
        b.transport.enabled = true;
        b.transport.cargo_slots = ReadU8(t, "cargo_slots", b.transport.cargo_slots);
        b.transport.fireport_slots = ReadU8(t, "fireport_slots", b.transport.fireport_slots);
    }
    if (const JsonValue* t = obj->Find("harvester_spec"); t != nullptr && t->IsObject()) {
        b.harvester.enabled = true;
        b.harvester.carry_capacity = ReadI32(t, "carry_capacity", b.harvester.carry_capacity);
        b.harvester.gather_ticks = ReadU16(t, "gather_ticks", b.harvester.gather_ticks);
        b.harvester.dock_rvo_mass = ReadU8(t, "dock_rvo_mass", b.harvester.dock_rvo_mass);
    }
    if (const JsonValue* t = obj->Find("mcr_deploy"); t != nullptr && t->IsObject()) {
        b.mcr_deploy.enabled = true;
        b.mcr_deploy.deployed_def_hash =
            ReadHashId(t, "deployed_def_id", b.mcr_deploy.deployed_def_hash);
        b.mcr_deploy.packed_def_hash = ReadHashId(t, "packed_def_id", b.mcr_deploy.packed_def_hash);
        b.mcr_deploy.transform_ticks = ReadU16(t, "transform_ticks", b.mcr_deploy.transform_ticks);
    }
    if (const JsonValue* t = obj->Find("salvage_drop"); t != nullptr && t->IsObject()) {
        b.salvage.enabled = true;
        b.salvage.scrap_value = ReadI32(t, "scrap_value", b.salvage.scrap_value);
        b.salvage.max_tiers = ReadU8(t, "max_tiers", b.salvage.max_tiers);
        b.salvage.dps_bonus_per_tier_bps =
            ReadI32(t, "dps_bonus_per_tier_bps", b.salvage.dps_bonus_per_tier_bps);
    }
    if (const JsonValue* t = obj->Find("tunnel_network"); t != nullptr && t->IsObject()) {
        b.tunnel.enabled = true;
        b.tunnel.is_hub = ReadBool(t, "is_hub", true);
        b.tunnel.drill_ticks = ReadU16(t, "drill_ticks", b.tunnel.drill_ticks);
        b.tunnel.min_enemy_hq_dist_cm =
            ReadI32(t, "min_enemy_hq_dist_cm", b.tunnel.min_enemy_hq_dist_cm);
        b.tunnel.max_weight_slots = ReadU8(t, "max_weight_slots", b.tunnel.max_weight_slots);
        b.tunnel.exit_throttle_ticks =
            ReadU16(t, "exit_throttle_ticks", b.tunnel.exit_throttle_ticks);
    }
    if (const JsonValue* t = obj->Find("subterranean_burrow"); t != nullptr && t->IsObject()) {
        b.burrow.enabled = true;
        b.burrow.max_range_cm = ReadI32(t, "max_range_cm", b.burrow.max_range_cm);
        b.burrow.telegraph_ticks = ReadU16(t, "telegraph_ticks", b.burrow.telegraph_ticks);
    }
    if (const JsonValue* t = obj->Find("radar_spoof"); t != nullptr && t->IsObject()) {
        b.radar_spoof.enabled = true;
        b.radar_spoof.fake_blip_count = ReadU8(t, "fake_blip_count", b.radar_spoof.fake_blip_count);
        b.radar_spoof.radius_cm = ReadI32(t, "radius_cm", b.radar_spoof.radius_cm);
    }
    if (const JsonValue* t = obj->Find("holo_decoy"); t != nullptr && t->IsObject()) {
        b.holo_decoy.enabled = true;
        b.holo_decoy.decoy_count = ReadU8(t, "decoy_count", b.holo_decoy.decoy_count);
        b.holo_decoy.duration_ticks = ReadU16(t, "duration_ticks", b.holo_decoy.duration_ticks);
    }
    if (const JsonValue* t = obj->Find("drone_bay_spawner"); t != nullptr && t->IsObject()) {
        b.drone_bay.enabled = true;
        b.drone_bay.spawn_def_hash = ReadHashId(t, "spawn_def_id", b.drone_bay.spawn_def_hash);
        b.drone_bay.count = ReadU8(t, "count", b.drone_bay.count);
        b.drone_bay.cooldown_ticks = ReadU16(t, "cooldown_ticks", b.drone_bay.cooldown_ticks);
    }
    if (const JsonValue* t = obj->Find("shield_aura"); t != nullptr && t->IsObject()) {
        b.shield_aura.enabled = true;
        b.shield_aura.radius_cm = ReadI32(t, "radius_cm", b.shield_aura.radius_cm);
        b.shield_aura.splash_reduction_bps =
            ReadI32(t, "splash_reduction_bps", b.shield_aura.splash_reduction_bps);
        b.shield_aura.sw_attenuation_bps =
            ReadI32(t, "sw_attenuation_bps", b.shield_aura.sw_attenuation_bps);
    }
    if (const JsonValue* t = obj->Find("reactive_plating"); t != nullptr && t->IsObject()) {
        b.reactive_plating.enabled = true;
        b.reactive_plating.aps_cooldown_ticks =
            ReadU16(t, "aps_cooldown_ticks", b.reactive_plating.aps_cooldown_ticks);
        b.reactive_plating.intercept_damage_cap =
            ReadI32(t, "intercept_damage_cap", b.reactive_plating.intercept_damage_cap);
    }
    if (const JsonValue* t = obj->Find("infiltrate_tag"); t != nullptr && t->IsString()) {
        b.infiltrate_tag = ParseInfiltrateTag(t->AsString());
    }
    if (const JsonValue* t = obj->Find("superweapon"); t != nullptr && t->IsObject()) {
        b.superweapon.enabled = true;
        if (const JsonValue* m = t->Find("mode"); m != nullptr && m->IsString()) {
            b.superweapon.mode = ParseSuperweaponMode(m->AsString());
        }
        b.superweapon.countdown_ticks =
            ReadU16(t, "countdown_ticks", b.superweapon.countdown_ticks);
        b.superweapon.radius_cm = ReadI32(t, "radius_cm", b.superweapon.radius_cm);
        b.superweapon.line_length_cm = ReadI32(t, "line_length_cm", b.superweapon.line_length_cm);
        b.superweapon.total_damage = ReadI32(t, "total_damage", b.superweapon.total_damage);
        b.superweapon.salvo_count = ReadU8(t, "salvo_count", b.superweapon.salvo_count);
        b.superweapon.emp_ticks = ReadU16(t, "emp_ticks", b.superweapon.emp_ticks);
        b.superweapon.hazmat_ticks = ReadU16(t, "hazmat_ticks", b.superweapon.hazmat_ticks);
        b.superweapon.max_mitigation_bps =
            std::clamp<int32_t>(ReadI32(t, "max_mitigation_bps", b.superweapon.max_mitigation_bps),
                                0, 4500);
    }
    if (const JsonValue* t = obj->Find("general_power"); t != nullptr && t->IsObject()) {
        b.general_power.enabled = true;
        if (const JsonValue* m = t->Find("mode"); m != nullptr && m->IsString()) {
            b.general_power.mode = ParseGeneralPowerMode(m->AsString());
        }
        b.general_power.xp_cost = ReadU8(t, "xp_cost", b.general_power.xp_cost);
        b.general_power.cooldown_ticks =
            ReadU16(t, "cooldown_ticks", b.general_power.cooldown_ticks);
        b.general_power.radius_cm = ReadI32(t, "radius_cm", b.general_power.radius_cm);
        b.general_power.requires_live_visual =
            ReadBool(t, "requires_live_visual", b.general_power.requires_live_visual);
        b.general_power.spawn_def_hash =
            ReadHashId(t, "spawn_def_id", b.general_power.spawn_def_hash);
        b.general_power.spawn_count = ReadU8(t, "spawn_count", b.general_power.spawn_count);
        b.general_power.damage = ReadI32(t, "damage", b.general_power.damage);
    }
    if (const JsonValue* t = obj->Find("cyber_override"); t != nullptr && t->IsObject()) {
        b.cyber_override.enabled = true;
        b.cyber_override.duration_ticks =
            ReadU16(t, "duration_ticks", b.cyber_override.duration_ticks);
        b.cyber_override.range_cm = ReadI32(t, "range_cm", b.cyber_override.range_cm);
        b.cyber_override.cooldown_ticks =
            ReadU16(t, "cooldown_ticks", b.cyber_override.cooldown_ticks);
    }
    if (const JsonValue* t = obj->Find("self_detonate"); t != nullptr && t->IsObject()) {
        b.self_detonate.enabled = true;
        b.self_detonate.radius_cm = ReadI32(t, "radius_cm", b.self_detonate.radius_cm);
        b.self_detonate.damage = ReadI32(t, "damage", b.self_detonate.damage);
        b.self_detonate.self_damage_bps =
            ReadI32(t, "self_damage_bps", b.self_detonate.self_damage_bps);
        b.self_detonate.battery_ticks = ReadU16(t, "battery_ticks", b.self_detonate.battery_ticks);
        b.self_detonate.leaves_hazmat_ticks =
            ReadU16(t, "leaves_hazmat_ticks", b.self_detonate.leaves_hazmat_ticks);
    }
}

WeaponTraitBundle TraitRegistry::ParseWeaponTraits(const JsonValue* traits_obj) noexcept {
    WeaponTraitBundle b{};
    MergeWeaponTraits(b, traits_obj);
    return b;
}

EntityTraitBundle TraitRegistry::ParseEntityTraits(const JsonValue* traits_obj) noexcept {
    EntityTraitBundle b{};
    MergeEntityTraits(b, traits_obj);
    return b;
}

}  // namespace iron_horizon::sim
