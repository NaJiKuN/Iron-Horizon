use alloc::vec;
use alloc::vec::Vec;

use crate::math::fixed64::Fixed64;
use crate::pathfinding::terrain_grid::{CHUNK_SIDE_TILES, TerrainGrid};
use crate::pathfinding::tile_packed::{NavDomain, TileCoord};
use crate::serialization::codec::{CANONICAL_XXH64_SEED, DeterministicXxh64};

pub const FLOW_COST_CARDINAL: u32 = 1000;
pub const FLOW_COST_DIAGONAL: u32 = 1414;
pub const FLOW_TURN_TIEBREAK_EPSILON: u32 = 1;
pub const FLOW_COST_UNREACHABLE: u32 = u32::MAX;

pub const FLOW_DIR_AT_GOAL: u8 = 8;
pub const FLOW_DIR_UNREACHABLE: u8 = 0xFF;

// Canonical 8-direction offsets starting at 0 = +X East, clockwise (+9000 cdeg = +Y South):
// 0: (+1, 0), 1: (+1, +1), 2: (0, +1), 3: (-1, +1), 4: (-1, 0), 5: (-1, -1), 6: (0, -1), 7: (+1, -1)
const DIR8_DX: [i32; 8] = [1, 1, 0, -1, -1, -1, 0, 1];
const DIR8_DY: [i32; 8] = [0, 1, 1, 1, 0, -1, -1, -1];

// Exact Q32.32 unit vector components: 1.0 = 4294967296, 1/sqrt(2) = 3037000500
const INV_SQRT2_Q32: i64 = 3_037_000_500;
const ONE_Q32: i64 = 1_i64 << 32;

const DIR8_UNIT_X_RAW: [i64; 8] = [
    ONE_Q32,
    INV_SQRT2_Q32,
    0,
    -INV_SQRT2_Q32,
    -ONE_Q32,
    -INV_SQRT2_Q32,
    0,
    INV_SQRT2_Q32,
];
const DIR8_UNIT_Y_RAW: [i64; 8] = [
    0,
    INV_SQRT2_Q32,
    ONE_Q32,
    INV_SQRT2_Q32,
    0,
    -INV_SQRT2_Q32,
    -ONE_Q32,
    -INV_SQRT2_Q32,
];

const fn step_cost_for_dir(dir: u8) -> u32 {
    if (dir & 1) == 0 {
        FLOW_COST_CARDINAL
    } else {
        FLOW_COST_DIAGONAL
    }
}

const fn opposite_dir8(dir: u8) -> u8 {
    (dir + 4) & 7
}

/// Normative Stateless `LazyFlowField` Cache Key:
/// Strictly a pure deterministic function of `(DestinationTile, PassabilityDomain, ClearanceTier, ChunkTerrainVersion)`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FlowFieldCacheKey {
    pub dest_tile_x: u16,
    pub dest_tile_y: u16,
    pub domain: NavDomain,
    pub clearance_tier: u8,
    pub reserved: u16,
    pub terrain_version_digest: u64,
}

impl FlowFieldCacheKey {
    pub const fn new(
        dest: TileCoord,
        domain: NavDomain,
        clearance_tier: u8,
        terrain_version_digest: u64,
    ) -> Self {
        Self {
            dest_tile_x: dest.x,
            dest_tile_y: dest.y,
            domain,
            clearance_tier: if clearance_tier > 2 {
                2
            } else {
                clearance_tier
            },
            reserved: 0,
            terrain_version_digest,
        }
    }
}

pub struct LazyFlowField {
    key: FlowFieldCacheKey,
    width: u16,
    height: u16,
    integration_cost: Vec<u32>,
    flow_dir: Vec<u8>,
}

impl LazyFlowField {
    pub fn allocate_empty(width: u16, height: u16) -> Self {
        let count = (width as u32) * (height as u32);
        Self {
            key: FlowFieldCacheKey::default(),
            width,
            height,
            integration_cost: vec![FLOW_COST_UNREACHABLE; count as usize],
            flow_dir: vec![FLOW_DIR_UNREACHABLE; count as usize],
        }
    }

    pub const fn key(&self) -> FlowFieldCacheKey {
        self.key
    }

    pub const fn width(&self) -> u16 {
        self.width
    }

    pub const fn height(&self) -> u16 {
        self.height
    }

    pub fn integration_costs(&self) -> &[u32] {
        &self.integration_cost
    }

    pub fn flow_dirs(&self) -> &[u8] {
        &self.flow_dir
    }

