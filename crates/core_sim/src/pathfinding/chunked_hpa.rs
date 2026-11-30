use alloc::vec;
use alloc::vec::Vec;

use crate::pathfinding::terrain_grid::{CHUNK_SIDE_TILES, TerrainGrid};
use crate::pathfinding::tile_packed::{NavDomain, TileCoord};

pub const MAX_RADIAL_FALLBACK_RADIUS_TILES: u8 = 8;
const MAX_PORTALS_PER_CHUNK: u32 = 16;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TargetTileResolution {
    Direct(TileCoord),
    SnappedRadial { tile: TileCoord, ring_radius: u8 },
    UnreachableIsolated,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum HpaQueryResult {
    Found { waypoint_count: u32 },
    AirDirect { waypoint_count: u32 },
    UnreachableIsland,
    BlockedByClearance,
}

#[derive(Copy, Clone, Debug, Default)]
struct ChunkPortal {
    tile: TileCoord,
    edge_dir: u8, // 0=North, 1=East, 2=South, 3=West
    span_lo: u8,
    span_hi: u8,
}

#[derive(Copy, Clone, Debug, Default)]
struct HeapEntry {
    f_score: u32,
    g_score: u32,
    portal_id: u32,
}

/// Resolves a clicked world coordinate `(clicked_x_cm, clicked_y_cm)` for `(domain, clearance_tier)`
/// originating from `src_tile`:
/// 1. `Air` bypasses island/clearance checks and clamps to map bounds.
/// 2. Exact clicked tile passes in `O(1)` if passable for `(domain, clearance_tier)` and on `src_tile`'s `domain_island_id`.
/// 3. Otherwise scans bounded Chebyshev rings `1 <= r <= 8` for the nearest passable tile sharing
///    `(src_island_id, clearance_tier)`, tie-broken deterministically by `(dist_sq_cm ASC, tile_y ASC, tile_x ASC)`.
/// 4. Returns `UnreachableIsolated` in `O(1)` bounded time if no valid tile exists.
pub fn resolve_destination_with_radial_fallback(
    grid: &TerrainGrid,
    domain: NavDomain,
    clearance_tier: u8,
    src_tile: TileCoord,
    clicked_x_cm: i32,
    clicked_y_cm: i32,
) -> TargetTileResolution {
    let clicked_tile = grid.world_cm_to_clamped_tile(clicked_x_cm, clicked_y_cm);
    if domain == NavDomain::Air {
        return TargetTileResolution::Direct(clicked_tile);
    }

    if !grid.in_bounds(src_tile.x as i32, src_tile.y as i32) {
        return TargetTileResolution::UnreachableIsolated;
    }
    let src_island = grid.domain_island_id(domain, src_tile.x, src_tile.y);
    if src_island == 0 {
        return TargetTileResolution::UnreachableIsolated;
    }

    if grid.domain_island_id(domain, clicked_tile.x, clicked_tile.y) == src_island
        && grid.is_tile_passable_for(clicked_tile.x, clicked_tile.y, domain, clearance_tier)
    {
        return TargetTileResolution::Direct(clicked_tile);
    }

    let mut best_tile = TileCoord::new(0, 0);
    let mut best_dist_sq: u64 = u64::MAX;
    let mut best_ring: u8 = 0;
    let mut found = false;

    let cx = clicked_tile.x as i32;
    let cy = clicked_tile.y as i32;

    let mut r: i32 = 1;
    while r <= (MAX_RADIAL_FALLBACK_RADIUS_TILES as i32) {
        // Exact Euclidean lower bound from any point inside clicked_tile to any tile center at Chebyshev ring r:
        // Nearest tile center in ring r is at >= ((r - 1) * 300 + 150) cm from clicked_tile boundary.
        if found && r >= 2 {
            let min_axis_cm = ((r - 1) as u64) * 300;
            let ring_lb_sq = min_axis_cm * min_axis_cm;
            if ring_lb_sq > best_dist_sq {
                break;
            }
        }

        let mut dy = -r;
        while dy <= r {
            let ty_i32 = cy + dy;
            if ty_i32 >= 0 && ty_i32 < (grid.height() as i32) {
                let mut dx = -r;
                while dx <= r {
                    let on_ring = dx.abs() == r || dy.abs() == r;
                    if on_ring {
                        let tx_i32 = cx + dx;
                        if tx_i32 >= 0 && tx_i32 < (grid.width() as i32) {
                            let tx = tx_i32 as u16;
                            let ty = ty_i32 as u16;
                            if grid.domain_island_id(domain, tx, ty) == src_island
                                && grid.is_tile_passable_for(tx, ty, domain, clearance_tier)
                            {
                                let cand = TileCoord::new(tx, ty);
                                let ddx = (cand.center_x_cm() as i64) - (clicked_x_cm as i64);
                                let ddy = (cand.center_y_cm() as i64) - (clicked_y_cm as i64);
                                let dist_sq =
                                    ((ddx * ddx) as u64).saturating_add((ddy * ddy) as u64);

                                let better = if !found {
                                    true
                                } else if dist_sq != best_dist_sq {
                                    dist_sq < best_dist_sq
                                } else if ty != best_tile.y {
                                    ty < best_tile.y
                                } else {
                                    tx < best_tile.x
                                };

                                if better {
                                    best_tile = cand;
                                    best_dist_sq = dist_sq;
                                    best_ring = r as u8;
                                    found = true;
                                }
                            }
                        }
                    }
                    dx += 1;
                }
            }
            dy += 1;
        }
        r += 1;
    }

    if found {
        TargetTileResolution::SnappedRadial {
            tile: best_tile,
            ring_radius: best_ring,
        }
    } else {
        TargetTileResolution::UnreachableIsolated
    }
}

struct DomainClearanceLayer {
    domain: NavDomain,
    clearance_tier: u8,
    chunk_versions: Vec<u32>,
    chunk_portal_counts: Vec<u8>,
    portals: Vec<ChunkPortal>,
    intra_chunk_cost: Vec<u16>, // [chunk_idx * 256 + p_a * 16 + p_b]
}

impl DomainClearanceLayer {
    fn new(chunks_total: u32, domain: NavDomain, clearance_tier: u8) -> Self {
        let max_portals_total = chunks_total * MAX_PORTALS_PER_CHUNK;
        let intra_matrix_total = chunks_total * MAX_PORTALS_PER_CHUNK * MAX_PORTALS_PER_CHUNK;
        Self {
            domain,
            clearance_tier,
            chunk_versions: vec![0_u32; chunks_total as usize],
            chunk_portal_counts: vec![0_u8; chunks_total as usize],
            portals: vec![ChunkPortal::default(); max_portals_total as usize],
            intra_chunk_cost: vec![u16::MAX; intra_matrix_total as usize],
        }
    }

    fn refresh_dirty_chunks(&mut self, grid: &TerrainGrid) {
        let chunks_x = grid.chunks_x();
        let chunks_y = grid.chunks_y();
        let mut cy: u16 = 0;
        while cy < chunks_y {
            let mut cx: u16 = 0;
            while cx < chunks_x {
                let cidx = (cy as u32) * (chunks_x as u32) + (cx as u32);
                let ver = grid.chunk_terrain_version(cx, cy);
                // Neighbor border changes can also affect cross-border portal spans, so combine 3x3 chunk versions
                let mut border_sig = ver;
                if cy > 0 {
                    border_sig = border_sig
                        .rotate_left(5)
                        .wrapping_add(grid.chunk_terrain_version(cx, cy - 1));
                }
                if cx + 1 < chunks_x {
                    border_sig = border_sig
                        .rotate_left(5)
                        .wrapping_add(grid.chunk_terrain_version(cx + 1, cy));
                }
                if cy + 1 < chunks_y {
                    border_sig = border_sig
                        .rotate_left(5)
                        .wrapping_add(grid.chunk_terrain_version(cx, cy + 1));
                }
                if cx > 0 {
                    border_sig = border_sig
                        .rotate_left(5)
                        .wrapping_add(grid.chunk_terrain_version(cx - 1, cy));
                }
                if border_sig == 0 {
                    border_sig = 1;
                }

                if self.chunk_versions[cidx as usize] != border_sig {
                    self.rebuild_single_chunk(grid, cx, cy, cidx);
                    self.chunk_versions[cidx as usize] = border_sig;
                }
                cx += 1;
            }
            cy += 1;
        }
    }

    fn rebuild_single_chunk(&mut self, grid: &TerrainGrid, cx: u16, cy: u16, cidx: u32) {
        let base_portal = cidx * MAX_PORTALS_PER_CHUNK;
        let mut p_count: u32 = 0;
        let x0 = cx * CHUNK_SIDE_TILES;
        let y0 = cy * CHUNK_SIDE_TILES;

        // 0=North, 1=East, 2=South, 3=West
        let mut edge: u8 = 0;
        while edge < 4 {
            let has_neighbor = match edge {
                0 => cy > 0,
                1 => cx + 1 < grid.chunks_x(),
                2 => cy + 1 < grid.chunks_y(),
                _ => cx > 0,
            };
            if has_neighbor {
                let mut s: u16 = 0;
                while s < CHUNK_SIDE_TILES {
                    if self.can_cross_chunk_border_at(grid, x0, y0, edge, s) {
                        let span_lo = s;
                        let mut span_hi = s;
                        while span_hi + 1 < CHUNK_SIDE_TILES
                            && self.can_cross_chunk_border_at(grid, x0, y0, edge, span_hi + 1)
                        {
                            span_hi += 1;
                        }
                        if p_count < MAX_PORTALS_PER_CHUNK {
                            let mid = (span_lo + span_hi) / 2;
                            let pt = Self::edge_offset_to_tile(x0, y0, edge, mid);
                            self.portals[(base_portal + p_count) as usize] = ChunkPortal {
                                tile: pt,
                                edge_dir: edge,
                                span_lo: span_lo as u8,
                                span_hi: span_hi as u8,
                            };
                            p_count += 1;
                        }
                        s = span_hi + 1;
                    } else {
                        s += 1;
                    }
                }
            }
            edge += 1;
        }

        self.chunk_portal_counts[cidx as usize] = p_count as u8;

        // Precompute exact intra-chunk octile costs on stack ([u16; 256], 0 heap allocs!)
        let intra_base = cidx * MAX_PORTALS_PER_CHUNK * MAX_PORTALS_PER_CHUNK;
        let mut clr: u32 = 0;
        while clr < MAX_PORTALS_PER_CHUNK * MAX_PORTALS_PER_CHUNK {
            self.intra_chunk_cost[(intra_base + clr) as usize] = u16::MAX;
            clr += 1;
        }

        let mut pa: u32 = 0;
        while pa < p_count {
            let src_tile = self.portals[(base_portal + pa) as usize].tile;
            let dist_grid = self.compute_local_chunk_dists(grid, x0, y0, src_tile);
            let mut pb: u32 = 0;
            while pb < p_count {
                let dst_tile = self.portals[(base_portal + pb) as usize].tile;
                let lx = (dst_tile.x - x0) as u32;
                let ly = (dst_tile.y - y0) as u32;
                let d = dist_grid[(ly * 16 + lx) as usize];
                self.intra_chunk_cost[(intra_base + pa * MAX_PORTALS_PER_CHUNK + pb) as usize] = d;
                pb += 1;
            }
            pa += 1;
        }
    }

    fn edge_offset_to_tile(x0: u16, y0: u16, edge: u8, s: u16) -> TileCoord {
        match edge {
            0 => TileCoord::new(x0 + s, y0),
            1 => TileCoord::new(x0 + CHUNK_SIDE_TILES - 1, y0 + s),
            2 => TileCoord::new(x0 + s, y0 + CHUNK_SIDE_TILES - 1),
            _ => TileCoord::new(x0, y0 + s),
        }
    }

    fn can_cross_chunk_border_at(
        &self,
        grid: &TerrainGrid,
        x0: u16,
        y0: u16,
        edge: u8,
        s: u16,
    ) -> bool {
        let inside = Self::edge_offset_to_tile(x0, y0, edge, s);
        let outside = match edge {
            0 => TileCoord::new(inside.x, inside.y - 1),
            1 => TileCoord::new(inside.x + 1, inside.y),
            2 => TileCoord::new(inside.x, inside.y + 1),
            _ => TileCoord::new(inside.x - 1, inside.y),
        };
        grid.can_step_domain(
            inside.x,
            inside.y,
            outside.x,
            outside.y,
            self.domain,
            self.clearance_tier,
        )
    }

    /// Stack-only (`[u16; 256]`) octile Dijkstra restricted to the `16x16` chunk `[x0..x0+16) x [y0..y0+16)`.
    fn compute_local_chunk_dists(
        &self,
        grid: &TerrainGrid,
        x0: u16,
        y0: u16,
        start: TileCoord,
    ) -> [u16; 256] {
        let mut dist = [u16::MAX; 256];
        let mut visited = [0_u8; 256];
        let sx = (start.x - x0) as u32;
        let sy = (start.y - y0) as u32;
        dist[(sy * 16 + sx) as usize] = 0;

        const DX: [i32; 8] = [1, 1, 0, -1, -1, -1, 0, 1];
        const DY: [i32; 8] = [0, 1, 1, 1, 0, -1, -1, -1];
        const STEP_COST: [u16; 8] = [100, 141, 100, 141, 100, 141, 100, 141];

        let mut iter: u32 = 0;
        while iter < 256 {
            let mut best_u: u32 = 256;
            let mut best_d: u16 = u16::MAX;
            let mut idx: u32 = 0;
            while idx < 256 {
                if visited[idx as usize] == 0 && dist[idx as usize] < best_d {
                    best_d = dist[idx as usize];
                    best_u = idx;
                }
                idx += 1;
            }
            if best_u == 256 {
                break;
            }
            visited[best_u as usize] = 1;

            let ux = x0 + ((best_u % 16) as u16);
            let uy = y0 + ((best_u / 16) as u16);

            let mut dir_i: u32 = 0;
            while dir_i < 8 {
                let nx_i32 = (ux as i32) + DX[dir_i as usize];
                let ny_i32 = (uy as i32) + DY[dir_i as usize];
                if nx_i32 >= (x0 as i32)
                    && nx_i32 < ((x0 + CHUNK_SIDE_TILES) as i32)
                    && ny_i32 >= (y0 as i32)
                    && ny_i32 < ((y0 + CHUNK_SIDE_TILES) as i32)
                {
                    let nx = nx_i32 as u16;
                    let ny = ny_i32 as u16;
                    let n_local = ((ny - y0) as u32) * 16 + ((nx - x0) as u32);
                    if visited[n_local as usize] == 0
                        && grid.can_step_domain(ux, uy, nx, ny, self.domain, self.clearance_tier)
                    {
                        let cand = best_d.saturating_add(STEP_COST[dir_i as usize]);
                        if cand < dist[n_local as usize] {
                            dist[n_local as usize] = cand;
                        }
                    }
                }
                dir_i += 1;
            }
            iter += 1;
        }
        dist
    }
}

/// Zero-allocation Hierarchical Chunk Portal Pathfinder (`16x16` chunks, `3` surface domains × `3` clearance tiers).
pub struct ChunkedHpaStar {
    chunks_x: u16,
    chunks_y: u16,
    layers: Vec<DomainClearanceLayer>, // 9 layers: domain(0..3) * 3 + clearance(0..3)
    g_scores: Vec<u32>,
    came_from: Vec<u32>,
    closed: Vec<u8>,
    open_heap: Vec<HeapEntry>,
    open_len: u32,
    o1_island_rejections: u64,
}

impl ChunkedHpaStar {
    pub fn new(map_width: u16, map_height: u16) -> Self {
        let chunks_x = map_width / CHUNK_SIDE_TILES;
        let chunks_y = map_height / CHUNK_SIDE_TILES;
        let chunks_total = (chunks_x as u32) * (chunks_y as u32);
        let max_portals_total = chunks_total * MAX_PORTALS_PER_CHUNK;

        let mut layers = Vec::with_capacity(9);
        for dom in [NavDomain::Ground, NavDomain::Naval, NavDomain::Amphibious] {
            for clr in 0..=2_u8 {
                layers.push(DomainClearanceLayer::new(chunks_total, dom, clr));
            }
        }

        Self {
            chunks_x,
            chunks_y,
            layers,
            g_scores: vec![u32::MAX; max_portals_total as usize],
            came_from: vec![u32::MAX; max_portals_total as usize],
            closed: vec![0_u8; max_portals_total as usize],
            open_heap: vec![HeapEntry::default(); (max_portals_total * 4) as usize],
            open_len: 0,
            o1_island_rejections: 0,
        }
    }

    pub const fn o1_island_rejections(&self) -> u64 {
        self.o1_island_rejections
    }

    /// Zero-allocation invalidation of cached chunk portal versions on snapshot reload.
    pub fn invalidate_all_chunks(&mut self) {
        let len = self.layers.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            self.layers[i as usize].chunk_versions.fill(0);
            i += 1;
        }
        self.open_len = 0;
    }

    fn layer_index(domain: NavDomain, clearance_tier: u8) -> u32 {
        let d = match domain {
            NavDomain::Ground => 0_u32,
            NavDomain::Naval => 1_u32,
            NavDomain::Amphibious | NavDomain::Air => 2_u32,
        };
        let c = (clearance_tier.min(2)) as u32;
        d * 3 + c
    }

    fn octile_heuristic_100(a: TileCoord, b: TileCoord) -> u32 {
        let dx = ((a.x as i32) - (b.x as i32)).unsigned_abs();
        let dy = ((a.y as i32) - (b.y as i32)).unsigned_abs();
        let mn = dx.min(dy);
        let mx = dx.max(dy);
        mn * 141 + (mx - mn) * 100
    }

    fn heap_push(&mut self, entry: HeapEntry) {
        if self.open_len >= (self.open_heap.len() as u32) {
            return;
        }
        let mut idx = self.open_len;
        self.open_heap[idx as usize] = entry;
        self.open_len += 1;

        while idx > 0 {
            let parent = (idx - 1) / 2;
            let cur_e = self.open_heap[idx as usize];
            let par_e = self.open_heap[parent as usize];
            if (cur_e.f_score, cur_e.portal_id) < (par_e.f_score, par_e.portal_id) {
                self.open_heap[idx as usize] = par_e;
                self.open_heap[parent as usize] = cur_e;
                idx = parent;
            } else {
                break;
            }
        }
    }

    #[allow(clippy::manual_swap)]
    fn heap_pop(&mut self) -> Option<HeapEntry> {
        if self.open_len == 0 {
            return None;
        }
        let top = self.open_heap[0];
        self.open_len -= 1;
        if self.open_len > 0 {
            self.open_heap[0] = self.open_heap[self.open_len as usize];
            let mut idx: u32 = 0;
            loop {
                let left = idx * 2 + 1;
                let right = left + 1;
                let mut smallest = idx;

                if left < self.open_len {
                    let le = self.open_heap[left as usize];
                    let se = self.open_heap[smallest as usize];
                    if (le.f_score, le.portal_id) < (se.f_score, se.portal_id) {
                        smallest = left;
                    }
                }
                if right < self.open_len {
                    let re = self.open_heap[right as usize];
                    let se = self.open_heap[smallest as usize];
                    if (re.f_score, re.portal_id) < (se.f_score, se.portal_id) {
                        smallest = right;
                    }
                }
                if smallest != idx {
                    let tmp = self.open_heap[idx as usize];
                    self.open_heap[idx as usize] = self.open_heap[smallest as usize];
                    self.open_heap[smallest as usize] = tmp;
                    idx = smallest;
                } else {
                    break;
                }
            }
        }
        Some(top)
    }

    /// Queries hierarchical chunk portal waypoints from `src` to `dst` with `0` heap allocations.
    /// Enforces `O(1)` `domain_island_id` pre-check BEFORE touching chunk portals or A*.
    pub fn query_portal_corridor(
        &mut self,
        grid: &TerrainGrid,
        domain: NavDomain,
        clearance_tier: u8,
        src: TileCoord,
        dst: TileCoord,
        out_waypoints: &mut [TileCoord],
    ) -> HpaQueryResult {
        if out_waypoints.is_empty() {
            return HpaQueryResult::BlockedByClearance;
        }
        if domain == NavDomain::Air {
            out_waypoints[0] = dst;
            return HpaQueryResult::AirDirect { waypoint_count: 1 };
        }

        // Mandatory O(1) domain_island_id reachability pre-check
        if !grid.are_tiles_on_same_island(domain, src, dst) {
            self.o1_island_rejections += 1;
            return HpaQueryResult::UnreachableIsland;
        }

        if !grid.is_tile_passable_for(src.x, src.y, domain, clearance_tier)
            || !grid.is_tile_passable_for(dst.x, dst.y, domain, clearance_tier)
        {
            return HpaQueryResult::BlockedByClearance;
        }

        let src_cx = src.x / CHUNK_SIDE_TILES;
        let src_cy = src.y / CHUNK_SIDE_TILES;
        let dst_cx = dst.x / CHUNK_SIDE_TILES;
        let dst_cy = dst.y / CHUNK_SIDE_TILES;

        let l_idx = Self::layer_index(domain, clearance_tier);
        self.layers[l_idx as usize].refresh_dirty_chunks(grid);

        // Same chunk: verify direct local 16x16 chunk connectivity first
        if src_cx == dst_cx && src_cy == dst_cy {
            let x0 = src_cx * CHUNK_SIDE_TILES;
            let y0 = src_cy * CHUNK_SIDE_TILES;
            let local_d = self.layers[l_idx as usize].compute_local_chunk_dists(grid, x0, y0, src);
            let lx = (dst.x - x0) as u32;
            let ly = (dst.y - y0) as u32;
            if local_d[(ly * 16 + lx) as usize] != u16::MAX {
                out_waypoints[0] = dst;
                return HpaQueryResult::Found { waypoint_count: 1 };
            }
        }

        self.g_scores.fill(u32::MAX);
        self.came_from.fill(u32::MAX);
        self.closed.fill(0);
        self.open_len = 0;

        let src_cidx = (src_cy as u32) * (self.chunks_x as u32) + (src_cx as u32);
        let dst_cidx = (dst_cy as u32) * (self.chunks_x as u32) + (dst_cx as u32);

        let src_x0 = src_cx * CHUNK_SIDE_TILES;
        let src_y0 = src_cy * CHUNK_SIDE_TILES;
        let dst_x0 = dst_cx * CHUNK_SIDE_TILES;
        let dst_y0 = dst_cy * CHUNK_SIDE_TILES;

        let src_dists =
            self.layers[l_idx as usize].compute_local_chunk_dists(grid, src_x0, src_y0, src);
        let dst_dists =
            self.layers[l_idx as usize].compute_local_chunk_dists(grid, dst_x0, dst_y0, dst);

        let src_p_count = self.layers[l_idx as usize].chunk_portal_counts[src_cidx as usize] as u32;
        let mut p: u32 = 0;
        while p < src_p_count {
            let pid = src_cidx * MAX_PORTALS_PER_CHUNK + p;
            let pt = self.layers[l_idx as usize].portals[pid as usize].tile;
            let d = src_dists[(((pt.y - src_y0) as u32) * 16 + ((pt.x - src_x0) as u32)) as usize];
            if d != u16::MAX {
                let g = d as u32;
                let f = g.saturating_add(Self::octile_heuristic_100(pt, dst));
                self.g_scores[pid as usize] = g;
                self.heap_push(HeapEntry {
                    f_score: f,
                    g_score: g,
                    portal_id: pid,
                });
            }
            p += 1;
        }

        let mut best_goal_pid: u32 = u32::MAX;
        let mut best_goal_cost: u32 = u32::MAX;

        while let Some(curr) = self.heap_pop() {
            if curr.f_score >= best_goal_cost {
                break;
            }
            let pid = curr.portal_id;
            if self.closed[pid as usize] != 0 {
                continue;
            }
            self.closed[pid as usize] = 1;

            let cidx = pid / MAX_PORTALS_PER_CHUNK;
            let local_p = pid % MAX_PORTALS_PER_CHUNK;

            if cidx == dst_cidx {
                let pt = self.layers[l_idx as usize].portals[pid as usize].tile;
                let to_dst =
                    dst_dists[(((pt.y - dst_y0) as u32) * 16 + ((pt.x - dst_x0) as u32)) as usize];
                if to_dst != u16::MAX {
                    let total = curr.g_score.saturating_add(to_dst as u32);
                    if total < best_goal_cost {
                        best_goal_cost = total;
                        best_goal_pid = pid;
                    }
                }
            }

            // 1. Intra-chunk portal transitions
            let p_cnt = self.layers[l_idx as usize].chunk_portal_counts[cidx as usize] as u32;
            let intra_base = cidx * MAX_PORTALS_PER_CHUNK * MAX_PORTALS_PER_CHUNK;
            let mut q: u32 = 0;
            while q < p_cnt {
                if q != local_p {
                    let edge_d = self.layers[l_idx as usize].intra_chunk_cost
                        [(intra_base + local_p * MAX_PORTALS_PER_CHUNK + q) as usize];
                    if edge_d != u16::MAX {
                        let q_pid = cidx * MAX_PORTALS_PER_CHUNK + q;
                        let cand_g = curr.g_score.saturating_add(edge_d as u32);
                        if cand_g < self.g_scores[q_pid as usize] {
                            self.g_scores[q_pid as usize] = cand_g;
                            self.came_from[q_pid as usize] = pid;
                            let q_pt = self.layers[l_idx as usize].portals[q_pid as usize].tile;
                            let f = cand_g.saturating_add(Self::octile_heuristic_100(q_pt, dst));
                            self.heap_push(HeapEntry {
                                f_score: f,
                                g_score: cand_g,
                                portal_id: q_pid,
                            });
                        }
                    }
                }
                q += 1;
            }

            // 2. Cross-chunk portal transitions across shared boundary edge
            let portal = self.layers[l_idx as usize].portals[pid as usize];
            let cx = (cidx % (self.chunks_x as u32)) as i32;
            let cy = (cidx / (self.chunks_x as u32)) as i32;
            let (ncx, ncy, opp_edge) = match portal.edge_dir {
                0 => (cx, cy - 1, 2_u8),
                1 => (cx + 1, cy, 3_u8),
                2 => (cx, cy + 1, 0_u8),
                _ => (cx - 1, cy, 1_u8),
            };
            if ncx >= 0 && ncx < (self.chunks_x as i32) && ncy >= 0 && ncy < (self.chunks_y as i32)
            {
                let ncidx = (ncy as u32) * (self.chunks_x as u32) + (ncx as u32);
                let np_cnt = self.layers[l_idx as usize].chunk_portal_counts[ncidx as usize] as u32;
                let mut np: u32 = 0;
                while np < np_cnt {
                    let npid = ncidx * MAX_PORTALS_PER_CHUNK + np;
                    let nportal = self.layers[l_idx as usize].portals[npid as usize];
                    if nportal.edge_dir == opp_edge
                        && portal.span_lo <= nportal.span_hi
                        && nportal.span_lo <= portal.span_hi
                    {
                        let step_cost: u32 = 100;
                        let cand_g = curr.g_score.saturating_add(step_cost);
                        if cand_g < self.g_scores[npid as usize] {
                            self.g_scores[npid as usize] = cand_g;
                            self.came_from[npid as usize] = pid;
                            let f = cand_g
                                .saturating_add(Self::octile_heuristic_100(nportal.tile, dst));
                            self.heap_push(HeapEntry {
                                f_score: f,
                                g_score: cand_g,
                                portal_id: npid,
                            });
                        }
                    }
                    np += 1;
                }
            }
        }

        if best_goal_pid == u32::MAX {
            return HpaQueryResult::BlockedByClearance;
        }

        // Reconstruct reverse chain into stack buffer and write forward waypoints ending with `dst`
        let mut rev_chain = [TileCoord::new(0, 0); 128];
        let mut rev_len: u32 = 0;
        let mut trace = best_goal_pid;
        while trace != u32::MAX && rev_len < 127 {
            rev_chain[rev_len as usize] = self.layers[l_idx as usize].portals[trace as usize].tile;
            rev_len += 1;
            trace = self.came_from[trace as usize];
        }

        let out_cap = out_waypoints.len() as u32;
        let mut written: u32 = 0;
        let mut idx_back = rev_len;
        while idx_back > 0 && written + 1 < out_cap {
            idx_back -= 1;
            let wp = rev_chain[idx_back as usize];
            if written == 0 || out_waypoints[(written - 1) as usize] != wp {
                out_waypoints[written as usize] = wp;
                written += 1;
            }
        }
        if written < out_cap {
            out_waypoints[written as usize] = dst;
            written += 1;
        }
        HpaQueryResult::Found {
            waypoint_count: written,
        }
    }
}
