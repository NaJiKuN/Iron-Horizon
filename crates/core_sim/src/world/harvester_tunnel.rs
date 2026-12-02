use alloc::vec;
use alloc::vec::Vec;

use crate::data::balance_matrix::ArmorClass;
use crate::data::socket_tables::{OffsetCm3, SocketTables};
use crate::pathfinding::terrain_grid::{TILE_SIZE_CM, TerrainGrid};
use crate::pathfinding::tile_packed::NavDomain;
use crate::serialization::codec::DeterministicXxh64;
use crate::serialization::lz4_snapshot::{SnapshotError, SnapshotReader, SnapshotWriter};
use crate::world::entity::{EntityKind, EntityState, EntityStatusFlags};
use crate::world::sparse_set::{INVALID_ENTITY_ID, SparseSet};

pub const MAX_TRACKED_REFINERIES: u32 = 32;
pub const MAX_REFINERY_FIFO_WAITERS: u32 = 8;
pub const MAX_TRACKED_SUPPLY_NODES: u32 = 32;
pub const MAX_TRACKED_HARVESTERS: u32 = 64;
pub const MAX_TUNNEL_POCKET_UNITS: u32 = 16;
pub const MAX_TRACKED_TUNNEL_HUBS: u32 = 32;
pub const MAX_BRIDGE_REPAIR_JOBS: u32 = 16;
pub const BRIDGE_REPAIR_COST_CREDITS: i32 = 500;
pub const BRIDGE_REPAIR_DURATION_TICKS: u16 = 240; // 12s at 20 Hz

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum HarvesterPhase {
    #[default]
    Idle = 0,
    MovingToSupply = 1,
    Gathering = 2,
    MovingToRefineryStaging = 3,
    WaitingInRefineryFifo = 4,
    ApproachingDockBay = 5,
    UnloadingInBay = 6,
    ExitingApron = 7,
}

impl HarvesterPhase {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Idle),
            1 => Some(Self::MovingToSupply),
            2 => Some(Self::Gathering),
            3 => Some(Self::MovingToRefineryStaging),
            4 => Some(Self::WaitingInRefineryFifo),
            5 => Some(Self::ApproachingDockBay),
            6 => Some(Self::UnloadingInBay),
            7 => Some(Self::ExitingApron),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct RefineryDockState {
    pub refinery_entity_id: u32,
    pub owner_slot: u8,
    pub bay_occupants: [u32; 2],
    pub fifo_waiters: [u32; 8],
    pub fifo_len: u8,
}

impl RefineryDockState {
    pub fn release_harvester(&mut self, harvester_id: u32) {
        if self.bay_occupants[0] == harvester_id {
            self.bay_occupants[0] = INVALID_ENTITY_ID;
        }
        if self.bay_occupants[1] == harvester_id {
            self.bay_occupants[1] = INVALID_ENTITY_ID;
        }
        let mut w: u32 = 0;
        let len = self.fifo_len as u32;
        while w < len {
            if self.fifo_waiters[w as usize] == harvester_id {
                let mut k = w;
                while k + 1 < len {
                    self.fifo_waiters[k as usize] = self.fifo_waiters[(k + 1) as usize];
                    k += 1;
                }
                self.fifo_waiters[(len - 1) as usize] = INVALID_ENTITY_ID;
                self.fifo_len -= 1;
                break;
            }
            w += 1;
        }
    }

    pub fn enqueue_fifo(&mut self, harvester_id: u32) -> bool {
        let mut i: u32 = 0;
        while i < (self.fifo_len as u32) {
            if self.fifo_waiters[i as usize] == harvester_id {
                return true;
            }
            i += 1;
        }
        if (self.fifo_len as u32) >= MAX_REFINERY_FIFO_WAITERS {
            return false;
        }
        self.fifo_waiters[self.fifo_len as usize] = harvester_id;
        self.fifo_len += 1;
        true
    }