    pub fn cost_at(&self, x: u16, y: u16) -> u32 {
        if x >= self.width || y >= self.height {
            return FLOW_COST_UNREACHABLE;
        }
        let idx = (y as u32) * (self.width as u32) + (x as u32);
        self.integration_cost[idx as usize]
    }

    pub fn dir_at(&self, x: u16, y: u16) -> u8 {
        if x >= self.width || y >= self.height {
            return FLOW_DIR_UNREACHABLE;
        }
        let idx = (y as u32) * (self.width as u32) + (x as u32);
        self.flow_dir[idx as usize]
    }

    /// Returns the unit `Fixed64` steering vector `(vx, vy)` at tile `(x, y)`.
    pub fn sample_unit_vector(&self, x: u16, y: u16) -> (Fixed64, Fixed64) {
        let d = self.dir_at(x, y);
        if d < 8 {
            (
                Fixed64::from_raw(DIR8_UNIT_X_RAW[d as usize]),
                Fixed64::from_raw(DIR8_UNIT_Y_RAW[d as usize]),
            )
        } else {
            (Fixed64::ZERO, Fixed64::ZERO)
        }
    }

    pub fn next_tile_from(&self, x: u16, y: u16) -> Option<TileCoord> {
        let d = self.dir_at(x, y);
        if d >= 8 {
            return None;
        }
        let nx = (x as i32) + DIR8_DX[d as usize];
        let ny = (y as i32) + DIR8_DY[d as usize];
        if nx >= 0 && ny >= 0 && nx < (self.width as i32) && ny < (self.height as i32) {
            Some(TileCoord::new(nx as u16, ny as u16))
        } else {
            None
        }
    }

    /// Deterministic XXH64 digest of the entire flow-field (`integration_cost` + `flow_dir`)
    /// used to prove warm-cache == cold-rebuild bit-identity.
    pub fn digest_xxh64(&self) -> u64 {
        let mut h = DeterministicXxh64::new(CANONICAL_XXH64_SEED ^ 0x464C_4F57_0042);
        h.write_u16_le(self.key.dest_tile_x);
        h.write_u16_le(self.key.dest_tile_y);
        h.write_u8(self.key.domain as u8);
        h.write_u8(self.key.clearance_tier);
        h.write_u64_le(self.key.terrain_version_digest);
        let len = self.integration_cost.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            h.write_u32_le(self.integration_cost[i as usize]);
            h.write_u8(self.flow_dir[i as usize]);
            i += 1;
        }
        h.finish()
    }
}

const DIAL_BUCKET_MASK: u32 = 2047;
const DIAL_WORD_COUNT: u32 = 32;

#[derive(Copy, Clone, Debug, Default)]
struct DialNode {
    tile_idx: u32,
    next: u32,
}

/// O(1) circular bitmask-indexed Dial bucket queue for bounded integer edge weights (`1000..=1415 < 2048`).
/// Pre-allocated once at match start; executes with strictly `0` heap allocations during `step_tick`.
struct DialWaveQueue {
    bucket_heads: [u32; 2048],
    nonempty_words: [u64; 32],
    nodes: Vec<DialNode>,
    node_cap: u32,
    pool_len: u32,
    count: u32,
    cur_cost: u32,
}

impl DialWaveQueue {
    fn new(capacity: u32) -> Self {
        let cap = capacity.max(64);
        Self {
            bucket_heads: [u32::MAX; 2048],
            nonempty_words: [0_u64; 32],
            nodes: vec![
                DialNode {
                    tile_idx: 0,
                    next: u32::MAX
                };
                cap as usize
            ],
            node_cap: cap,
            pool_len: 0,
            count: 0,
            cur_cost: 0,
        }
    }

    fn clear(&mut self) {
        self.bucket_heads.fill(u32::MAX);
        self.nonempty_words.fill(0);
        self.pool_len = 0;
        self.count = 0;
        self.cur_cost = 0;
    }

    fn push(&mut self, cost: u32, tile_idx: u32) {
        let idx = self.pool_len;
        if idx >= self.node_cap {
            return;
        }
        self.pool_len = idx + 1;
        self.count += 1;
        let b = cost & DIAL_BUCKET_MASK;
        let word = (b >> 6) & 31;
        let bit = b & 63;
        self.nodes[idx as usize] = DialNode {
            tile_idx,
            next: self.bucket_heads[b as usize],
        };
        self.bucket_heads[b as usize] = idx;
        self.nonempty_words[word as usize] |= 1_u64 << bit;
    }

