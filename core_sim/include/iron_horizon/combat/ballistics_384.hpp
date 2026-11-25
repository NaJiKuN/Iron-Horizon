#pragma once

#include <array>
#include <cstdint>
#include <span>

#include "iron_horizon/combat/sensor_grid_4hz.hpp"
#include "iron_horizon/data/balance_matrix.hpp"
#include "iron_horizon/data/faction_registry.hpp"
#include "iron_horizon/math/fixed64.hpp"
#include "iron_horizon/pathfinding/terrain_grid.hpp"
#include "iron_horizon/serialization/lz4_snapshot.hpp"
#include "iron_horizon/world/entity.hpp"
#include "iron_horizon/world/sim_world_abi.hpp"
#include "iron_horizon/world/sparse_set.hpp"

namespace iron_horizon::sim {

struct CombatEventSink {
    void (*on_vfx)(void* user, const SimVfxEvent& ev){nullptr};
    void (*on_audio)(void* user, const SimAudioEvent& ev){nullptr};
    void (*on_entity_killed)(void* user, uint32_t victim_id, uint32_t killer_id,
                             uint8_t killer_slot){nullptr};
    void* user{nullptr};
};

struct Projectile {
    bool active{false};
    uint32_t id{0U};
    uint32_t shooter_id{0U};
    uint8_t owner_slot{0U};
    uint32_t target_entity_id{0U};
    BallisticTier tier{BallisticTier::DirectApOccluded};
    DamageType damage_type{DamageType::AtKineticAp};
    int32_t damage{0};
    int32_t splash_radius_cm{0};
    int32_t speed_cm_per_sec{1200};
    int32_t intercept_hp{0};
    bool clears_cover{false};
    bool is_attack_ground{false};
    bool is_superweapon{false};
    bool is_energy_weapon{false};
    int32_t attacker_bonus_bps{10000};
    uint16_t flight_ticks{0U};
    uint16_t total_flight_ticks{1U};
    FixedVec2 start_pos{};
    FixedVec2 pos{};
    FixedVec2 target_pos{};
    int32_t pos_z_cm{50};
    int32_t arc_apex_z_cm{200};
    WeaponTraitBundle traits{};
};

struct DelayedHitscan {
    bool active{false};
    uint16_t remaining_ticks{0U};
    uint32_t shooter_id{0U};
    uint8_t owner_slot{0U};
    uint32_t target_entity_id{0U};
    FixedVec2 impact_pos{};
    DamageType damage_type{DamageType::SmallArmsMg};
    int32_t damage{0};
    int32_t splash_radius_cm{0};
    bool clears_cover{false};
    bool is_attack_ground{false};
    bool is_superweapon{false};
    int32_t attacker_bonus_bps{10000};
    WeaponTraitBundle traits{};
};

struct TacticalZone {
    bool active{false};
    uint8_t owner_slot{0U};
    FixedVec2 pos{};
    int32_t radius_cm{0};
    uint16_t remaining_ticks{0U};
    int32_t dps_per_tick{0};
    bool blocks_los{false};
    bool clears_cover{false};
};

// Fixed-capacity 384-slot deterministic ballistics & ordnance system.
// Enforces 3-tier ballistics (Hitscan / DirectApOccluded / BallisticArc), overflow
// Delayed-Tick Hitscan queue, zero-RNG APS & CIWS, EMCON > 2.5t ARM deflection,
// directional armor arcs, cover DR, 25% allied splash FF, 50% SW self-damage, and EMP grace.
class Ballistics384 {
public:
    static constexpr size_t kMaxProjectiles = 384U;
    static constexpr size_t kMaxDelayedHitscans = 128U;
    static constexpr size_t kMaxTacticalZones = 64U;
    static constexpr int32_t kDirectApInfantryMiniSplashCm = 150;  // 1.5m mini-splash

    Ballistics384() noexcept = default;

    void Clear() noexcept;

    uint32_t ActiveProjectileCount() const noexcept { return active_projectile_count_; }
    uint32_t ActiveDelayedCount() const noexcept { return active_delayed_count_; }
    uint32_t ActiveZoneCount() const noexcept { return active_zone_count_; }

    // Fires a weapon from shooter toward target_entity (optional) or target_pos.
    void FireWeapon(uint32_t current_tick, const Entity& shooter, const WeaponDef& weapon,
                    uint32_t target_entity_id, FixedVec2 target_pos, bool is_attack_ground,
                    int32_t attacker_bonus_bps, const BalanceMatrix& balance,
                    const FactionRegistry& registry, const TerrainGrid& terrain,
                    SparseSet<Entity>& entities, const CombatEventSink& sink) noexcept;

