use alloc::vec;
use alloc::vec::Vec;

use crate::math::fixed64::Fixed64;
use crate::pathfinding::terrain_grid::TerrainGrid;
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

#[derive(Copy, Clone, Debug, Default)]
struct WaveNode {
    cost: u32,
    tile_idx: u32,
    flow_dir: u8,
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

struct MinWaveHeap {
    nodes: Vec<WaveNode>,
    len: u32,
}

impl MinWaveHeap {
    fn new(capacity: u32) -> Self {
        Self {
            nodes: vec![WaveNode::default(); capacity as usize],
            len: 0,
        }
    }

    fn clear(&mut self) {
        self.len = 0;
    }

    const fn less_than(a: WaveNode, b: WaveNode) -> bool {
        if a.cost != b.cost {
            a.cost < b.cost
        } else if a.flow_dir != b.flow_dir {
            a.flow_dir < b.flow_dir
        } else {
            a.tile_idx < b.tile_idx
        }
    }

    fn push(&mut self, node: WaveNode) {
        if self.len >= (self.nodes.len() as u32) {
            return;
        }
        let mut idx = self.len;
        self.nodes[idx as usize] = node;
        self.len += 1;
        while idx > 0 {
            let parent = (idx - 1) / 2;
            let cur = self.nodes[idx as usize];
            let par = self.nodes[parent as usize];
            if Self::less_than(cur, par) {
                self.nodes[idx as usize] = par;
                self.nodes[parent as usize] = cur;
                idx = parent;
            } else {
                break;
            }
        }
    }

    #[allow(clippy::manual_swap)]
    fn pop(&mut self) -> Option<WaveNode> {
        if self.len == 0 {
            return None;
        }
        let out = self.nodes[0];
        self.len -= 1;
        if self.len > 0 {
            self.nodes[0] = self.nodes[self.len as usize];
            let mut idx: u32 = 0;
            loop {
                let left = idx * 2 + 1;
                let right = left + 1;
                let mut smallest = idx;
                if left < self.len
                    && Self::less_than(self.nodes[left as usize], self.nodes[smallest as usize])
                {
                    smallest = left;
                }
                if right < self.len
                    && Self::less_than(self.nodes[right as usize], self.nodes[smallest as usize])
                {
                    smallest = right;
                }
                if smallest != idx {
                    let tmp = self.nodes[idx as usize];
                    self.nodes[idx as usize] = self.nodes[smallest as usize];
                    self.nodes[smallest as usize] = tmp;
                    idx = smallest;
                } else {
                    break;
                }
            }
        }
        Some(out)
    }
}

/// Pre-allocated Zero-Allocation Stateless `LazyFlowField` LRU Cache.
pub struct LazyFlowFieldCache {
    slots: Vec<LazyFlowField>,
    slot_valid: Vec<u8>,
    slot_lru_stamp: Vec<u64>,
    access_counter: u64,
    heap_scratch: MinWaveHeap,
    settled_scratch: Vec<u8>,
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
            heap_scratch: MinWaveHeap::new(tile_count.saturating_mul(4)),
            settled_scratch: vec![0_u8; tile_count as usize],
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

        Self::build_flow_field_in_place(
            grid,
            key,
            &mut self.slots[chosen_slot as usize],
            &mut self.heap_scratch,
            &mut self.settled_scratch,
        );
        self.slot_valid[chosen_slot as usize] = 1;
        self.slot_lru_stamp[chosen_slot as usize] = self.access_counter;
        Some(&self.slots[chosen_slot as usize])
    }

