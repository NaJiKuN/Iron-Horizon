use wire_protocol::{CommandHeader, CommandOpcode};

use crate::combat::per_player_ghost_map::{FrozenGhostRecord, PerPlayerGhostMap};
use crate::combat::sensor_grid_4hz::SensorGrid4Hz;
use crate::pathfinding::terrain_grid::TILE_SIZE_CM;
use crate::world::economy_production::MAX_PLAYERS;
use crate::world::entity::{EntityState, NEUTRAL_OWNER_SLOT};
use crate::world::sparse_set::{INVALID_ENTITY_ID, SparseSet};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum VisibilityGateVerdict {
    /// Non-targeted command or target is allied/live-visible (`Visual | Radar`).
    AllowedLive(CommandHeader),
    /// `AttackEntity` targeted an unvisible enemy structure that has a `FrozenGhostRecord` in
    /// `PerPlayerGhostMap` -> rewritten deterministically to `AttackGhostFootprint` without
    /// inspecting whether the live structure still exists in Fog-of-War (`0` fog info leak!).
    RewrittenToGhostFootprint {
        rewritten: CommandHeader,
        ghost: FrozenGhostRecord,
    },
    /// `AttackEntity` or forged `AttackGhostFootprint` targeted an unvisible mobile unit or
    /// unscouted entity with no `FrozenGhostRecord` -> rejected deterministically as `NoOp`.
    RejectedAsNoOp(CommandHeader),
}

impl VisibilityGateVerdict {
    pub const fn header(self) -> CommandHeader {
        match self {
            Self::AllowedLive(h) => h,
            Self::RewrittenToGhostFootprint { rewritten, .. } => rewritten,
            Self::RejectedAsNoOp(h) => h,
        }
    }
}

/// Deterministic Fog-of-War Command Gate (`SPEC.md` §7 / `prompts/M02_core_combat_economy_sensors.md`).
///
/// Rules:
/// 1. `CommandOpcode::AttackEntity (3)`:
///    - Own/allied entities are never valid attack targets -> `NoOp`.
///    - If `target_entity_id` is currently live-visible to `player_slot` via `(Visual | Radar)`
///      (accounting for stealth reveal & `2`-tier power radar cutoff) AND alive, passes `AttackEntity` through.
///    - Otherwise (target is NOT live-visible in `(Visual | Radar)`): consults **ONLY** `PerPlayerGhostMap`
///      (NEVER branching on whether `entities.get(target_entity_id)` was secretly sold or destroyed in Fog-of-War!).
///      * If `PerPlayerGhostMap` holds an active `FrozenGhostRecord` for `target_entity_id` (or target tile),
///        rewrites the command into `CommandOpcode::AttackGhostFootprint (4)` aimed at the frozen footprint center.
///      * Otherwise rewrites the command into `CommandOpcode::NoOp (0)`.
/// 2. `CommandOpcode::AttackGhostFootprint (4)`:
///    - Validates that `player_slot` holds an active `FrozenGhostRecord` matching `target_entity_id` (or target tile);
///      if already live-visible in `(Visual | Radar)`, upgrades immediately to `CommandOpcode::AttackEntity (3)`;
///      if neither live-visible nor backed by a `FrozenGhostRecord`, rejects as `NoOp` so crafted wire packets
///      cannot probe unscouted fog tiles.
pub fn gate_player_command(
    hdr: CommandHeader,
    player_teams: &[u8; 8],
    sensors: &SensorGrid4Hz,
    ghost_map: &PerPlayerGhostMap,
    entities: &SparseSet<EntityState>,
) -> VisibilityGateVerdict {
    let slot = hdr.player_slot;
    if (slot as u32) >= MAX_PLAYERS {
        return VisibilityGateVerdict::RejectedAsNoOp(make_noop_header(hdr));
    }
    let issuer_team = player_teams[slot as usize];

    match hdr.opcode {
        CommandOpcode::AttackEntity => {
            if hdr.target_entity_id == INVALID_ENTITY_ID {
                return VisibilityGateVerdict::RejectedAsNoOp(make_noop_header(hdr));
            }

            // Live visibility check: ONLY inspect `entities` if `sensors` already grants `(Visual | Radar)`!
            if sensors.is_entity_visible_visual_or_radar(slot, hdr.target_entity_id)
                && let Some(live_target) = entities.get(hdr.target_entity_id)
                && live_target.hp_current > 0
            {
                if live_target.owner_slot != NEUTRAL_OWNER_SLOT
                    && (live_target.owner_slot == slot || live_target.team_id == issuer_team)
                {
                    return VisibilityGateVerdict::RejectedAsNoOp(make_noop_header(hdr));
                }
                return VisibilityGateVerdict::AllowedLive(hdr);
            }

            // Target is NOT live-visible in `(Visual | Radar)`: check ONLY `PerPlayerGhostMap`!
            if let Some(ghost) = resolve_player_ghost_for_header(slot, hdr, ghost_map) {
                let mut rewritten = hdr;
                rewritten.opcode = CommandOpcode::AttackGhostFootprint;
                rewritten.target_entity_id = ghost.entity_id;
                rewritten.target_x_cm = ghost.pos_x_cm;
                rewritten.target_y_cm = ghost.pos_y_cm;
                return VisibilityGateVerdict::RewrittenToGhostFootprint { rewritten, ghost };
            }

            VisibilityGateVerdict::RejectedAsNoOp(make_noop_header(hdr))
        }
        CommandOpcode::AttackGhostFootprint => {
            if hdr.target_entity_id != INVALID_ENTITY_ID
                && sensors.is_entity_visible_visual_or_radar(slot, hdr.target_entity_id)
                && let Some(live_target) = entities.get(hdr.target_entity_id)
                && live_target.hp_current > 0
                && (live_target.owner_slot == NEUTRAL_OWNER_SLOT
                    || (live_target.owner_slot != slot && live_target.team_id != issuer_team))
            {
                let mut upgraded = hdr;
                upgraded.opcode = CommandOpcode::AttackEntity;
                upgraded.target_x_cm = live_target.pos_x_cm;
                upgraded.target_y_cm = live_target.pos_y_cm;
                return VisibilityGateVerdict::AllowedLive(upgraded);
            }

            if let Some(ghost) = resolve_player_ghost_for_header(slot, hdr, ghost_map) {
                let mut canonical = hdr;
                canonical.opcode = CommandOpcode::AttackGhostFootprint;
                canonical.target_entity_id = ghost.entity_id;
                canonical.target_x_cm = ghost.pos_x_cm;
                canonical.target_y_cm = ghost.pos_y_cm;
                return VisibilityGateVerdict::RewrittenToGhostFootprint {
                    rewritten: canonical,
                    ghost,
                };
            }

            VisibilityGateVerdict::RejectedAsNoOp(make_noop_header(hdr))
        }
        _ => VisibilityGateVerdict::AllowedLive(hdr),
    }
}

