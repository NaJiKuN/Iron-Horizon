#pragma once

#include <cstdint>

#include "iron_horizon/combat/per_player_ghost_map.hpp"
#include "iron_horizon/combat/sensor_grid_4hz.hpp"
#include "iron_horizon/data/faction_registry.hpp"
#include "iron_horizon/serialization/lockstep_wire.hpp"
#include "iron_horizon/world/entity.hpp"
#include "iron_horizon/world/sparse_set.hpp"

namespace iron_horizon::sim {

// Result of evaluating a LockstepCommandView against player visibility rules.
// Enforces P0 anti-maphack invariant:
// - AttackEntity targeting an entity outside (Visual | Radar) is rejected strictly as NoOp.
// - AttackGhostFootprint validates solely against PerPlayerGhostMap (zero live-existence leak!).
struct GatedCommand {
    CommandHeader hdr{};
    bool rejected_to_noop{false};
};

class VisibilityCommandGate {
public:
    static GatedCommand Filter(const LockstepCommandView& cmd, const SparseSet<Entity>& entities,
                               const SensorGrid4Hz& sensors, const PerPlayerGhostMap& ghosts,
                               const FactionRegistry& registry,
                               uint8_t global_revealed_player_mask) noexcept;
};

}  // namespace iron_horizon::sim
