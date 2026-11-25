#include "iron_horizon/pathfinding/chunked_hpa.hpp"

#include <algorithm>
#include <array>
#include <limits>
#include <queue>
#include <utility>

namespace iron_horizon::sim {

namespace {

constexpr int32_t kDir8Dx[8] = {0, 1, 1, 1, 0, -1, -1, -1};
constexpr int32_t kDir8Dy[8] = {-1, -1, 0, 1, 1, 1, 0, -1};
constexpr uint32_t kDir8Cost[8] = {10U, 14U, 10U, 14U, 10U, 14U, 10U, 14U};

uint32_t OctileHeuristic(TileCoord a, TileCoord b) noexcept {
    const int32_t dx = a.x >= b.x ? (a.x - b.x) : (b.x - a.x);
    const int32_t dy = a.y >= b.y ? (a.y - b.y) : (b.y - a.y);
    const int32_t mn = std::min(dx, dy);
    const int32_t mx = std::max(dx, dy);
    return static_cast<uint32_t>(mn) * 14U + static_cast<uint32_t>(mx - mn) * 10U;
}

// Local 16x16 chunk Dijkstra from a single tile inside the chunk.
// Populates dist[256] indexed by (local_y * 16 + local_x).
void RunLocalChunkDijkstra(const TerrainGrid& grid, uint32_t chunk_id, TileCoord src,
                           HpaDomainKey key, std::array<uint32_t, 256>& dist) noexcept {
    dist.fill(std::numeric_limits<uint32_t>::max());
    const uint16_t chunks_x = grid.ChunksX();
    if (chunks_x == 0U) {
        return;
    }
    const int32_t cx = static_cast<int32_t>(chunk_id % chunks_x);
    const int32_t cy = static_cast<int32_t>(chunk_id / chunks_x);
    const int32_t x0 = cx * kChunkSizeTiles;
    const int32_t y0 = cy * kChunkSizeTiles;
    const int32_t lx0 = static_cast<int32_t>(src.x) - x0;
    const int32_t ly0 = static_cast<int32_t>(src.y) - y0;
    if (lx0 < 0 || lx0 >= kChunkSizeTiles || ly0 < 0 || ly0 >= kChunkSizeTiles) {
        return;
    }

    struct QNode {
        uint32_t cost;
        uint16_t local_idx;
        bool operator>(const QNode& rhs) const noexcept {
            if (cost != rhs.cost) {
                return cost > rhs.cost;
            }
            return local_idx > rhs.local_idx;
        }
    };

    std::priority_queue<QNode, std::vector<QNode>, std::greater<QNode>> pq;
    const uint16_t start_idx = static_cast<uint16_t>(ly0 * kChunkSizeTiles + lx0);
    dist[start_idx] = 0U;
    pq.push({0U, start_idx});

    while (!pq.empty()) {
        const QNode top = pq.top();
        pq.pop();
        if (top.cost > dist[top.local_idx]) {
            continue;
        }
        const int32_t lx = top.local_idx % kChunkSizeTiles;
        const int32_t ly = top.local_idx / kChunkSizeTiles;
        const int32_t wx = x0 + lx;
        const int32_t wy = y0 + ly;

        for (int d = 0; d < 8; ++d) {
            const int32_t nlx = lx + kDir8Dx[d];
            const int32_t nly = ly + kDir8Dy[d];
            if (nlx < 0 || nlx >= kChunkSizeTiles || nly < 0 || nly >= kChunkSizeTiles) {
                continue;
            }
            const int32_t nwx = x0 + nlx;
            const int32_t nwy = y0 + nly;
            if (!grid.CanTraverseEdge(wx, wy, nwx, nwy, key.nav_query_mask, key.clearance_tier)) {
                continue;
            }
            const uint16_t nidx = static_cast<uint16_t>(nly * kChunkSizeTiles + nlx);
            const uint32_t ncost = top.cost + kDir8Cost[d];
            if (ncost < dist[nidx]) {
                dist[nidx] = ncost;
                pq.push({ncost, nidx});
            }
        }
    }
}

}  // namespace

void ChunkedHpaStar::ClearCache() noexcept {
    graphs_.clear();
}

void ChunkedHpaStar::ComputeIntraChunkEdges(const TerrainGrid& grid, uint32_t chunk_id,
                                            HpaDomainKey key,
                                            const std::vector<uint32_t>& chunk_portal_ids,
                                            const std::vector<PortalNode>& nodes,
                                            std::vector<std::vector<Edge>>& adj) noexcept {
    const uint16_t chunks_x = grid.ChunksX();
    if (chunk_portal_ids.size() <= 1U || chunks_x == 0U) {
        return;
    }
    const int32_t cx = static_cast<int32_t>(chunk_id % chunks_x);
    const int32_t cy = static_cast<int32_t>(chunk_id / chunks_x);
    const int32_t x0 = cx * kChunkSizeTiles;
    const int32_t y0 = cy * kChunkSizeTiles;

    std::array<uint32_t, 256> dist{};
    for (size_t i = 0; i < chunk_portal_ids.size(); ++i) {
        const uint32_t pid_a = chunk_portal_ids[i];
        RunLocalChunkDijkstra(grid, chunk_id, nodes[pid_a].tile, key, dist);
        for (size_t j = i + 1; j < chunk_portal_ids.size(); ++j) {
            const uint32_t pid_b = chunk_portal_ids[j];
            const TileCoord tb = nodes[pid_b].tile;
            const uint16_t local_b =
                static_cast<uint16_t>((tb.y - y0) * kChunkSizeTiles + (tb.x - x0));
            const uint32_t d = dist[local_b];
            if (d != std::numeric_limits<uint32_t>::max()) {
                adj[pid_a].push_back({pid_b, d});
                adj[pid_b].push_back({pid_a, d});
            }
        }
    }
}

void ChunkedHpaStar::RebuildDomainGraph(const TerrainGrid& grid, HpaDomainKey key,
                                        DomainGraph& graph) const noexcept {
    graph.width = grid.Width();
    graph.height = grid.Height();
    graph.built_global_version = grid.GlobalTerrainVersion();
    graph.nodes.clear();
    graph.adj.clear();
    graph.chunks.assign(grid.ChunkCount(), ChunkGraphData{});

    const uint16_t cx_count = grid.ChunksX();
    const uint16_t cy_count = grid.ChunksY();

    for (uint32_t c = 0; c < grid.ChunkCount(); ++c) {
        graph.chunks[c].chunk_version = grid.ChunkVersion(c);
    }

    auto add_portal_pair = [&](uint32_t chunk_a, TileCoord tile_a, uint32_t chunk_b,
                               TileCoord tile_b) {
        const uint32_t id_a = static_cast<uint32_t>(graph.nodes.size());
        const uint32_t id_b = id_a + 1U;
        graph.nodes.push_back({id_a, chunk_a, tile_a, id_b});
        graph.nodes.push_back({id_b, chunk_b, tile_b, id_a});
        graph.adj.emplace_back();
        graph.adj.emplace_back();
        graph.adj[id_a].push_back({id_b, kCostCardinal});
        graph.adj[id_b].push_back({id_a, kCostCardinal});
        graph.chunks[chunk_a].portal_ids.push_back(id_a);
        graph.chunks[chunk_b].portal_ids.push_back(id_b);
    };

    // 1. Horizontal borders (east-west adjacent chunks).
    for (int32_t cy = 0; cy < cy_count; ++cy) {
        for (int32_t cx = 0; cx + 1 < cx_count; ++cx) {
            const uint32_t chunk_a = static_cast<uint32_t>(cy) * cx_count + static_cast<uint32_t>(cx);
            const uint32_t chunk_b = chunk_a + 1U;
            const int32_t border_x_a = (cx + 1) * kChunkSizeTiles - 1;
            const int32_t border_x_b = border_x_a + 1;
            const int32_t y_base = cy * kChunkSizeTiles;

            int32_t run_start = -1;
            for (int32_t ly = 0; ly <= kChunkSizeTiles; ++ly) {
                const bool ok =
                    (ly < kChunkSizeTiles) &&
                    grid.CanTraverseEdge(border_x_a, y_base + ly, border_x_b, y_base + ly,
                                         key.nav_query_mask, key.clearance_tier);
                if (ok && run_start < 0) {
                    run_start = ly;
                } else if (!ok && run_start >= 0) {
                    const int32_t run_len = ly - run_start;
                    int32_t seg_start = run_start;
                    while (seg_start < run_start + run_len) {
                        const int32_t seg_end =
                            std::min(seg_start + kMaxPortalWidth, run_start + run_len);
                        const int32_t mid = seg_start + (seg_end - seg_start) / 2;
                        add_portal_pair(chunk_a,
                                        {static_cast<int16_t>(border_x_a),
                                         static_cast<int16_t>(y_base + mid)},
                                        chunk_b,
                                        {static_cast<int16_t>(border_x_b),
                                         static_cast<int16_t>(y_base + mid)});
                        seg_start = seg_end;
                    }
                    run_start = -1;
                }
            }
        }
    }

    // 2. Vertical borders (north-south adjacent chunks).
    for (int32_t cy = 0; cy + 1 < cy_count; ++cy) {
        for (int32_t cx = 0; cx < cx_count; ++cx) {
            const uint32_t chunk_a = static_cast<uint32_t>(cy) * cx_count + static_cast<uint32_t>(cx);
            const uint32_t chunk_b = chunk_a + cx_count;
            const int32_t border_y_a = (cy + 1) * kChunkSizeTiles - 1;
            const int32_t border_y_b = border_y_a + 1;
            const int32_t x_base = cx * kChunkSizeTiles;

            int32_t run_start = -1;
            for (int32_t lx = 0; lx <= kChunkSizeTiles; ++lx) {
                const bool ok =
                    (lx < kChunkSizeTiles) &&
                    grid.CanTraverseEdge(x_base + lx, border_y_a, x_base + lx, border_y_b,
                                         key.nav_query_mask, key.clearance_tier);
                if (ok && run_start < 0) {
                    run_start = lx;
                } else if (!ok && run_start >= 0) {
                    const int32_t run_len = lx - run_start;
                    int32_t seg_start = run_start;
                    while (seg_start < run_start + run_len) {
                        const int32_t seg_end =
                            std::min(seg_start + kMaxPortalWidth, run_start + run_len);
                        const int32_t mid = seg_start + (seg_end - seg_start) / 2;
                        add_portal_pair(chunk_a,
                                        {static_cast<int16_t>(x_base + mid),
                                         static_cast<int16_t>(border_y_a)},
                                        chunk_b,
                                        {static_cast<int16_t>(x_base + mid),
                                         static_cast<int16_t>(border_y_b)});
                        seg_start = seg_end;
                    }
                    run_start = -1;
                }
            }
        }
    }

    // 3. Intra-chunk shortest paths between portals inside each chunk.
    for (uint32_t c = 0; c < grid.ChunkCount(); ++c) {
        ComputeIntraChunkEdges(grid, c, key, graph.chunks[c].portal_ids, graph.nodes, graph.adj);
    }
}

void ChunkedHpaStar::EnsureGraphUpToDate(const TerrainGrid& grid, HpaDomainKey key,
                                         DomainGraph& graph) noexcept {
    if (graph.width != grid.Width() || graph.height != grid.Height() ||
        graph.built_global_version != grid.GlobalTerrainVersion()) {
        RebuildDomainGraph(grid, key, graph);
    }
}

HpaPathResult ChunkedHpaStar::FindPath(const TerrainGrid& grid, TileCoord start, TileCoord dest,
                                       uint8_t nav_query_mask,
                                       uint8_t clearance_tier) noexcept {
    HpaPathResult result{};
    if (grid.ChunksX() == 0U || grid.ChunksY() == 0U) {
        return result;
    }
    if (!grid.InBounds(start.x, start.y) || !grid.InBounds(dest.x, dest.y)) {
        return result;
    }
    if (!grid.IsTilePassable(start.x, start.y, nav_query_mask, clearance_tier) ||
        !grid.IsTilePassable(dest.x, dest.y, nav_query_mask, clearance_tier)) {
        return result;
    }

    const HpaDomainKey key{nav_query_mask, clearance_tier};
    const uint32_t start_chunk = grid.ChunkIndexFromTile(start.x, start.y);
    const uint32_t dest_chunk = grid.ChunkIndexFromTile(dest.x, dest.y);

    // Fast path: same chunk direct local check.
    if (start_chunk == dest_chunk) {
        std::array<uint32_t, 256> dist{};
        RunLocalChunkDijkstra(grid, start_chunk, start, key, dist);
        const int32_t x0 = static_cast<int32_t>(start_chunk % grid.ChunksX()) * kChunkSizeTiles;
        const int32_t y0 = static_cast<int32_t>(start_chunk / grid.ChunksX()) * kChunkSizeTiles;
        const uint16_t d_local =
            static_cast<uint16_t>((dest.y - y0) * kChunkSizeTiles + (dest.x - x0));
        if (dist[d_local] != std::numeric_limits<uint32_t>::max()) {
            result.reachable = true;
            result.total_cost = dist[d_local];
            result.chunk_corridor.push_back(start_chunk);
            result.portal_waypoints.push_back(dest);
            return result;
        }
        // Might still be reachable by exiting and re-entering the chunk around an internal wall.
    }

    DomainGraph& graph = graphs_[key];
    EnsureGraphUpToDate(grid, key, graph);

    const uint32_t base_nodes = static_cast<uint32_t>(graph.nodes.size());
    const uint32_t start_node_id = base_nodes;
    const uint32_t dest_node_id = base_nodes + 1U;
    const uint32_t total_nodes = base_nodes + 2U;

    // Connect temporary start node to portals in start_chunk, and portals in dest_chunk to dest.
    std::vector<Edge> start_edges;
    {
        std::array<uint32_t, 256> dist{};
        RunLocalChunkDijkstra(grid, start_chunk, start, key, dist);
        const int32_t x0 = static_cast<int32_t>(start_chunk % grid.ChunksX()) * kChunkSizeTiles;
        const int32_t y0 = static_cast<int32_t>(start_chunk / grid.ChunksX()) * kChunkSizeTiles;
        for (const uint32_t pid : graph.chunks[start_chunk].portal_ids) {
            const TileCoord pt = graph.nodes[pid].tile;
            const uint16_t local =
                static_cast<uint16_t>((pt.y - y0) * kChunkSizeTiles + (pt.x - x0));
            if (dist[local] != std::numeric_limits<uint32_t>::max()) {
                start_edges.push_back({pid, dist[local]});
            }
        }
    }

    std::vector<uint32_t> dest_portal_cost(base_nodes, std::numeric_limits<uint32_t>::max());
    {
        std::array<uint32_t, 256> dist{};
        RunLocalChunkDijkstra(grid, dest_chunk, dest, key, dist);
        const int32_t x0 = static_cast<int32_t>(dest_chunk % grid.ChunksX()) * kChunkSizeTiles;
        const int32_t y0 = static_cast<int32_t>(dest_chunk / grid.ChunksX()) * kChunkSizeTiles;
        for (const uint32_t pid : graph.chunks[dest_chunk].portal_ids) {
            const TileCoord pt = graph.nodes[pid].tile;
            const uint16_t local =
                static_cast<uint16_t>((pt.y - y0) * kChunkSizeTiles + (pt.x - x0));
            if (dist[local] != std::numeric_limits<uint32_t>::max()) {
                dest_portal_cost[pid] = dist[local];
            }
        }
    }

    struct OpenEntry {
        uint32_t f_score;
        uint32_t g_score;
        uint32_t node_id;
        bool operator>(const OpenEntry& rhs) const noexcept {
            if (f_score != rhs.f_score) {
                return f_score > rhs.f_score;
            }
            if (g_score != rhs.g_score) {
                return g_score > rhs.g_score;
            }
            return node_id > rhs.node_id;  // Strict deterministic node_id ASC tie-break.
        }
    };

    std::vector<uint32_t> g_score(total_nodes, std::numeric_limits<uint32_t>::max());
    std::vector<uint32_t> parent(total_nodes, kInvalidNode);
    std::priority_queue<OpenEntry, std::vector<OpenEntry>, std::greater<OpenEntry>> open;

    g_score[start_node_id] = 0U;
    open.push({OctileHeuristic(start, dest), 0U, start_node_id});

    while (!open.empty()) {
        const OpenEntry cur = open.top();
        open.pop();
        if (cur.g_score > g_score[cur.node_id]) {
            continue;
        }
        if (cur.node_id == dest_node_id) {
            break;
        }

        if (cur.node_id == start_node_id) {
            for (const Edge& e : start_edges) {
                const uint32_t ng = cur.g_score + e.cost;
                if (ng < g_score[e.to_node]) {
                    g_score[e.to_node] = ng;
                    parent[e.to_node] = cur.node_id;
                    const uint32_t f = ng + OctileHeuristic(graph.nodes[e.to_node].tile, dest);
                    open.push({f, ng, e.to_node});
                }
            }
            continue;
        }

        // Direct link to destination if this portal is in dest_chunk.
        if (dest_portal_cost[cur.node_id] != std::numeric_limits<uint32_t>::max()) {
            const uint32_t ng = cur.g_score + dest_portal_cost[cur.node_id];
            if (ng < g_score[dest_node_id]) {
                g_score[dest_node_id] = ng;
                parent[dest_node_id] = cur.node_id;
                open.push({ng, ng, dest_node_id});
            }
        }

        for (const Edge& e : graph.adj[cur.node_id]) {
            const uint32_t ng = cur.g_score + e.cost;
            if (ng < g_score[e.to_node]) {
                g_score[e.to_node] = ng;
                parent[e.to_node] = cur.node_id;
                const uint32_t f = ng + OctileHeuristic(graph.nodes[e.to_node].tile, dest);
                open.push({f, ng, e.to_node});
            }
        }
    }

    if (g_score[dest_node_id] == std::numeric_limits<uint32_t>::max()) {
        return result;
    }

    result.reachable = true;
    result.total_cost = g_score[dest_node_id];

    std::vector<uint32_t> rev_nodes;
    for (uint32_t n = dest_node_id; n != kInvalidNode; n = parent[n]) {
        rev_nodes.push_back(n);
    }
    std::reverse(rev_nodes.begin(), rev_nodes.end());

    result.chunk_corridor.push_back(start_chunk);
    for (const uint32_t nid : rev_nodes) {
        if (nid < base_nodes) {
            const PortalNode& pn = graph.nodes[nid];
            result.portal_waypoints.push_back(pn.tile);
            if (result.chunk_corridor.empty() || result.chunk_corridor.back() != pn.chunk_id) {
                result.chunk_corridor.push_back(pn.chunk_id);
            }
        }
    }
    if (result.chunk_corridor.empty() || result.chunk_corridor.back() != dest_chunk) {
        result.chunk_corridor.push_back(dest_chunk);
    }
    result.portal_waypoints.push_back(dest);
    return result;
}

bool ChunkedHpaStar::IsReachable(const TerrainGrid& grid, TileCoord start, TileCoord dest,
                                 uint8_t nav_query_mask, uint8_t clearance_tier) noexcept {
    return FindPath(grid, start, dest, nav_query_mask, clearance_tier).reachable;
}

}  // namespace iron_horizon::sim
