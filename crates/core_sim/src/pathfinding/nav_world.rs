use alloc::vec;
use alloc::vec::Vec;

use wire_protocol::{CommandOpcode, LockstepCommandView};

use crate::math::xoshiro256ss::Xoshiro256StarStar;
use crate::pathfinding::chunked_hpa::{
    ChunkedHpaStar, TargetTileResolution, resolve_destination_with_radial_fallback,
};
use crate::pathfinding::lazy_flow_field::LazyFlowFieldCache;
use crate::pathfinding::rvo_nonholonomic::{MAX_RVO_AGENTS, RvoAgentState, RvoLocomotionArena};
use crate::pathfinding::terrain_grid::TerrainGrid;
use crate::pathfinding::tile_packed::{BridgeSpanRecord, DamBreachState, TilePacked4B};
use crate::serialization::lz4_snapshot::{
    LZ4_SNAPSHOT_HEADER_BYTES, SnapshotError, SnapshotReader, SnapshotWriter,
    pack_lz4_snapshot_into, unpack_lz4_snapshot_into,
};
use crate::serialization::split_sub_hasher::{SplitSubHasher, SplitSubHashes};

/// Pre-M02 deterministic navigation & terrain simulation harness (`M01b`)
/// uniting `TerrainGrid`, `ChunkedHpaStar`, `LazyFlowFieldCache`, `RvoLocomotionArena`,
/// `Xoshiro256StarStar`, `SplitSubHashes`, and zero-allocation `Lz4Snapshot`.
pub struct NavigationWorld {
    tick: u32,
    prng: Xoshiro256StarStar,
    terrain: TerrainGrid,
    hpa: ChunkedHpaStar,
    flow_cache: LazyFlowFieldCache,
    rvo: RvoLocomotionArena,
    snapshot_raw_scratch: Vec<u8>,
}

impl NavigationWorld {
    pub fn new(terrain: TerrainGrid, seed: u64, flow_cache_slots: u32) -> Self {
        let w = terrain.width();
        let h = terrain.height();
        let raw_cap = Self::max_uncompressed_snapshot_bytes(w, h);
        Self {
            tick: 0,
            prng: Xoshiro256StarStar::from_seed(seed),
            terrain,
            hpa: ChunkedHpaStar::new(w, h),
            flow_cache: LazyFlowFieldCache::new(w, h, flow_cache_slots),
            rvo: RvoLocomotionArena::new(w, h),
            snapshot_raw_scratch: vec![0_u8; raw_cap as usize],
        }
    }

    pub const fn max_uncompressed_snapshot_bytes(map_width: u16, map_height: u16) -> u32 {
        let tile_count = (map_width as u32) * (map_height as u32);
        let chunk_count = ((map_width as u32) / 16) * ((map_height as u32) / 16);
        // Header (36B) + Terrain (tiles*4 + bridges/dams + chunks*8 + worst-case sparse flood*10) + Agents (1024 * 64B) + margin
        512 + tile_count * 14 + chunk_count * 8 + MAX_RVO_AGENTS * 64
    }

    pub const fn current_tick(&self) -> u32 {
        self.tick
    }

    pub const fn map_width(&self) -> u16 {
        self.terrain.width()
    }

    pub const fn map_height(&self) -> u16 {
        self.terrain.height()
    }

    pub fn terrain(&self) -> &TerrainGrid {
        &self.terrain
    }

    pub fn terrain_mut(&mut self) -> &mut TerrainGrid {
        &mut self.terrain
    }

    pub fn terrain_tiles(&self) -> &[TilePacked4B] {
        self.terrain.tiles()
    }

    pub fn bridge_spans(&self) -> &[BridgeSpanRecord] {
        self.terrain.bridge_spans()
    }

    pub fn dam_breach_states(&self) -> &[DamBreachState] {
        self.terrain.dam_breach_states()
    }

    pub fn chunk_terrain_version(&self, chunk_x: u16, chunk_y: u16) -> u32 {
        self.terrain.chunk_terrain_version(chunk_x, chunk_y)
    }

    pub fn copy_dirty_chunks(&self, out_chunk_coords: &mut [u32], since_tick: u32) -> u32 {
        self.terrain.copy_dirty_chunks(out_chunk_coords, since_tick)
    }

    pub fn hpa_mut(&mut self) -> &mut ChunkedHpaStar {
        &mut self.hpa
    }

    pub fn flow_cache(&self) -> &LazyFlowFieldCache {
        &self.flow_cache
    }

    pub fn flow_cache_mut(&mut self) -> &mut LazyFlowFieldCache {
        &mut self.flow_cache
    }

    pub fn rvo(&self) -> &RvoLocomotionArena {
        &self.rvo
    }

    pub fn rvo_mut(&mut self) -> &mut RvoLocomotionArena {
        &mut self.rvo
    }

    pub fn spawn_agent(&mut self, agent: RvoAgentState) -> bool {
        self.rvo.spawn_or_replace(agent, &self.terrain)
    }

