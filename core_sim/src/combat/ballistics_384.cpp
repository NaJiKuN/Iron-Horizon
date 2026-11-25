#include "iron_horizon/combat/ballistics_384.hpp"

#include <algorithm>
#include <limits>

#include "iron_horizon/math/lut_trig.hpp"
#include "iron_horizon/serialization/split_sub_hasher.hpp"

namespace iron_horizon::sim {

namespace {

constexpr int32_t kTicksPerSec = 20;
constexpr uint16_t kVfxImpactExplosion = 1U;
constexpr uint16_t kVfxBeamTracer = 2U;
constexpr uint16_t kVfxApsIntercept = 3U;
constexpr uint16_t kVfxCiwsIntercept = 4U;
constexpr uint16_t kVfxEmpBurst = 5U;

void SerializeWeaponTraits(BinaryWriter& w, const WeaponTraitBundle& t) noexcept {
    w.WriteU8(t.beam_cascade.enabled ? 1U : 0U);
    w.WriteU8(t.beam_cascade.max_jumps);
    w.WriteI32(t.beam_cascade.range_cm);
    w.WriteI32(t.beam_cascade.falloff_bps);

    w.WriteU8(t.chain_jump.enabled ? 1U : 0U);
    w.WriteU8(t.chain_jump.max_jumps);
    w.WriteI32(t.chain_jump.range_cm);
    w.WriteI32(t.chain_jump.falloff_bps);

    w.WriteU8(t.self_detonate.enabled ? 1U : 0U);
    w.WriteI32(t.self_detonate.radius_cm);
    w.WriteI32(t.self_detonate.damage);
    w.WriteI32(t.self_detonate.self_damage_bps);
    w.WriteU16(t.self_detonate.battery_ticks);
    w.WriteU16(t.self_detonate.leaves_hazmat_ticks);

    w.WriteU8(t.hazmat_zone.enabled ? 1U : 0U);
    w.WriteI32(t.hazmat_zone.radius_cm);
    w.WriteU16(t.hazmat_zone.duration_ticks);
    w.WriteI32(t.hazmat_zone.dps_per_tick);
    w.WriteU8(t.hazmat_zone.clears_cover ? 1U : 0U);

    w.WriteU8(t.emp_pulse.enabled ? 1U : 0U);
    w.WriteI32(t.emp_pulse.radius_cm);
    w.WriteU16(t.emp_pulse.disable_ticks);

    w.WriteU8(t.emp_slow.enabled ? 1U : 0U);
    w.WriteU16(t.emp_slow.duration_ticks);
    w.WriteI32(t.emp_slow.speed_mult_bps);

    w.WriteU8(t.target_mark.enabled ? 1U : 0U);
    w.WriteI32(t.target_mark.bonus_damage_bps);
    w.WriteU16(t.target_mark.duration_ticks);

    w.WriteU8(t.ambush_first_strike.enabled ? 1U : 0U);
    w.WriteI32(t.ambush_first_strike.bonus_damage_bps);

    w.WriteU8(t.arm_homing.enabled ? 1U : 0U);
    w.WriteI32(t.arm_homing.emcon_deflect_min_dist_cm);
    w.WriteU16(t.arm_homing.radar_emp_ticks);
}

bool DeserializeWeaponTraits(BinaryReader& r, WeaponTraitBundle& t) noexcept {
    uint8_t b = 0U;
    if (!r.ReadU8(b) || !r.ReadU8(t.beam_cascade.max_jumps) ||
        !r.ReadI32(t.beam_cascade.range_cm) || !r.ReadI32(t.beam_cascade.falloff_bps)) {
        return false;
    }
    t.beam_cascade.enabled = (b != 0U);

    if (!r.ReadU8(b) || !r.ReadU8(t.chain_jump.max_jumps) ||
        !r.ReadI32(t.chain_jump.range_cm) || !r.ReadI32(t.chain_jump.falloff_bps)) {
        return false;
    }
    t.chain_jump.enabled = (b != 0U);

    if (!r.ReadU8(b) || !r.ReadI32(t.self_detonate.radius_cm) ||
        !r.ReadI32(t.self_detonate.damage) || !r.ReadI32(t.self_detonate.self_damage_bps) ||
        !r.ReadU16(t.self_detonate.battery_ticks) ||
        !r.ReadU16(t.self_detonate.leaves_hazmat_ticks)) {
        return false;
    }
    t.self_detonate.enabled = (b != 0U);

    uint8_t cc = 0U;
    if (!r.ReadU8(b) || !r.ReadI32(t.hazmat_zone.radius_cm) ||
        !r.ReadU16(t.hazmat_zone.duration_ticks) || !r.ReadI32(t.hazmat_zone.dps_per_tick) ||
        !r.ReadU8(cc)) {
        return false;
    }
    t.hazmat_zone.enabled = (b != 0U);
    t.hazmat_zone.clears_cover = (cc != 0U);

    if (!r.ReadU8(b) || !r.ReadI32(t.emp_pulse.radius_cm) ||
        !r.ReadU16(t.emp_pulse.disable_ticks)) {
        return false;
    }
    t.emp_pulse.enabled = (b != 0U);

    if (!r.ReadU8(b) || !r.ReadU16(t.emp_slow.duration_ticks) ||
        !r.ReadI32(t.emp_slow.speed_mult_bps)) {
        return false;
    }
    t.emp_slow.enabled = (b != 0U);

    if (!r.ReadU8(b) || !r.ReadI32(t.target_mark.bonus_damage_bps) ||
        !r.ReadU16(t.target_mark.duration_ticks)) {
        return false;
    }
    t.target_mark.enabled = (b != 0U);

    if (!r.ReadU8(b) || !r.ReadI32(t.ambush_first_strike.bonus_damage_bps)) {
        return false;
    }
    t.ambush_first_strike.enabled = (b != 0U);

    if (!r.ReadU8(b) || !r.ReadI32(t.arm_homing.emcon_deflect_min_dist_cm) ||
        !r.ReadU16(t.arm_homing.radar_emp_ticks)) {
        return false;
    }
    t.arm_homing.enabled = (b != 0U);
    return true;
}

int32_t DistanceCmApprox(FixedVec2 a, FixedVec2 b) noexcept {
    const Fixed64 dx = b.x - a.x;
    const Fixed64 dy = b.y - a.y;
    const Fixed64 d = Fixed64::Sqrt(dx * dx + dy * dy);
    return static_cast<int32_t>((d.raw * 100LL) >> Fixed64::kFracBits);
}

int32_t AbsAngleDiffCdeg(int32_t a, int32_t b) noexcept {
    int32_t diff = (a - b) % 36000;
    if (diff > 18000) {
        diff -= 36000;
    } else if (diff < -18000) {
        diff += 36000;
    }
    return diff < 0 ? -diff : diff;
}

void EmitVfx(const CombatEventSink& sink, const SimVfxEvent& ev) noexcept {
    if (sink.on_vfx != nullptr) {
        sink.on_vfx(sink.user, ev);
    }
}

void EmitAudio(const CombatEventSink& sink, const SimAudioEvent& ev) noexcept {
    if (sink.on_audio != nullptr) {
        sink.on_audio(sink.user, ev);
    }
}

}  // namespace

void Ballistics384::Clear() noexcept {
    next_projectile_id_ = 1U;
    active_projectile_count_ = 0U;
    active_delayed_count_ = 0U;
    active_zone_count_ = 0U;
    for (auto& p : projectiles_) {
        p = Projectile{};
    }
    for (auto& d : delayed_hitscans_) {
        d = DelayedHitscan{};
    }
    for (auto& z : tactical_zones_) {
        z = TacticalZone{};
    }
}

ImpactArc Ballistics384::ComputeImpactArc(FixedVec2 from_pos, const Entity& target,
                                          DamageType dt) noexcept {
    if (dt == DamageType::AtgmTopAttack) {
        return ImpactArc::TopAttack;
    }
    const Fixed64 dx = from_pos.x - target.pos.x;
    const Fixed64 dy = from_pos.y - target.pos.y;
    if (dx.raw == 0 && dy.raw == 0) {
        return ImpactArc::Front;
    }
    const int32_t incoming_cdeg = LutTrig::Atan2Cdeg(dy, dx);
    const int32_t diff = AbsAngleDiffCdeg(incoming_cdeg, target.hull_yaw_cdeg);
    if (diff <= 6000) {
        return ImpactArc::Front;
    }
    if (diff >= 12000) {
        return ImpactArc::Rear;
    }
    return ImpactArc::Side;
}

ActiveCoverState Ballistics384::QueryTargetCover(const Entity& target, const EntityDef& target_def,
                                                 const TerrainGrid& terrain) noexcept {
    if (target.is_structure || target_def.armor_class != ArmorClass::InfantryUnarmored) {
        return ActiveCoverState::None;
    }
    if (target.transport_parent_id != 0U) {
        return ActiveCoverState::Garrison;
    }
    const TileCoord tc = TerrainGrid::WorldToTile(target.pos);
    if (terrain.InBounds(tc.x, tc.y)) {
        const TilePacked4B tile = terrain.At(tc.x, tc.y);
        if (tile.Cover() == TileCover::Rubble) {
            return ActiveCoverState::Rubble;
        }
        if (tile.Cover() == TileCover::Bunker || tile.Cover() == TileCover::Civilian) {
            return ActiveCoverState::Garrison;
        }
    }
    return ActiveCoverState::None;
}

int32_t Ballistics384::QueryShieldAuraReductionBps(const Entity& target, bool is_superweapon,
                                                   const SparseSet<Entity>& entities,
                                                   const FactionRegistry& registry) noexcept {
    int32_t best_bps = 0;
    for (const Entity& e : entities.Dense()) {
        if (!e.alive || e.owner_slot != target.owner_slot || e.scaffold_active ||
            e.emp_disabled_ticks > 0U) {
            continue;
        }
        const EntityDef* def = registry.FindEntity(e.def_hash);
        if (def == nullptr || !def->traits.shield_aura.enabled) {
            continue;
        }
        const int32_t dist_cm = DistanceCmApprox(e.pos, target.pos);
        if (dist_cm <= def->traits.shield_aura.radius_cm) {
            const int32_t bps = is_superweapon ? def->traits.shield_aura.sw_attenuation_bps
                                               : def->traits.shield_aura.splash_reduction_bps;
            if (bps > best_bps) {
                best_bps = bps;
            }
        }
    }
    return best_bps;
}

void Ballistics384::FireWeapon(uint32_t current_tick, const Entity& shooter,
                               const WeaponDef& weapon, uint32_t target_entity_id,
                               FixedVec2 target_pos, bool is_attack_ground,
                               int32_t attacker_bonus_bps, const BalanceMatrix& balance,
                               const FactionRegistry& registry, const TerrainGrid& terrain,
                               SparseSet<Entity>& entities, const CombatEventSink& sink) noexcept {
    int32_t bonus_bps = attacker_bonus_bps;
    if (weapon.traits.ambush_first_strike.enabled && shooter.is_cloaked) {
        bonus_bps = static_cast<int32_t>(
            (static_cast<int64_t>(bonus_bps) *
             (10000LL + weapon.traits.ambush_first_strike.bonus_damage_bps)) /
            10000LL);
    }

    if (weapon.ballistic_tier == BallisticTier::Hitscan) {
        SimVfxEvent vfx{};
        vfx.vfx_id = kVfxBeamTracer;
        vfx.owner_slot = shooter.owner_slot;
        vfx.x0_cm = static_cast<int32_t>((shooter.pos.x.raw * 100LL) >> Fixed64::kFracBits);
        vfx.y0_cm = static_cast<int32_t>((shooter.pos.y.raw * 100LL) >> Fixed64::kFracBits);
        vfx.z0_cm = shooter.pos_z_cm + 50;
        vfx.x1_cm = static_cast<int32_t>((target_pos.x.raw * 100LL) >> Fixed64::kFracBits);
        vfx.y1_cm = static_cast<int32_t>((target_pos.y.raw * 100LL) >> Fixed64::kFracBits);
        vfx.z1_cm = 50;
        EmitVfx(sink, vfx);

        ResolveImpact(current_tick, shooter.entity_id, shooter.owner_slot, target_pos,
                      is_attack_ground ? 0U : target_entity_id, BallisticTier::Hitscan,
                      weapon.damage_type, weapon.damage, weapon.splash_radius_cm,
                      weapon.clears_cover, is_attack_ground, false, bonus_bps, weapon.traits,
                      balance, registry, terrain, entities, sink);
        return;
    }

    const int32_t speed = std::max(300, weapon.projectile_speed_cm_per_sec);
    const int32_t dist_cm = DistanceCmApprox(shooter.pos, target_pos);
    const int32_t speed_per_tick = std::max(15, speed / kTicksPerSec);
    const uint16_t flight_ticks = static_cast<uint16_t>(
        std::clamp((dist_cm + speed_per_tick - 1) / speed_per_tick, 1, 600));

    // Try allocating a slot in the fixed 384 projectile pool.
    for (auto& slot : projectiles_) {
        if (!slot.active) {
            slot.active = true;
            slot.id = next_projectile_id_++;
            slot.shooter_id = shooter.entity_id;
            slot.owner_slot = shooter.owner_slot;
            slot.target_entity_id = is_attack_ground ? 0U : target_entity_id;
            slot.tier = weapon.ballistic_tier;
            slot.damage_type = weapon.damage_type;
            slot.damage = weapon.damage;
            slot.splash_radius_cm = weapon.splash_radius_cm;
            slot.speed_cm_per_sec = speed;
            slot.intercept_hp = weapon.intercept_hp;
            slot.clears_cover = weapon.clears_cover;
            slot.is_attack_ground = is_attack_ground;
            slot.is_superweapon = false;
            slot.is_energy_weapon = weapon.is_energy_weapon;
            slot.attacker_bonus_bps = bonus_bps;
            slot.flight_ticks = 0U;
            slot.total_flight_ticks = flight_ticks;
            slot.start_pos = shooter.pos;
            slot.pos = shooter.pos;
            slot.target_pos = target_pos;
            slot.pos_z_cm = shooter.pos_z_cm + 50;
            slot.arc_apex_z_cm =
                (weapon.ballistic_tier == BallisticTier::BallisticArc)
                    ? std::clamp(dist_cm / 4, 150, 1200)
                    : 60;
            slot.traits = weapon.traits;
            ++active_projectile_count_;
            return;
        }
    }

    // Pool full (384 active): fall back cleanly to Delayed-Tick Hitscan queue.
    for (auto& dh : delayed_hitscans_) {
        if (!dh.active) {
            dh.active = true;
            dh.remaining_ticks = flight_ticks;
            dh.shooter_id = shooter.entity_id;
            dh.owner_slot = shooter.owner_slot;
            dh.target_entity_id = is_attack_ground ? 0U : target_entity_id;
            dh.impact_pos = target_pos;
            dh.damage_type = weapon.damage_type;
            dh.damage = weapon.damage;
            dh.splash_radius_cm = weapon.splash_radius_cm;
            dh.clears_cover = weapon.clears_cover;
            dh.is_attack_ground = is_attack_ground;
            dh.is_superweapon = false;
            dh.attacker_bonus_bps = bonus_bps;
            dh.traits = weapon.traits;
            ++active_delayed_count_;
            return;
        }
    }
}

void Ballistics384::ApplyAreaDamage(uint32_t current_tick, uint32_t shooter_id, uint8_t owner_slot,
                                    FixedVec2 impact_pos, int32_t radius_cm, int32_t base_damage,
                                    DamageType damage_type, bool clears_cover, bool is_superweapon,
                                    int32_t attacker_bonus_bps, const WeaponTraitBundle& traits,
                                    const BalanceMatrix& balance, const FactionRegistry& registry,
                                    const TerrainGrid& terrain, SparseSet<Entity>& entities,
                                    const CombatEventSink& sink) noexcept {
    ResolveImpact(current_tick, shooter_id, owner_slot, impact_pos, 0U, BallisticTier::BallisticArc,
                  damage_type, base_damage, radius_cm, clears_cover, true, is_superweapon,
                  attacker_bonus_bps, traits, balance, registry, terrain, entities, sink);
}

void Ballistics384::SpawnTacticalZone(uint8_t owner_slot, FixedVec2 pos, int32_t radius_cm,
                                      uint16_t duration_ticks, int32_t dps_per_tick,
                                      bool blocks_los, bool clears_cover) noexcept {
    if (duration_ticks == 0U || radius_cm <= 0) {
        return;
    }
    size_t target_idx = kMaxTacticalZones;
    uint16_t min_remaining = std::numeric_limits<uint16_t>::max();
    size_t oldest_idx = 0U;
    for (size_t i = 0; i < kMaxTacticalZones; ++i) {
        if (!tactical_zones_[i].active) {
            target_idx = i;
            break;
        }
        if (tactical_zones_[i].remaining_ticks < min_remaining) {
            min_remaining = tactical_zones_[i].remaining_ticks;
            oldest_idx = i;
        }
    }
    if (target_idx == kMaxTacticalZones) {
        target_idx = oldest_idx;
    } else {
        ++active_zone_count_;
    }
    TacticalZone& z = tactical_zones_[target_idx];
    z.active = true;
    z.owner_slot = owner_slot;
    z.pos = pos;
    z.radius_cm = radius_cm;
    z.remaining_ticks = duration_ticks;
    z.dps_per_tick = dps_per_tick;
    z.blocks_los = blocks_los;
    z.clears_cover = clears_cover;
}

void Ballistics384::StepTick(uint32_t current_tick, const BalanceMatrix& balance,
                             const FactionRegistry& registry, const TerrainGrid& terrain,
                             const std::array<uint8_t, kMaxPlayers>& player_power_state,
                             SparseSet<Entity>& entities, const CombatEventSink& sink) noexcept {
    // 1. Step persistent tactical zones (Hazmat DPS & Smoke timers).
    if (active_zone_count_ > 0U) {
        for (auto& z : tactical_zones_) {
            if (!z.active) {
                continue;
            }
            if (z.dps_per_tick > 0) {
                const auto& dense = entities.Dense();
                for (size_t i = 0; i < dense.size(); ++i) {
                    const uint32_t eid = dense[i].entity_id;
                    Entity* e = entities.Find(eid);
                    if (e == nullptr || !e->alive || e->altitude_layer == AltitudeLayer::HighAlt) {
                        continue;
                    }
                    const EntityDef* def = registry.FindEntity(e->def_hash);
                    if (def == nullptr) {
                        continue;
                    }
                    if (DistanceCmApprox(z.pos, e->pos) <= z.radius_cm) {
                        WeaponTraitBundle empty_traits{};
                        ResolveSingleHit(current_tick, 0U, z.owner_slot, z.pos, *e, *def,
                                         z.dps_per_tick, DamageType::ThermobaricHazmat,
                                         z.clears_cover, true, false, 10000, empty_traits, balance,
                                         registry, terrain, entities, sink);
                    }
                }
            }
            if (z.remaining_ticks <= 1U) {
                z.active = false;
                z.remaining_ticks = 0U;
                --active_zone_count_;
            } else {
                --z.remaining_ticks;
            }
        }
    }

    // 2. Zero-RNG CIWS / InterceptOrdnance pass against in-flight interceptable projectiles.
    if (active_projectile_count_ > 0U) {
        for (Entity& interceptor : entities.Dense()) {
            if (!interceptor.alive || interceptor.scaffold_active ||
                interceptor.emp_disabled_ticks > 0U) {
                continue;
            }
            if (interceptor.intercept_cooldown > 0U) {
                --interceptor.intercept_cooldown;
                continue;
            }
            const EntityDef* def = registry.FindEntity(interceptor.def_hash);
            if (def == nullptr) {
                continue;
            }
            const InterceptOrdnanceTrait* ciws = nullptr;
            bool is_energy = false;
            for (uint8_t w = 0U; w < def->weapon_count; ++w) {
                if (def->weapons[w].traits.intercept_ordnance.enabled) {
                    ciws = &def->weapons[w].traits.intercept_ordnance;
                    is_energy = def->weapons[w].is_energy_weapon;
                    break;
                }
            }
            if (ciws == nullptr) {
                continue;
            }
            if (is_energy && interceptor.owner_slot < kMaxPlayers &&
                player_power_state[interceptor.owner_slot] >= 2U) {
                continue;
            }

            // Pick lowest-ID enemy interceptable projectile in range.
            for (auto& proj : projectiles_) {
                if (!proj.active || proj.owner_slot == interceptor.owner_slot ||
                    proj.intercept_hp <= 0) {
                    continue;
                }
                if (DistanceCmApprox(interceptor.pos, proj.pos) <= ciws->range_cm) {
                    proj.intercept_hp -= ciws->dps_vs_ordnance;
                    interceptor.intercept_cooldown = ciws->cooldown_ticks;
                    if (proj.intercept_hp <= 0) {
                        SimVfxEvent ev{};
                        ev.vfx_id = kVfxCiwsIntercept;
                        ev.owner_slot = interceptor.owner_slot;
                        ev.x0_cm = static_cast<int32_t>((proj.pos.x.raw * 100LL) >>
                                                        Fixed64::kFracBits);
                        ev.y0_cm = static_cast<int32_t>((proj.pos.y.raw * 100LL) >>
                                                        Fixed64::kFracBits);
                        ev.z0_cm = proj.pos_z_cm;
                        EmitVfx(sink, ev);
                        proj.active = false;
                        --active_projectile_count_;
                    }
                    break;
                }
            }
        }
    }

    // 3. Step active projectiles.
    if (active_projectile_count_ > 0U) {
        for (auto& proj : projectiles_) {
            if (!proj.active) {
                continue;
            }

            // Homing & EMCON > 2.5t ARM deflection check.
            if (!proj.is_attack_ground && proj.target_entity_id != 0U) {
                const Entity* target = entities.Find(proj.target_entity_id);
                if (target != nullptr && target->alive) {
                    if (proj.traits.arm_homing.enabled && target->emcon_active) {
                        const int32_t dist_cm = DistanceCmApprox(proj.pos, target->pos);
                        if (dist_cm > proj.traits.arm_homing.emcon_deflect_min_dist_cm) {
                            // EMCON deflects incoming ARM: breaks homing lock, impacts old ground pos.
                            proj.target_entity_id = 0U;
                        } else {
                            proj.target_pos = target->pos;
                        }
                    } else {
                        proj.target_pos = target->pos;
                    }
                } else {
                    proj.target_entity_id = 0U;
                }
            }

            ++proj.flight_ticks;
            const int32_t t_num = static_cast<int32_t>(proj.flight_ticks);
            const int32_t t_den = std::max<int32_t>(1, static_cast<int32_t>(proj.total_flight_ticks));
            const Fixed64 alpha = Fixed64::FromRaw(
                (static_cast<int64_t>(std::min(t_num, t_den)) << Fixed64::kFracBits) / t_den);

            const FixedVec2 prev_pos = proj.pos;
            proj.pos.x = proj.start_pos.x + (proj.target_pos.x - proj.start_pos.x) * alpha;
            proj.pos.y = proj.start_pos.y + (proj.target_pos.y - proj.start_pos.y) * alpha;

            if (proj.tier == BallisticTier::BallisticArc) {
                // Parabolic height: 4 * t * (1 - t) * apex.
                const int64_t t_clamped = std::min(t_num, t_den);
                const int64_t num = 4LL * t_clamped * (t_den - t_clamped) * proj.arc_apex_z_cm;
                proj.pos_z_cm = static_cast<int32_t>(num / (static_cast<int64_t>(t_den) * t_den));
            } else {
                proj.pos_z_cm = 50;
            }

            // DirectApOccluded terrain / building occlusion check along flight.
            bool occluded = false;
            if (proj.tier == BallisticTier::DirectApOccluded && proj.flight_ticks < proj.total_flight_ticks) {
                const TileCoord tc = TerrainGrid::WorldToTile(proj.pos);
                const TileCoord start_tc = TerrainGrid::WorldToTile(proj.start_pos);
                const TileCoord tgt_tc = TerrainGrid::WorldToTile(proj.target_pos);
                if (terrain.InBounds(tc.x, tc.y) && !(tc == start_tc) && !(tc == tgt_tc)) {
                    const TilePacked4B tile = terrain.At(tc.x, tc.y);
                    const uint8_t start_elev =
                        terrain.InBounds(start_tc.x, start_tc.y)
                            ? terrain.At(start_tc.x, start_tc.y).Elevation()
                            : 0U;
                    if (terrain.BuildingOccupancy()[terrain.TileIndex(tc.x, tc.y)] != 0U ||
                        tile.Elevation() > static_cast<uint8_t>(start_elev + 1U)) {
                        occluded = true;
                        proj.target_pos = proj.pos;
                        proj.target_entity_id = 0U;
                    }
                }
            }

            if (!occluded && proj.flight_ticks < proj.total_flight_ticks) {
                (void)prev_pos;
                continue;
            }

            // Impact! Check zero-RNG APS (ReactivePlating) first on direct target.
            bool intercepted_by_aps = false;
            if (!occluded && proj.target_entity_id != 0U && proj.intercept_hp > 0) {
                Entity* direct = entities.Find(proj.target_entity_id);
                if (direct != nullptr && direct->alive && direct->aps_cooldown_ticks == 0U &&
                    direct->emp_disabled_ticks == 0U) {
                    const EntityDef* ddef = registry.FindEntity(direct->def_hash);
                    if (ddef != nullptr && ddef->traits.reactive_plating.enabled) {
                        direct->aps_cooldown_ticks = ddef->traits.reactive_plating.aps_cooldown_ticks;
                        intercepted_by_aps = true;
                        SimVfxEvent ev{};
                        ev.vfx_id = kVfxApsIntercept;
                        ev.owner_slot = direct->owner_slot;
                        ev.x0_cm = static_cast<int32_t>((direct->pos.x.raw * 100LL) >>
                                                        Fixed64::kFracBits);
                        ev.y0_cm = static_cast<int32_t>((direct->pos.y.raw * 100LL) >>
                                                        Fixed64::kFracBits);
                        ev.z0_cm = direct->pos_z_cm + 50;
                        EmitVfx(sink, ev);
                    }
                }
            }

            if (!intercepted_by_aps) {
                ResolveImpact(current_tick, proj.shooter_id, proj.owner_slot, proj.pos,
                              occluded ? 0U : proj.target_entity_id, proj.tier, proj.damage_type,
                              proj.damage, proj.splash_radius_cm, proj.clears_cover,
                              proj.is_attack_ground, proj.is_superweapon, proj.attacker_bonus_bps,
                              proj.traits, balance, registry, terrain, entities, sink);
            }

            proj.active = false;
            --active_projectile_count_;
        }
    }

    // 4. Step overflow Delayed-Tick Hitscans.
    if (active_delayed_count_ > 0U) {
        for (auto& dh : delayed_hitscans_) {
            if (!dh.active) {
                continue;
            }
            if (dh.remaining_ticks > 1U) {
                --dh.remaining_ticks;
                continue;
            }
            ResolveImpact(current_tick, dh.shooter_id, dh.owner_slot, dh.impact_pos,
                          dh.target_entity_id, BallisticTier::Hitscan, dh.damage_type, dh.damage,
                          dh.splash_radius_cm, dh.clears_cover, dh.is_attack_ground,
                          dh.is_superweapon, dh.attacker_bonus_bps, dh.traits, balance, registry,
                          terrain, entities, sink);
            dh.active = false;
            --active_delayed_count_;
        }
    }
}

void Ballistics384::ResolveSingleHit(uint32_t current_tick, uint32_t shooter_id,
                                     uint8_t owner_slot, FixedVec2 impact_origin, Entity& victim,
                                     const EntityDef& victim_def, int32_t base_damage,
                                     DamageType damage_type, bool clears_cover, bool is_splash,
                                     bool is_superweapon, int32_t attacker_bonus_bps,
                                     const WeaponTraitBundle& traits, const BalanceMatrix& balance,
                                     const FactionRegistry& registry, const TerrainGrid& terrain,
                                     SparseSet<Entity>& entities,
                                     const CombatEventSink& sink) noexcept {
    if (!victim.alive || victim.hp <= 0) {
        return;
    }

    const bool is_same_owner = (victim.owner_slot == owner_slot);
    if (is_same_owner && !is_splash && !is_superweapon) {
        return;  // 0% direct friendly fire
    }

    int32_t total_bonus_bps = attacker_bonus_bps;
    if (victim.target_mark_ticks > 0U && victim.target_mark_bonus_bps > 0) {
        total_bonus_bps = static_cast<int32_t>(
            (static_cast<int64_t>(total_bonus_bps) * (10000LL + victim.target_mark_bonus_bps)) /
            10000LL);
    }

    DamageEvalParams params{};
    params.base_damage = base_damage;
    params.damage_type = damage_type;
    params.armor_class = victim_def.armor_class;
    params.impact_arc = ComputeImpactArc(impact_origin, victim, damage_type);
    params.cover_state = QueryTargetCover(victim, victim_def, terrain);
    params.clears_cover = clears_cover;
    params.attacker_bonus_bps = total_bonus_bps;
    params.shield_reduction_bps =
        (is_splash || is_superweapon)
            ? QueryShieldAuraReductionBps(victim, is_superweapon, entities, registry)
            : 0;
    params.is_allied_splash = is_same_owner && is_splash && !is_superweapon;
    params.is_self_damage = is_same_owner && is_superweapon;

    const int32_t final_dmg = balance.ComputeFinalDamage(params);
    if (final_dmg <= 0) {
        return;
    }

    victim.hp -= final_dmg;
    victim.last_damaged_tick = current_tick;
    if (!is_same_owner) {
        ApplyStatusTraitsOnTarget(victim, traits, balance);
    }

    if (victim.hp <= 0) {
        victim.hp = 0;
        victim.alive = false;
        victim.squad_alive = 0U;
        if (shooter_id != 0U && !is_same_owner) {
            if (Entity* killer = entities.Find(shooter_id)) {
                killer->AddKillXp(victim.cost_value);
            }
        }
        if (sink.on_entity_killed != nullptr) {
            sink.on_entity_killed(sink.user, victim.entity_id, shooter_id, owner_slot);
        }
    } else {
        victim.SyncSquadAlive();
    }
}

void Ballistics384::ApplyStatusTraitsOnTarget(Entity& victim, const WeaponTraitBundle& traits,
                                              const BalanceMatrix& balance) noexcept {
    if (traits.emp_pulse.enabled && victim.emp_grace_ticks == 0U) {
        const uint16_t clamped = balance.ClampEmpTicks(traits.emp_pulse.disable_ticks);
        if (clamped > victim.emp_disabled_ticks) {
            victim.emp_disabled_ticks = clamped;
        }
        victim.emp_grace_ticks = balance.EmpGracePeriodTicks();
    }
    if (traits.arm_homing.enabled && victim.emp_grace_ticks == 0U &&
        traits.arm_homing.radar_emp_ticks > 0U) {
        const uint16_t clamped = balance.ClampEmpTicks(traits.arm_homing.radar_emp_ticks);
        if (clamped > victim.emp_disabled_ticks) {
            victim.emp_disabled_ticks = clamped;
        }
        victim.emp_grace_ticks = balance.EmpGracePeriodTicks();
    }
    if (traits.emp_slow.enabled) {
        if (traits.emp_slow.duration_ticks > victim.emp_slow_ticks) {
            victim.emp_slow_ticks = traits.emp_slow.duration_ticks;
        }
        if (traits.emp_slow.speed_mult_bps < victim.emp_slow_mult_bps) {
            victim.emp_slow_mult_bps = traits.emp_slow.speed_mult_bps;
        }
    }
    if (traits.target_mark.enabled) {
        if (traits.target_mark.duration_ticks > victim.target_mark_ticks) {
            victim.target_mark_ticks = traits.target_mark.duration_ticks;
        }
        if (traits.target_mark.bonus_damage_bps > victim.target_mark_bonus_bps) {
            victim.target_mark_bonus_bps = traits.target_mark.bonus_damage_bps;
        }
    }
}

void Ballistics384::ApplyChainOrCascade(uint32_t current_tick, uint32_t shooter_id,
                                        uint8_t owner_slot, uint32_t first_victim_id,
                                        FixedVec2 first_pos, int32_t base_damage,
                                        DamageType damage_type, int32_t attacker_bonus_bps,
                                        const WeaponTraitBundle& traits,
                                        const BalanceMatrix& balance,
                                        const FactionRegistry& registry, const TerrainGrid& terrain,
                                        SparseSet<Entity>& entities,
                                        const CombatEventSink& sink) noexcept {
    uint8_t max_jumps = 0U;
    int32_t jump_range_cm = 0;
    int32_t falloff_bps = 10000;
    if (traits.beam_cascade.enabled) {
        max_jumps = traits.beam_cascade.max_jumps;
        jump_range_cm = traits.beam_cascade.range_cm;
        falloff_bps = traits.beam_cascade.falloff_bps;
    } else if (traits.chain_jump.enabled) {
        max_jumps = traits.chain_jump.max_jumps;
        jump_range_cm = traits.chain_jump.range_cm;
        falloff_bps = traits.chain_jump.falloff_bps;
    }
    if (max_jumps == 0U || jump_range_cm <= 0) {
        return;
    }

    std::array<uint32_t, 8> visited{};
    size_t visited_count = 0U;
    if (first_victim_id != 0U) {
        visited[visited_count++] = first_victim_id;
    }

    FixedVec2 curr_pos = first_pos;
    int32_t curr_dmg = base_damage;
    WeaponTraitBundle no_chain_traits = traits;
    no_chain_traits.beam_cascade.enabled = false;
    no_chain_traits.chain_jump.enabled = false;

    for (uint8_t jump = 0U; jump < max_jumps && visited_count < visited.size(); ++jump) {
        curr_dmg = static_cast<int32_t>((static_cast<int64_t>(curr_dmg) * falloff_bps) / 10000LL);
        if (curr_dmg <= 0) {
            break;
        }
        uint32_t best_id = 0U;
        int32_t best_dist = jump_range_cm + 1;
        for (const Entity& candidate : entities.Dense()) {
            if (!candidate.alive || candidate.owner_slot == owner_slot ||
                candidate.in_tunnel_network || candidate.transport_parent_id != 0U) {
                continue;
            }
            bool already = false;
            for (size_t v = 0; v < visited_count; ++v) {
                if (visited[v] == candidate.entity_id) {
                    already = true;
                    break;
                }
            }
            if (already) {
                continue;
            }
            const int32_t d = DistanceCmApprox(curr_pos, candidate.pos);
            if (d <= jump_range_cm &&
                (d < best_dist || (d == best_dist && candidate.entity_id < best_id))) {
                best_dist = d;
                best_id = candidate.entity_id;
            }
        }
        if (best_id == 0U) {
            break;
        }
        Entity* next_victim = entities.Find(best_id);
        if (next_victim == nullptr) {
            break;
        }
        const EntityDef* vdef = registry.FindEntity(next_victim->def_hash);
        if (vdef == nullptr) {
            break;
        }
        visited[visited_count++] = best_id;
        const FixedVec2 next_pos = next_victim->pos;
        ResolveSingleHit(current_tick, shooter_id, owner_slot, curr_pos, *next_victim, *vdef,
                         curr_dmg, damage_type, false, false, false, attacker_bonus_bps,
                         no_chain_traits, balance, registry, terrain, entities, sink);
        curr_pos = next_pos;
    }
}

void Ballistics384::ResolveImpact(uint32_t current_tick, uint32_t shooter_id, uint8_t owner_slot,
                                  FixedVec2 impact_pos, uint32_t direct_target_id,
                                  BallisticTier tier, DamageType damage_type, int32_t base_damage,
                                  int32_t splash_radius_cm, bool clears_cover,
                                  bool is_attack_ground, bool is_superweapon,
                                  int32_t attacker_bonus_bps, const WeaponTraitBundle& traits,
                                  const BalanceMatrix& balance, const FactionRegistry& registry,
                                  const TerrainGrid& terrain, SparseSet<Entity>& entities,
                                  const CombatEventSink& sink) noexcept {
    // Emit impact VFX & audio cue.
    SimVfxEvent vfx{};
    vfx.vfx_id = traits.emp_pulse.enabled ? kVfxEmpBurst : kVfxImpactExplosion;
    vfx.owner_slot = owner_slot;
    vfx.x0_cm = static_cast<int32_t>((impact_pos.x.raw * 100LL) >> Fixed64::kFracBits);
    vfx.y0_cm = static_cast<int32_t>((impact_pos.y.raw * 100LL) >> Fixed64::kFracBits);
    vfx.z0_cm = 20;
    EmitVfx(sink, vfx);

    SimAudioEvent aud{};
    aud.cue_id = 1U;
    aud.bus_id = 1U;
    aud.priority = is_superweapon ? 10U : 3U;
    aud.x_cm = vfx.x0_cm;
    aud.y_cm = vfx.y0_cm;
    aud.source_entity_id = shooter_id;
    EmitAudio(sink, aud);

    // Spawn Hazmat zone on impact if weapon has HazmatZone trait.
    if (traits.hazmat_zone.enabled) {
        SpawnTacticalZone(owner_slot, impact_pos, traits.hazmat_zone.radius_cm,
                          traits.hazmat_zone.duration_ticks, traits.hazmat_zone.dps_per_tick, false,
                          traits.hazmat_zone.clears_cover);
    }

    // 1. Direct target impact (non-AttackGround with live target).
    if (!is_attack_ground && direct_target_id != 0U) {
        if (Entity* target = entities.Find(direct_target_id)) {
            if (target->alive) {
                const EntityDef* tdef = registry.FindEntity(target->def_hash);
                if (tdef != nullptr) {
                    const FixedVec2 tpos = target->pos;
                    ResolveSingleHit(current_tick, shooter_id, owner_slot, impact_pos, *target,
                                     *tdef, base_damage, damage_type, clears_cover, false,
                                     is_superweapon, attacker_bonus_bps, traits, balance, registry,
                                     terrain, entities, sink);
                    if (traits.beam_cascade.enabled || traits.chain_jump.enabled) {
                        ApplyChainOrCascade(current_tick, shooter_id, owner_slot, direct_target_id,
                                            tpos, base_damage, damage_type, attacker_bonus_bps,
                                            traits, balance, registry, terrain, entities, sink);
                    }
                }
            }
        }
    }

    // 2. Splash / EMP radius / DirectApOccluded 1.5m infantry mini-splash.
    int32_t effective_splash = splash_radius_cm;
    bool infantry_only_mini_splash = false;
    if (effective_splash <= 0 && tier == BallisticTier::DirectApOccluded) {
        effective_splash = kDirectApInfantryMiniSplashCm;
        infantry_only_mini_splash = true;
    }
    if (traits.emp_pulse.enabled && traits.emp_pulse.radius_cm > effective_splash) {
        effective_splash = traits.emp_pulse.radius_cm;
    }

    if (effective_splash > 0) {
        const auto& dense = entities.Dense();
        for (size_t i = 0; i < dense.size(); ++i) {
            const uint32_t eid = dense[i].entity_id;
            if (!is_attack_ground && eid == direct_target_id) {
                continue;
            }
            Entity* e = entities.Find(eid);
            if (e == nullptr || !e->alive || e->in_tunnel_network || e->transport_parent_id != 0U) {
                continue;
            }
            const EntityDef* edef = registry.FindEntity(e->def_hash);
            if (edef == nullptr) {
                continue;
            }
            if (infantry_only_mini_splash && edef->armor_class != ArmorClass::InfantryUnarmored) {
                continue;
            }
            const int32_t dist_cm = DistanceCmApprox(impact_pos, e->pos);
            if (dist_cm > effective_splash) {
                continue;
            }

            // EMP pulse radius applies EMP even if splash damage radius is smaller.
            if (traits.emp_pulse.enabled && dist_cm <= traits.emp_pulse.radius_cm &&
                e->owner_slot != owner_slot) {
                ApplyStatusTraitsOnTarget(*e, traits, balance);
            }

            const int32_t dmg_radius =
                infantry_only_mini_splash ? kDirectApInfantryMiniSplashCm : splash_radius_cm;
            if (dmg_radius > 0 && dist_cm <= dmg_radius) {
                // Linear falloff: 100% at center down to 50% at edge (AttackGround hits stealthed!).
                const int32_t falloff_bps =
                    10000 - static_cast<int32_t>((static_cast<int64_t>(dist_cm) * 5000LL) /
                                                 std::max(1, dmg_radius));
                const int32_t scaled_dmg =
                    static_cast<int32_t>((static_cast<int64_t>(base_damage) * falloff_bps) /
                                         10000LL);
                ResolveSingleHit(current_tick, shooter_id, owner_slot, impact_pos, *e, *edef,
                                 scaled_dmg, damage_type, clears_cover, true, is_superweapon,
                                 attacker_bonus_bps, traits, balance, registry, terrain, entities,
                                 sink);
            }
        }
    }
}

size_t Ballistics384::FillSmokeZoneRefs(std::span<SmokeZoneRef> out) const noexcept {
    size_t count = 0U;
    if (active_zone_count_ == 0U || out.empty()) {
        return 0U;
    }
    for (const auto& z : tactical_zones_) {
        if (!z.active || !z.blocks_los) {
            continue;
        }
        if (count >= out.size()) {
            break;
        }
        out[count++] = SmokeZoneRef{z.pos, z.radius_cm, true};
    }
    return count;
}

void Ballistics384::Serialize(BinaryWriter& w) const noexcept {
    w.WriteU32(next_projectile_id_);
    w.WriteU32(active_projectile_count_);
    for (const auto& p : projectiles_) {
        if (!p.active) {
            continue;
        }
        w.WriteU32(p.id);
        w.WriteU32(p.shooter_id);
        w.WriteU8(p.owner_slot);
        w.WriteU32(p.target_entity_id);
        w.WriteU8(static_cast<uint8_t>(p.tier));
        w.WriteU8(static_cast<uint8_t>(p.damage_type));
        w.WriteI32(p.damage);
        w.WriteI32(p.splash_radius_cm);
        w.WriteI32(p.speed_cm_per_sec);
        w.WriteI32(p.intercept_hp);
        w.WriteU8(static_cast<uint8_t>((p.clears_cover ? 1U : 0U) |
                                       (p.is_attack_ground ? 2U : 0U) |
                                       (p.is_superweapon ? 4U : 0U) |
                                       (p.is_energy_weapon ? 8U : 0U)));
        w.WriteI32(p.attacker_bonus_bps);
        w.WriteU16(p.flight_ticks);
        w.WriteU16(p.total_flight_ticks);
        w.WriteI64(p.start_pos.x.raw);
        w.WriteI64(p.start_pos.y.raw);
        w.WriteI64(p.pos.x.raw);
        w.WriteI64(p.pos.y.raw);
        w.WriteI64(p.target_pos.x.raw);
        w.WriteI64(p.target_pos.y.raw);
        w.WriteI32(p.pos_z_cm);
        w.WriteI32(p.arc_apex_z_cm);
        SerializeWeaponTraits(w, p.traits);
    }

    w.WriteU32(active_delayed_count_);
    for (const auto& d : delayed_hitscans_) {
        if (!d.active) {
            continue;
        }
        w.WriteU16(d.remaining_ticks);
        w.WriteU32(d.shooter_id);
        w.WriteU8(d.owner_slot);
        w.WriteU32(d.target_entity_id);
        w.WriteI64(d.impact_pos.x.raw);
        w.WriteI64(d.impact_pos.y.raw);
        w.WriteU8(static_cast<uint8_t>(d.damage_type));
        w.WriteI32(d.damage);
        w.WriteI32(d.splash_radius_cm);
        w.WriteU8(static_cast<uint8_t>((d.clears_cover ? 1U : 0U) |
                                       (d.is_attack_ground ? 2U : 0U) |
                                       (d.is_superweapon ? 4U : 0U)));
        w.WriteI32(d.attacker_bonus_bps);
        SerializeWeaponTraits(w, d.traits);
    }

    w.WriteU32(active_zone_count_);
    for (const auto& z : tactical_zones_) {
        if (!z.active) {
            continue;
        }
        w.WriteU8(z.owner_slot);
        w.WriteI64(z.pos.x.raw);
        w.WriteI64(z.pos.y.raw);
        w.WriteI32(z.radius_cm);
        w.WriteU16(z.remaining_ticks);
        w.WriteI32(z.dps_per_tick);
        w.WriteU8(static_cast<uint8_t>((z.blocks_los ? 1U : 0U) | (z.clears_cover ? 2U : 0U)));
    }
}

bool Ballistics384::Deserialize(BinaryReader& r) noexcept {
    Clear();
    uint32_t proj_count = 0U;
    if (!r.ReadU32(next_projectile_id_) || !r.ReadU32(proj_count) || proj_count > kMaxProjectiles) {
        return false;
    }
    for (uint32_t i = 0U; i < proj_count; ++i) {
        Projectile& p = projectiles_[i];
        p.active = true;
        uint8_t tier_raw = 0U;
        uint8_t dt_raw = 0U;
        uint8_t flags = 0U;
        if (!r.ReadU32(p.id) || !r.ReadU32(p.shooter_id) || !r.ReadU8(p.owner_slot) ||
            !r.ReadU32(p.target_entity_id) || !r.ReadU8(tier_raw) || !r.ReadU8(dt_raw) ||
            !r.ReadI32(p.damage) || !r.ReadI32(p.splash_radius_cm) ||
            !r.ReadI32(p.speed_cm_per_sec) || !r.ReadI32(p.intercept_hp) || !r.ReadU8(flags) ||
            !r.ReadI32(p.attacker_bonus_bps) || !r.ReadU16(p.flight_ticks) ||
            !r.ReadU16(p.total_flight_ticks) || !r.ReadI64(p.start_pos.x.raw) ||
            !r.ReadI64(p.start_pos.y.raw) || !r.ReadI64(p.pos.x.raw) ||
            !r.ReadI64(p.pos.y.raw) || !r.ReadI64(p.target_pos.x.raw) ||
            !r.ReadI64(p.target_pos.y.raw) || !r.ReadI32(p.pos_z_cm) ||
            !r.ReadI32(p.arc_apex_z_cm) || !DeserializeWeaponTraits(r, p.traits)) {
            return false;
        }
        p.tier = static_cast<BallisticTier>(tier_raw);
        p.damage_type = static_cast<DamageType>(dt_raw);
        p.clears_cover = (flags & 1U) != 0U;
        p.is_attack_ground = (flags & 2U) != 0U;
        p.is_superweapon = (flags & 4U) != 0U;
        p.is_energy_weapon = (flags & 8U) != 0U;
    }
    active_projectile_count_ = proj_count;

    uint32_t dh_count = 0U;
    if (!r.ReadU32(dh_count) || dh_count > kMaxDelayedHitscans) {
        return false;
    }
    for (uint32_t i = 0U; i < dh_count; ++i) {
        DelayedHitscan& d = delayed_hitscans_[i];
        d.active = true;
        uint8_t dt_raw = 0U;
        uint8_t flags = 0U;
        if (!r.ReadU16(d.remaining_ticks) || !r.ReadU32(d.shooter_id) || !r.ReadU8(d.owner_slot) ||
            !r.ReadU32(d.target_entity_id) || !r.ReadI64(d.impact_pos.x.raw) ||
            !r.ReadI64(d.impact_pos.y.raw) || !r.ReadU8(dt_raw) || !r.ReadI32(d.damage) ||
            !r.ReadI32(d.splash_radius_cm) || !r.ReadU8(flags) ||
            !r.ReadI32(d.attacker_bonus_bps) || !DeserializeWeaponTraits(r, d.traits)) {
            return false;
        }
        d.damage_type = static_cast<DamageType>(dt_raw);
        d.clears_cover = (flags & 1U) != 0U;
        d.is_attack_ground = (flags & 2U) != 0U;
        d.is_superweapon = (flags & 4U) != 0U;
    }
    active_delayed_count_ = dh_count;

    uint32_t zone_count = 0U;
    if (!r.ReadU32(zone_count) || zone_count > kMaxTacticalZones) {
        return false;
    }
    for (uint32_t i = 0U; i < zone_count; ++i) {
        TacticalZone& z = tactical_zones_[i];
        z.active = true;
        uint8_t flags = 0U;
        if (!r.ReadU8(z.owner_slot) || !r.ReadI64(z.pos.x.raw) || !r.ReadI64(z.pos.y.raw) ||
            !r.ReadI32(z.radius_cm) || !r.ReadU16(z.remaining_ticks) || !r.ReadI32(z.dps_per_tick) ||
            !r.ReadU8(flags)) {
            return false;
        }
        z.blocks_los = (flags & 1U) != 0U;
        z.clears_cover = (flags & 2U) != 0U;
    }
    active_zone_count_ = zone_count;
    return true;
}

uint64_t Ballistics384::ComputeHash() const noexcept {
    BinaryWriter w;
    Serialize(w);
    return SplitSubHasher::HashBytes(w.Data(), SplitSubHasher::kSeedProjectiles);
}

}  // namespace iron_horizon::sim
