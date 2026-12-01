use alloc::vec;
use alloc::vec::Vec;

use crate::pathfinding::tile_packed::{
    BridgeAxis, BridgeSpanRecord, CardinalDir, DamBreachState, NavDomain, PassabilityBits,
    TileCoord, TilePacked4B, TileSlopeKind,
};
use crate::serialization::codec::{CANONICAL_XXH64_SEED, DeterministicXxh64};
use crate::serialization::lz4_snapshot::{SnapshotError, SnapshotReader, SnapshotWriter};

pub const CHUNK_SIDE_TILES: u16 = 16;
pub const TILE_SIZE_CM: i32 = 300;
pub const ELEVATION_STEP_CM: i32 = 300;
pub const MAX_BRIDGE_SPANS: u32 = 16;
pub const MAX_HYDRO_DAMS: u32 = 4;
pub const MAX_MAP_DIMENSION_TILES: u16 = 512;

const DIRTY_DOMAIN_GROUND: u8 = 1 << 0;
const DIRTY_DOMAIN_NAVAL: u8 = 1 << 1;
const DIRTY_DOMAIN_AMPHIB: u8 = 1 << 2;
const DIRTY_DOMAIN_LANDMASS: u8 = 1 << 3;
const DIRTY_DOMAIN_ALL: u8 =
    DIRTY_DOMAIN_GROUND | DIRTY_DOMAIN_NAVAL | DIRTY_DOMAIN_AMPHIB | DIRTY_DOMAIN_LANDMASS;

const DIR8_DX: [i32; 8] = [1, 1, 0, -1, -1, -1, 0, 1];
const DIR8_DY: [i32; 8] = [0, 1, 1, 1, 0, -1, -1, -1];

pub struct TerrainGrid {
    width: u16,
    height: u16,
    chunks_x: u16,
    chunks_y: u16,
    tiles: Vec<TilePacked4B>,
    clearance_ground: Vec<u8>,
    clearance_naval: Vec<u8>,
    clearance_amphib: Vec<u8>,
    island_ground: Vec<u16>,
    island_naval: Vec<u16>,
    island_amphib: Vec<u16>,
    island_landmass: Vec<u16>,
    bridge_spans: [BridgeSpanRecord; 16],
    dam_breach_states: [DamBreachState; 4],
    dam_seed_tiles: [TileCoord; 4],
    dam_applied_step: [u16; 4],
    flood_wave_step: Vec<u16>,
    flood_source_dam_id: Vec<u8>,
    flood_plan_step: Vec<u16>,
    flood_plan_dam: Vec<u8>,
    chunk_versions: Vec<u32>,
    chunk_dirty_ticks: Vec<u32>,
    terrain_version_digest: u64,
    dirty_domain_mask: u8,
    batch_defer_island_flush: bool,
    bfs_queue_scratch: Vec<u32>,
    pass_scratch: Vec<u8>,
    adj_scratch: Vec<u8>,
}

impl TerrainGrid {
    pub fn new_flat_dry(width: u16, height: u16, default_elevation: u8, biome: u8) -> Self {
        assert!(
            width >= CHUNK_SIDE_TILES
                && height >= CHUNK_SIDE_TILES
                && width <= MAX_MAP_DIMENSION_TILES
                && height <= MAX_MAP_DIMENSION_TILES
                && width.is_multiple_of(CHUNK_SIDE_TILES)
                && height.is_multiple_of(CHUNK_SIDE_TILES),
            "map dimensions must be multiples of 16 in [16..=512]"
        );
        let tile_count = (width as u32) * (height as u32);
        let chunks_x = width / CHUNK_SIDE_TILES;
        let chunks_y = height / CHUNK_SIDE_TILES;
        let chunk_count = (chunks_x as u32) * (chunks_y as u32);

        let default_tile = TilePacked4B::flat_dry_land(default_elevation, biome);
        let mut dam_breach_states = [DamBreachState::default(); 4];
        let mut d: u32 = 0;
        while d < MAX_HYDRO_DAMS {
            dam_breach_states[d as usize].dam_id = d as u8;
            d += 1;
        }
        let mut bridge_spans = [BridgeSpanRecord::default(); 16];
        let mut b: u32 = 0;
        while b < MAX_BRIDGE_SPANS {
            bridge_spans[b as usize].bridge_id = b as u8;
            b += 1;
        }

        let mut grid = Self {
            width,
            height,
            chunks_x,
            chunks_y,
            tiles: vec![default_tile; tile_count as usize],
            clearance_ground: vec![0_u8; tile_count as usize],
            clearance_naval: vec![0_u8; tile_count as usize],
            clearance_amphib: vec![0_u8; tile_count as usize],
            island_ground: vec![0_u16; tile_count as usize],
            island_naval: vec![0_u16; tile_count as usize],
            island_amphib: vec![0_u16; tile_count as usize],
            island_landmass: vec![0_u16; tile_count as usize],
            bridge_spans,
            dam_breach_states,
            dam_seed_tiles: [TileCoord::new(0, 0); 4],
            dam_applied_step: [0_u16; 4],
            flood_wave_step: vec![0_u16; tile_count as usize],
            flood_source_dam_id: vec![0xFF_u8; tile_count as usize],
            flood_plan_step: vec![0_u16; tile_count as usize],
            flood_plan_dam: vec![0xFF_u8; tile_count as usize],
            chunk_versions: vec![1_u32; chunk_count as usize],
            chunk_dirty_ticks: vec![0_u32; chunk_count as usize],
            terrain_version_digest: 0,
            dirty_domain_mask: DIRTY_DOMAIN_ALL,
            batch_defer_island_flush: false,
            bfs_queue_scratch: vec![0_u32; tile_count as usize],
            pass_scratch: vec![0_u8; tile_count as usize],
            adj_scratch: vec![0_u8; tile_count as usize],
        };
        grid.recompute_all_clearances_and_islands();
        grid.recompute_version_digest();
        grid
    }

    pub const fn width(&self) -> u16 {
        self.width
    }

    pub const fn height(&self) -> u16 {
        self.height
    }

    pub const fn chunks_x(&self) -> u16 {
        self.chunks_x
    }

    pub const fn chunks_y(&self) -> u16 {
        self.chunks_y
    }

    pub const fn terrain_version_digest(&self) -> u64 {
        self.terrain_version_digest
    }

    pub fn tiles(&self) -> &[TilePacked4B] {
        &self.tiles
    }

    pub fn bridge_spans(&self) -> &[BridgeSpanRecord] {
        &self.bridge_spans
    }

    pub fn dam_breach_states(&self) -> &[DamBreachState] {
        &self.dam_breach_states
    }

    pub fn flood_wave_steps(&self) -> &[u16] {
        &self.flood_wave_step
    }

    pub fn flood_source_dam_ids(&self) -> &[u8] {
        &self.flood_source_dam_id
    }

