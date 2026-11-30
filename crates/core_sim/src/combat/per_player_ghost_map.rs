use alloc::vec;
use alloc::vec::Vec;

use crate::combat::sensor_grid_4hz::SensorGrid4Hz;
use crate::data::balance_matrix::ArmorClass;
use crate::serialization::codec::DeterministicXxh64;
use crate::serialization::lz4_snapshot::{SnapshotError, SnapshotReader, SnapshotWriter};
use crate::world::economy_production::MAX_PLAYERS;
use crate::world::entity::{EntityKind, EntityState, NEUTRAL_OWNER_SLOT};
use crate::world::sparse_set::{INVALID_ENTITY_ID, SparseSet};

pub const MAX_GHOSTS_PER_PLAYER: u32 = 256;

/// Frozen Fog-of-War snapshot of a previously scouted enemy structure (`PerPlayerGhostMap`).
/// Updated and cleared **strictly** when the viewer has live `Visual` sight on the footprint —
/// never updated or cleared through `Radar` or Fog-of-War (`0` fog info leak if sold/destroyed!).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct FrozenGhostRecord {
    pub active: bool,
    pub entity_id: u32,
    pub prototype_hash_id: u32,
    pub archetype_id: u16,
    pub owner_slot: u8,
    pub team_id: u8,
    pub armor_class: ArmorClass,
    pub pos_x_cm: i32,
    pub pos_y_cm: i32,
    pub pos_z_cm: i32,
    pub footprint_x0: u16,
    pub footprint_y0: u16,
    pub footprint_w: u8,
    pub footprint_h: u8,
    pub last_seen_hp_bps: u16,
    pub was_scaffold: bool,
    pub last_seen_tick: u32,
}

impl FrozenGhostRecord {
    pub fn contains_tile(&self, tile_x: u16, tile_y: u16) -> bool {
        if !self.active {
            return false;
        }
        let x1 = self
            .footprint_x0
            .saturating_add(self.footprint_w.max(1) as u16);
        let y1 = self
            .footprint_y0
            .saturating_add(self.footprint_h.max(1) as u16);
        tile_x >= self.footprint_x0 && tile_x < x1 && tile_y >= self.footprint_y0 && tile_y < y1
    }

    pub fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_bool(self.active)?;
        w.write_u32_le(self.entity_id)?;
        w.write_u32_le(self.prototype_hash_id)?;
        w.write_u16_le(self.archetype_id)?;
        w.write_u8(self.owner_slot)?;
        w.write_u8(self.team_id)?;
        w.write_u8(self.armor_class as u8)?;
        w.write_i32_le(self.pos_x_cm)?;
        w.write_i32_le(self.pos_y_cm)?;
        w.write_i32_le(self.pos_z_cm)?;
        w.write_u16_le(self.footprint_x0)?;
        w.write_u16_le(self.footprint_y0)?;
        w.write_u8(self.footprint_w)?;
        w.write_u8(self.footprint_h)?;
        w.write_u16_le(self.last_seen_hp_bps)?;
        w.write_bool(self.was_scaffold)?;
        w.write_u32_le(self.last_seen_tick)?;
        Ok(())
    }

    pub fn read_from_snapshot(r: &mut SnapshotReader<'_>) -> Result<Self, SnapshotError> {
        let active = r.read_bool()?;
        let entity_id = r.read_u32_le()?;
        let prototype_hash_id = r.read_u32_le()?;
        let archetype_id = r.read_u16_le()?;
        let owner_slot = r.read_u8()?;
        let team_id = r.read_u8()?;
        let armor_class = ArmorClass::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
        let pos_x_cm = r.read_i32_le()?;
        let pos_y_cm = r.read_i32_le()?;
        let pos_z_cm = r.read_i32_le()?;
        let footprint_x0 = r.read_u16_le()?;
        let footprint_y0 = r.read_u16_le()?;
        let footprint_w = r.read_u8()?;
        let footprint_h = r.read_u8()?;
        let last_seen_hp_bps = r.read_u16_le()?;
        let was_scaffold = r.read_bool()?;
        let last_seen_tick = r.read_u32_le()?;
        Ok(Self {
            active,
            entity_id,
            prototype_hash_id,
            archetype_id,
            owner_slot,
            team_id,
            armor_class,
            pos_x_cm,
            pos_y_cm,
            pos_z_cm,
            footprint_x0,
            footprint_y0,
            footprint_w,
            footprint_h,
            last_seen_hp_bps,
            was_scaffold,
            last_seen_tick,
        })
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u8(u8::from(self.active));
        if self.active {
            h.write_u32_le(self.entity_id);
            h.write_u32_le(self.prototype_hash_id);
            h.write_u16_le(self.archetype_id);
            h.write_u8(self.owner_slot);
            h.write_u8(self.team_id);
            h.write_u8(self.armor_class as u8);
            h.write_i32_le(self.pos_x_cm);
            h.write_i32_le(self.pos_y_cm);
            h.write_i32_le(self.pos_z_cm);
            h.write_u16_le(self.footprint_x0);
            h.write_u16_le(self.footprint_y0);
            h.write_u8(self.footprint_w);
            h.write_u8(self.footprint_h);
            h.write_u16_le(self.last_seen_hp_bps);
            h.write_u8(u8::from(self.was_scaffold));
            h.write_u32_le(self.last_seen_tick);
        }
    }
}

