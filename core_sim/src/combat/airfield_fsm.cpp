#include "iron_horizon/combat/airfield_fsm.hpp"

#include <algorithm>

#include "iron_horizon/math/lut_trig.hpp"

namespace iron_horizon::sim {

bool AirfieldFsm::CanWeaponTargetAltitude(const WeaponDef& weapon,
                                          AltitudeLayer target_alt) noexcept {
    switch (target_alt) {
        case AltitudeLayer::Ground:
        case AltitudeLayer::Naval:
            return weapon.can_target_ground;
        case AltitudeLayer::LowAlt:
            return weapon.can_target_low_air;
        case AltitudeLayer::HighAlt:
            // Strict P0 rule: AutoCannon_CIWS intercepts HighAlt ordnance ONLY, never HighAlt airframes.
            if (weapon.damage_type == DamageType::AutoCannonCiws) {
                return false;
            }
            return weapon.can_target_high_air;
    }
    return false;
}

bool AirfieldFsm::BindToFreePad(Entity& aircraft, SparseSet<Entity>& entities,
                                const FactionRegistry& registry) noexcept {
    Entity* best_field = nullptr;
    uint8_t best_pad = 0xFFU;
    Fixed64 best_d2 = Fixed64::FromRaw(Fixed64::kMaxRaw);

    for (Entity& e : entities.Dense()) {
        if (!e.alive || !e.is_structure || e.scaffold_active || e.owner_slot != aircraft.owner_slot) {
            continue;
        }
        const EntityDef* def = registry.FindEntity(e.def_hash);
        if (def == nullptr || !def->is_airfield || def->airfield_pads == 0U) {
            continue;
        }
        const uint8_t pad_cap = std::min<uint8_t>(def->airfield_pads, 4U);
        for (uint8_t p = 0; p < pad_cap; ++p) {
            if (e.airfield_pad_occupants[p] == 0U) {
                const Fixed64 d2 = FixedVec2::DistSq(aircraft.pos, e.pos);
                if (best_field == nullptr || d2 < best_d2) {
                    best_d2 = d2;
                    best_field = &e;
                    best_pad = p;
                }
                break;
            }
        }
    }

    if (best_field == nullptr) {
        return false;
    }

    best_field->airfield_pad_occupants[best_pad] = aircraft.entity_id;
    aircraft.airfield_home_id = best_field->entity_id;
    aircraft.airfield_pad_index = best_pad;
    return true;
}

FixedVec2 AirfieldFsm::FindNearestFriendlyStructurePos(uint8_t owner_slot, FixedVec2 from_pos,
                                                       uint32_t exclude_id,
                                                       const SparseSet<Entity>& entities) noexcept {
    FixedVec2 best_pos = from_pos;
    Fixed64 best_d2 = Fixed64::FromRaw(Fixed64::kMaxRaw);
    bool found = false;

    for (const Entity& e : entities.Dense()) {
        if (!e.alive || !e.is_structure || e.owner_slot != owner_slot || e.entity_id == exclude_id) {
            continue;
        }
        const Fixed64 d2 = FixedVec2::DistSq(from_pos, e.pos);
        if (!found || d2 < best_d2) {
            best_d2 = d2;
            best_pos = e.pos;
            found = true;
        }
    }
    return best_pos;
}

void AirfieldFsm::OnAirfieldDestroyed(uint32_t airfield_id, uint8_t owner_slot,
                                      SparseSet<Entity>& entities,
                                      const FactionRegistry& registry) noexcept {
    for (Entity& e : entities.Dense()) {
        if (!e.alive || e.owner_slot != owner_slot || e.airfield_home_id != airfield_id) {
            continue;
        }
        e.airfield_home_id = 0U;
        e.airfield_pad_index = 0xFFU;

        // Try immediate auto-rebind to another owned Airfield with a free pad.
        if (BindToFreePad(e, entities, registry)) {
            if (e.airfield_state == AirfieldUnitState::Parked) {
                // Take off cleanly toward new home pad.
                e.airfield_state = AirfieldUnitState::Returning;
                e.pos_z_cm = kHighAltCruiseZCm;
            }
            continue;
        }

        // No free pad exists: transition safely to OrphanLoiter over nearest owned friendly structure!
        e.airfield_state = AirfieldUnitState::OrphanLoiter;
        e.pos_z_cm = kHighAltCruiseZCm;
        e.loiter_anchor = FindNearestFriendlyStructurePos(owner_slot, e.pos, airfield_id, entities);
        e.has_goal = true;
        e.goal_pos = e.loiter_anchor;
        e.goal_tile = TerrainGrid::WorldToTile(e.loiter_anchor);
    }
}

void AirfieldFsm::OnAircraftDestroyed(const Entity& aircraft,
                                      SparseSet<Entity>& entities) noexcept {
    if (aircraft.airfield_home_id == 0U || aircraft.airfield_pad_index >= 4U) {
        return;
    }
    Entity* field = entities.Find(aircraft.airfield_home_id);
    if (field != nullptr &&
        field->airfield_pad_occupants[aircraft.airfield_pad_index] == aircraft.entity_id) {
        field->airfield_pad_occupants[aircraft.airfield_pad_index] = 0U;
    }
}

void AirfieldFsm::StepAll(uint32_t current_tick, SparseSet<Entity>& entities,
                          const FactionRegistry& registry) noexcept {
    constexpr Fixed64 kDt = Fixed64::FromRatio(1, 20);
    constexpr Fixed64 kLandDistSq = Fixed64::FromMeters(9);  // 3.0m

    for (Entity& e : entities.Dense()) {
        if (!e.alive || e.is_structure || e.altitude_layer != AltitudeLayer::HighAlt) {
            continue;
        }
        const EntityDef* def = registry.FindEntity(e.def_hash);
        if (def == nullptr) {
            continue;
        }

        const uint8_t max_ammo = (def->weapon_count > 0U) ? def->weapons[0].ammo_capacity : 0U;

        // Verify bound home airfield still exists.
        Entity* home = (e.airfield_home_id != 0U) ? entities.Find(e.airfield_home_id) : nullptr;
        if (home == nullptr || !home->alive || home->owner_slot != e.owner_slot) {
            if (e.airfield_state != AirfieldUnitState::OrphanLoiter) {
                OnAirfieldDestroyed(e.airfield_home_id, e.owner_slot, entities, registry);
                home = (e.airfield_home_id != 0U) ? entities.Find(e.airfield_home_id) : nullptr;
            }
        }

        switch (e.airfield_state) {
            case AirfieldUnitState::None: {
                if (BindToFreePad(e, entities, registry)) {
                    e.airfield_state = AirfieldUnitState::Sortie;
                } else {
                    e.airfield_state = AirfieldUnitState::OrphanLoiter;
                    e.loiter_anchor =
                        FindNearestFriendlyStructurePos(e.owner_slot, e.pos, 0U, entities);
                }
                e.pos_z_cm = kHighAltCruiseZCm;
                break;
            }

            case AirfieldUnitState::Parked: {
                e.pos_z_cm = 0;
                e.vel = FixedVec2::Zero();
                // Rearm ammo and repair HP on pad (cannot rearm/repair in OrphanLoiter!).
                if (max_ammo > 0U && e.ammo[0] < max_ammo) {
                    ++e.airfield_timer_ticks;
                    if (e.airfield_timer_ticks >= kRearmTicksPerShot) {
                        e.airfield_timer_ticks = 0U;
                        ++e.ammo[0];
                    }
                }
                if (e.hp < e.max_hp && (current_tick % 5U) == 0U) {
                    e.hp = std::min(e.max_hp, e.hp + std::max<int32_t>(1, e.max_hp / 40));
                }
                // Launch if ordered to move/attack and has ammo (or unlimited ammo).
                if ((e.has_goal || e.target_entity_id != 0U || e.attack_ground_active) &&
                    (max_ammo == 0U || e.ammo[0] > 0U)) {
                    e.airfield_state = AirfieldUnitState::Takeoff;
                    e.airfield_timer_ticks = kTakeoffTicks;
                }
                break;
            }

            case AirfieldUnitState::Takeoff: {
                if (e.airfield_timer_ticks > 0U) {
                    --e.airfield_timer_ticks;
                }
                const int32_t progress = static_cast<int32_t>(kTakeoffTicks - e.airfield_timer_ticks);
                e.pos_z_cm = (kHighAltCruiseZCm * progress) / static_cast<int32_t>(kTakeoffTicks);
                if (e.airfield_timer_ticks == 0U) {
                    e.airfield_state = AirfieldUnitState::Sortie;
                    e.pos_z_cm = kHighAltCruiseZCm;
                }
                break;
            }

            case AirfieldUnitState::Sortie: {
                e.pos_z_cm = kHighAltCruiseZCm;
                // Auto-RTB immediately when finite ordnance is expended.
                if (max_ammo > 0U && e.ammo[0] == 0U) {
                    if (home != nullptr) {
                        e.airfield_state = AirfieldUnitState::Returning;
                        e.target_entity_id = 0U;
                        e.attack_ground_active = false;
                        e.has_goal = true;
                        e.goal_pos = home->pos;
                        e.goal_tile = TerrainGrid::WorldToTile(home->pos);
                    } else {
                        e.airfield_state = AirfieldUnitState::OrphanLoiter;
                        e.loiter_anchor =
                            FindNearestFriendlyStructurePos(e.owner_slot, e.pos, 0U, entities);
                    }
                } else if (e.has_goal) {
                    const FixedVec2 diff = e.goal_pos - e.pos;
                    const Fixed64 d2 = diff.LengthSq();
                    if (d2 > Fixed64::FromMeters(4)) {
                        const FixedVec2 dir = diff.Normalized();
                        e.vel = dir * e.max_speed;
                        e.pos = e.pos + e.vel * kDt;
                        e.hull_yaw_cdeg = LutTrig::Atan2Cdeg(dir.y, dir.x);
                    } else {
                        // Orbit gently around waypoint at cruise altitude.
                        const int32_t angle =
                            static_cast<int32_t>((current_tick * 450U + e.entity_id * 1800U) % 36000U);
                        const FixedVec2 orbit =
                            e.goal_pos + LutTrig::UnitDirCdeg(angle) * Fixed64::FromMeters(4);
                        const FixedVec2 dir = (orbit - e.pos).Normalized();
                        e.vel = dir * (e.max_speed * Fixed64::FromBps(6000));
                        e.pos = e.pos + e.vel * kDt;
                        e.hull_yaw_cdeg = LutTrig::Atan2Cdeg(dir.y, dir.x);
                    }
                }
                break;
            }

            case AirfieldUnitState::Returning: {
                e.pos_z_cm = kHighAltCruiseZCm;
                if (home == nullptr) {
                    e.airfield_state = AirfieldUnitState::OrphanLoiter;
                    e.loiter_anchor =
                        FindNearestFriendlyStructurePos(e.owner_slot, e.pos, 0U, entities);
                    break;
                }
                const FixedVec2 diff = home->pos - e.pos;
                if (diff.LengthSq() <= kLandDistSq) {
                    e.pos = home->pos;
                    e.vel = FixedVec2::Zero();
                    e.pos_z_cm = 0;
                    e.has_goal = false;
                    e.airfield_state = AirfieldUnitState::Parked;
                    e.airfield_timer_ticks = 0U;
                } else {
                    const FixedVec2 dir = diff.Normalized();
                    e.vel = dir * e.max_speed;
                    e.pos = e.pos + e.vel * kDt;
                    e.hull_yaw_cdeg = LutTrig::Atan2Cdeg(dir.y, dir.x);
                }
                break;
            }

            case AirfieldUnitState::OrphanLoiter: {
                e.pos_z_cm = kHighAltCruiseZCm;
                // Periodically check if a new owned Airfield with a free pad became available.
                if ((current_tick % 10U) == 0U && BindToFreePad(e, entities, registry)) {
                    const Entity* new_home = entities.Find(e.airfield_home_id);
                    e.airfield_state = AirfieldUnitState::Returning;
                    if (new_home != nullptr) {
                        e.has_goal = true;
                        e.goal_pos = new_home->pos;
                        e.goal_tile = TerrainGrid::WorldToTile(new_home->pos);
                    }
                    break;
                }

                // Refresh loiter anchor to nearest alive friendly structure every 20 ticks.
                if ((current_tick % 20U) == 0U) {
                    e.loiter_anchor =
                        FindNearestFriendlyStructurePos(e.owner_slot, e.pos, 0U, entities);
                }

                // Orbit safely around loiter_anchor (radius 6m) — zero fatal fuel crash, no reload/repair.
                const int32_t orbit_angle =
                    static_cast<int32_t>((current_tick * 400U + e.entity_id * 2700U) % 36000U);
                const FixedVec2 orbit_pt =
                    e.loiter_anchor + LutTrig::UnitDirCdeg(orbit_angle) * Fixed64::FromMeters(6);
                const FixedVec2 dir = (orbit_pt - e.pos).Normalized();
                e.vel = dir * (e.max_speed * Fixed64::FromBps(6500));
                e.pos = e.pos + e.vel * kDt;
                e.hull_yaw_cdeg = LutTrig::Atan2Cdeg(dir.y, dir.x);
                break;
            }
        }
    }
}

}  // namespace iron_horizon::sim