    /// Issues a deterministic move order to `entity_id`, applying `O(1)` `domain_island_id`
    /// verification and bounded `1 <= r <= 8` radial fallback onto the nearest valid tile.
    pub fn issue_move_order(
        &mut self,
        entity_id: u32,
        clicked_x_cm: i32,
        clicked_y_cm: i32,
    ) -> TargetTileResolution {
        let Some(agent_idx) = self.rvo.find_agent_index(entity_id) else {
            return TargetTileResolution::UnreachableIsolated;
        };
        let ag = self.rvo.agents()[agent_idx as usize];
        let src_tile = self
            .terrain
            .world_cm_to_clamped_tile(ag.pos_x_cm, ag.pos_y_cm);

        let res = resolve_destination_with_radial_fallback(
            &self.terrain,
            ag.domain,
            ag.clearance_tier,
            src_tile,
            clicked_x_cm,
            clicked_y_cm,
        );

        match res {
            TargetTileResolution::Direct(tile) => {
                let gx = clicked_x_cm.clamp(15, (self.terrain.width() as i32) * 300 - 15);
                let gy = clicked_y_cm.clamp(15, (self.terrain.height() as i32) * 300 - 15);
                self.rvo.assign_resolved_move_goal(agent_idx, tile, gx, gy);
            }
            TargetTileResolution::SnappedRadial { tile, .. } => {
                self.rvo.assign_resolved_move_goal(
                    agent_idx,
                    tile,
                    tile.center_x_cm(),
                    tile.center_y_cm(),
                );
            }
            TargetTileResolution::UnreachableIsolated => {}
        }
        res
    }

    fn issue_platoon_move_member(
        &mut self,
        entity_id: u32,
        shared_target_x_cm: i32,
        shared_target_y_cm: i32,
        sub_dx_cm: i32,
        sub_dy_cm: i32,
    ) {
        let Some(agent_idx) = self.rvo.find_agent_index(entity_id) else {
            return;
        };
        let ag = self.rvo.agents()[agent_idx as usize];
        let src_tile = self
            .terrain
            .world_cm_to_clamped_tile(ag.pos_x_cm, ag.pos_y_cm);

        let res = resolve_destination_with_radial_fallback(
            &self.terrain,
            ag.domain,
            ag.clearance_tier,
            src_tile,
            shared_target_x_cm,
            shared_target_y_cm,
        );

        let goal_tile = match res {
            TargetTileResolution::Direct(tile)
            | TargetTileResolution::SnappedRadial { tile, .. } => tile,
            TargetTileResolution::UnreachableIsolated => return,
        };

        let tile_min_x = (goal_tile.x as i32) * 300 + 25;
        let tile_max_x = (goal_tile.x as i32) * 300 + 275;
        let tile_min_y = (goal_tile.y as i32) * 300 + 25;
        let tile_max_y = (goal_tile.y as i32) * 300 + 275;
        let gx = (goal_tile.center_x_cm() + sub_dx_cm).clamp(tile_min_x, tile_max_x);
        let gy = (goal_tile.center_y_cm() + sub_dy_cm).clamp(tile_min_y, tile_max_y);
        self.rvo
            .assign_resolved_move_goal(agent_idx, goal_tile, gx, gy);
    }