/// Pre-allocated per-player `Frozen Ghost` table (`0` mid-tick heap allocations).
pub struct PerPlayerGhostMap {
    ghosts: [Vec<FrozenGhostRecord>; 8],
}

impl Default for PerPlayerGhostMap {
    fn default() -> Self {
        Self::new()
    }
}

impl PerPlayerGhostMap {
    pub fn new() -> Self {
        Self {
            ghosts: [
                vec![FrozenGhostRecord::default(); MAX_GHOSTS_PER_PLAYER as usize],
                vec![FrozenGhostRecord::default(); MAX_GHOSTS_PER_PLAYER as usize],
                vec![FrozenGhostRecord::default(); MAX_GHOSTS_PER_PLAYER as usize],
                vec![FrozenGhostRecord::default(); MAX_GHOSTS_PER_PLAYER as usize],
                vec![FrozenGhostRecord::default(); MAX_GHOSTS_PER_PLAYER as usize],
                vec![FrozenGhostRecord::default(); MAX_GHOSTS_PER_PLAYER as usize],
                vec![FrozenGhostRecord::default(); MAX_GHOSTS_PER_PLAYER as usize],
                vec![FrozenGhostRecord::default(); MAX_GHOSTS_PER_PLAYER as usize],
            ],
        }
    }

    pub fn ghosts_for_player(&self, player_slot: u8) -> &[FrozenGhostRecord] {
        if (player_slot as u32) >= MAX_PLAYERS {
            return &[];
        }
        &self.ghosts[player_slot as usize]
    }

    pub fn active_ghost_count(&self, player_slot: u8) -> u32 {
        if (player_slot as u32) >= MAX_PLAYERS {
            return 0;
        }
        let slice = &self.ghosts[player_slot as usize];
        let mut count: u32 = 0;
        let mut i: u32 = 0;
        while i < MAX_GHOSTS_PER_PLAYER {
            if slice[i as usize].active {
                count += 1;
            }
            i += 1;
        }
        count
    }

    pub fn find_ghost_by_entity_id(
        &self,
        player_slot: u8,
        entity_id: u32,
    ) -> Option<FrozenGhostRecord> {
        if (player_slot as u32) >= MAX_PLAYERS || entity_id == INVALID_ENTITY_ID {
            return None;
        }
        let slice = &self.ghosts[player_slot as usize];
        let mut i: u32 = 0;
        while i < MAX_GHOSTS_PER_PLAYER {
            let g = slice[i as usize];
            if g.active && g.entity_id == entity_id {
                return Some(g);
            }
            i += 1;
        }
        None
    }

    pub fn find_ghost_at_tile(
        &self,
        player_slot: u8,
        tile_x: u16,
        tile_y: u16,
    ) -> Option<FrozenGhostRecord> {
        if (player_slot as u32) >= MAX_PLAYERS {
            return None;
        }
        let slice = &self.ghosts[player_slot as usize];
        let mut i: u32 = 0;
        while i < MAX_GHOSTS_PER_PLAYER {
            let g = slice[i as usize];
            if g.contains_tile(tile_x, tile_y) {
                return Some(g);
            }
            i += 1;
        }
        None
    }

    /// Synchronizes `Frozen Ghosts` strictly against live `Visual` sight (`SensorGrid4Hz::is_entity_visually_seen`
    /// and `is_footprint_visually_seen`).
    /// - Enemy structures inside live `Visual` sight insert/update their ghost snapshot (`last_seen_hp_bps`, `was_scaffold`).
    /// - Enemy structures outside live `Visual` sight (even if inside `Radar` or destroyed/sold in Fog-of-War!)
    ///   keep their frozen ghost untouched until live `Visual` re-observes the footprint!
    pub fn sync_visual_only(
        &mut self,
        current_tick: u32,
        player_teams: &[u8; 8],
        player_active: &[bool; 8],
        sensors: &SensorGrid4Hz,
        entities: &SparseSet<EntityState>,
    ) {
        let mut viewer: u32 = 0;
        while viewer < MAX_PLAYERS {
            if !player_active[viewer as usize] {
                viewer += 1;
                continue;
            }
            let viewer_u8 = viewer as u8;
            let viewer_team = player_teams[viewer as usize];

            // Step A: Reconcile existing frozen ghosts ONLY when live `Visual` currently observes their footprint.
            let mut gi: u32 = 0;
            while gi < MAX_GHOSTS_PER_PLAYER {
                let ghost = self.ghosts[viewer as usize][gi as usize];
                if ghost.active
                    && sensors.is_footprint_visually_seen(
                        viewer_u8,
                        ghost.footprint_x0,
                        ghost.footprint_y0,
                        ghost.footprint_w,
                        ghost.footprint_h,
                    )
                {
                    match entities.get(ghost.entity_id) {
                        Some(live_ent)
                            if live_ent.hp_current > 0
                                && is_ghost_eligible_structure(
                                    live_ent,
                                    viewer_u8,
                                    viewer_team,
                                )
                                && sensors
                                    .is_entity_visually_seen(viewer_u8, live_ent.entity_id) =>
                        {
                            self.ghosts[viewer as usize][gi as usize] =
                                snapshot_structure_ghost(live_ent, current_tick);
                        }
                        _ => {
                            // Live Visual sees the footprint and confirms the structure was sold, destroyed, or captured by ally!
                            self.ghosts[viewer as usize][gi as usize] =
                                FrozenGhostRecord::default();
                        }
                    }
                }
                gi += 1;
            }

            // Step B: Record or refresh any live enemy structure currently inside live `Visual` sight.
            let dense = entities.as_slice();
            let ent_count = dense.len() as u32;
            let mut ei: u32 = 0;
            while ei < ent_count {
                let ent = &dense[ei as usize];
                if ent.hp_current > 0
                    && is_ghost_eligible_structure(ent, viewer_u8, viewer_team)
                    && sensors.is_entity_visually_seen(viewer_u8, ent.entity_id)
                {
                    self.upsert_ghost_for_player(
                        viewer_u8,
                        snapshot_structure_ghost(ent, current_tick),
                    );
                }
                ei += 1;
            }

            viewer += 1;
        }
    }