    // Directly applies deterministic area damage (for Superweapons, General Powers, SelfDetonate).
    void ApplyAreaDamage(uint32_t current_tick, uint32_t shooter_id, uint8_t owner_slot,
                         FixedVec2 impact_pos, int32_t radius_cm, int32_t base_damage,
                         DamageType damage_type, bool clears_cover, bool is_superweapon,
                         int32_t attacker_bonus_bps, const WeaponTraitBundle& traits,
                         const BalanceMatrix& balance, const FactionRegistry& registry,
                         const TerrainGrid& terrain, SparseSet<Entity>& entities,
                         const CombatEventSink& sink) noexcept;

    // Spawns a persistent HazmatZone or SmokeZone (zero heap allocation).
    void SpawnTacticalZone(uint8_t owner_slot, FixedVec2 pos, int32_t radius_cm,
                           uint16_t duration_ticks, int32_t dps_per_tick, bool blocks_los,
                           bool clears_cover) noexcept;

    // Advances all tactical zones, CIWS interceptors, in-flight projectiles, and delayed hitscans.
    void StepTick(uint32_t current_tick, const BalanceMatrix& balance,
                  const FactionRegistry& registry, const TerrainGrid& terrain,
                  const std::array<uint8_t, kMaxPlayers>& player_power_state,
                  SparseSet<Entity>& entities, const CombatEventSink& sink) noexcept;

    // Fills caller-owned scratch span with active LOS-blocking smoke zones (zero heap alloc).
    size_t FillSmokeZoneRefs(std::span<SmokeZoneRef> out) const noexcept;

    void Serialize(BinaryWriter& w) const noexcept;
    bool Deserialize(BinaryReader& r) noexcept;
    uint64_t ComputeHash() const noexcept;

    static ImpactArc ComputeImpactArc(FixedVec2 from_pos, const Entity& target,
                                      DamageType dt) noexcept;

private:
    static ActiveCoverState QueryTargetCover(const Entity& target, const EntityDef& target_def,
                                             const TerrainGrid& terrain) noexcept;

    static int32_t QueryShieldAuraReductionBps(const Entity& target, bool is_superweapon,
                                               const SparseSet<Entity>& entities,
                                               const FactionRegistry& registry) noexcept;

    void ResolveSingleHit(uint32_t current_tick, uint32_t shooter_id, uint8_t owner_slot,
                          FixedVec2 impact_origin, Entity& victim, const EntityDef& victim_def,
                          int32_t base_damage, DamageType damage_type, bool clears_cover,
                          bool is_splash, bool is_superweapon, int32_t attacker_bonus_bps,
                          const WeaponTraitBundle& traits, const BalanceMatrix& balance,
                          const FactionRegistry& registry, const TerrainGrid& terrain,
                          SparseSet<Entity>& entities, const CombatEventSink& sink) noexcept;

    void ResolveImpact(uint32_t current_tick, uint32_t shooter_id, uint8_t owner_slot,
                       FixedVec2 impact_pos, uint32_t direct_target_id, BallisticTier tier,
                       DamageType damage_type, int32_t base_damage, int32_t splash_radius_cm,
                       bool clears_cover, bool is_attack_ground, bool is_superweapon,
                       int32_t attacker_bonus_bps, const WeaponTraitBundle& traits,
                       const BalanceMatrix& balance, const FactionRegistry& registry,
                       const TerrainGrid& terrain, SparseSet<Entity>& entities,
                       const CombatEventSink& sink) noexcept;

    void ApplyStatusTraitsOnTarget(Entity& victim, const WeaponTraitBundle& traits,
                                   const BalanceMatrix& balance) noexcept;

    void ApplyChainOrCascade(uint32_t current_tick, uint32_t shooter_id, uint8_t owner_slot,
                             uint32_t first_victim_id, FixedVec2 first_pos, int32_t base_damage,
                             DamageType damage_type, int32_t attacker_bonus_bps,
                             const WeaponTraitBundle& traits, const BalanceMatrix& balance,
                             const FactionRegistry& registry, const TerrainGrid& terrain,
                             SparseSet<Entity>& entities, const CombatEventSink& sink) noexcept;

    uint32_t next_projectile_id_{1U};
    uint32_t active_projectile_count_{0U};
    uint32_t active_delayed_count_{0U};
    uint32_t active_zone_count_{0U};
    std::array<Projectile, kMaxProjectiles> projectiles_{};
    std::array<DelayedHitscan, kMaxDelayedHitscans> delayed_hitscans_{};
    std::array<TacticalZone, kMaxTacticalZones> tactical_zones_{};
};

}  // namespace iron_horizon::sim