    fn pop(&mut self) -> Option<(u32, u32)> {
        if self.count == 0 {
            return None;
        }
        let start_b = self.cur_cost & DIAL_BUCKET_MASK;
        let start_word = (start_b >> 6) & 31;
        let start_bit = start_b & 63;

        let first_mask = self.nonempty_words[start_word as usize] & (!0_u64 << start_bit);
        let found_b = if first_mask != 0 {
            (start_word << 6) | first_mask.trailing_zeros()
        } else {
            let mut w_off: u32 = 1;
            let mut out_b: u32 = start_b;
            while w_off <= DIAL_WORD_COUNT {
                let w = (start_word + w_off) & 31;
                let bits = self.nonempty_words[w as usize];
                if bits != 0 {
                    out_b = (w << 6) | bits.trailing_zeros();
                    break;
                }
                w_off += 1;
            }
            out_b
        };

        let head_idx = self.bucket_heads[found_b as usize];
        if head_idx == u32::MAX {
            return None;
        }
        let node = self.nodes[head_idx as usize];
        self.bucket_heads[found_b as usize] = node.next;
        if node.next == u32::MAX {
            let word = (found_b >> 6) & 31;
            let bit = found_b & 63;
            self.nonempty_words[word as usize] &= !(1_u64 << bit);
        }
        self.count -= 1;
        let cost = self
            .cur_cost
            .wrapping_add(found_b.wrapping_sub(start_b) & DIAL_BUCKET_MASK);
        self.cur_cost = cost;
        Some((cost, node.tile_idx))
    }
}

struct CachedAdjMask {
    valid: bool,
    domain: NavDomain,
    clearance_tier: u8,
    terrain_version_digest: u64,
    lru_stamp: u64,
    chunk_versions: Vec<u32>,
    masks: Vec<u8>,
}

impl CachedAdjMask {
    fn new(width: u16, height: u16) -> Self {
        let tile_count = (width as u32) * (height as u32);
        let chunks_x = width.div_ceil(CHUNK_SIDE_TILES) as u32;
        let chunks_y = height.div_ceil(CHUNK_SIDE_TILES) as u32;
        Self {
            valid: false,
            domain: NavDomain::Ground,
            clearance_tier: 0,
            terrain_version_digest: 0,
            lru_stamp: 0,
            chunk_versions: vec![0_u32; (chunks_x * chunks_y) as usize],
            masks: vec![0_u8; tile_count as usize],
        }
    }
}

/// Pre-allocated Zero-Allocation Stateless `LazyFlowField` LRU Cache.
pub struct LazyFlowFieldCache {
    slots: Vec<LazyFlowField>,
    slot_valid: Vec<u8>,
    slot_lru_stamp: Vec<u64>,
    access_counter: u64,
    heap_scratch: DialWaveQueue,
    settled_scratch: Vec<u8>,
    adj_cache: [CachedAdjMask; 4],
    cache_hits: u64,
    cache_misses: u64,
    o1_island_rejections: u64,
}

impl LazyFlowFieldCache {
    pub fn new(width: u16, height: u16, slot_capacity: u32) -> Self {
        let cap = if slot_capacity == 0 {
            64
        } else {
            slot_capacity
        };
        let tile_count = (width as u32) * (height as u32);
        let slots: Vec<LazyFlowField> = (0..cap)
            .map(|_| LazyFlowField::allocate_empty(width, height))
            .collect();
        Self {
            slots,
            slot_valid: vec![0_u8; cap as usize],
            slot_lru_stamp: vec![0_u64; cap as usize],
            access_counter: 0,
            heap_scratch: DialWaveQueue::new(tile_count.saturating_mul(6)),
            settled_scratch: vec![0_u8; tile_count as usize],
            adj_cache: [
                CachedAdjMask::new(width, height),
                CachedAdjMask::new(width, height),
                CachedAdjMask::new(width, height),
                CachedAdjMask::new(width, height),
            ],
            cache_hits: 0,
            cache_misses: 0,
            o1_island_rejections: 0,
        }
    }

    pub const fn cache_hits(&self) -> u64 {
        self.cache_hits
    }

    pub const fn cache_misses(&self) -> u64 {
        self.cache_misses
    }

    pub const fn o1_island_rejections(&self) -> u64 {
        self.o1_island_rejections
    }

    pub fn clear_all_cached_fields(&mut self) {
        self.slot_valid.fill(0);
        let mut a: u32 = 0;
        while a < 4 {
            self.adj_cache[a as usize].valid = false;
            a += 1;
        }
    }