    pub const fn in_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < (self.width as i32) && y < (self.height as i32)
    }

    pub const fn tile_index(&self, x: u16, y: u16) -> u32 {
        (y as u32) * (self.width as u32) + (x as u32)
    }

    pub fn world_cm_to_clamped_tile(&self, x_cm: i32, y_cm: i32) -> TileCoord {
        let tx = (x_cm.div_euclid(TILE_SIZE_CM)).clamp(0, (self.width as i32) - 1) as u16;
        let ty = (y_cm.div_euclid(TILE_SIZE_CM)).clamp(0, (self.height as i32) - 1) as u16;
        TileCoord::new(tx, ty)
    }

    pub fn tile_at(&self, x: u16, y: u16) -> TilePacked4B {
        let idx = self.tile_index(x, y);
        self.tiles[idx as usize]
    }

    pub fn flood_wave_step_at(&self, x: u16, y: u16) -> u16 {
        let idx = self.tile_index(x, y);
        self.flood_wave_step[idx as usize]
    }

    pub fn clearance_at(&self, domain: NavDomain, x: u16, y: u16) -> u8 {
        let idx = self.tile_index(x, y);
        match domain {
            NavDomain::Ground => self.clearance_ground[idx as usize],
            NavDomain::Naval => self.clearance_naval[idx as usize],
            NavDomain::Amphibious => self.clearance_amphib[idx as usize],
            NavDomain::Air => 2,
        }
    }

    pub fn domain_island_id(&self, domain: NavDomain, x: u16, y: u16) -> u16 {
        let idx = self.tile_index(x, y);
        match domain {
            NavDomain::Ground => self.island_ground[idx as usize],
            NavDomain::Naval => self.island_naval[idx as usize],
            NavDomain::Amphibious => self.island_amphib[idx as usize],
            NavDomain::Air => 1,
        }
    }

    pub fn landmass_island_id(&self, x: u16, y: u16) -> u16 {
        let idx = self.tile_index(x, y);
        self.island_landmass[idx as usize]
    }

    /// `O(1)` domain island reachability pre-check (`Air` bypasses island checks).
    pub fn are_tiles_on_same_island(
        &self,
        domain: NavDomain,
        src: TileCoord,
        dst: TileCoord,
    ) -> bool {
        if !self.in_bounds(src.x as i32, src.y as i32)
            || !self.in_bounds(dst.x as i32, dst.y as i32)
        {
            return false;
        }
        if domain == NavDomain::Air {
            return true;
        }
        let id_src = self.domain_island_id(domain, src.x, src.y);
        let id_dst = self.domain_island_id(domain, dst.x, dst.y);
        id_src != 0 && id_src == id_dst
    }

    pub fn are_tiles_on_same_landmass(&self, a: TileCoord, b: TileCoord) -> bool {
        if !self.in_bounds(a.x as i32, a.y as i32) || !self.in_bounds(b.x as i32, b.y as i32) {
            return false;
        }
        let la = self.landmass_island_id(a.x, a.y);
        let lb = self.landmass_island_id(b.x, b.y);
        la != 0 && la == lb
    }

    pub fn chunk_terrain_version(&self, chunk_x: u16, chunk_y: u16) -> u32 {
        if chunk_x >= self.chunks_x || chunk_y >= self.chunks_y {
            return 0;
        }
        let cidx = (chunk_y as u32) * (self.chunks_x as u32) + (chunk_x as u32);
        self.chunk_versions[cidx as usize]
    }

    /// Packs dirty chunk coordinates modified at `tick >= since_tick` as `((chunk_y as u32) << 16) | (chunk_x as u32)`.
    /// Performs `0` heap allocations.
    pub fn copy_dirty_chunks(&self, out_chunk_coords: &mut [u32], since_tick: u32) -> u32 {
        let out_cap = out_chunk_coords.len() as u32;
        let mut written: u32 = 0;
        let mut cy: u16 = 0;
        while cy < self.chunks_y {
            let mut cx: u16 = 0;
            while cx < self.chunks_x {
                let cidx = (cy as u32) * (self.chunks_x as u32) + (cx as u32);
                if self.chunk_dirty_ticks[cidx as usize] >= since_tick {
                    if written >= out_cap {
                        return written;
                    }
                    out_chunk_coords[written as usize] = ((cy as u32) << 16) | (cx as u32);
                    written += 1;
                }
                cx += 1;
            }
            cy += 1;
        }
        written
    }

    pub fn begin_mutation_batch(&mut self) {
        self.batch_defer_island_flush = true;
    }

    pub fn end_mutation_batch(&mut self) {
        self.batch_defer_island_flush = false;
        self.flush_dirty_islands();
    }

    /// Replaces tile `(x, y)` and updates local clearances, chunk version, and connected islands (`0` heap allocs).
    pub fn set_tile(&mut self, x: u16, y: u16, tile: TilePacked4B, current_tick: u32) {
        if x >= self.width || y >= self.height {
            return;
        }
        let idx = self.tile_index(x, y);
        if self.tiles[idx as usize] == tile {
            return;
        }
        self.tiles[idx as usize] = tile;
        self.mark_rect_chunks_dirty(x, y, 1, 1, current_tick);
        self.recompute_clearances_in_margin(x, y, 1, 1);
        self.dirty_domain_mask |= DIRTY_DOMAIN_ALL;
        if !self.batch_defer_island_flush {
            self.flush_dirty_islands();
        }
    }

    /// Synchronously blocks or unblocks a rectangular structure/obstacle footprint (`O(footprint)` + `O(perimeter)` local-ring fast path, `0` heap allocs).
    #[allow(clippy::too_many_arguments)]
    pub fn set_footprint_ground_blocked(
        &mut self,
        x0: u16,
        y0: u16,
        w: u16,
        h: u16,
        blocked: bool,
        restored_passability: u8,
        current_tick: u32,
    ) {
        if w == 0 || h == 0 || x0 >= self.width || y0 >= self.height {
            return;
        }
        let x_end = (x0.saturating_add(w)).min(self.width);
        let y_end = (y0.saturating_add(h)).min(self.height);
        let eff_w = x_end - x0;
        let eff_h = y_end - y0;

        let mut any_deep_naval_changed = false;
        let mut ty = y0;
        while ty < y_end {
            let mut tx = x0;
            while tx < x_end {
                let idx = self.tile_index(tx, ty);
                let mut t = self.tiles[idx as usize];
                let was_deep = t.is_deep_naval_only();
                if blocked {
                    t.set_passability_mask(PassabilityBits::NONE);
                } else {
                    t.set_passability_mask(restored_passability);
                }
                if t.is_deep_naval_only() != was_deep {
                    any_deep_naval_changed = true;
                }
                self.tiles[idx as usize] = t;
                tx += 1;
            }
            ty += 1;
        }

        self.mark_rect_chunks_dirty(x0, y0, eff_w, eff_h, current_tick);
        self.recompute_clearances_in_margin(x0, y0, eff_w, eff_h);

        // Attempt O(perimeter) local-ring island update for Ground, Naval, Amphibious before falling back to full BFS
        if !self.try_update_footprint_islands_local_ring(
            NavDomain::Ground,
            x0,
            y0,
            eff_w,
            eff_h,
            blocked,
        ) {
            self.dirty_domain_mask |= DIRTY_DOMAIN_GROUND;
        }
        if !self.try_update_footprint_islands_local_ring(
            NavDomain::Naval,
            x0,
            y0,
            eff_w,
            eff_h,
            blocked,
        ) {
            self.dirty_domain_mask |= DIRTY_DOMAIN_NAVAL;
        }
        if !self.try_update_footprint_islands_local_ring(
            NavDomain::Amphibious,
            x0,
            y0,
            eff_w,
            eff_h,
            blocked,
        ) {
            self.dirty_domain_mask |= DIRTY_DOMAIN_AMPHIB;
        }
        if any_deep_naval_changed {
            self.dirty_domain_mask |= DIRTY_DOMAIN_LANDMASS;
        }

        if !self.batch_defer_island_flush {
            self.flush_dirty_islands();
        }
    }

    /// Configures a dual-layer bridge span across `[x0..x0+w) × [y0..y0+h)` (`0` heap allocs).
    #[allow(clippy::too_many_arguments)]
    pub fn configure_bridge_span(
        &mut self,
        bridge_id: u8,
        x0: u16,
        y0: u16,
        w: u16,
        h: u16,
        deck_elevation: u8,
        water_elevation: u8,
        axis: BridgeAxis,
        intact: bool,
        water_navigable_under: bool,
        span_entity_id: u32,
        current_tick: u32,
    ) {
        let bid = (bridge_id & 0x0F) as u32;
        let rec = BridgeSpanRecord::new(
            bridge_id & 0x0F,
            deck_elevation,
            water_elevation,
            axis,
            intact,
            water_navigable_under,
            span_entity_id,
        );
        self.bridge_spans[bid as usize] = rec;

        let x_end = (x0.saturating_add(w)).min(self.width);
        let y_end = (y0.saturating_add(h)).min(self.height);
        let deck_delta = deck_elevation.saturating_sub(water_elevation) & 0x03;

        let mut ty = y0;
        while ty < y_end {
            let mut tx = x0;
            while tx < x_end {
                let idx = self.tile_index(tx, ty);
                let mut t = self.tiles[idx as usize];
                t.set_base_elevation(water_elevation & 0x03);
                t.set_upper_nav_bits(deck_elevation & 0x03);
                t.set_bridge_slope_encoding(axis, deck_delta);
                t.set_has_bridge(true);
                t.set_is_intact(intact);
                t.set_bridge_or_struct_id(bridge_id & 0x0F);

                let mut pass = PassabilityBits::NONE;
                if intact {
                    pass |= PassabilityBits::GROUND | PassabilityBits::AMPHIBIOUS;
                }
                if water_navigable_under {
                    pass |= PassabilityBits::NAVAL | PassabilityBits::AMPHIBIOUS;
                }
                t.set_passability_mask(pass);
                self.tiles[idx as usize] = t;
                tx += 1;
            }
            ty += 1;
        }

        self.mark_rect_chunks_dirty(
            x0,
            y0,
            x_end.saturating_sub(x0),
            y_end.saturating_sub(y0),
            current_tick,
        );
        self.recompute_clearances_in_margin(
            x0,
            y0,
            x_end.saturating_sub(x0),
            y_end.saturating_sub(y0),
        );
        self.dirty_domain_mask |= DIRTY_DOMAIN_ALL;
        if !self.batch_defer_island_flush {
            self.flush_dirty_islands();
        }
    }

    /// Toggles a dual-layer bridge between intact and destroyed (`0` heap allocs),
    /// keeping `Water` navigable underneath when destroyed.
    pub fn set_bridge_intact(&mut self, bridge_id: u8, intact: bool, current_tick: u32) -> bool {
        let bid = (bridge_id & 0x0F) as u32;
        if !self.bridge_spans[bid as usize].is_configured() {
            return false;
        }
        if self.bridge_spans[bid as usize].is_intact() == intact {
            return false;
        }
        self.bridge_spans[bid as usize].set_intact(intact);
        let water_under = self.bridge_spans[bid as usize].is_water_navigable_under();

        let mut min_x = self.width;
        let mut min_y = self.height;
        let mut max_x: u16 = 0;
        let mut max_y: u16 = 0;
        let mut any_tile = false;

        let mut ty: u16 = 0;
        while ty < self.height {
            let mut tx: u16 = 0;
            while tx < self.width {
                let idx = self.tile_index(tx, ty);
                let mut t = self.tiles[idx as usize];
                if t.has_bridge() && t.bridge_or_struct_id() == (bridge_id & 0x0F) {
                    t.set_is_intact(intact);
                    let mut pass = PassabilityBits::NONE;
                    if intact {
                        pass |= PassabilityBits::GROUND | PassabilityBits::AMPHIBIOUS;
                    }
                    if water_under {
                        pass |= PassabilityBits::NAVAL | PassabilityBits::AMPHIBIOUS;
                    }
                    t.set_passability_mask(pass);
                    self.tiles[idx as usize] = t;

                    if tx < min_x {
                        min_x = tx;
                    }
                    if ty < min_y {
                        min_y = ty;
                    }
                    if tx > max_x {
                        max_x = tx;
                    }
                    if ty > max_y {
                        max_y = ty;
                    }
                    any_tile = true;
                }
                tx += 1;
            }
            ty += 1;
        }

        if any_tile {
            let span_w = max_x - min_x + 1;
            let span_h = max_y - min_y + 1;
            self.mark_rect_chunks_dirty(min_x, min_y, span_w, span_h, current_tick);
            self.recompute_clearances_in_margin(min_x, min_y, span_w, span_h);
            self.dirty_domain_mask |=
                DIRTY_DOMAIN_GROUND | DIRTY_DOMAIN_AMPHIB | DIRTY_DOMAIN_LANDMASS;
            if !self.batch_defer_island_flush {
                self.flush_dirty_islands();
            }
        }
        any_tile
    }

    /// Registers a Hydro Dam (`0..=3`) and its breach outflow seed tile.
    pub fn configure_hydro_dam(
        &mut self,
        dam_id: u8,
        seed_tile: TileCoord,
        dam_entity_id: u32,
    ) -> bool {
        if dam_id as u32 >= MAX_HYDRO_DAMS
            || !self.in_bounds(seed_tile.x as i32, seed_tile.y as i32)
        {
            return false;
        }
        let d = dam_id as u32;
        self.dam_seed_tiles[d as usize] = seed_tile;
        self.dam_breach_states[d as usize] = DamBreachState {
            dam_id,
            is_breached: 0,
            max_wave_step: 0,
            breached_tick: 0,
            dam_entity_id,
        };
        self.dam_applied_step[d as usize] = 0;
        true
    }

    /// Marks `[x0..x0+w) × [y0..y0+h)` as `flood_basin = true` (`0` heap allocs).
    pub fn mark_flood_basin_rect(&mut self, x0: u16, y0: u16, w: u16, h: u16, current_tick: u32) {
        let x_end = (x0.saturating_add(w)).min(self.width);
        let y_end = (y0.saturating_add(h)).min(self.height);
        let mut ty = y0;
        while ty < y_end {
            let mut tx = x0;
            while tx < x_end {
                let idx = self.tile_index(tx, ty);
                let mut t = self.tiles[idx as usize];
                t.set_is_flood_basin(true);
                self.tiles[idx as usize] = t;
                tx += 1;
            }
            ty += 1;
        }
        if x_end > x0 && y_end > y0 {
            self.mark_rect_chunks_dirty(x0, y0, x_end - x0, y_end - y0, current_tick);
        }
    }

    /// Triggers a deterministic `u16` BFS flood wave from `dam_id` (`0` heap allocs, zero 4-bit overflow).
    pub fn breach_hydro_dam(&mut self, dam_id: u8, current_tick: u32) -> bool {
        if dam_id as u32 >= MAX_HYDRO_DAMS {
            return false;
        }
        let d = dam_id as u32;
        if self.dam_breach_states[d as usize].is_breached != 0 {
            return false;
        }
        let seed = self.dam_seed_tiles[d as usize];
        if !self.in_bounds(seed.x as i32, seed.y as i32) {
            return false;
        }
        let seed_idx = self.tile_index(seed.x, seed.y);
        if !self.tiles[seed_idx as usize].is_flood_basin() {
            return false;
        }

        // Compute deterministic cardinal BFS flood steps in `u16` across connected flood-basin tiles
        let mut head: u32 = 0;
        let mut tail: u32 = 0;
        let mut max_step: u16 = 1;

        if self.flood_plan_step[seed_idx as usize] == 0
            || self.flood_plan_step[seed_idx as usize] > 1
        {
            self.flood_plan_step[seed_idx as usize] = 1;
            self.flood_plan_dam[seed_idx as usize] = dam_id;
            self.bfs_queue_scratch[tail as usize] = seed_idx;
            tail += 1;
        }

        const CARD_DX: [i32; 4] = [0, 1, 0, -1];
        const CARD_DY: [i32; 4] = [-1, 0, 1, 0];

        while head < tail {
            let curr_idx = self.bfs_queue_scratch[head as usize];
            head += 1;
            let curr_step = self.flood_plan_step[curr_idx as usize];
            if curr_step > max_step {
                max_step = curr_step;
            }
            if curr_step == u16::MAX {
                continue;
            }
            let next_step = curr_step + 1;
            let cx = (curr_idx % (self.width as u32)) as i32;
            let cy = (curr_idx / (self.width as u32)) as i32;
            let curr_elev = self.tiles[curr_idx as usize].base_elevation();

            let mut dir_i: u32 = 0;
            while dir_i < 4 {
                let nx = cx + CARD_DX[dir_i as usize];
                let ny = cy + CARD_DY[dir_i as usize];
                if self.in_bounds(nx, ny) {
                    let nidx = self.tile_index(nx as u16, ny as u16);
                    let nt = self.tiles[nidx as usize];
                    // Flood water flows across flood-basin tiles at equal or lower base elevation
                    if nt.is_flood_basin() && nt.base_elevation() <= curr_elev {
                        let existing_step = self.flood_plan_step[nidx as usize];
                        let existing_dam = self.flood_plan_dam[nidx as usize];
                        let better = existing_step == 0
                            || next_step < existing_step
                            || (next_step == existing_step && dam_id < existing_dam);
                        if better {
                            self.flood_plan_step[nidx as usize] = next_step;
                            self.flood_plan_dam[nidx as usize] = dam_id;
                            if tail < (self.bfs_queue_scratch.len() as u32) {
                                self.bfs_queue_scratch[tail as usize] = nidx;
                                tail += 1;
                            }
                        }
                    }
                }
                dir_i += 1;
            }
        }

        self.dam_breach_states[d as usize].is_breached = 1;
        self.dam_breach_states[d as usize].breached_tick = current_tick;
        self.dam_breach_states[d as usize].max_wave_step = max_step;
        self.dam_applied_step[d as usize] = 0;

        // Immediately flood step 1 on breach tick
        let _ = self.step_flood_waves(current_tick);
        true
    }

    /// Advances all active Hydro Dam flood waves (`1` `16`-tile chunk per `15` ticks -> `240` ticks across `16` chunks).
    /// Coalesces all flooded tile conversions into `<= 1` zero-alloc island rebuild per domain per tick.
    pub fn step_flood_waves(&mut self, current_tick: u32) -> u32 {
        let mut newly_flooded_count: u32 = 0;
        let mut any_frontier_advanced = false;
        let mut target_frontiers = [0_u16; 4];

        let mut d: u32 = 0;
        while d < MAX_HYDRO_DAMS {
            let state = self.dam_breach_states[d as usize];
            if state.is_breached != 0 && current_tick >= state.breached_tick {
                let elapsed = (current_tick - state.breached_tick) as u64;
                // 1 chunk (16 tiles) per 15 ticks => step 1 at dt=0, step 17 at dt=15, step 257 at dt=240
                let raw_step = ((elapsed * 16) / 15) + 1;
                let clamped_target = if raw_step > (state.max_wave_step as u64) {
                    state.max_wave_step
                } else {
                    raw_step as u16
                };
                target_frontiers[d as usize] = clamped_target;
                if clamped_target > self.dam_applied_step[d as usize] {
                    any_frontier_advanced = true;
                }
            }
            d += 1;
        }

        if !any_frontier_advanced {
            return 0;
        }

        let mut min_x = self.width;
        let mut min_y = self.height;
        let mut max_x: u16 = 0;
        let mut max_y: u16 = 0;

        let mut ty: u16 = 0;
        while ty < self.height {
            let mut tx: u16 = 0;
            while tx < self.width {
                let idx = self.tile_index(tx, ty);
                let plan_step = self.flood_plan_step[idx as usize];
                let plan_dam = self.flood_plan_dam[idx as usize];
                if plan_step > 0 && (plan_dam as u32) < MAX_HYDRO_DAMS {
                    let prev_applied = self.dam_applied_step[plan_dam as usize];
                    let curr_target = target_frontiers[plan_dam as usize];
                    if plan_step > prev_applied
                        && plan_step <= curr_target
                        && self.flood_wave_step[idx as usize] == 0
                    {
                        self.flood_wave_step[idx as usize] = plan_step;
                        self.flood_source_dam_id[idx as usize] = plan_dam;

                        let mut t = self.tiles[idx as usize];
                        t.set_is_flooded(true);
                        let vis_clamped = if plan_step > 15 { 15 } else { plan_step as u8 };
                        t.set_visual_wave_step_clamped(vis_clamped);

                        // Permanently convert open basin tiles to Shallow_Amphibious
                        if t.has_bridge() {
                            let bid = t.bridge_or_struct_id() as u32;
                            let mut pass = PassabilityBits::AMPHIBIOUS;
                            if self.bridge_spans[bid as usize].is_intact() {
                                pass |= PassabilityBits::GROUND;
                            }
                            if self.bridge_spans[bid as usize].is_water_navigable_under() {
                                pass |= PassabilityBits::NAVAL;
                            }
                            t.set_passability_mask(pass);
                        } else {
                            t.set_passability_mask(PassabilityBits::SHALLOW_AMPHIBIOUS);
                        }
                        self.tiles[idx as usize] = t;
                        self.mark_rect_chunks_dirty(tx, ty, 1, 1, current_tick);

                        if tx < min_x {
                            min_x = tx;
                        }
                        if ty < min_y {
                            min_y = ty;
                        }
                        if tx > max_x {
                            max_x = tx;
                        }
                        if ty > max_y {
                            max_y = ty;
                        }
                        newly_flooded_count += 1;
                    }
                }
                tx += 1;
            }
            ty += 1;
        }

        let mut d_upd: u32 = 0;
        while d_upd < MAX_HYDRO_DAMS {
            if target_frontiers[d_upd as usize] > self.dam_applied_step[d_upd as usize] {
                self.dam_applied_step[d_upd as usize] = target_frontiers[d_upd as usize];
            }
            d_upd += 1;
        }

        if newly_flooded_count > 0 {
            let span_w = max_x - min_x + 1;
            let span_h = max_y - min_y + 1;
            self.recompute_clearances_in_margin(min_x, min_y, span_w, span_h);
            self.dirty_domain_mask |=
                DIRTY_DOMAIN_GROUND | DIRTY_DOMAIN_AMPHIB | DIRTY_DOMAIN_LANDMASS;
            if !self.batch_defer_island_flush {
                self.flush_dirty_islands();
            }
        }

        newly_flooded_count
    }

    pub fn is_tile_base_passable(&self, x: u16, y: u16, domain: NavDomain) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        if domain == NavDomain::Air {
            return true;
        }
        let idx = self.tile_index(x, y);
        let t = self.tiles[idx as usize];
        if t.has_bridge() {
            let bid = t.bridge_or_struct_id() as u32;
            let rec = self.bridge_spans[bid as usize];
            return match domain {
                NavDomain::Ground => rec.is_intact() && t.is_intact(),
                NavDomain::Naval => {
                    rec.is_water_navigable_under()
                        && (t.passability_mask() & PassabilityBits::NAVAL) != 0
                }
                NavDomain::Amphibious => {
                    (rec.is_intact() && t.is_intact())
                        || (rec.is_water_navigable_under()
                            && (t.passability_mask()
                                & (PassabilityBits::AMPHIBIOUS | PassabilityBits::NAVAL))
                                != 0)
                }
                NavDomain::Air => true,
            };
        }

        if t.slope_kind() == TileSlopeKind::Cliff {
            return false;
        }
        let mask = t.passability_mask();
        match domain {
            NavDomain::Ground => (mask & PassabilityBits::GROUND) != 0,
            NavDomain::Naval => (mask & PassabilityBits::NAVAL) != 0,
            NavDomain::Amphibious => (mask & PassabilityBits::AMPHIBIOUS) != 0,
            NavDomain::Air => true,
        }
    }

    pub fn is_tile_passable_for(
        &self,
        x: u16,
        y: u16,
        domain: NavDomain,
        clearance_tier: u8,
    ) -> bool {
        if !self.is_tile_base_passable(x, y, domain) {
            return false;
        }
        if domain == NavDomain::Air || clearance_tier == 0 {
            return true;
        }
        self.clearance_at(domain, x, y) >= clearance_tier
    }

    /// Symmetric non-corner-cutting step adjacency shared identically across `domain_island_id`,
    /// `ChunkedHpaStar`, and `LazyFlowField`.
    pub fn can_step_domain(
        &self,
        from_x: u16,
        from_y: u16,
        to_x: u16,
        to_y: u16,
        domain: NavDomain,
        clearance_tier: u8,
    ) -> bool {
        if !self.is_tile_passable_for(from_x, from_y, domain, clearance_tier)
            || !self.is_tile_passable_for(to_x, to_y, domain, clearance_tier)
        {
            return false;
        }
        let dx = (to_x as i32) - (from_x as i32);
        let dy = (to_y as i32) - (from_y as i32);
        let adx = dx.abs();
        let ady = dy.abs();
        if adx > 1 || ady > 1 || (adx == 0 && ady == 0) {
            return false;
        }
        if domain == NavDomain::Air {
            return true;
        }
        if adx + ady == 1 {
            return self.can_cardinal_base_step(from_x, from_y, to_x, to_y, domain);
        }
        // Non-corner-cutting diagonal: both orthogonal intermediate tiles & all 4 cardinal quad edges must be passable
        if !self.is_tile_passable_for(to_x, from_y, domain, clearance_tier)
            || !self.is_tile_passable_for(from_x, to_y, domain, clearance_tier)
        {
            return false;
        }
        self.can_cardinal_base_step(from_x, from_y, to_x, from_y, domain)
            && self.can_cardinal_base_step(from_x, from_y, from_x, to_y, domain)
            && self.can_cardinal_base_step(to_x, from_y, to_x, to_y, domain)
            && self.can_cardinal_base_step(from_x, to_y, to_x, to_y, domain)
    }

    /// Pure-integer supercover line-of-sight passability test (`0` heap allocs, `0` floats).
    /// Returns `true` iff `src` -> `dst` is unobstructed within `max_chebyshev_tiles` so RVO
    /// can steer straight without building a full-grid `LazyFlowField`.
    pub fn has_unobstructed_line(
        &self,
        src: TileCoord,
        dst: TileCoord,
        domain: NavDomain,
        clearance_tier: u8,
        max_chebyshev_tiles: u16,
    ) -> bool {
        if domain == NavDomain::Air {
            return true;
        }
        if src == dst {
            return true;
        }
        let dx_i = (dst.x as i32) - (src.x as i32);
        let dy_i = (dst.y as i32) - (src.y as i32);
        let adx = dx_i.abs();
        let ady = dy_i.abs();
        if adx.max(ady) > (max_chebyshev_tiles as i32) {
            return false;
        }
        if !self.is_tile_passable_for(src.x, src.y, domain, clearance_tier)
            || !self.is_tile_passable_for(dst.x, dst.y, domain, clearance_tier)
        {
            return false;
        }

        let sx = dx_i.signum();
        let sy = dy_i.signum();
        let mut x = src.x as i32;
        let mut y = src.y as i32;
        let mut err = adx - ady;
        let mut guard: i32 = adx + ady + 2;

        while (x != (dst.x as i32) || y != (dst.y as i32)) && guard > 0 {
            guard -= 1;
            let e2 = err * 2;
            let step_x = e2 > -ady;
            let step_y = e2 < adx;
            let nx = if step_x { x + sx } else { x };
            let ny = if step_y { y + sy } else { y };
            if step_x {
                err -= ady;
            }
            if step_y {
                err += adx;
            }
            let cur_x = x as u16;
            let cur_y = y as u16;
            let nxt_x = nx as u16;
            let nxt_y = ny as u16;
            let step_ok = if domain == NavDomain::Ground
                && nxt_x < self.width
                && nxt_y < self.height
            {
                let w_u32 = self.width as u32;
                let c_idx = (cur_y as u32) * w_u32 + (cur_x as u32);
                let n_idx = (nxt_y as u32) * w_u32 + (nxt_x as u32);
                let ta = self.tiles[c_idx as usize];
                let tb = self.tiles[n_idx as usize];
                if !ta.has_bridge()
                    && !tb.has_bridge()
                    && ta.slope_kind() == TileSlopeKind::Flat
                    && tb.slope_kind() == TileSlopeKind::Flat
                    && (ta.passability_mask() & PassabilityBits::GROUND) != 0
                    && (tb.passability_mask() & PassabilityBits::GROUND) != 0
                    && ta.base_elevation() == tb.base_elevation()
                    && (clearance_tier == 0
                        || (self.clearance_ground[c_idx as usize] >= clearance_tier
                            && self.clearance_ground[n_idx as usize] >= clearance_tier))
                {
                    if step_x && step_y {
                        let i1 = (cur_y as u32) * w_u32 + (nxt_x as u32);
                        let i2 = (nxt_y as u32) * w_u32 + (cur_x as u32);
                        let t1 = self.tiles[i1 as usize];
                        let t2 = self.tiles[i2 as usize];
                        if !t1.has_bridge()
                            && !t2.has_bridge()
                            && t1.slope_kind() == TileSlopeKind::Flat
                            && t2.slope_kind() == TileSlopeKind::Flat
                            && (t1.passability_mask() & PassabilityBits::GROUND) != 0
                            && (t2.passability_mask() & PassabilityBits::GROUND) != 0
                            && t1.base_elevation() == ta.base_elevation()
                            && t2.base_elevation() == ta.base_elevation()
                            && (clearance_tier == 0
                                || (self.clearance_ground[i1 as usize] >= clearance_tier
                                    && self.clearance_ground[i2 as usize] >= clearance_tier))
                        {
                            true
                        } else {
                            self.can_step_domain(cur_x, cur_y, nxt_x, nxt_y, domain, clearance_tier)
                        }
                    } else {
                        true
                    }
                } else {
                    self.can_step_domain(cur_x, cur_y, nxt_x, nxt_y, domain, clearance_tier)
                }
            } else {
                self.can_step_domain(cur_x, cur_y, nxt_x, nxt_y, domain, clearance_tier)
            };
            if !step_ok {
                return false;
            }
            x = nx;
            y = ny;
        }
        x == (dst.x as i32) && y == (dst.y as i32)
    }

    pub fn can_cardinal_base_step_assuming_passable(
        &self,
        ax: u16,
        ay: u16,
        bx: u16,
        by: u16,
        domain: NavDomain,
    ) -> bool {
        match domain {
            NavDomain::Air => true,
            NavDomain::Naval => {
                let ta = self.tile_at(ax, ay);
                let tb = self.tile_at(bx, by);
                self.effective_water_elevation(ta) == self.effective_water_elevation(tb)
            }
            NavDomain::Ground => self.can_cardinal_surface_ramp_or_deck_step(ax, ay, bx, by),
            NavDomain::Amphibious => {
                self.can_cardinal_surface_ramp_or_deck_step(ax, ay, bx, by)
                    || self.can_cardinal_amphib_water_or_shore_step(ax, ay, bx, by)
            }
        }
    }

    fn can_cardinal_base_step(
        &self,
        ax: u16,
        ay: u16,
        bx: u16,
        by: u16,
        domain: NavDomain,
    ) -> bool {
        if !self.is_tile_base_passable(ax, ay, domain)
            || !self.is_tile_base_passable(bx, by, domain)
        {
            return false;
        }
        self.can_cardinal_base_step_assuming_passable(ax, ay, bx, by, domain)
    }

    fn effective_water_elevation(&self, t: TilePacked4B) -> u8 {
        if t.has_bridge() {
            let bid = t.bridge_or_struct_id() as u32;
            self.bridge_spans[bid as usize].water_elevation
        } else {
            t.base_elevation()
        }
    }

    fn effective_ground_elevation(&self, t: TilePacked4B) -> u8 {
        if t.has_bridge() && t.is_intact() {
            let bid = t.bridge_or_struct_id() as u32;
            self.bridge_spans[bid as usize].deck_elevation
        } else {
            t.base_elevation()
        }
    }

    fn can_cardinal_surface_ramp_or_deck_step(&self, ax: u16, ay: u16, bx: u16, by: u16) -> bool {
        let ta = self.tile_at(ax, ay);
        let tb = self.tile_at(bx, by);
        let dx = (bx as i32) - (ax as i32);
        let dy = (by as i32) - (ay as i32);

        let a_bridge = ta.has_bridge() && ta.is_intact();
        let b_bridge = tb.has_bridge() && tb.is_intact();

        // Bridge deck railing constraint: bridge <-> non-bridge (or different bridge) must step along bridge axis
        if a_bridge || b_bridge {
            let same_bridge =
                a_bridge && b_bridge && ta.bridge_or_struct_id() == tb.bridge_or_struct_id();
            if !same_bridge {
                if a_bridge && !Self::step_matches_bridge_axis(ta.bridge_axis(), dx, dy) {
                    return false;
                }
                if b_bridge && !Self::step_matches_bridge_axis(tb.bridge_axis(), dx, dy) {
                    return false;
                }
            }
        }

        let ea = self.effective_ground_elevation(ta);
        let eb = self.effective_ground_elevation(tb);
        let sa = if a_bridge {
            TileSlopeKind::BridgeDeck
        } else {
            ta.slope_kind()
        };
        let sb = if b_bridge {
            TileSlopeKind::BridgeDeck
        } else {
            tb.slope_kind()
        };

        if sa == TileSlopeKind::Cliff || sb == TileSlopeKind::Cliff {
            return false;
        }

        if sa != TileSlopeKind::Ramp && sb != TileSlopeKind::Ramp {
            return ea == eb;
        }

        if sa == TileSlopeKind::Ramp && sb == TileSlopeKind::Ramp {
            let ca = ta.ramp_climb_dir();
            let cb = tb.ramp_climb_dir();
            if ea == eb && ca == cb {
                return true;
            }
            let (ux, uy) = ca.step_delta();
            if ca == cb && eb == ea + 1 && dx == ux && dy == uy {
                return true;
            }
            if ca == cb && ea == eb + 1 && dx == -ux && dy == -uy {
                return true;
            }
            return false;
        }

        // Exactly one endpoint is a Ramp: verify symmetric entry/exit along ramp climb direction
        if sa == TileSlopeKind::Ramp {
            Self::ramp_connects_to_flat(ea, ta.ramp_climb_dir(), eb, dx, dy)
        } else {
            Self::ramp_connects_to_flat(eb, tb.ramp_climb_dir(), ea, -dx, -dy)
        }
    }

    fn ramp_connects_to_flat(
        ramp_base_elev: u8,
        climb_dir: CardinalDir,
        flat_elev: u8,
        step_from_ramp_dx: i32,
        step_from_ramp_dy: i32,
    ) -> bool {
        let (ux, uy) = climb_dir.step_delta();
        // Stepping uphill off ramp onto flat(ramp_base_elev + 1)
        if flat_elev == ramp_base_elev + 1 && step_from_ramp_dx == ux && step_from_ramp_dy == uy {
            return true;
        }
        // Stepping downhill off ramp onto flat(ramp_base_elev)
        if flat_elev == ramp_base_elev && step_from_ramp_dx == -ux && step_from_ramp_dy == -uy {
            return true;
        }
        false
    }

    const fn step_matches_bridge_axis(axis: BridgeAxis, dx: i32, dy: i32) -> bool {
        match axis {
            BridgeAxis::NorthSouth => dx == 0 && dy != 0,
            BridgeAxis::EastWest => dy == 0 && dx != 0,
        }
    }

    fn can_cardinal_amphib_water_or_shore_step(&self, ax: u16, ay: u16, bx: u16, by: u16) -> bool {
        let ta = self.tile_at(ax, ay);
        let tb = self.tile_at(bx, by);
        let sa = ta.slope_kind();
        let sb = tb.slope_kind();
        if sa == TileSlopeKind::Cliff || sb == TileSlopeKind::Cliff {
            return false;
        }
        if (!ta.has_bridge() && sa == TileSlopeKind::Ramp)
            || (!tb.has_bridge() && sb == TileSlopeKind::Ramp)
        {
            return false;
        }
        let a_water_elev = self.effective_water_elevation(ta);
        let b_water_elev = self.effective_water_elevation(tb);
        a_water_elev == b_water_elev
    }

    /// Logical height `z_cm` at `(x_cm, y_cm)` for ground/surface rendering & locomotion.
    pub fn sample_surface_z_cm(&self, x_cm: i32, y_cm: i32, domain: NavDomain) -> i32 {
        let tc = self.world_cm_to_clamped_tile(x_cm, y_cm);
        let t = self.tile_at(tc.x, tc.y);
        if domain == NavDomain::Naval {
            return (self.effective_water_elevation(t) as i32) * ELEVATION_STEP_CM;
        }
        let base_z = (self.effective_ground_elevation(t) as i32) * ELEVATION_STEP_CM;
        if !(t.has_bridge() && t.is_intact()) && t.slope_kind() == TileSlopeKind::Ramp {
            let local_x = x_cm - (tc.x as i32) * TILE_SIZE_CM;
            let local_y = y_cm - (tc.y as i32) * TILE_SIZE_CM;
            let frac_cm = match t.ramp_climb_dir() {
                CardinalDir::North => (TILE_SIZE_CM - local_y).clamp(0, TILE_SIZE_CM),
                CardinalDir::East => local_x.clamp(0, TILE_SIZE_CM),
                CardinalDir::South => local_y.clamp(0, TILE_SIZE_CM),
                CardinalDir::West => (TILE_SIZE_CM - local_x).clamp(0, TILE_SIZE_CM),
            };
            return base_z + (frac_cm * ELEVATION_STEP_CM) / TILE_SIZE_CM;
        }
        base_z
    }

    fn mark_rect_chunks_dirty(&mut self, x0: u16, y0: u16, w: u16, h: u16, current_tick: u32) {
        if w == 0 || h == 0 {
            return;
        }
        let cx0 = x0 / CHUNK_SIDE_TILES;
        let cy0 = y0 / CHUNK_SIDE_TILES;
        let cx1 = (x0 + w - 1) / CHUNK_SIDE_TILES;
        let cy1 = (y0 + h - 1) / CHUNK_SIDE_TILES;

        let mut cy = cy0;
        while cy <= cy1 && cy < self.chunks_y {
            let mut cx = cx0;
            while cx <= cx1 && cx < self.chunks_x {
                let cidx = (cy as u32) * (self.chunks_x as u32) + (cx as u32);
                self.chunk_versions[cidx as usize] =
                    self.chunk_versions[cidx as usize].wrapping_add(1);
                if self.chunk_versions[cidx as usize] == 0 {
                    self.chunk_versions[cidx as usize] = 1;
                }
                self.chunk_dirty_ticks[cidx as usize] = current_tick;
                cx += 1;
            }
            cy += 1;
        }
        self.recompute_version_digest();
    }

    fn recompute_version_digest(&mut self) {
        let mut hasher = DeterministicXxh64::new(CANONICAL_XXH64_SEED ^ 0x5445_5256_0001);
        hasher.write_u16_le(self.width);
        hasher.write_u16_le(self.height);
        let count = self.chunk_versions.len() as u32;
        let mut i: u32 = 0;
        while i < count {
            hasher.write_u32_le(self.chunk_versions[i as usize]);
            i += 1;
        }
        self.terrain_version_digest = hasher.finish();
    }

    fn recompute_all_clearances_and_islands(&mut self) {
        self.recompute_clearances_in_margin(0, 0, self.width, self.height);
        self.dirty_domain_mask = DIRTY_DOMAIN_ALL;
        self.flush_dirty_islands();
    }

    fn recompute_clearances_in_margin(&mut self, x0: u16, y0: u16, w: u16, h: u16) {
        let rx0 = x0.saturating_sub(2);
        let ry0 = y0.saturating_sub(2);
        let rx1 = (x0.saturating_add(w).saturating_add(2)).min(self.width);
        let ry1 = (y0.saturating_add(h).saturating_add(2)).min(self.height);

        let mut ty = ry0;
        while ty < ry1 {
            let mut tx = rx0;
            while tx < rx1 {
                let idx = self.tile_index(tx, ty);
                let cg = self.compute_single_tile_clearance(tx, ty, NavDomain::Ground);
                let cn = self.compute_single_tile_clearance(tx, ty, NavDomain::Naval);
                let ca = self.compute_single_tile_clearance(tx, ty, NavDomain::Amphibious);
                self.clearance_ground[idx as usize] = cg;
                self.clearance_naval[idx as usize] = cn;
                self.clearance_amphib[idx as usize] = ca;

                let mut t = self.tiles[idx as usize];
                if !t.has_bridge() {
                    t.set_upper_nav_bits(cg);
                    self.tiles[idx as usize] = t;
                }
                tx += 1;
            }
            ty += 1;
        }
    }

    fn compute_single_tile_clearance(&self, x: u16, y: u16, domain: NavDomain) -> u8 {
        if !self.is_tile_base_passable(x, y, domain) {
            return 0;
        }

        // Tier 2 (Colossus / Capital Ship): symmetric 3x3 single-step neighborhood around (x, y)
        if x > 0 && y > 0 && x + 1 < self.width && y + 1 < self.height {
            let mut all_3x3 = true;
            let mut dir_i: u32 = 0;
            while dir_i < 8 {
                let nx = ((x as i32) + DIR8_DX[dir_i as usize]) as u16;
                let ny = ((y as i32) + DIR8_DY[dir_i as usize]) as u16;
                if !self.can_step_domain(x, y, nx, ny, domain, 0) {
                    all_3x3 = false;
                    break;
                }
                dir_i += 1;
            }
            if all_3x3 {
                return 2;
            }
        }

        // Tier 1 (MBT / Escort Ship / 2x2 Bridge Span): belongs to at least one connected 2x2 passable block
        const QUADS: [(i32, i32); 4] = [(1, 1), (-1, 1), (1, -1), (-1, -1)];
        let mut q_i: u32 = 0;
        while q_i < 4 {
            let (ox, oy) = QUADS[q_i as usize];
            let nx = (x as i32) + ox;
            let ny = (y as i32) + oy;
            if self.in_bounds(nx, ny) {
                let ux = nx as u16;
                let uy = ny as u16;
                if self.can_step_domain(x, y, ux, y, domain, 0)
                    && self.can_step_domain(x, y, x, uy, domain, 0)
                    && self.can_step_domain(x, y, ux, uy, domain, 0)
                {
                    return 1;
                }
            }
            q_i += 1;
        }

        0
    }

    /// `O(perimeter)` local-ring connectivity fast path for open-field building footprints (`0` heap allocs).
    fn try_update_footprint_islands_local_ring(
        &mut self,
        domain: NavDomain,
        x0: u16,
        y0: u16,
        w: u16,
        h: u16,
        blocked: bool,
    ) -> bool {
        if w > 12 || h > 12 {
            return false;
        }
        // Require the 1-tile ring to sit completely inside map bounds so border cuts safely trigger exact BFS
        if x0 == 0 || y0 == 0 || x0 + w >= self.width || y0 + h >= self.height {
            return false;
        }

        let rx0 = x0 - 1;
        let ry0 = y0 - 1;
        let rx1 = x0 + w;
        let ry1 = y0 + h;

        let mut ring_coords = [TileCoord::new(0, 0); 64];
        let mut ring_len: u32 = 0;

        let mut ty = ry0;
        while ty <= ry1 {
            let mut tx = rx0;
            while tx <= rx1 {
                let on_ring = tx == rx0 || tx == rx1 || ty == ry0 || ty == ry1;
                if on_ring && self.is_tile_base_passable(tx, ty, domain) {
                    if ring_len >= 64 {
                        return false;
                    }
                    ring_coords[ring_len as usize] = TileCoord::new(tx, ty);
                    ring_len += 1;
                }
                tx += 1;
            }
            ty += 1;
        }

        if ring_len == 0 {
            return false;
        }

        let first = ring_coords[0];
        let expected_island = self.domain_island_id(domain, first.x, first.y);
        if expected_island == 0 {
            return false;
        }

        let mut ri: u32 = 1;
        while ri < ring_len {
            let rc = ring_coords[ri as usize];
            if self.domain_island_id(domain, rc.x, rc.y) != expected_island {
                return false;
            }
            ri += 1;
        }

        if blocked {
            // Verify all passable perimeter tiles remain mutually connected purely within the 1-tile ring
            let mut visited_mask: u64 = 1;
            let mut queue = [0_u8; 64];
            let mut q_head: u32 = 0;
            let mut q_tail: u32 = 1;
            let mut visited_count: u32 = 1;

            while q_head < q_tail {
                let cur_i = queue[q_head as usize] as u32;
                q_head += 1;
                let cur_c = ring_coords[cur_i as usize];

                let mut cand_i: u32 = 0;
                while cand_i < ring_len {
                    let bit = 1_u64 << cand_i;
                    if (visited_mask & bit) == 0 {
                        let cand_c = ring_coords[cand_i as usize];
                        let dx = ((cand_c.x as i32) - (cur_c.x as i32)).abs();
                        let dy = ((cand_c.y as i32) - (cur_c.y as i32)).abs();
                        if dx <= 1
                            && dy <= 1
                            && self.can_step_domain(cur_c.x, cur_c.y, cand_c.x, cand_c.y, domain, 0)
                        {
                            visited_mask |= bit;
                            queue[q_tail as usize] = cand_i as u8;
                            q_tail += 1;
                            visited_count += 1;
                        }
                    }
                    cand_i += 1;
                }
            }

            if visited_count != ring_len {
                return false;
            }

            let mut iy = y0;
            while iy < y0 + h {
                let mut ix = x0;
                while ix < x0 + w {
                    self.set_domain_island_entry(domain, ix, iy, 0);
                    ix += 1;
                }
                iy += 1;
            }
            true
        } else {
            // Unblocking: verify every interior tile is base-passable and connected to the unified ring island
            let mut iy = y0;
            while iy < y0 + h {
                let mut ix = x0;
                while ix < x0 + w {
                    if !self.is_tile_base_passable(ix, iy, domain) {
                        return false;
                    }
                    ix += 1;
                }
                iy += 1;
            }
            // Verify interior connects to at least one ring tile via can_step_domain
            let mut connected_to_ring = false;
            let mut cy = y0;
            while cy < y0 + h && !connected_to_ring {
                let mut cx = x0;
                while cx < x0 + w {
                    let mut rk: u32 = 0;
                    while rk < ring_len {
                        let rc = ring_coords[rk as usize];
                        if self.can_step_domain(cx, cy, rc.x, rc.y, domain, 0) {
                            connected_to_ring = true;
                            break;
                        }
                        rk += 1;
                    }
                    if connected_to_ring {
                        break;
                    }
                    cx += 1;
                }
                cy += 1;
            }
            if !connected_to_ring {
                return false;
            }
            let mut fy = y0;
            while fy < y0 + h {
                let mut fx = x0;
                while fx < x0 + w {
                    self.set_domain_island_entry(domain, fx, fy, expected_island);
                    fx += 1;
                }
                fy += 1;
            }
            true
        }
    }

    fn set_domain_island_entry(&mut self, domain: NavDomain, x: u16, y: u16, island_id: u16) {
        let idx = self.tile_index(x, y);
        match domain {
            NavDomain::Ground => self.island_ground[idx as usize] = island_id,
            NavDomain::Naval => self.island_naval[idx as usize] = island_id,
            NavDomain::Amphibious => self.island_amphib[idx as usize] = island_id,
            NavDomain::Air => {}
        }
    }

    /// Coalesced zero-allocation connected-component rebuild (`<= 1` pass per dirty domain).
    pub fn flush_dirty_islands(&mut self) {
        let mask = self.dirty_domain_mask;
        if mask == 0 {
            return;
        }
        if (mask & DIRTY_DOMAIN_GROUND) != 0 {
            self.rebuild_domain_islands_zero_alloc(NavDomain::Ground);
        }
        if (mask & DIRTY_DOMAIN_NAVAL) != 0 {
            self.rebuild_domain_islands_zero_alloc(NavDomain::Naval);
        }
        if (mask & DIRTY_DOMAIN_AMPHIB) != 0 {
            self.rebuild_domain_islands_zero_alloc(NavDomain::Amphibious);
        }
        if (mask & DIRTY_DOMAIN_LANDMASS) != 0 {
            self.rebuild_landmass_islands_zero_alloc();
        }
        self.dirty_domain_mask = 0;
    }

    fn rebuild_domain_islands_zero_alloc(&mut self, domain: NavDomain) {
        if domain == NavDomain::Air {
            return;
        }
        let width = self.width;
        let height = self.height;
        let w_u32 = width as u32;
        let w_i32 = width as i32;
        let total = w_u32 * (height as u32);
        let nbr_offset: [i32; 8] = [
            1,
            w_i32 + 1,
            w_i32,
            w_i32 - 1,
            -1,
            -w_i32 - 1,
            -w_i32,
            -w_i32 + 1,
        ];

        let mut pass_scratch = core::mem::take(&mut self.pass_scratch);
        let mut adj_scratch = core::mem::take(&mut self.adj_scratch);
        self.write_adj_mask_fast(domain, 0, &mut pass_scratch, &mut adj_scratch);
        self.pass_scratch = pass_scratch;

        let island_slice: &mut [u16] = match domain {
            NavDomain::Ground => &mut self.island_ground,
            NavDomain::Naval => &mut self.island_naval,
            NavDomain::Amphibious => &mut self.island_amphib,
            NavDomain::Air => {
                self.adj_scratch = adj_scratch;
                return;
            }
        };
        island_slice.fill(0);

        let mut next_island_id: u16 = 1;
        let mut start_idx: u32 = 0;
        while start_idx < total {
            if island_slice[start_idx as usize] == 0
                && (self.pass_scratch[start_idx as usize] & 1) != 0
            {
                let assigned_id = next_island_id;
                next_island_id = next_island_id.saturating_add(1);
                if next_island_id == 0 {
                    next_island_id = u16::MAX;
                }

                island_slice[start_idx as usize] = assigned_id;
                self.bfs_queue_scratch[0] = start_idx;
                let mut head: u32 = 0;
                let mut tail: u32 = 1;

                while head < tail {
                    let cur_idx = self.bfs_queue_scratch[head as usize];
                    head += 1;
                    let mut m = adj_scratch[cur_idx as usize];
                    while m != 0 {
                        let d = m.trailing_zeros() as u8;
                        m &= m - 1;
                        let n_idx = ((cur_idx as i32) + nbr_offset[d as usize]) as u32;
                        if island_slice[n_idx as usize] == 0 {
                            island_slice[n_idx as usize] = assigned_id;
                            self.bfs_queue_scratch[tail as usize] = n_idx;
                            tail += 1;
                        }
                    }
                }
            }
            start_idx += 1;
        }
        self.adj_scratch = adj_scratch;
    }

    fn rebuild_landmass_islands_zero_alloc(&mut self) {
        self.island_landmass.fill(0);
        let mut next_id: u16 = 1;
        const CARD_DX: [i32; 4] = [0, 1, 0, -1];
        const CARD_DY: [i32; 4] = [-1, 0, 1, 0];

        let mut sy: u16 = 0;
        while sy < self.height {
            let mut sx: u16 = 0;
            while sx < self.width {
                let sidx = self.tile_index(sx, sy);
                if self.island_landmass[sidx as usize] == 0
                    && !self.tiles[sidx as usize].is_deep_naval_only()
                {
                    let assigned = next_id;
                    next_id = next_id.saturating_add(1);
                    self.island_landmass[sidx as usize] = assigned;
                    self.bfs_queue_scratch[0] = sidx;
                    let mut head: u32 = 0;
                    let mut tail: u32 = 1;

                    while head < tail {
                        let cur = self.bfs_queue_scratch[head as usize];
                        head += 1;
                        let cx = (cur % (self.width as u32)) as i32;
                        let cy = (cur / (self.width as u32)) as i32;

                        let mut k: u32 = 0;
                        while k < 4 {
                            let nx = cx + CARD_DX[k as usize];
                            let ny = cy + CARD_DY[k as usize];
                            if self.in_bounds(nx, ny) {
                                let nidx = self.tile_index(nx as u16, ny as u16);
                                if self.island_landmass[nidx as usize] == 0
                                    && !self.tiles[nidx as usize].is_deep_naval_only()
                                {
                                    self.island_landmass[nidx as usize] = assigned;
                                    self.bfs_queue_scratch[tail as usize] = nidx;
                                    tail += 1;
                                }
                            }
                            k += 1;
                        }
                    }
                }
                sx += 1;
            }
            sy += 1;
        }
    }

    pub fn hash_into(&self, hasher: &mut DeterministicXxh64) {
        hasher.write_u16_le(self.width);
        hasher.write_u16_le(self.height);
        hasher.write_u64_le(self.terrain_version_digest);

        let tile_count = self.tiles.len() as u32;
        let mut i: u32 = 0;
        while i < tile_count {
            hasher.update(&self.tiles[i as usize].to_le_bytes());
            i += 1;
        }
        let mut b: u32 = 0;
        while b < MAX_BRIDGE_SPANS {
            hasher.update(&self.bridge_spans[b as usize].to_le_bytes());
            b += 1;
        }
        let mut d: u32 = 0;
        while d < MAX_HYDRO_DAMS {
            hasher.update(&self.dam_breach_states[d as usize].to_le_bytes());
            hasher.write_u16_le(self.dam_applied_step[d as usize]);
            d += 1;
        }
        let mut f: u32 = 0;
        while f < tile_count {
            let step = self.flood_wave_step[f as usize];
            if step != 0 {
                hasher.write_u32_le(f);
                hasher.write_u16_le(step);
                hasher.write_u8(self.flood_source_dam_id[f as usize]);
            }
            f += 1;
        }
    }

    pub fn write_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_u16_le(self.width)?;
        w.write_u16_le(self.height)?;

        let tile_count = self.tiles.len() as u32;
        let mut i: u32 = 0;
        while i < tile_count {
            w.write_bytes(&self.tiles[i as usize].to_le_bytes())?;
            i += 1;
        }

        let mut b: u32 = 0;
        while b < MAX_BRIDGE_SPANS {
            w.write_bytes(&self.bridge_spans[b as usize].to_le_bytes())?;
            b += 1;
        }

        let mut d: u32 = 0;
        while d < MAX_HYDRO_DAMS {
            w.write_bytes(&self.dam_breach_states[d as usize].to_le_bytes())?;
            w.write_u16_le(self.dam_seed_tiles[d as usize].x)?;
            w.write_u16_le(self.dam_seed_tiles[d as usize].y)?;
            w.write_u16_le(self.dam_applied_step[d as usize])?;
            d += 1;
        }

        let chunk_count = self.chunk_versions.len() as u32;
        let mut c: u32 = 0;
        while c < chunk_count {
            w.write_u32_le(self.chunk_versions[c as usize])?;
            w.write_u32_le(self.chunk_dirty_ticks[c as usize])?;
            c += 1;
        }

        // Sparse encoding for active/planned flood steps keeps dry-map snapshots ultra-compact
        let mut flood_entries: u32 = 0;
        let mut fi: u32 = 0;
        while fi < tile_count {
            if self.flood_wave_step[fi as usize] != 0 || self.flood_plan_step[fi as usize] != 0 {
                flood_entries += 1;
            }
            fi += 1;
        }
        w.write_u32_le(flood_entries)?;

        let mut fj: u32 = 0;
        while fj < tile_count {
            let ws = self.flood_wave_step[fj as usize];
            let ps = self.flood_plan_step[fj as usize];
            if ws != 0 || ps != 0 {
                w.write_u32_le(fj)?;
                w.write_u16_le(ws)?;
                w.write_u8(self.flood_source_dam_id[fj as usize])?;
                w.write_u16_le(ps)?;
                w.write_u8(self.flood_plan_dam[fj as usize])?;
            }
            fj += 1;
        }

        Ok(())
    }

    pub fn read_snapshot(&mut self, r: &mut SnapshotReader<'_>) -> Result<(), SnapshotError> {
        let w = r.read_u16_le()?;
        let h = r.read_u16_le()?;
        if w != self.width || h != self.height {
            return Err(SnapshotError::InvalidData);
        }

        let tile_count = self.tiles.len() as u32;
        let mut i: u32 = 0;
        while i < tile_count {
            let raw = r.read_exact(4)?;
            self.tiles[i as usize] = TilePacked4B::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
            i += 1;
        }

        let mut b: u32 = 0;
        while b < MAX_BRIDGE_SPANS {
            let raw = r.read_exact(8)?;
            self.bridge_spans[b as usize] = BridgeSpanRecord::from_le_bytes([
                raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
            ]);
            b += 1;
        }

        let mut d: u32 = 0;
        while d < MAX_HYDRO_DAMS {
            let raw = r.read_exact(12)?;
            self.dam_breach_states[d as usize] = DamBreachState::from_le_bytes([
                raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7], raw[8], raw[9],
                raw[10], raw[11],
            ]);
            let sx = r.read_u16_le()?;
            let sy = r.read_u16_le()?;
            self.dam_seed_tiles[d as usize] = TileCoord::new(sx, sy);
            self.dam_applied_step[d as usize] = r.read_u16_le()?;
            d += 1;
        }

        let chunk_count = self.chunk_versions.len() as u32;
        let mut c: u32 = 0;
        while c < chunk_count {
            self.chunk_versions[c as usize] = r.read_u32_le()?;
            self.chunk_dirty_ticks[c as usize] = r.read_u32_le()?;
            c += 1;
        }

        self.flood_wave_step.fill(0);
        self.flood_source_dam_id.fill(0xFF);
        self.flood_plan_step.fill(0);
        self.flood_plan_dam.fill(0xFF);

        let flood_entries = r.read_u32_le()?;
        if flood_entries > tile_count {
            return Err(SnapshotError::InvalidData);
        }
        let mut k: u32 = 0;
        while k < flood_entries {
            let idx = r.read_u32_le()?;
            if idx >= tile_count {
                return Err(SnapshotError::InvalidData);
            }
            self.flood_wave_step[idx as usize] = r.read_u16_le()?;
            self.flood_source_dam_id[idx as usize] = r.read_u8()?;
            self.flood_plan_step[idx as usize] = r.read_u16_le()?;
            self.flood_plan_dam[idx as usize] = r.read_u8()?;
            k += 1;
        }

        self.batch_defer_island_flush = false;
        self.recompute_all_clearances_and_islands();
        self.recompute_version_digest();
        Ok(())
    }

    /// Populates `adj_mask[0..w*h]` directly from `self.tiles` and `self.clearance_*` (`0` heap allocs).
    pub fn write_adj_mask_fast(
        &self,
        domain: NavDomain,
        clearance_tier: u8,
        scratch: &mut [u8],
        adj_mask: &mut [u8],
    ) {
        if self.width == 0 || self.height == 0 {
            return;
        }
        self.write_adj_mask_rect(
            0,
            0,
            self.width - 1,
            self.height - 1,
            domain,
            clearance_tier,
            scratch,
            adj_mask,
        );
    }

    /// Incrementally updates `adj_mask` across `[rx0..=rx1] x [ry0..=ry1]` (`0` heap allocs).
    #[allow(clippy::too_many_arguments)]
    pub fn write_adj_mask_rect(
        &self,
        rx0: u16,
        ry0: u16,
        rx1: u16,
        ry1: u16,
        domain: NavDomain,
        clearance_tier: u8,
        scratch: &mut [u8],
        adj_mask: &mut [u8],
    ) {
        const PASS_BIT: u8 = 1 << 0;
        const EAST_BIT: u8 = 1 << 1;
        const SOUTH_BIT: u8 = 1 << 2;

        let width = self.width;
        let height = self.height;
        if width == 0 || height == 0 {
            return;
        }
        let max_x = width - 1;
        let max_y = height - 1;
        let rx0 = rx0.min(max_x);
        let ry0 = ry0.min(max_y);
        let rx1 = rx1.min(max_x);
        let ry1 = ry1.min(max_y);
        if rx0 > rx1 || ry0 > ry1 {
            return;
        }

        let px0 = rx0.saturating_sub(1);
        let py0 = ry0.saturating_sub(1);
        let px1 = rx1.saturating_add(2).min(max_x);
        let py1 = ry1.saturating_add(2).min(max_y);

        let cx0 = px0;
        let cy0 = py0;
        let cx1 = rx1.saturating_add(1).min(max_x);
        let cy1 = ry1.saturating_add(1).min(max_y);

        let w_u32 = width as u32;
        let tiles = &self.tiles;
        let check_clearance = domain != NavDomain::Air && clearance_tier > 0;
        let clear_slice: &[u8] = match domain {
            NavDomain::Ground => &self.clearance_ground,
            NavDomain::Naval => &self.clearance_naval,
            NavDomain::Amphibious => &self.clearance_amphib,
            NavDomain::Air => &[],
        };

        let mut py = py0;
        while py <= py1 {
            let row_base = (py as u32) * w_u32;
            let mut px = px0;
            while px <= px1 {
                let idx = row_base + (px as u32);
                let t = tiles[idx as usize];
                let base_ok = if domain == NavDomain::Air {
                    true
                } else if t.has_bridge() {
                    let bid = t.bridge_or_struct_id() as u32;
                    let rec = self.bridge_spans[bid as usize];
                    match domain {
                        NavDomain::Ground => rec.is_intact() && t.is_intact(),
                        NavDomain::Naval => {
                            rec.is_water_navigable_under()
                                && (t.passability_mask() & PassabilityBits::NAVAL) != 0
                        }
                        NavDomain::Amphibious => {
                            (rec.is_intact() && t.is_intact())
                                || (rec.is_water_navigable_under()
                                    && (t.passability_mask()
                                        & (PassabilityBits::AMPHIBIOUS | PassabilityBits::NAVAL))
                                        != 0)
                        }
                        NavDomain::Air => true,
                    }
                } else if t.slope_kind() == TileSlopeKind::Cliff {
                    false
                } else {
                    let mask = t.passability_mask();
                    match domain {
                        NavDomain::Ground => (mask & PassabilityBits::GROUND) != 0,
                        NavDomain::Naval => (mask & PassabilityBits::NAVAL) != 0,
                        NavDomain::Amphibious => (mask & PassabilityBits::AMPHIBIOUS) != 0,
                        NavDomain::Air => true,
                    }
                };
                let ok =
                    base_ok && (!check_clearance || clear_slice[idx as usize] >= clearance_tier);
                scratch[idx as usize] = u8::from(ok);
                px += 1;
            }
            py += 1;
        }

        let mut cy = cy0;
        while cy <= cy1 {
            let row_base = (cy as u32) * w_u32;
            let has_south = cy + 1 < height;
            let mut cx = cx0;
            while cx <= cx1 {
                let c_idx = row_base + (cx as u32);
                if (scratch[c_idx as usize] & PASS_BIT) != 0 {
                    let ta = tiles[c_idx as usize];
                    let ta_simple = !ta.has_bridge() && ta.slope_kind() == TileSlopeKind::Flat;
                    let mut cbits: u8 = PASS_BIT;

                    if cx + 1 < width && (scratch[(c_idx + 1) as usize] & PASS_BIT) != 0 {
                        let tb = tiles[(c_idx + 1) as usize];
                        let east_ok = match domain {
                            NavDomain::Air => true,
                            NavDomain::Ground
                                if ta_simple
                                    && !tb.has_bridge()
                                    && tb.slope_kind() == TileSlopeKind::Flat =>
                            {
                                ta.base_elevation() == tb.base_elevation()
                            }
                            _ => self.can_cardinal_base_step_assuming_passable(
                                cx,
                                cy,
                                cx + 1,
                                cy,
                                domain,
                            ),
                        };
                        if east_ok {
                            cbits |= EAST_BIT;
                        }
                    }

                    if has_south && (scratch[(c_idx + w_u32) as usize] & PASS_BIT) != 0 {
                        let tb = tiles[(c_idx + w_u32) as usize];
                        let south_ok = match domain {
                            NavDomain::Air => true,
                            NavDomain::Ground
                                if ta_simple
                                    && !tb.has_bridge()
                                    && tb.slope_kind() == TileSlopeKind::Flat =>
                            {
                                ta.base_elevation() == tb.base_elevation()
                            }
                            _ => self.can_cardinal_base_step_assuming_passable(
                                cx,
                                cy,
                                cx,
                                cy + 1,
                                domain,
                            ),
                        };
                        if south_ok {
                            cbits |= SOUTH_BIT;
                        }
                    }
                    scratch[c_idx as usize] = cbits;
                }
                cx += 1;
            }
            cy += 1;
        }

        let mut ay = ry0;
        while ay <= ry1 {
            let row_base = (ay as u32) * w_u32;
            let mut ax = rx0;
            while ax <= rx1 {
                let a_idx = row_base + (ax as u32);
                let here = scratch[a_idx as usize];
                if (here & PASS_BIT) == 0 {
                    adj_mask[a_idx as usize] = 0;
                } else {
                    let e_ok = (here & EAST_BIT) != 0;
                    let s_ok = (here & SOUTH_BIT) != 0;
                    let w_ok = ax > 0 && (scratch[(a_idx - 1) as usize] & EAST_BIT) != 0;
                    let n_ok = ay > 0 && (scratch[(a_idx - w_u32) as usize] & SOUTH_BIT) != 0;

                    let mut m: u8 = 0;
                    if e_ok {
                        m |= 1 << 0;
                    }
                    if e_ok
                        && s_ok
                        && (scratch[(a_idx + 1) as usize] & SOUTH_BIT) != 0
                        && (scratch[(a_idx + w_u32) as usize] & EAST_BIT) != 0
                    {
                        m |= 1 << 1;
                    }
                    if s_ok {
                        m |= 1 << 2;
                    }
                    if w_ok
                        && s_ok
                        && (scratch[(a_idx - 1) as usize] & SOUTH_BIT) != 0
                        && (scratch[(a_idx + w_u32 - 1) as usize] & EAST_BIT) != 0
                    {
                        m |= 1 << 3;
                    }
                    if w_ok {
                        m |= 1 << 4;
                    }
                    if w_ok
                        && n_ok
                        && (scratch[(a_idx - w_u32 - 1) as usize] & SOUTH_BIT) != 0
                        && (scratch[(a_idx - w_u32 - 1) as usize] & EAST_BIT) != 0
                    {
                        m |= 1 << 5;
                    }
                    if n_ok {
                        m |= 1 << 6;
                    }
                    if e_ok
                        && n_ok
                        && (scratch[(a_idx - w_u32 + 1) as usize] & SOUTH_BIT) != 0
                        && (scratch[(a_idx - w_u32) as usize] & EAST_BIT) != 0
                    {
                        m |= 1 << 7;
                    }
                    adj_mask[a_idx as usize] = m;
                }
                ax += 1;
            }
            ay += 1;
        }
    }
}
