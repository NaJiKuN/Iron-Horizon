#pragma once

#include <cstdint>

#include "iron_horizon/data/faction_registry.hpp"
#include "iron_horizon/world/entity.hpp"
#include "iron_horizon/world/sparse_set.hpp"

namespace iron_horizon::sim {

// 4-Pad 5-State Airfield FSM + Altitude AA Targeting Matrix + OrphanLoiter safety.
class AirfieldFsm {
public:
    static constexpr uint16_t kTakeoffTicks = 20U;
    static constexpr uint16_t kRearmTicksPerShot = 40U;
    static constexpr int32_t kHighAltCruiseZCm = 1200;
    static constexpr int32_t kLowAltCruiseZCm = 550;

    // Enforces Altitude AA Matrix:
    // - AutoCannon_CIWS / Point-Defense targets LowAlt hulls & intercepts HighAlt ordnance,
    //   NEVER targets HighAlt jet hulls.
    // - Flak_SAM_AA targets BOTH LowAlt and HighAlt airframes.
    static bool CanWeaponTargetAltitude(const WeaponDef& weapon,
                                        AltitudeLayer target_alt) noexcept;

    // Attempts to bind an aircraft to a free pad on an owned completed Airfield.
    static bool BindToFreePad(Entity& aircraft, SparseSet<Entity>& entities,
                              const FactionRegistry& registry) noexcept;

    // Called when an Airfield structure is destroyed or sold:
    // auto-rebinds airborne jets to another free pad, or transitions them to OrphanLoiter
    // orbiting safely over the nearest owned friendly structure.
    static void OnAirfieldDestroyed(uint32_t airfield_id, uint8_t owner_slot,
                                    SparseSet<Entity>& entities,
                                    const FactionRegistry& registry) noexcept;

    // Releases pad reservation when an aircraft dies.
    static void OnAircraftDestroyed(const Entity& aircraft, SparseSet<Entity>& entities) noexcept;

    // Steps all HighAlt / Airfield-bound aircraft through Parked/Takeoff/Sortie/Returning/OrphanLoiter.
    static void StepAll(uint32_t current_tick, SparseSet<Entity>& entities,
                        const FactionRegistry& registry) noexcept;

private:
    static FixedVec2 FindNearestFriendlyStructurePos(uint8_t owner_slot, FixedVec2 from_pos,
                                                     uint32_t exclude_id,
                                                     const SparseSet<Entity>& entities) noexcept;
};

}  // namespace iron_horizon::sim