    /// Queries or builds a stateless `LazyFlowField` for `(dst_tile, domain, clearance_tier, ChunkTerrainVersion)`
    /// after enforcing the mandatory `O(1)` `domain_island_id` reachability pre-check against `src_tile`.
    /// Executes with `0` heap allocations.
    pub fn get_or_build_for_source(
        &mut self,
        grid: &TerrainGrid,
        domain: NavDomain,
        clearance_tier: u8,
        src_tile: TileCoord,
        dst_tile: TileCoord,
    ) -> Option<&LazyFlowField> {
        if !grid.are_tiles_on_same_island(domain, src_tile, dst_tile) {
            self.o1_island_rejections += 1;
            return None;
        }
        self.get_or_build_stateless(grid, domain, clearance_tier, dst_tile)
    }

    /// Pure stateless lookup/build keyed strictly by `(DestinationTile, PassabilityMask/Domain, ClearanceTier, ChunkTerrainVersion)`.
    pub fn get_or_build_stateless(
        &mut self,
        grid: &TerrainGrid,
        domain: NavDomain,
        clearance_tier: u8,
        dst_tile: TileCoord,
    ) -> Option<&LazyFlowField> {
        if domain == NavDomain::Air {
            return None;
        }
        if !grid.is_tile_passable_for(dst_tile.x, dst_tile.y, domain, clearance_tier) {
            return None;
        }

        let key = FlowFieldCacheKey::new(
            dst_tile,
            domain,
            clearance_tier,
            grid.terrain_version_digest(),
        );
        self.access_counter = self.access_counter.wrapping_add(1);

        let slot_cnt = self.slots.len() as u32;
        let mut s: u32 = 0;
        while s < slot_cnt {
            if self.slot_valid[s as usize] != 0 && self.slots[s as usize].key == key {
                self.slot_lru_stamp[s as usize] = self.access_counter;
                self.cache_hits += 1;
                return Some(&self.slots[s as usize]);
            }
            s += 1;
        }

        self.cache_misses += 1;

        // Evict invalid or least-recently-used slot deterministically
        let mut chosen_slot: u32 = 0;
        let mut oldest_stamp: u64 = u64::MAX;
        let mut k: u32 = 0;
        while k < slot_cnt {
            if self.slot_valid[k as usize] == 0 {
                chosen_slot = k;
                break;
            }
            if self.slot_lru_stamp[k as usize] < oldest_stamp {
                oldest_stamp = self.slot_lru_stamp[k as usize];
                chosen_slot = k;
            }
            k += 1;
        }

        let mut adj_slot: u32 = 4;
        let mut stale_domain_slot: u32 = 4;
        let mut a: u32 = 0;
        while a < 4 {
            let entry = &mut self.adj_cache[a as usize];
            if entry.valid
                && entry.domain == key.domain
                && entry.clearance_tier == key.clearance_tier
            {
                if entry.terrain_version_digest == key.terrain_version_digest {
                    entry.lru_stamp = self.access_counter;
                    adj_slot = a;
                    break;
                }
                stale_domain_slot = a;
            }
            a += 1;
        }
        if adj_slot >= 4 && stale_domain_slot < 4 {
            let entry = &mut self.adj_cache[stale_domain_slot as usize];
            let chunks_x = grid.width().div_ceil(CHUNK_SIDE_TILES);
            let chunks_y = grid.height().div_ceil(CHUNK_SIDE_TILES);
            let mut cy: u16 = 0;
            while cy < chunks_y {
                let mut cx: u16 = 0;
                while cx < chunks_x {
                    let cidx = (cy as u32) * (chunks_x as u32) + (cx as u32);
                    let cur_ver = grid.chunk_terrain_version(cx, cy);
                    if entry.chunk_versions[cidx as usize] != cur_ver {
                        let rx0 = (cx * CHUNK_SIDE_TILES).saturating_sub(2);
                        let ry0 = (cy * CHUNK_SIDE_TILES).saturating_sub(2);
                        let rx1 = (cx + 1) * CHUNK_SIDE_TILES + 1;
                        let ry1 = (cy + 1) * CHUNK_SIDE_TILES + 1;
                        grid.write_adj_mask_rect(
                            rx0,
                            ry0,
                            rx1,
                            ry1,
                            key.domain,
                            key.clearance_tier,
                            &mut self.settled_scratch,
                            &mut entry.masks,
                        );
                        entry.chunk_versions[cidx as usize] = cur_ver;
                    }
                    cx += 1;
                }
                cy += 1;
            }
            entry.terrain_version_digest = key.terrain_version_digest;
            entry.lru_stamp = self.access_counter;
            adj_slot = stale_domain_slot;
        }
        if adj_slot >= 4 {
            let mut oldest_a: u32 = 0;
            let mut oldest_lru: u64 = u64::MAX;
            let mut k_a: u32 = 0;
            while k_a < 4 {
                if !self.adj_cache[k_a as usize].valid {
                    oldest_a = k_a;
                    break;
                }
                if self.adj_cache[k_a as usize].lru_stamp < oldest_lru {
                    oldest_lru = self.adj_cache[k_a as usize].lru_stamp;
                    oldest_a = k_a;
                }
                k_a += 1;
            }
            let entry = &mut self.adj_cache[oldest_a as usize];
            grid.write_adj_mask_fast(
                key.domain,
                key.clearance_tier,
                &mut self.settled_scratch,
                &mut entry.masks,
            );
            let chunks_x = grid.width().div_ceil(CHUNK_SIDE_TILES);
            let chunks_y = grid.height().div_ceil(CHUNK_SIDE_TILES);
            let mut cy: u16 = 0;
            while cy < chunks_y {
                let mut cx: u16 = 0;
                while cx < chunks_x {
                    let cidx = (cy as u32) * (chunks_x as u32) + (cx as u32);
                    entry.chunk_versions[cidx as usize] = grid.chunk_terrain_version(cx, cy);
                    cx += 1;
                }
                cy += 1;
            }
            entry.valid = true;
            entry.domain = key.domain;
            entry.clearance_tier = key.clearance_tier;
            entry.terrain_version_digest = key.terrain_version_digest;
            entry.lru_stamp = self.access_counter;
            adj_slot = oldest_a;
        }

        Self::build_flow_field_in_place(
            grid,
            key,
            &mut self.slots[chosen_slot as usize],
            &mut self.heap_scratch,
            &mut self.settled_scratch,
            &self.adj_cache[adj_slot as usize].masks,
        );
        self.slot_valid[chosen_slot as usize] = 1;
        self.slot_lru_stamp[chosen_slot as usize] = self.access_counter;
        Some(&self.slots[chosen_slot as usize])
    }