    pub fn try_claim_bay(&mut self, harvester_id: u32) -> Option<u8> {
        if self.bay_occupants[0] == harvester_id {
            return Some(0);
        }
        if self.bay_occupants[1] == harvester_id {
            return Some(1);
        }
        if self.fifo_len > 0 && self.fifo_waiters[0] != harvester_id {
            return None;
        }
        let free_bay = if self.bay_occupants[0] == INVALID_ENTITY_ID {
            Some(0_u8)
        } else if self.bay_occupants[1] == INVALID_ENTITY_ID {
            Some(1_u8)
        } else {
            None
        }?;

        if self.fifo_len > 0 && self.fifo_waiters[0] == harvester_id {
            let len = self.fifo_len as u32;
            let mut k: u32 = 0;
            while k + 1 < len {
                self.fifo_waiters[k as usize] = self.fifo_waiters[(k + 1) as usize];
                k += 1;
            }
            self.fifo_waiters[(len - 1) as usize] = INVALID_ENTITY_ID;
            self.fifo_len -= 1;
        }
        self.bay_occupants[free_bay as usize] = harvester_id;
        Some(free_bay)
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SupplyNodeSlotState {
    pub node_entity_id: u32,
    pub slot_occupants: [u32; 3],
}

impl SupplyNodeSlotState {
    pub fn try_claim_slot(&mut self, harvester_id: u32) -> Option<u8> {
        let mut i: u32 = 0;
        while i < 3 {
            if self.slot_occupants[i as usize] == harvester_id {
                return Some(i as u8);
            }
            i += 1;
        }
        let mut s: u32 = 0;
        while s < 3 {
            if self.slot_occupants[s as usize] == INVALID_ENTITY_ID {
                self.slot_occupants[s as usize] = harvester_id;
                return Some(s as u8);
            }
            s += 1;
        }
        None
    }

    pub fn release_harvester(&mut self, harvester_id: u32) {
        let mut s: u32 = 0;
        while s < 3 {
            if self.slot_occupants[s as usize] == harvester_id {
                self.slot_occupants[s as usize] = INVALID_ENTITY_ID;
            }
            s += 1;
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct HarvesterAgentRecord {
    pub harvester_id: u32,
    pub owner_slot: u8,
    pub base_rvo_mass: u8,
    pub phase: HarvesterPhase,
    pub target_node_id: u32,
    pub claimed_node_slot: u8,
    pub home_refinery_id: u32,
    pub claimed_bay_index: u8,
    pub carried_credits: i32,
    pub phase_timer_ticks: u16,
    pub goal_x_cm: i32,
    pub goal_y_cm: i32,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct TunnelHubThrottleRecord {
    pub hub_entity_id: u32,
    pub owner_slot: u8,
    pub exit_cooldown_ticks: u16,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerTunnelPocket {
    pub used_weight_slots: u8,
    pub unit_count: u8,
    pub unit_ids: [u32; 16],
    pub unit_weights: [u8; 16],
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct BridgeRepairJob {
    pub active: bool,
    pub engineer_entity_id: u32,
    pub owner_slot: u8,
    pub bridge_id: u8,
    pub remaining_ticks: u16,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TunnelPlacementError {
    TooCloseToEnemyHq,
    ExceedsMaxBoreDistance,
    DisconnectedLandmassOrDeepNavalCrossing,
    NoFriendlyTunnelAnchor,
}

/// Validates `HFS` `hfs_tbm_tunnel_hub` forward placement (`SPEC.md` §4.4 & §4.6.B):
/// 1) `>= 3000 cm` (`10` tiles) from every opposing HQ/MCR,
/// 2) Shares a connected non-`Deep_Naval` landmass component (`TerrainGrid::are_tiles_on_same_landmass`)
///    with an owned `Command HQ` or completed `hfs_tbm_tunnel_hub`,
/// 3) Center-to-center distance `<= 14_400 cm` (`48` tiles) to that same landmass-connected friendly anchor.
#[allow(clippy::too_many_arguments)]
pub fn validate_hfs_tunnel_bore_placement(
    owner_slot: u8,
    owner_team_id: u8,
    target_tile_x: u16,
    target_tile_y: u16,
    tunnel_hub_proto_hash: u32,
    entities: &SparseSet<EntityState>,
    terrain: &TerrainGrid,
    sockets: &SocketTables,
) -> Result<(), TunnelPlacementError> {
    let target_center_x_cm = (target_tile_x as i32) * TILE_SIZE_CM + TILE_SIZE_CM; // 2x2 center
    let target_center_y_cm = (target_tile_y as i32) * TILE_SIZE_CM + TILE_SIZE_CM;
    let target_tile = terrain.world_cm_to_clamped_tile(target_center_x_cm, target_center_y_cm);

    let min_enemy_dist_sq = (sockets.tunnel_node.min_enemy_hq_dist_cm as i64)
        * (sockets.tunnel_node.min_enemy_hq_dist_cm as i64);
    let max_bore_dist_sq = (sockets.tunnel_node.max_bore_dist_cm as i64)
        * (sockets.tunnel_node.max_bore_dist_cm as i64);

    let slice = entities.as_slice();
    let count = slice.len() as u32;
    let mut found_friendly_anchor = false;
    let mut found_same_landmass = false;
    let mut found_within_range = false;

    let mut i: u32 = 0;
    while i < count {
        let e = &slice[i as usize];
        if e.hp_current <= 0 {
            i += 1;
            continue;
        }
        let dx = (target_center_x_cm - e.pos_x_cm) as i64;
        let dy = (target_center_y_cm - e.pos_y_cm) as i64;
        let dist_sq = dx * dx + dy * dy;

        if e.is_vital_hq_or_mcr
            && e.team_id != owner_team_id
            && e.owner_slot != 0xFF
            && dist_sq < min_enemy_dist_sq
        {
            return Err(TunnelPlacementError::TooCloseToEnemyHq);
        }

        if e.owner_slot == owner_slot {
            let is_valid_anchor = e.is_completed_structure()
                && (e.is_hq_structure || e.prototype_hash_id == tunnel_hub_proto_hash);
            if is_valid_anchor {
                found_friendly_anchor = true;
                let anchor_tile = terrain.world_cm_to_clamped_tile(e.pos_x_cm, e.pos_y_cm);
                let landmass_ok = if sockets.tunnel_node.forbid_deep_naval_crossing {
                    terrain.are_tiles_on_same_landmass(anchor_tile, target_tile)
                } else {
                    true
                };
                if landmass_ok {
                    found_same_landmass = true;
                    if dist_sq <= max_bore_dist_sq {
                        found_within_range = true;
                    }
                }
            }
        }
        i += 1;
    }

    if !found_friendly_anchor {
        return Err(TunnelPlacementError::NoFriendlyTunnelAnchor);
    }
    if !found_same_landmass {
        return Err(TunnelPlacementError::DisconnectedLandmassOrDeepNavalCrossing);
    }
    if !found_within_range {
        return Err(TunnelPlacementError::ExceedsMaxBoreDistance);
    }
    Ok(())
}

pub fn tunnel_unit_slot_weight(entity: &EntityState) -> Option<u8> {
    if entity.kind != EntityKind::Unit
        || entity.is_mcr_unit
        || matches!(entity.domain, NavDomain::Air | NavDomain::Naval)
    {
        return None;
    }
    if entity.clearance_tier >= 2 {
        Some(4) // Tier-3 Colossus
    } else if entity.armor_class == ArmorClass::HeavyArmor {
        Some(2) // MBT
    } else {
        Some(1) // Infantry & Light Vehicles
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogisticsAndTunnelArena {
    pub refineries: Vec<RefineryDockState>,
    pub refinery_count: u32,
    pub supply_nodes: Vec<SupplyNodeSlotState>,
    pub supply_node_count: u32,
    pub harvesters: Vec<HarvesterAgentRecord>,
    pub harvester_count: u32,
    pub tunnel_pockets: [PlayerTunnelPocket; 8],
    pub tunnel_hubs: Vec<TunnelHubThrottleRecord>,
    pub tunnel_hub_count: u32,
    pub bridge_repairs: [BridgeRepairJob; 16],
}

impl LogisticsAndTunnelArena {
    pub fn new() -> Self {
        Self {
            refineries: vec![RefineryDockState::default(); MAX_TRACKED_REFINERIES as usize],
            refinery_count: 0,
            supply_nodes: vec![SupplyNodeSlotState::default(); MAX_TRACKED_SUPPLY_NODES as usize],
            supply_node_count: 0,
            harvesters: vec![HarvesterAgentRecord::default(); MAX_TRACKED_HARVESTERS as usize],
            harvester_count: 0,
            tunnel_pockets: [PlayerTunnelPocket::default(); 8],
            tunnel_hubs: vec![TunnelHubThrottleRecord::default(); MAX_TRACKED_TUNNEL_HUBS as usize],
            tunnel_hub_count: 0,
            bridge_repairs: [BridgeRepairJob::default(); 16],
        }
    }

    pub fn register_refinery(&mut self, refinery_entity_id: u32, owner_slot: u8) {
        let mut i: u32 = 0;
        while i < self.refinery_count {
            if self.refineries[i as usize].refinery_entity_id == refinery_entity_id {
                self.refineries[i as usize].owner_slot = owner_slot;
                return;
            }
            i += 1;
        }
        if self.refinery_count < MAX_TRACKED_REFINERIES {
            self.refineries[self.refinery_count as usize] = RefineryDockState {
                refinery_entity_id,
                owner_slot,
                bay_occupants: [INVALID_ENTITY_ID; 2],
                fifo_waiters: [INVALID_ENTITY_ID; 8],
                fifo_len: 0,
            };
            self.refinery_count += 1;
        }
    }

    pub fn unregister_refinery(&mut self, refinery_entity_id: u32) {
        let mut i: u32 = 0;
        while i < self.refinery_count {
            if self.refineries[i as usize].refinery_entity_id == refinery_entity_id {
                let last = self.refinery_count - 1;
                let mut k = i;
                while k < last {
                    self.refineries[k as usize] = self.refineries[(k + 1) as usize];
                    k += 1;
                }
                self.refineries[last as usize] = RefineryDockState::default();
                self.refinery_count = last;
                return;
            }
            i += 1;
        }
    }

    pub fn register_supply_node(&mut self, node_entity_id: u32) {
        let mut i: u32 = 0;
        while i < self.supply_node_count {
            if self.supply_nodes[i as usize].node_entity_id == node_entity_id {
                return;
            }
            i += 1;
        }
        if self.supply_node_count < MAX_TRACKED_SUPPLY_NODES {
            self.supply_nodes[self.supply_node_count as usize] = SupplyNodeSlotState {
                node_entity_id,
                slot_occupants: [INVALID_ENTITY_ID; 3],
            };
            self.supply_node_count += 1;
        }
    }

    pub fn register_harvester(
        &mut self,
        harvester_id: u32,
        owner_slot: u8,
        base_rvo_mass: u8,
        preferred_refinery_id: u32,
    ) {
        let mut i: u32 = 0;
        while i < self.harvester_count {
            if self.harvesters[i as usize].harvester_id == harvester_id {
                return;
            }
            i += 1;
        }
        if self.harvester_count < MAX_TRACKED_HARVESTERS {
            self.harvesters[self.harvester_count as usize] = HarvesterAgentRecord {
                harvester_id,
                owner_slot,
                base_rvo_mass: base_rvo_mass.max(1),
                phase: HarvesterPhase::Idle,
                target_node_id: INVALID_ENTITY_ID,
                claimed_node_slot: 0xFF,
                home_refinery_id: preferred_refinery_id,
                claimed_bay_index: 0xFF,
                carried_credits: 0,
                phase_timer_ticks: 0,
                goal_x_cm: 0,
                goal_y_cm: 0,
            };
            self.harvester_count += 1;
        }
    }

    pub fn register_tunnel_hub(&mut self, hub_entity_id: u32, owner_slot: u8) {
        let mut i: u32 = 0;
        while i < self.tunnel_hub_count {
            if self.tunnel_hubs[i as usize].hub_entity_id == hub_entity_id {
                return;
            }
            i += 1;
        }
        if self.tunnel_hub_count < MAX_TRACKED_TUNNEL_HUBS {
            self.tunnel_hubs[self.tunnel_hub_count as usize] = TunnelHubThrottleRecord {
                hub_entity_id,
                owner_slot,
                exit_cooldown_ticks: 0,
            };
            self.tunnel_hub_count += 1;
        }
    }

    pub fn enter_tunnel_pocket(
        &mut self,
        owner_slot: u8,
        unit_id: u32,
        subterranean_logistics_active: bool,
        entities: &mut SparseSet<EntityState>,
        sockets: &SocketTables,
    ) -> bool {
        if owner_slot >= 8 {
            return false;
        }
        let max_cap: u8 = if subterranean_logistics_active {
            16
        } else {
            sockets.tunnel_node.pocket_cap
        };
        let Some(unit) = entities.get(unit_id) else {
            return false;
        };
        if unit.owner_slot != owner_slot
            || unit.hp_current <= 0
            || (unit.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) != 0
        {
            return false;
        }
        let Some(weight) = tunnel_unit_slot_weight(unit) else {
            return false;
        };
        let pocket = &mut self.tunnel_pockets[owner_slot as usize];
        let mut dup_i: u32 = 0;
        while dup_i < (pocket.unit_count as u32) {
            if pocket.unit_ids[dup_i as usize] == unit_id {
                return false;
            }
            dup_i += 1;
        }
        if (pocket.unit_count as u32) >= MAX_TUNNEL_POCKET_UNITS
            || pocket.used_weight_slots.saturating_add(weight) > max_cap
        {
            return false;
        }
        let idx = pocket.unit_count as u32;
        pocket.unit_ids[idx as usize] = unit_id;
        pocket.unit_weights[idx as usize] = weight;
        pocket.unit_count += 1;
        pocket.used_weight_slots += weight;

        if let Some(u_mut) = entities.get_mut(unit_id) {
            u_mut.status_flags |= EntityStatusFlags::GARRISONED_OR_EMBARKED;
            u_mut.status_flags &= !EntityStatusFlags::DISCONTINUOUS_TELEPORT;
        }
        true
    }

    /// Ejects `1` FIFO unit from `owner_slot`'s shared tunnel pocket at `hub_entity_id`
    /// if the hub's exit throttle (`12t`, or `8t` with `Subterranean_Logistics`) is ready,
    /// setting **`Bit5: DiscontinuousTeleport`** (`EntityStatusFlags::DISCONTINUOUS_TELEPORT`)!
    pub fn exit_one_from_tunnel_hub(
        &mut self,
        owner_slot: u8,
        hub_entity_id: u32,
        subterranean_logistics_active: bool,
        entities: &mut SparseSet<EntityState>,
        sockets: &SocketTables,
    ) -> Option<u32> {
        if owner_slot >= 8 {
            return None;
        }
        let mut hub_rec_idx: Option<u32> = None;
        let mut i: u32 = 0;
        while i < self.tunnel_hub_count {
            let r = &self.tunnel_hubs[i as usize];
            if r.hub_entity_id == hub_entity_id && r.owner_slot == owner_slot {
                if r.exit_cooldown_ticks > 0 {
                    return None;
                }
                hub_rec_idx = Some(i);
                break;
            }
            i += 1;
        }
        let h_idx = hub_rec_idx?;
        let hub_ent = *entities.get(hub_entity_id)?;
        if !hub_ent.is_completed_structure() || hub_ent.hp_current <= 0 {
            return None;
        }

        let pocket = &mut self.tunnel_pockets[owner_slot as usize];
        if pocket.unit_count == 0 {
            return None;
        }
        let ejected_id = pocket.unit_ids[0];
        let ejected_weight = pocket.unit_weights[0];
        let count = pocket.unit_count as u32;
        let mut k: u32 = 0;
        while k + 1 < count {
            pocket.unit_ids[k as usize] = pocket.unit_ids[(k + 1) as usize];
            pocket.unit_weights[k as usize] = pocket.unit_weights[(k + 1) as usize];
            k += 1;
        }
        pocket.unit_ids[(count - 1) as usize] = INVALID_ENTITY_ID;
        pocket.unit_weights[(count - 1) as usize] = 0;
        pocket.unit_count -= 1;
        pocket.used_weight_slots = pocket.used_weight_slots.saturating_sub(ejected_weight);

        let throttle = if subterranean_logistics_active {
            8
        } else {
            sockets.tunnel_node.exit_throttle_ticks
        };
        self.tunnel_hubs[h_idx as usize].exit_cooldown_ticks = throttle;

        let exit_world = sockets.tunnel_node.exit_primary_cm.to_world_cm(
            hub_ent.pos_x_cm,
            hub_ent.pos_y_cm,
            hub_ent.pos_z_cm,
            hub_ent.hull_yaw_cdeg,
        );
        if let Some(u_mut) = entities.get_mut(ejected_id) {
            u_mut.pos_x_cm = exit_world.x_cm;
            u_mut.pos_y_cm = exit_world.y_cm;
            u_mut.pos_z_cm = exit_world.z_cm;
            u_mut.status_flags &= !EntityStatusFlags::GARRISONED_OR_EMBARKED;
            u_mut.status_flags |= EntityStatusFlags::DISCONTINUOUS_TELEPORT;
        }
        Some(ejected_id)
    }

    pub fn tick_tunnel_hubs_and_bridges(
        &mut self,
        current_tick: u32,
        subterranean_logistics_mask: u8,
        entities: &mut SparseSet<EntityState>,
        terrain: &mut TerrainGrid,
    ) {
        let mut h: u32 = 0;
        while h < self.tunnel_hub_count {
            if self.tunnel_hubs[h as usize].exit_cooldown_ticks > 0 {
                self.tunnel_hubs[h as usize].exit_cooldown_ticks -= 1;
            }
            h += 1;
        }

        // Subterranean_Logistics +30 HP/s = +3 HP every 2 ticks for units inside tunnel pocket
        if current_tick.is_multiple_of(2) {
            let mut slot: u8 = 0;
            while slot < 8 {
                if (subterranean_logistics_mask & (1 << slot)) != 0 {
                    let pocket = &self.tunnel_pockets[slot as usize];
                    let mut u_i: u32 = 0;
                    while u_i < (pocket.unit_count as u32) {
                        let uid = pocket.unit_ids[u_i as usize];
                        if let Some(u) = entities.get_mut(uid)
                            && u.hp_current > 0
                        {
                            u.hp_current = (u.hp_current + 3).min(u.hp_max_effective);
                            u.recompute_squad_alive();
                        }
                        u_i += 1;
                    }
                }
                slot += 1;
            }
        }

        let mut b: u32 = 0;
        while b < MAX_BRIDGE_REPAIR_JOBS {
            if self.bridge_repairs[b as usize].active {
                let eng_id = self.bridge_repairs[b as usize].engineer_entity_id;
                let eng_alive = entities
                    .get(eng_id)
                    .is_some_and(|e| e.hp_current > 0 && e.is_engineer);
                if !eng_alive {
                    self.bridge_repairs[b as usize] = BridgeRepairJob::default();
                } else if self.bridge_repairs[b as usize].remaining_ticks <= 1 {
                    let bridge_id = self.bridge_repairs[b as usize].bridge_id;
                    let _ = terrain.set_bridge_intact(bridge_id, true, current_tick);
                    self.bridge_repairs[b as usize] = BridgeRepairJob::default();
                } else {
                    self.bridge_repairs[b as usize].remaining_ticks -= 1;
                }
            }
            b += 1;
        }
    }

    /// Steps all registered Harvesters (`0` heap allocations), advancing deterministic movement,
    /// `3`-slot Supply Node gathering (`$600` / `$750` Rich over `80t`), `2`-bay Refinery FIFO docking
    /// (`rvo_mass = 6` inside `apron_rvo_zone_cm`), and returning per-player credits deposited this tick.
    pub fn step_harvesters_tick(
        &mut self,
        entities: &mut SparseSet<EntityState>,
        terrain: &TerrainGrid,
        sockets: &SocketTables,
        out_deposited_per_player: &mut [i32; 8],
    ) {
        *out_deposited_per_player = [0; 8];
        let mut h_idx: u32 = 0;
        while h_idx < self.harvester_count {
            let mut rec = self.harvesters[h_idx as usize];
            let Some(harv_snap) = entities.get(rec.harvester_id).copied() else {
                self.release_all_claims_for(rec.harvester_id);
                rec.phase = HarvesterPhase::Idle;
                self.harvesters[h_idx as usize] = rec;
                h_idx += 1;
                continue;
            };
            if harv_snap.hp_current <= 0 {
                self.release_all_claims_for(rec.harvester_id);
                rec.phase = HarvesterPhase::Idle;
                self.harvesters[h_idx as usize] = rec;
                h_idx += 1;
                continue;
            }

            // Update RVO mass = 6 when inside home refinery apron_rvo_zone_cm
            let mut inside_apron = false;
            if let Some(ref_ent) = entities.get(rec.home_refinery_id)
                && ref_ent.is_completed_structure()
                && ref_ent.hp_current > 0
            {
                let local = OffsetCm3::new(
                    harv_snap.pos_x_cm - ref_ent.pos_x_cm,
                    harv_snap.pos_y_cm - ref_ent.pos_y_cm,
                    0,
                );
                inside_apron = sockets.refinery.apron_rvo_zone_cm.contains_local(local);
            }
            if let Some(h_mut) = entities.get_mut(rec.harvester_id) {
                h_mut.rvo_mass = if inside_apron {
                    sockets.refinery.harvester_rvo_mass
                } else {
                    rec.base_rvo_mass
                };
            }

            let step_cm = (harv_snap.effective_speed_cm_per_sec() / 20).max(15);

            match rec.phase {
                HarvesterPhase::Idle => {
                    if rec.carried_credits > 0 {
                        if let Some(ref_id) =
                            self.find_nearest_owned_refinery(rec.owner_slot, &harv_snap, entities)
                        {
                            rec.home_refinery_id = ref_id;
                            rec.phase = HarvesterPhase::MovingToRefineryStaging;
                        }
                    } else if let Some((node_id, slot_idx, slot_world)) = self
                        .find_and_claim_nearest_supply_slot(&harv_snap, entities, terrain, sockets)
                    {
                        rec.target_node_id = node_id;
                        rec.claimed_node_slot = slot_idx;
                        rec.goal_x_cm = slot_world.x_cm;
                        rec.goal_y_cm = slot_world.y_cm;
                        rec.phase = HarvesterPhase::MovingToSupply;
                    }
                }
                HarvesterPhase::MovingToSupply => {
                    let node_valid = entities
                        .get(rec.target_node_id)
                        .is_some_and(|n| n.remaining_supply_credits > 0);
                    if !node_valid {
                        self.release_supply_slot_for(rec.harvester_id);
                        rec.phase = HarvesterPhase::Idle;
                    } else if move_entity_toward(
                        entities,
                        rec.harvester_id,
                        rec.goal_x_cm,
                        rec.goal_y_cm,
                        step_cm,
                    ) {
                        rec.phase = HarvesterPhase::Gathering;
                        rec.phase_timer_ticks = sockets.refinery.gather_ticks;
                    }
                }
                HarvesterPhase::Gathering => {
                    if rec.phase_timer_ticks > 1 {
                        rec.phase_timer_ticks -= 1;
                    } else {
                        let mut gathered: i32 = 0;
                        if let Some(node_mut) = entities.get_mut(rec.target_node_id)
                            && node_mut.remaining_supply_credits > 0
                        {
                            let desired = if node_mut.is_rich_supply_node {
                                ((sockets.refinery.gather_chunk_credits as i64)
                                    * (sockets.refinery.rich_ore_bonus_bps as i64)
                                    / 10_000) as i32
                            } else {
                                sockets.refinery.gather_chunk_credits
                            };
                            gathered = desired.min(node_mut.remaining_supply_credits);
                            node_mut.remaining_supply_credits -= gathered;
                        }
                        self.release_supply_slot_for(rec.harvester_id);
                        rec.carried_credits = rec.carried_credits.saturating_add(gathered);
                        if rec.carried_credits > 0 {
                            if let Some(ref_id) = self.find_nearest_owned_refinery(
                                rec.owner_slot,
                                &harv_snap,
                                entities,
                            ) {
                                rec.home_refinery_id = ref_id;
                                if let Some(ref_ent) = entities.get(ref_id) {
                                    let stg =
                                        sockets.refinery.bays[0].queue_staging_cm.to_world_cm(
                                            ref_ent.pos_x_cm,
                                            ref_ent.pos_y_cm,
                                            ref_ent.pos_z_cm,
                                            ref_ent.hull_yaw_cdeg,
                                        );
                                    rec.goal_x_cm = stg.x_cm;
                                    rec.goal_y_cm = stg.y_cm;
                                }
                                rec.phase = HarvesterPhase::MovingToRefineryStaging;
                            } else {
                                rec.phase = HarvesterPhase::Idle;
                            }
                        } else {
                            rec.phase = HarvesterPhase::Idle;
                        }
                    }
                }
                HarvesterPhase::MovingToRefineryStaging => {
                    let Some(ref_ent) = entities.get(rec.home_refinery_id).copied() else {
                        rec.phase = HarvesterPhase::Idle;
                        self.harvesters[h_idx as usize] = rec;
                        h_idx += 1;
                        continue;
                    };
                    if !ref_ent.is_completed_structure() || ref_ent.hp_current <= 0 {
                        rec.phase = HarvesterPhase::Idle;
                    } else if move_entity_toward(
                        entities,
                        rec.harvester_id,
                        rec.goal_x_cm,
                        rec.goal_y_cm,
                        step_cm,
                    ) {
                        if let Some(r_idx) = self.refinery_index_of(rec.home_refinery_id) {
                            let _ = self.refineries[r_idx as usize].enqueue_fifo(rec.harvester_id);
                            rec.phase = HarvesterPhase::WaitingInRefineryFifo;
                        } else {
                            rec.phase = HarvesterPhase::Idle;
                        }
                    }
                }
                HarvesterPhase::WaitingInRefineryFifo => {
                    let Some(ref_ent) = entities.get(rec.home_refinery_id).copied() else {
                        self.release_refinery_for(rec.harvester_id);
                        rec.phase = HarvesterPhase::Idle;
                        self.harvesters[h_idx as usize] = rec;
                        h_idx += 1;
                        continue;
                    };
                    if let Some(r_idx) = self.refinery_index_of(rec.home_refinery_id)
                        && let Some(bay_idx) =
                            self.refineries[r_idx as usize].try_claim_bay(rec.harvester_id)
                    {
                        rec.claimed_bay_index = bay_idx;
                        let dock = sockets.refinery.bays[bay_idx as usize]
                            .dock_slot_cm
                            .to_world_cm(
                                ref_ent.pos_x_cm,
                                ref_ent.pos_y_cm,
                                ref_ent.pos_z_cm,
                                ref_ent.hull_yaw_cdeg,
                            );
                        rec.goal_x_cm = dock.x_cm;
                        rec.goal_y_cm = dock.y_cm;
                        rec.phase = HarvesterPhase::ApproachingDockBay;
                    }
                }
                HarvesterPhase::ApproachingDockBay => {
                    if move_entity_toward(
                        entities,
                        rec.harvester_id,
                        rec.goal_x_cm,
                        rec.goal_y_cm,
                        step_cm,
                    ) {
                        rec.phase = HarvesterPhase::UnloadingInBay;
                        rec.phase_timer_ticks = sockets.refinery.unload_ticks;
                    }
                }
                HarvesterPhase::UnloadingInBay => {
                    if rec.phase_timer_ticks > 1 {
                        rec.phase_timer_ticks -= 1;
                    } else {
                        let deposited = rec.carried_credits.max(0);
                        rec.carried_credits = 0;
                        if rec.owner_slot < 8 && deposited > 0 {
                            out_deposited_per_player[rec.owner_slot as usize] =
                                out_deposited_per_player[rec.owner_slot as usize]
                                    .saturating_add(deposited);
                        }
                        self.release_refinery_for(rec.harvester_id);
                        let bay_i = rec.claimed_bay_index.min(1);
                        rec.claimed_bay_index = 0xFF;
                        if let Some(ref_ent) = entities.get(rec.home_refinery_id) {
                            let ex = sockets.refinery.bays[bay_i as usize].exit_cm.to_world_cm(
                                ref_ent.pos_x_cm,
                                ref_ent.pos_y_cm,
                                ref_ent.pos_z_cm,
                                ref_ent.hull_yaw_cdeg,
                            );
                            rec.goal_x_cm = ex.x_cm;
                            rec.goal_y_cm = ex.y_cm;
                            rec.phase = HarvesterPhase::ExitingApron;
                        } else {
                            rec.phase = HarvesterPhase::Idle;
                        }
                    }
                }
                HarvesterPhase::ExitingApron => {
                    if move_entity_toward(
                        entities,
                        rec.harvester_id,
                        rec.goal_x_cm,
                        rec.goal_y_cm,
                        step_cm,
                    ) {
                        rec.phase = HarvesterPhase::Idle;
                    }
                }
            }

            if let Some(h_mut) = entities.get_mut(rec.harvester_id) {
                h_mut.pos_z_cm =
                    terrain.sample_surface_z_cm(h_mut.pos_x_cm, h_mut.pos_y_cm, h_mut.domain);
            }

            self.harvesters[h_idx as usize] = rec;
            h_idx += 1;
        }
    }

    fn refinery_index_of(&self, refinery_entity_id: u32) -> Option<u32> {
        let mut i: u32 = 0;
        while i < self.refinery_count {
            if self.refineries[i as usize].refinery_entity_id == refinery_entity_id {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn release_supply_slot_for(&mut self, harvester_id: u32) {
        let mut i: u32 = 0;
        while i < self.supply_node_count {
            self.supply_nodes[i as usize].release_harvester(harvester_id);
            i += 1;
        }
    }

    fn release_refinery_for(&mut self, harvester_id: u32) {
        let mut i: u32 = 0;
        while i < self.refinery_count {
            self.refineries[i as usize].release_harvester(harvester_id);
            i += 1;
        }
    }

    pub fn release_all_claims_for(&mut self, harvester_id: u32) {
        self.release_supply_slot_for(harvester_id);
        self.release_refinery_for(harvester_id);
    }

    fn find_nearest_owned_refinery(
        &self,
        owner_slot: u8,
        harv: &EntityState,
        entities: &SparseSet<EntityState>,
    ) -> Option<u32> {
        let mut best_id: Option<u32> = None;
        let mut best_dist_sq: i64 = i64::MAX;
        let mut i: u32 = 0;
        while i < self.refinery_count {
            let r = &self.refineries[i as usize];
            if r.owner_slot == owner_slot
                && let Some(re) = entities.get(r.refinery_entity_id)
                && re.is_completed_structure()
                && re.hp_current > 0
            {
                let dx = (re.pos_x_cm - harv.pos_x_cm) as i64;
                let dy = (re.pos_y_cm - harv.pos_y_cm) as i64;
                let dsq = dx * dx + dy * dy;
                if dsq < best_dist_sq {
                    best_dist_sq = dsq;
                    best_id = Some(r.refinery_entity_id);
                }
            }
            i += 1;
        }
        best_id
    }

    fn find_and_claim_nearest_supply_slot(
        &mut self,
        harv: &EntityState,
        entities: &SparseSet<EntityState>,
        terrain: &TerrainGrid,
        sockets: &SocketTables,
    ) -> Option<(u32, u8, OffsetCm3)> {
        let harv_tile = terrain.world_cm_to_clamped_tile(harv.pos_x_cm, harv.pos_y_cm);
        let mut best_node_idx: Option<u32> = None;
        let mut best_dist_sq: i64 = i64::MAX;

        let mut i: u32 = 0;
        while i < self.supply_node_count {
            let srec = &self.supply_nodes[i as usize];
            let has_free = srec.slot_occupants[0] == INVALID_ENTITY_ID
                || srec.slot_occupants[1] == INVALID_ENTITY_ID
                || srec.slot_occupants[2] == INVALID_ENTITY_ID;
            if has_free
                && let Some(ne) = entities.get(srec.node_entity_id)
                && ne.remaining_supply_credits > 0
            {
                let node_tile = terrain.world_cm_to_clamped_tile(ne.pos_x_cm, ne.pos_y_cm);
                // Check slot_0 tile reachability if node center itself is blocked prop
                let slot0_world = sockets.supply_node.slots[0].harvest_slot_cm.to_world_cm(
                    ne.pos_x_cm,
                    ne.pos_y_cm,
                    ne.pos_z_cm,
                    ne.hull_yaw_cdeg,
                );
                let slot_tile =
                    terrain.world_cm_to_clamped_tile(slot0_world.x_cm, slot0_world.y_cm);
                let reachable = terrain.are_tiles_on_same_island(harv.domain, harv_tile, slot_tile)
                    || terrain.are_tiles_on_same_island(harv.domain, harv_tile, node_tile);
                if reachable {
                    let dx = (ne.pos_x_cm - harv.pos_x_cm) as i64;
                    let dy = (ne.pos_y_cm - harv.pos_y_cm) as i64;
                    let dsq = dx * dx + dy * dy;
                    if dsq < best_dist_sq {
                        best_dist_sq = dsq;
                        best_node_idx = Some(i);
                    }
                }
            }
            i += 1;
        }

        let n_idx = best_node_idx?;
        let slot_idx = self.supply_nodes[n_idx as usize].try_claim_slot(harv.entity_id)?;
        let node_id = self.supply_nodes[n_idx as usize].node_entity_id;
        let ne = entities.get(node_id)?;
        let slot_world = sockets.supply_node.slots[slot_idx as usize]
            .harvest_slot_cm
            .to_world_cm(ne.pos_x_cm, ne.pos_y_cm, ne.pos_z_cm, ne.hull_yaw_cdeg);
        Some((node_id, slot_idx, slot_world))
    }

    pub fn write_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_u32_le(self.refinery_count)?;
        let mut i: u32 = 0;
        while i < self.refinery_count {
            let r = &self.refineries[i as usize];
            w.write_u32_le(r.refinery_entity_id)?;
            w.write_u8(r.owner_slot)?;
            w.write_u32_le(r.bay_occupants[0])?;
            w.write_u32_le(r.bay_occupants[1])?;
            w.write_u8(r.fifo_len)?;
            let mut k: u32 = 0;
            while k < MAX_REFINERY_FIFO_WAITERS {
                w.write_u32_le(r.fifo_waiters[k as usize])?;
                k += 1;
            }
            i += 1;
        }

        w.write_u32_le(self.supply_node_count)?;
        let mut s: u32 = 0;
        while s < self.supply_node_count {
            let sn = &self.supply_nodes[s as usize];
            w.write_u32_le(sn.node_entity_id)?;
            w.write_u32_le(sn.slot_occupants[0])?;
            w.write_u32_le(sn.slot_occupants[1])?;
            w.write_u32_le(sn.slot_occupants[2])?;
            s += 1;
        }

        w.write_u32_le(self.harvester_count)?;
        let mut h: u32 = 0;
        while h < self.harvester_count {
            let hr = &self.harvesters[h as usize];
            w.write_u32_le(hr.harvester_id)?;
            w.write_u8(hr.owner_slot)?;
            w.write_u8(hr.base_rvo_mass)?;
            w.write_u8(hr.phase as u8)?;
            w.write_u32_le(hr.target_node_id)?;
            w.write_u8(hr.claimed_node_slot)?;
            w.write_u32_le(hr.home_refinery_id)?;
            w.write_u8(hr.claimed_bay_index)?;
            w.write_i32_le(hr.carried_credits)?;
            w.write_u16_le(hr.phase_timer_ticks)?;
            w.write_i32_le(hr.goal_x_cm)?;
            w.write_i32_le(hr.goal_y_cm)?;
            h += 1;
        }

        let mut p: u32 = 0;
        while p < 8 {
            let pk = &self.tunnel_pockets[p as usize];
            w.write_u8(pk.used_weight_slots)?;
            w.write_u8(pk.unit_count)?;
            let mut u_i: u32 = 0;
            while u_i < MAX_TUNNEL_POCKET_UNITS {
                w.write_u32_le(pk.unit_ids[u_i as usize])?;
                w.write_u8(pk.unit_weights[u_i as usize])?;
                u_i += 1;
            }
            p += 1;
        }

        w.write_u32_le(self.tunnel_hub_count)?;
        let mut th: u32 = 0;
        while th < self.tunnel_hub_count {
            let tr = &self.tunnel_hubs[th as usize];
            w.write_u32_le(tr.hub_entity_id)?;
            w.write_u8(tr.owner_slot)?;
            w.write_u16_le(tr.exit_cooldown_ticks)?;
            th += 1;
        }

        let mut br: u32 = 0;
        while br < MAX_BRIDGE_REPAIR_JOBS {
            let bj = &self.bridge_repairs[br as usize];
            w.write_bool(bj.active)?;
            w.write_u32_le(bj.engineer_entity_id)?;
            w.write_u8(bj.owner_slot)?;
            w.write_u8(bj.bridge_id)?;
            w.write_u16_le(bj.remaining_ticks)?;
            br += 1;
        }
        Ok(())
    }

    pub fn read_snapshot(&mut self, r: &mut SnapshotReader<'_>) -> Result<(), SnapshotError> {
        let ref_count = r.read_u32_le()?;
        if ref_count > MAX_TRACKED_REFINERIES {
            return Err(SnapshotError::InvalidData);
        }
        self.refinery_count = ref_count;
        let mut i: u32 = 0;
        while i < ref_count {
            let refinery_entity_id = r.read_u32_le()?;
            let owner_slot = r.read_u8()?;
            let b0 = r.read_u32_le()?;
            let b1 = r.read_u32_le()?;
            let fifo_len = r.read_u8()?;
            if (fifo_len as u32) > MAX_REFINERY_FIFO_WAITERS {
                return Err(SnapshotError::InvalidData);
            }
            let mut fifo_waiters = [INVALID_ENTITY_ID; 8];
            let mut k: u32 = 0;
            while k < MAX_REFINERY_FIFO_WAITERS {
                fifo_waiters[k as usize] = r.read_u32_le()?;
                k += 1;
            }
            self.refineries[i as usize] = RefineryDockState {
                refinery_entity_id,
                owner_slot,
                bay_occupants: [b0, b1],
                fifo_waiters,
                fifo_len,
            };
            i += 1;
        }

        let sup_count = r.read_u32_le()?;
        if sup_count > MAX_TRACKED_SUPPLY_NODES {
            return Err(SnapshotError::InvalidData);
        }
        self.supply_node_count = sup_count;
        let mut s: u32 = 0;
        while s < sup_count {
            self.supply_nodes[s as usize] = SupplyNodeSlotState {
                node_entity_id: r.read_u32_le()?,
                slot_occupants: [r.read_u32_le()?, r.read_u32_le()?, r.read_u32_le()?],
            };
            s += 1;
        }

        let harv_count = r.read_u32_le()?;
        if harv_count > MAX_TRACKED_HARVESTERS {
            return Err(SnapshotError::InvalidData);
        }
        self.harvester_count = harv_count;
        let mut h: u32 = 0;
        while h < harv_count {
            let harvester_id = r.read_u32_le()?;
            let owner_slot = r.read_u8()?;
            let base_rvo_mass = r.read_u8()?;
            let phase = HarvesterPhase::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
            self.harvesters[h as usize] = HarvesterAgentRecord {
                harvester_id,
                owner_slot,
                base_rvo_mass,
                phase,
                target_node_id: r.read_u32_le()?,
                claimed_node_slot: r.read_u8()?,
                home_refinery_id: r.read_u32_le()?,
                claimed_bay_index: r.read_u8()?,
                carried_credits: r.read_i32_le()?,
                phase_timer_ticks: r.read_u16_le()?,
                goal_x_cm: r.read_i32_le()?,
                goal_y_cm: r.read_i32_le()?,
            };
            h += 1;
        }

        let mut p: u32 = 0;
        while p < 8 {
            let used_weight_slots = r.read_u8()?;
            let unit_count = r.read_u8()?;
            if (unit_count as u32) > MAX_TUNNEL_POCKET_UNITS {
                return Err(SnapshotError::InvalidData);
            }
            let mut unit_ids = [INVALID_ENTITY_ID; 16];
            let mut unit_weights = [0_u8; 16];
            let mut u_i: u32 = 0;
            while u_i < MAX_TUNNEL_POCKET_UNITS {
                unit_ids[u_i as usize] = r.read_u32_le()?;
                unit_weights[u_i as usize] = r.read_u8()?;
                u_i += 1;
            }
            self.tunnel_pockets[p as usize] = PlayerTunnelPocket {
                used_weight_slots,
                unit_count,
                unit_ids,
                unit_weights,
            };
            p += 1;
        }

        let th_count = r.read_u32_le()?;
        if th_count > MAX_TRACKED_TUNNEL_HUBS {
            return Err(SnapshotError::InvalidData);
        }
        self.tunnel_hub_count = th_count;
        let mut th: u32 = 0;
        while th < th_count {
            self.tunnel_hubs[th as usize] = TunnelHubThrottleRecord {
                hub_entity_id: r.read_u32_le()?,
                owner_slot: r.read_u8()?,
                exit_cooldown_ticks: r.read_u16_le()?,
            };
            th += 1;
        }

        let mut br: u32 = 0;
        while br < MAX_BRIDGE_REPAIR_JOBS {
            self.bridge_repairs[br as usize] = BridgeRepairJob {
                active: r.read_bool()?,
                engineer_entity_id: r.read_u32_le()?,
                owner_slot: r.read_u8()?,
                bridge_id: r.read_u8()?,
                remaining_ticks: r.read_u16_le()?,
            };
            br += 1;
        }
        Ok(())
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u32_le(self.refinery_count);
        let mut i: u32 = 0;
        while i < self.refinery_count {
            let r = &self.refineries[i as usize];
            h.write_u32_le(r.refinery_entity_id);
            h.write_u8(r.owner_slot);
            h.write_u32_le(r.bay_occupants[0]);
            h.write_u32_le(r.bay_occupants[1]);
            h.write_u8(r.fifo_len);
            let mut k: u32 = 0;
            while k < (r.fifo_len as u32) {
                h.write_u32_le(r.fifo_waiters[k as usize]);
                k += 1;
            }
            i += 1;
        }
        h.write_u32_le(self.harvester_count);
        let mut j: u32 = 0;
        while j < self.harvester_count {
            let hr = &self.harvesters[j as usize];
            h.write_u32_le(hr.harvester_id);
            h.write_u8(hr.phase as u8);
            h.write_i32_le(hr.carried_credits);
            h.write_u16_le(hr.phase_timer_ticks);
            j += 1;
        }
        let mut p: u32 = 0;
        while p < 8 {
            h.write_u8(self.tunnel_pockets[p as usize].used_weight_slots);
            h.write_u8(self.tunnel_pockets[p as usize].unit_count);
            p += 1;
        }
        let mut br: u32 = 0;
        while br < MAX_BRIDGE_REPAIR_JOBS {
            let bj = &self.bridge_repairs[br as usize];
            h.write_u8(u8::from(bj.active));
            h.write_u32_le(bj.engineer_entity_id);
            h.write_u8(bj.bridge_id);
            h.write_u16_le(bj.remaining_ticks);
            br += 1;
        }
    }
}

impl Default for LogisticsAndTunnelArena {
    fn default() -> Self {
        Self::new()
    }
}

fn move_entity_toward(
    entities: &mut SparseSet<EntityState>,
    entity_id: u32,
    goal_x_cm: i32,
    goal_y_cm: i32,
    step_cm: i32,
) -> bool {
    let Some(ent) = entities.get_mut(entity_id) else {
        return false;
    };
    let dx = (goal_x_cm - ent.pos_x_cm) as i64;
    let dy = (goal_y_cm - ent.pos_y_cm) as i64;
    let dist_sq = dx * dx + dy * dy;
    let step64 = (step_cm.max(1)) as i64;
    if dist_sq <= step64 * step64 {
        ent.pos_x_cm = goal_x_cm;
        ent.pos_y_cm = goal_y_cm;
        true
    } else {
        let dist = ((dist_sq as u64).isqrt() as i64).max(1);
        let nx = ((dx * step64) / dist) as i32;
        let ny = ((dy * step64) / dist) as i32;
        ent.pos_x_cm = ent.pos_x_cm.saturating_add(nx);
        ent.pos_y_cm = ent.pos_y_cm.saturating_add(ny);
        false
    }
}
