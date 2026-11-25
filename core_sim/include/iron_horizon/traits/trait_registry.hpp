#pragma once

#include <cstdint>
#include <string_view>

#include "iron_horizon/data/pure_int_json.hpp"

namespace iron_horizon::sim {

// Deterministic FNV-1a 32-bit string ID hash (zero pointer hashing, platform-invariant).
constexpr uint32_t HashId32(std::string_view s) noexcept {
    uint32_t h = 2166136261U;
    for (const char c : s) {
        h ^= static_cast<uint8_t>(c);
        h *= 16777619U;
    }
    return h;
}

// --- Weapon / Combat Trait Modules ---
struct BeamCascadeTrait {
    bool enabled{false};
    uint8_t max_jumps{0U};
    int32_t range_cm{0};
    int32_t falloff_bps{4500};
};

struct ChainJumpTrait {
    bool enabled{false};
    uint8_t max_jumps{0U};
    int32_t range_cm{0};
    int32_t falloff_bps{7500};
};

struct SelfDetonateTrait {
    bool enabled{false};
    int32_t radius_cm{0};
    int32_t damage{0};
    int32_t self_damage_bps{5000};
    uint16_t battery_ticks{0U};
    uint16_t leaves_hazmat_ticks{0U};
};

struct HazmatZoneTrait {
    bool enabled{false};
    int32_t radius_cm{0};
    uint16_t duration_ticks{0U};
    int32_t dps_per_tick{0};
    bool clears_cover{true};
};

struct EmpPulseTrait {
    bool enabled{false};
    int32_t radius_cm{0};
    uint16_t disable_ticks{60U};
};

struct EmpSlowTrait {
    bool enabled{false};
    uint16_t duration_ticks{30U};
    int32_t speed_mult_bps{6500};
};

struct InterceptOrdnanceTrait {
    bool enabled{false};
    int32_t range_cm{0};
    int32_t dps_vs_ordnance{0};
    uint16_t cooldown_ticks{5U};
};

struct TargetMarkTrait {
    bool enabled{false};
    int32_t bonus_damage_bps{1500};
    uint16_t duration_ticks{80U};
};

struct AmbushFirstStrikeTrait {
    bool enabled{false};
    int32_t bonus_damage_bps{2000};
};

struct ArmHomingTrait {
    bool enabled{false};
    int32_t emcon_deflect_min_dist_cm{750};  // > 2.5 tiles
    uint16_t radar_emp_ticks{60U};
};

struct WeaponTraitBundle {
    BeamCascadeTrait beam_cascade{};
    ChainJumpTrait chain_jump{};
    SelfDetonateTrait self_detonate{};
    HazmatZoneTrait hazmat_zone{};
    EmpPulseTrait emp_pulse{};
    EmpSlowTrait emp_slow{};
    InterceptOrdnanceTrait intercept_ordnance{};
    TargetMarkTrait target_mark{};
    AmbushFirstStrikeTrait ambush_first_strike{};
    ArmHomingTrait arm_homing{};
};

// --- Unit / Structure / Strategic Trait Modules ---
enum class InfiltrateTag : uint8_t {
    None = 0,
    Power = 1,           // 350t Total Blackout (-15 deg droop)
    Refinery = 2,        // 25% cash steal ($2,000 cap)
    Superweapon = 3,     // -90s (1,800t) rewind
    Production = 4,      // +1 Veteran rank for 120s (2,400t)
    StrategyCenter = 5,  // 20s (400t) full reveal + XP
};

enum class SuperweaponMode : uint8_t {
    None = 0,
    SweepingBeam = 1,    // 3.0s, 6t line, 2,200 Helion + 70t EMP; domes attenuate -40%
    StaggeredSalvo = 2,  // 3 warheads, 8t radius, 2,400 Siege + 240t Hazmat; CIWS/SAM -33%
    SpawnLoiterers = 3,  // Seismic + 12 loitering warheads, 7t radius, 2,100 + 80t EMP; CIWS/EMP -45%
};

enum class GeneralPowerMode : uint8_t {
    None = 0,
    ReconSweep = 1,
    FieldRepairDrones = 2,
    GlideStrike = 3,
    ClusterMineDrop = 4,
    TunnelAmbushPod = 5,
    AirborneDrop = 6,
    BastionOverdrive = 7,
    EmpSwarmOverload = 8,
};

struct CloakRuleTrait {
    bool enabled{false};
    bool optical_stealth{true};
    bool radar_stealth{false};
    bool cloak_while_moving{false};
    int32_t max_cloak_speed_bps{5000};  // <=50% max speed for Chameleon Plating
    uint16_t fire_reveal_ticks{60U};    // 60t default, 40t w/ doctrine
    int32_t proximity_reveal_cm{750};   // <= 2.5 tiles
};

struct DetectorTrait {
    bool enabled{false};
    int32_t detect_range_cm{2400};  // 8..10 tiles (2400..3000 cm)
};

struct EwJamTrait {
    bool enabled{false};
    int32_t jam_radius_cm{2400};
};

struct TransportFireportTrait {
    bool enabled{false};
    uint8_t cargo_slots{0U};
    uint8_t fireport_slots{0U};
};

struct HarvesterSpecTrait {
    bool enabled{false};
    int32_t carry_capacity{600};
    uint16_t gather_ticks{80U};
    uint8_t dock_rvo_mass{6U};
};

struct McrDeployTrait {
    bool enabled{false};
    uint32_t deployed_def_hash{0U};
    uint32_t packed_def_hash{0U};
    uint16_t transform_ticks{54U};  // 0.7s outriggers + 2.0s sweep = 2.7s = 54t
};

struct SalvageDropTrait {
    bool enabled{false};
    int32_t scrap_value{100};
    uint8_t max_tiers{3U};
    int32_t dps_bonus_per_tier_bps{1000};
};

struct TunnelNetworkTrait {
    bool enabled{false};
    bool is_hub{false};
    uint16_t drill_ticks{280U};           // 14s forward seismic drill scaffold
    int32_t min_enemy_hq_dist_cm{3000};   // >= 10 tiles from enemy HQ
    uint8_t max_weight_slots{12U};        // Shared pocket capacity = 12 weight-slots
    uint16_t exit_throttle_ticks{12U};    // 1 entity per 12t (0.6s) per tunnel mouth
};

struct SubterraneanBurrowTrait {
    bool enabled{false};
    int32_t max_range_cm{5400};   // 18 tiles
    uint16_t telegraph_ticks{80U};
};

struct RadarSpoofTrait {
    bool enabled{false};
    uint8_t fake_blip_count{3U};
    int32_t radius_cm{3000};
};

struct HoloDecoyTrait {
    bool enabled{false};
    uint8_t decoy_count{2U};
    uint16_t duration_ticks{200U};
};

struct DroneBaySpawnerTrait {
    bool enabled{false};
    uint32_t spawn_def_hash{0U};
    uint8_t count{2U};
    uint16_t cooldown_ticks{200U};
};

struct ShieldAuraTrait {
    bool enabled{false};
    int32_t radius_cm{900};
    int32_t splash_reduction_bps{2500};
    int32_t sw_attenuation_bps{4000};
};

struct ReactivePlatingTrait {
    bool enabled{false};
    uint16_t aps_cooldown_ticks{120U};
    int32_t intercept_damage_cap{150};
};

struct SuperweaponTrait {
    bool enabled{false};
    SuperweaponMode mode{SuperweaponMode::None};
    uint16_t countdown_ticks{4800U};  // 240s
    int32_t radius_cm{2400};
    int32_t line_length_cm{1800};     // 6 tiles
    int32_t total_damage{2200};
    uint8_t salvo_count{3U};
    uint16_t emp_ticks{70U};
    uint16_t hazmat_ticks{240U};
    int32_t max_mitigation_bps{4500};  // <= 45% counterplay mitigation cap
};

struct GeneralPowerTrait {
    bool enabled{false};
    GeneralPowerMode mode{GeneralPowerMode::None};
    uint8_t xp_cost{1U};
    uint16_t cooldown_ticks{1800U};
    int32_t radius_cm{2400};
    bool requires_live_visual{true};
    uint32_t spawn_def_hash{0U};
    uint8_t spawn_count{0U};
    int32_t damage{0};
};

// v1.1 Expansion Hook (pure JSON-driven, zero hardcoded faction checks).
struct CyberOverrideTrait {
    bool enabled{false};
    uint16_t duration_ticks{160U};
    int32_t range_cm{2100};
    uint16_t cooldown_ticks{300U};
};

struct EntityTraitBundle {
    CloakRuleTrait cloak{};
    DetectorTrait detector{};
    EwJamTrait ew_jam{};
    TransportFireportTrait transport{};
    HarvesterSpecTrait harvester{};
    McrDeployTrait mcr_deploy{};
    SalvageDropTrait salvage{};
    TunnelNetworkTrait tunnel{};
    SubterraneanBurrowTrait burrow{};
    RadarSpoofTrait radar_spoof{};
    HoloDecoyTrait holo_decoy{};
    DroneBaySpawnerTrait drone_bay{};
    ShieldAuraTrait shield_aura{};
    ReactivePlatingTrait reactive_plating{};
    InfiltrateTag infiltrate_tag{InfiltrateTag::None};
    SuperweaponTrait superweapon{};
    GeneralPowerTrait general_power{};
    CyberOverrideTrait cyber_override{};
    SelfDetonateTrait self_detonate{};
};

// Faction-agnostic SAGE-style Trait/Module parser & inheritance merger.
class TraitRegistry {
public:
    static WeaponTraitBundle ParseWeaponTraits(const JsonValue* traits_obj) noexcept;
    static EntityTraitBundle ParseEntityTraits(const JsonValue* traits_obj) noexcept;

    // Applies JSON trait overrides on top of a parent bundle (for "extends" inheritance).
    static void MergeWeaponTraits(WeaponTraitBundle& base, const JsonValue* delta_obj) noexcept;
    static void MergeEntityTraits(EntityTraitBundle& base, const JsonValue* delta_obj) noexcept;

    static InfiltrateTag ParseInfiltrateTag(std::string_view name) noexcept;
    static SuperweaponMode ParseSuperweaponMode(std::string_view name) noexcept;
    static GeneralPowerMode ParseGeneralPowerMode(std::string_view name) noexcept;
};

}  // namespace iron_horizon::sim