/// Applies a gated `AttackEntity` or `AttackGhostFootprint` order onto the selected owned units (`0` heap allocations).
pub fn apply_gated_attack_order_to_selection(
    gated_hdr: CommandHeader,
    selected_unit_ids: &[u32],
    entities: &mut SparseSet<EntityState>,
) -> u32 {
    let sel_len = selected_unit_ids.len() as u32;
    let mut applied: u32 = 0;
    match gated_hdr.opcode {
        CommandOpcode::AttackEntity => {
            let mut i: u32 = 0;
            while i < sel_len {
                let uid = selected_unit_ids[i as usize];
                if let Some(unit) = entities.get_mut(uid)
                    && unit.hp_current > 0
                    && unit.owner_slot == gated_hdr.player_slot
                {
                    unit.explicit_target_entity_id = gated_hdr.target_entity_id;
                    unit.ghost_target_entity_id = INVALID_ENTITY_ID;
                    unit.ghost_target_x_cm = 0;
                    unit.ghost_target_y_cm = 0;
                    applied += 1;
                }
                i += 1;
            }
        }
        CommandOpcode::AttackGhostFootprint => {
            let mut i: u32 = 0;
            while i < sel_len {
                let uid = selected_unit_ids[i as usize];
                if let Some(unit) = entities.get_mut(uid)
                    && unit.hp_current > 0
                    && unit.owner_slot == gated_hdr.player_slot
                {
                    // March toward frozen footprint WITHOUT locking live weapon targeting until visibility confirms!
                    unit.explicit_target_entity_id = INVALID_ENTITY_ID;
                    unit.ghost_target_entity_id = gated_hdr.target_entity_id;
                    unit.ghost_target_x_cm = gated_hdr.target_x_cm;
                    unit.ghost_target_y_cm = gated_hdr.target_y_cm;
                    applied += 1;
                }
                i += 1;
            }
        }
        CommandOpcode::Stop | CommandOpcode::Move | CommandOpcode::AttackMove => {
            let mut i: u32 = 0;
            while i < sel_len {
                let uid = selected_unit_ids[i as usize];
                if let Some(unit) = entities.get_mut(uid)
                    && unit.hp_current > 0
                    && unit.owner_slot == gated_hdr.player_slot
                {
                    unit.explicit_target_entity_id = INVALID_ENTITY_ID;
                    unit.ghost_target_entity_id = INVALID_ENTITY_ID;
                    applied += 1;
                }
                i += 1;
            }
        }
        _ => {}
    }
    applied
}