    /// Advances the simulation by `1` `20 Hz` tick (`0` heap allocations).
    pub fn step_tick(&mut self, turn_cmds: &[LockstepCommandView<'_>]) {
        let cmd_len = turn_cmds.len() as u32;
        let mut ci: u32 = 0;
        while ci < cmd_len {
            let cmd = &turn_cmds[ci as usize];
            match cmd.hdr.opcode {
                CommandOpcode::Move | CommandOpcode::AttackMove => {
                    let uid_len = cmd.unit_ids.len() as u32;
                    let mut u: u32 = 0;
                    while u < uid_len {
                        let uid = cmd.unit_ids[u as usize];
                        if let Some(aidx) = self.rvo.find_agent_index(uid)
                            && self.rvo.agents()[aidx as usize].owner_slot == cmd.hdr.player_slot
                        {
                            // Share platoon goal_tile for O(1) FlowField cache hits while fanning sub-tile arrival points
                            let slot_col = ((u % 5) as i32) - 2;
                            let slot_row = (((u / 5) % 5) as i32) - 2;
                            self.issue_platoon_move_member(
                                uid,
                                cmd.hdr.target_x_cm,
                                cmd.hdr.target_y_cm,
                                slot_col * 55,
                                slot_row * 55,
                            );
                        }
                        u += 1;
                    }
                }
                CommandOpcode::Stop => {
                    let uid_len = cmd.unit_ids.len() as u32;
                    let mut u: u32 = 0;
                    while u < uid_len {
                        let uid = cmd.unit_ids[u as usize];
                        if let Some(aidx) = self.rvo.find_agent_index(uid)
                            && self.rvo.agents()[aidx as usize].owner_slot == cmd.hdr.player_slot
                        {
                            self.rvo.stop_agent(aidx);
                        }
                        u += 1;
                    }
                }
                _ => {}
            }
            ci += 1;
        }

        // Advance active Hydro Dam BFS flood waves (`1` chunk / `15` ticks)
        let _ = self.terrain.step_flood_waves(self.tick);

        // Advance deterministic PRNG cadence (1 word per tick baseline) and 2-stage RVO locomotion
        let _ = self.prng.next_u64();
        self.rvo
            .step_all(self.tick, &self.terrain, &mut self.flow_cache);

        self.tick = self.tick.wrapping_add(1);
    }

    pub fn compute_hashes(&self) -> SplitSubHashes {
        let mut h = SplitSubHasher::new(self.tick);
        self.rvo.hash_into(&mut h.entities);
        h.economy.write_u32_le(0);
        h.projectiles.write_u32_le(0);
        h.sensors.write_u32_le(0);
        h.prng.update(&self.prng.to_le_bytes());
        self.terrain.hash_into(&mut h.terrain);
        h.finish()
    }

    pub fn write_uncompressed_state(&self, raw_buf: &mut [u8]) -> Result<u32, SnapshotError> {
        let mut w = SnapshotWriter::new(raw_buf);
        w.write_u32_le(self.tick)?;
        w.write_bytes(&self.prng.to_le_bytes())?;
        self.terrain.write_snapshot(&mut w)?;
        self.rvo.write_snapshot(&mut w)?;
        Ok(w.position())
    }

    pub fn read_uncompressed_state(&mut self, raw_slice: &[u8]) -> Result<(), SnapshotError> {
        let mut r = SnapshotReader::new(raw_slice);
        let loaded_tick = r.read_u32_le()?;
        let prng_raw = r.read_exact(32)?;
        let mut prng_arr = [0_u8; 32];
        prng_arr.copy_from_slice(prng_raw);
        let loaded_prng =
            Xoshiro256StarStar::from_le_bytes(&prng_arr).ok_or(SnapshotError::InvalidData)?;

        self.terrain.read_snapshot(&mut r)?;
        self.rvo.read_snapshot(&mut r)?;
        if r.remaining() != 0 {
            return Err(SnapshotError::InvalidData);
        }

        self.tick = loaded_tick;
        self.prng = loaded_prng;
        // Stateless LazyFlowField invariant: clear warm cache on reload so cold-rebuilt fields match warm fields bit-for-bit!
        self.flow_cache.clear_all_cached_fields();
        Ok(())
    }

    /// Serializes and LZ4-compresses the complete `NavigationWorld` into `dst` with **`0` heap allocations**.
    /// Splits `dst` into `[compressed_front | raw_scratch_tail]` so `&self` needs zero interior mutability.
    /// Returns the packed byte length (`0` if `dst` is too small).
    pub fn write_lz4_snapshot(&self, dst: &mut [u8]) -> u32 {
        let total_cap = dst.len() as u32;
        if total_cap <= LZ4_SNAPSHOT_HEADER_BYTES + 256 {
            return 0;
        }
        let (comp_out, raw_scratch): (&mut [u8], &mut [u8]) = if total_cap >= 786_432
            && let Some((c, r)) = dst.split_first_chunk_mut::<262_144>()
        {
            (c.as_mut_slice(), r)
        } else if total_cap >= 524_288
            && let Some((c, r)) = dst.split_first_chunk_mut::<196_608>()
        {
            (c.as_mut_slice(), r)
        } else if total_cap >= 196_608
            && let Some((c, r)) = dst.split_first_chunk_mut::<65_536>()
        {
            (c.as_mut_slice(), r)
        } else if let Some((c, r)) = dst.split_first_chunk_mut::<16_384>() {
            (c.as_mut_slice(), r)
        } else {
            return 0;
        };
        let Ok(raw_len) = self.write_uncompressed_state(raw_scratch) else {
            return 0;
        };
        let raw_payload = &raw_scratch[0..raw_len as usize];
        pack_lz4_snapshot_into(self.tick, 0, raw_payload, comp_out).unwrap_or(0)
    }

    /// Validates, LZ4-decompresses, and restores the complete `NavigationWorld` from `src` with **`0` heap allocations**.
    pub fn read_lz4_snapshot(&mut self, src: &[u8]) -> bool {
        let Ok(hdr) = unpack_lz4_snapshot_into(src, &mut self.snapshot_raw_scratch) else {
            return false;
        };
        let raw_len = hdr.uncompressed_len;
        let mut r = SnapshotReader::new(&self.snapshot_raw_scratch[0..raw_len as usize]);
        let Ok(loaded_tick) = r.read_u32_le() else {
            return false;
        };
        if loaded_tick != hdr.tick {
            return false;
        }
        let Ok(prng_raw) = r.read_exact(32) else {
            return false;
        };
        let mut prng_arr = [0_u8; 32];
        prng_arr.copy_from_slice(prng_raw);
        let Some(loaded_prng) = Xoshiro256StarStar::from_le_bytes(&prng_arr) else {
            return false;
        };
        if self.terrain.read_snapshot(&mut r).is_err() {
            return false;
        }
        if self.rvo.read_snapshot(&mut r).is_err() {
            return false;
        }
        if r.remaining() != 0 {
            return false;
        }

        self.tick = loaded_tick;
        self.prng = loaded_prng;
        self.flow_cache.clear_all_cached_fields();
        true
    }
}
