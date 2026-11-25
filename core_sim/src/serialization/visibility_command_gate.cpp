#include "iron_horizon/serialization/visibility_command_gate.hpp"

namespace iron_horizon::sim {

GatedCommand VisibilityCommandGate::Filter(const LockstepCommandView& cmd,
                                           const SparseSet<Entity>& entities,
                                           const SensorGrid4Hz& sensors,
                                           const PerPlayerGhostMap& ghosts,
                                           const FactionRegistry& registry,
                                           uint8_t global_revealed_player_mask) noexcept {
    GatedCommand out{};
    out.hdr = cmd.hdr;

    if (cmd.hdr.player_slot >= kMaxPlayers) {
        out.hdr.opcode = CommandOpcode::NoOp;
        out.rejected_to_noop = true;
        return out;
    }

    if (cmd.hdr.opcode == CommandOpcode::AttackEntity) {
        const Entity* target = entities.Find(cmd.hdr.target_entity_id);
        if (target == nullptr || !target->alive) {
            // If player clicked a known FrozenGhost by ID, route cleanly to AttackGhostFootprint
            // without leaking whether the live structure still exists!
            const FrozenGhost* ghost =
                ghosts.FindGhostById(cmd.hdr.player_slot, cmd.hdr.target_entity_id);
            if (ghost != nullptr) {
                out.hdr.opcode = CommandOpcode::AttackGhostFootprint;
                out.hdr.target_entity_id = 0U;
                out.hdr.target_x_cm = ghost->pos_x_cm;
                out.hdr.target_y_cm = ghost->pos_y_cm;
                return out;
            }
            out.hdr.opcode = CommandOpcode::NoOp;
            out.rejected_to_noop = true;
            return out;
        }

        if (target->owner_slot == cmd.hdr.player_slot) {
            // Own entities are always visible (allow force-fire only if explicitly intended).
            return out;
        }

        const VisibilityLevel vis = sensors.QueryEntityVisibility(
            cmd.hdr.player_slot, *target, entities, registry, global_revealed_player_mask);
        if (vis == VisibilityLevel::Hidden) {
            // If this hidden entity is a previously scouted FrozenGhost structure, route to
            // AttackGhostFootprint using ONLY the frozen ghost coordinates (zero live leak!).
            const FrozenGhost* ghost =
                ghosts.FindGhostById(cmd.hdr.player_slot, cmd.hdr.target_entity_id);
            if (ghost != nullptr) {
                out.hdr.opcode = CommandOpcode::AttackGhostFootprint;
                out.hdr.target_entity_id = 0U;
                out.hdr.target_x_cm = ghost->pos_x_cm;
                out.hdr.target_y_cm = ghost->pos_y_cm;
                return out;
            }
            out.hdr.opcode = CommandOpcode::NoOp;
            out.rejected_to_noop = true;
            return out;
        }
        return out;
    }

    if (cmd.hdr.opcode == CommandOpcode::AttackGhostFootprint) {
        // Validate strictly against player's own FrozenGhost map (or explored tile) — NEVER query
        // live enemy entity state here so zero FoW information leaks if the building was sold!
        const FrozenGhost* ghost =
            ghosts.FindGhostNear(cmd.hdr.player_slot, cmd.hdr.target_x_cm, cmd.hdr.target_y_cm);
        if (ghost != nullptr) {
            out.hdr.target_entity_id = 0U;
            out.hdr.target_x_cm = ghost->pos_x_cm;
            out.hdr.target_y_cm = ghost->pos_y_cm;
            return out;
        }
        const TileCoord tc = TerrainGrid::WorldToTile(
            {Fixed64::FromCm(cmd.hdr.target_x_cm), Fixed64::FromCm(cmd.hdr.target_y_cm)});
        if (!sensors.IsTileExplored(cmd.hdr.player_slot, tc.x, tc.y)) {
            out.hdr.opcode = CommandOpcode::NoOp;
            out.rejected_to_noop = true;
        }
        out.hdr.target_entity_id = 0U;
        return out;
    }

    return out;
}

}  // namespace iron_horizon::sim