    fn build_flow_field_in_place(
        grid: &TerrainGrid,
        key: FlowFieldCacheKey,
        field: &mut LazyFlowField,
        heap: &mut MinWaveHeap,
        settled: &mut [u8],
    ) {
        field.key = key;
        field.integration_cost.fill(FLOW_COST_UNREACHABLE);
        field.flow_dir.fill(FLOW_DIR_UNREACHABLE);
        settled.fill(0);
        heap.clear();

        let width = grid.width();
        let height = grid.height();
        let domain = key.domain;
        let clearance = key.clearance_tier;
        let dst_idx = grid.tile_index(key.dest_tile_x, key.dest_tile_y);

        field.integration_cost[dst_idx as usize] = 0;
        field.flow_dir[dst_idx as usize] = FLOW_DIR_AT_GOAL;
        heap.push(WaveNode {
            cost: 0,
            tile_idx: dst_idx,
            flow_dir: FLOW_DIR_AT_GOAL,
        });

        // 1. Wave Integration: octile 1000 / 1414 + 1-unit parent-step heading-change tie-break epsilon
        while let Some(curr) = heap.pop() {
            let u_idx = curr.tile_idx;
            if settled[u_idx as usize] != 0 {
                continue;
            }
            settled[u_idx as usize] = 1;

            let ux = (u_idx % (width as u32)) as u16;
            let uy = (u_idx / (width as u32)) as u16;
            let u_cost = field.integration_cost[u_idx as usize];
            let u_flow_dir = field.flow_dir[u_idx as usize];

            let mut expand_dir: u8 = 0;
            while expand_dir < 8 {
                let vx_i32 = (ux as i32) + DIR8_DX[expand_dir as usize];
                let vy_i32 = (uy as i32) + DIR8_DY[expand_dir as usize];
                if grid.in_bounds(vx_i32, vy_i32) {
                    let vx = vx_i32 as u16;
                    let vy = vy_i32 as u16;
                    let v_idx = grid.tile_index(vx, vy);
                    if settled[v_idx as usize] == 0
                        && grid.can_step_domain(vx, vy, ux, uy, domain, clearance)
                    {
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

                        if cand_cost < existing_cost
                            || (cand_cost == existing_cost && step_v_to_u < existing_dir)
                        {
                            field.integration_cost[v_idx as usize] = cand_cost;
                            field.flow_dir[v_idx as usize] = step_v_to_u;
                            heap.push(WaveNode {
                                cost: cand_cost,
                                tile_idx: v_idx,
                                flow_dir: step_v_to_u,
                            });
                        }
                    }
                }
                expand_dir += 1;
            }
        }

        // 2. Deterministic Vector Extraction: `cost[neighbor] + step_cost + turn_eps`
        // Evaluates all valid outgoing transitions from every reachable non-goal tile.
        let mut ty: u16 = 0;
        while ty < height {
            let mut tx: u16 = 0;
            while tx < width {
                let idx = grid.tile_index(tx, ty);
                let c_here = field.integration_cost[idx as usize];
                if c_here != 0 && c_here != FLOW_COST_UNREACHABLE {
                    let mut best_eval: u32 = u32::MAX;
                    let mut best_dir: u8 = field.flow_dir[idx as usize];

                    let mut d: u8 = 0;
                    while d < 8 {
                        let nx_i32 = (tx as i32) + DIR8_DX[d as usize];
                        let ny_i32 = (ty as i32) + DIR8_DY[d as usize];
                        if grid.in_bounds(nx_i32, ny_i32) {
                            let nx = nx_i32 as u16;
                            let ny = ny_i32 as u16;
                            let n_idx = grid.tile_index(nx, ny);
                            let n_cost = field.integration_cost[n_idx as usize];
                            if n_cost != FLOW_COST_UNREACHABLE
                                && grid.can_step_domain(tx, ty, nx, ny, domain, clearance)
                            {
                                let n_dir = field.flow_dir[n_idx as usize];
                                let turn_eps = if n_dir < 8 && d != n_dir {
                                    FLOW_TURN_TIEBREAK_EPSILON
                                } else {
                                    0
                                };
                                let eval = n_cost
                                    .saturating_add(step_cost_for_dir(d))
                                    .saturating_add(turn_eps);
                                if eval < best_eval || (eval == best_eval && d < best_dir) {
                                    best_eval = eval;
                                    best_dir = d;
                                }
                            }
                        }
                        d += 1;
                    }
                    field.flow_dir[idx as usize] = best_dir;
                }
                tx += 1;
            }
            ty += 1;
        }
    }
}