    fn upsert_ghost_for_player(&mut self, player_slot: u8, record: FrozenGhostRecord) {
        let slice = &mut self.ghosts[player_slot as usize];
        let mut free_slot: Option<u32> = None;
        let mut oldest_slot: u32 = 0;
        let mut oldest_tick: u32 = u32::MAX;
        let mut i: u32 = 0;
        while i < MAX_GHOSTS_PER_PLAYER {
            let existing = slice[i as usize];
            if existing.active {
                if existing.entity_id == record.entity_id
                    || (existing.footprint_x0 == record.footprint_x0
                        && existing.footprint_y0 == record.footprint_y0)
                {
                    slice[i as usize] = record;
                    return;
                }
                if existing.last_seen_tick < oldest_tick {
                    oldest_tick = existing.last_seen_tick;
                    oldest_slot = i;
                }
            } else if free_slot.is_none() {
                free_slot = Some(i);
            }
            i += 1;
        }
        let dst = free_slot.unwrap_or(oldest_slot);
        slice[dst as usize] = record;
    }

    pub fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            let mut i: u32 = 0;
            while i < MAX_GHOSTS_PER_PLAYER {
                self.ghosts[p as usize][i as usize].write_to_snapshot(w)?;
                i += 1;
            }
            p += 1;
        }
        Ok(())
    }

    pub fn read_from_snapshot(&mut self, r: &mut SnapshotReader<'_>) -> Result<(), SnapshotError> {
        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            let mut i: u32 = 0;
            while i < MAX_GHOSTS_PER_PLAYER {
                self.ghosts[p as usize][i as usize] = FrozenGhostRecord::read_from_snapshot(r)?;
                i += 1;
            }
            p += 1;
        }
        Ok(())
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            let mut i: u32 = 0;
            while i < MAX_GHOSTS_PER_PLAYER {
                self.ghosts[p as usize][i as usize].hash_into(h);
                i += 1;
            }
            p += 1;
        }
    }
}

fn is_ghost_eligible_structure(ent: &EntityState, viewer_slot: u8, viewer_team: u8) -> bool {
    if !matches!(
        ent.kind,
        EntityKind::Structure | EntityKind::NeutralGarrison | EntityKind::NeutralTechOilDerrick
    ) {
        return false;
    }
    if ent.owner_slot == NEUTRAL_OWNER_SLOT {
        return true;
    }
    ent.owner_slot != viewer_slot && ent.team_id != viewer_team
}

fn snapshot_structure_ghost(ent: &EntityState, current_tick: u32) -> FrozenGhostRecord {
    let max_hp = ent.hp_max_effective.max(1) as i64;
    let hp_bps = (((ent.hp_current.max(0) as i64) * 10_000) / max_hp).clamp(0, 10_000) as u16;
    FrozenGhostRecord {
        active: true,
        entity_id: ent.entity_id,
        prototype_hash_id: ent.prototype_hash_id,
        archetype_id: ent.archetype_id,
        owner_slot: ent.owner_slot,
        team_id: ent.team_id,
        armor_class: ent.armor_class,
        pos_x_cm: ent.pos_x_cm,
        pos_y_cm: ent.pos_y_cm,
        pos_z_cm: ent.pos_z_cm,
        footprint_x0: ent.footprint_x0,
        footprint_y0: ent.footprint_y0,
        footprint_w: ent.footprint_w.max(1),
        footprint_h: ent.footprint_h.max(1),
        last_seen_hp_bps: hp_bps,
        was_scaffold: ent.is_scaffold,
        last_seen_tick: current_tick,
    }
}