    fn build_flow_field_in_place(
        grid: &TerrainGrid,
        key: FlowFieldCacheKey,
        field: &mut LazyFlowField,
        heap: &mut DialWaveQueue,
        settled: &mut [u8],
        adj_mask: &[u8],
    ) {
        field.key = key;
        field.integration_cost.fill(FLOW_COST_UNREACHABLE);
        field.flow_dir.fill(FLOW_DIR_UNREACHABLE);
        heap.clear();

        let w_i32 = grid.width() as i32;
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
        settled.fill(0);

        let dst_idx = grid.tile_index(key.dest_tile_x, key.dest_tile_y);

        field.integration_cost[dst_idx as usize] = 0;
        field.flow_dir[dst_idx as usize] = FLOW_DIR_AT_GOAL;
        heap.push(0, dst_idx);

        // 1. Wave Integration: octile 1000 / 1414 + 1-unit parent-step heading-change tie-break epsilon.
        // Because every step cost is >= 1000 > turn_eps = 1, popping buckets in ascending cost
        // finalizes both `integration_cost` and `flow_dir` directly with no second pass needed.
        while let Some((_curr_cost, u_idx)) = heap.pop() {
            if settled[u_idx as usize] != 0 {
                continue;
            }
            settled[u_idx as usize] = 1;

            let mut m = adj_mask[u_idx as usize];
            if m == 0 {
                continue;
            }
            let u_cost = field.integration_cost[u_idx as usize];
            let u_flow_dir = field.flow_dir[u_idx as usize];

            while m != 0 {
                let expand_dir = m.trailing_zeros() as u8;
                m &= m - 1;
                let v_idx = ((u_idx as i32) + nbr_offset[expand_dir as usize]) as u32;
                if settled[v_idx as usize] == 0 {
                    // Direction a unit at `v` steps to reach `u`
                    let step_v_to_u = opposite_dir8(expand_dir);
                    let step_c = step_cost_for_dir(step_v_to_u);
                    let turn_eps = if u_flow_dir < 8 && step_v_to_u != u_flow_dir {
                        FLOW_TURN_TIEBREAK_EPSILON
                    } else {
                        0
                    };
                    let cand_cost = u_cost.saturating_add(step_c).saturating_add(turn_eps);
                    let existing_cost = field.integration_cost[v_idx as usize];
                    let existing_dir = field.flow_dir[v_idx as usize];

                    if cand_cost < existing_cost {
                        field.integration_cost[v_idx as usize] = cand_cost;
                        field.flow_dir[v_idx as usize] = step_v_to_u;
                        heap.push(cand_cost, v_idx);
                    } else if cand_cost == existing_cost && step_v_to_u < existing_dir {
                        field.flow_dir[v_idx as usize] = step_v_to_u;
                    }
                }
            }
        }
    }
}