/// Reconciles active `AttackGhostFootprint` unit orders each tick (`0` heap allocations):
/// - Upgrades `ghost_target_entity_id` to live `explicit_target_entity_id` **only** once `(Visual | Radar)`
///   confirms the live target still exists.
/// - Clears `ghost_target_entity_id` once live `Visual` re-observes the footprint and `PerPlayerGhostMap`
///   has removed the stale ghost (e.g., structure was sold or destroyed in Fog-of-War).
/// - Also drops live `explicit_target_entity_id` if the target leaves `(Visual | Radar)` (converting back
///   to `ghost_target_entity_id` if a `FrozenGhostRecord` exists, or clearing lock if mobile unit cloaked/fled).
pub fn step_visibility_target_locks(
    sensors: &SensorGrid4Hz,
    ghost_map: &PerPlayerGhostMap,
    entities: &mut SparseSet<EntityState>,
) {
    let count = entities.len();
    let mut idx: u32 = 0;
    while idx < count {
        let uid = entities.ids_slice()[idx as usize];
        let (owner_slot, explicit_tid, ghost_tid, hp) = {
            let u = &entities.as_slice()[idx as usize];
            (
                u.owner_slot,
                u.explicit_target_entity_id,
                u.ghost_target_entity_id,
                u.hp_current,
            )
        };
        if hp <= 0 || (owner_slot as u32) >= MAX_PLAYERS {
            idx += 1;
            continue;
        }

        if explicit_tid != INVALID_ENTITY_ID {
            let still_live_visible = sensors
                .is_entity_visible_visual_or_radar(owner_slot, explicit_tid)
                && entities.get(explicit_tid).is_some_and(|t| t.hp_current > 0);
            if !still_live_visible {
                let fallback_ghost = ghost_map.find_ghost_by_entity_id(owner_slot, explicit_tid);
                if let Some(u_mut) = entities.get_mut(uid) {
                    u_mut.explicit_target_entity_id = INVALID_ENTITY_ID;
                    if let Some(g) = fallback_ghost {
                        u_mut.ghost_target_entity_id = g.entity_id;
                        u_mut.ghost_target_x_cm = g.pos_x_cm;
                        u_mut.ghost_target_y_cm = g.pos_y_cm;
                    }
                }
            }
        } else if ghost_tid != INVALID_ENTITY_ID {
            if sensors.is_entity_visible_visual_or_radar(owner_slot, ghost_tid)
                && entities.get(ghost_tid).is_some_and(|t| t.hp_current > 0)
            {
                if let Some(u_mut) = entities.get_mut(uid) {
                    u_mut.explicit_target_entity_id = ghost_tid;
                    u_mut.ghost_target_entity_id = INVALID_ENTITY_ID;
                    u_mut.ghost_target_x_cm = 0;
                    u_mut.ghost_target_y_cm = 0;
                }
            } else if ghost_map
                .find_ghost_by_entity_id(owner_slot, ghost_tid)
                .is_none()
                && let Some(u_mut) = entities.get_mut(uid)
            {
                // Live Visual observed the empty footprint and cleared the ghost -> stop marching!
                u_mut.ghost_target_entity_id = INVALID_ENTITY_ID;
                u_mut.ghost_target_x_cm = 0;
                u_mut.ghost_target_y_cm = 0;
            }
        }

        idx += 1;
    }
}

fn resolve_player_ghost_for_header(
    player_slot: u8,
    hdr: CommandHeader,
    ghost_map: &PerPlayerGhostMap,
) -> Option<FrozenGhostRecord> {
    if let Some(g) = ghost_map.find_ghost_by_entity_id(player_slot, hdr.target_entity_id) {
        return Some(g);
    }
    if hdr.target_x_cm >= 0 && hdr.target_y_cm >= 0 {
        let tx = (hdr.target_x_cm / TILE_SIZE_CM) as u16;
        let ty = (hdr.target_y_cm / TILE_SIZE_CM) as u16;
        if let Some(g) = ghost_map.find_ghost_at_tile(player_slot, tx, ty) {
            return Some(g);
        }
    }
    None
}

const fn make_noop_header(mut hdr: CommandHeader) -> CommandHeader {
    hdr.opcode = CommandOpcode::NoOp;
    hdr.target_entity_id = INVALID_ENTITY_ID;
    hdr
}
