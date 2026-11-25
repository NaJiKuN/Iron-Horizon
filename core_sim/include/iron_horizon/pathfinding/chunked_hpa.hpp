#pragma once

#include <cstdint>
#include <map>
#include <vector>

#include "iron_horizon/pathfinding/terrain_grid.hpp"

namespace iron_horizon::sim {

struct HpaDomainKey {
    uint8_t nav_query_mask{};
    uint8_t clearance_tier{};

    constexpr auto operator<=>(const HpaDomainKey&) const noexcept = default;
    constexpr bool operator==(const HpaDomainKey&) const noexcept = default;
};

struct HpaPathResult {
    bool reachable{false};
    uint32_t total_cost{0};
    // Ordered list of chunk indices (cy * chunks_x + cx) forming the macro corridor.
    std::vector<uint32_t> chunk_corridor{};
    // Ordered list of portal transition tiles along the abstract path.
    std::vector<TileCoord> portal_waypoints{};
};

// Deterministic 16x16 Chunked Hierarchical Pathfinding A* (HPA*).
// Rebuilds affected chunk border portals & intra-chunk shortest paths lazily whenever a
// chunk's ChunkTerrainVersion advances. Zero floats, zero std::unordered_*.
class ChunkedHpaStar {
public:
    ChunkedHpaStar() noexcept = default;

    // Invalidates all cached abstract graphs (e.g. on map load or snapshot reload).
    void ClearCache() noexcept;

    // Finds a deterministic macro chunk corridor & portal waypoint list between start and dest.
    HpaPathResult FindPath(const TerrainGrid& grid, TileCoord start, TileCoord dest,
                           uint8_t nav_query_mask, uint8_t clearance_tier) noexcept;

    // Fast reachability check via HPA* graph.
    bool IsReachable(const TerrainGrid& grid, TileCoord start, TileCoord dest,
                     uint8_t nav_query_mask, uint8_t clearance_tier) noexcept;

private:
    struct PortalNode {
        uint32_t id{};
        uint32_t chunk_id{};
        TileCoord tile{};
        // Cross-chunk link (kInvalidNode if none)
        uint32_t neighbor_portal_id{0xFFFFFFFFU};
    };

    struct Edge {
        uint32_t to_node{};
        uint32_t cost{};
    };

    struct ChunkGraphData {
        uint32_t chunk_version{0U};
        std::vector<uint32_t> portal_ids{};
    };

    struct DomainGraph {
        uint16_t width{0};
        uint16_t height{0};
        uint32_t built_global_version{0U};
        std::vector<ChunkGraphData> chunks{};
        std::vector<PortalNode> nodes{};
        std::vector<std::vector<Edge>> adj{};
    };

    void EnsureGraphUpToDate(const TerrainGrid& grid, HpaDomainKey key,
                             DomainGraph& graph) noexcept;
    void RebuildDomainGraph(const TerrainGrid& grid, HpaDomainKey key,
                            DomainGraph& graph) const noexcept;
    static void ComputeIntraChunkEdges(const TerrainGrid& grid, uint32_t chunk_id,
                                       HpaDomainKey key,
                                       const std::vector<uint32_t>& chunk_portal_ids,
                                       const std::vector<PortalNode>& nodes,
                                       std::vector<std::vector<Edge>>& adj) noexcept;

    static constexpr uint32_t kCostCardinal = 10U;
    static constexpr uint32_t kCostDiagonal = 14U;
    static constexpr uint32_t kInvalidNode = 0xFFFFFFFFU;
    static constexpr int32_t kMaxPortalWidth = 6;

    std::map<HpaDomainKey, DomainGraph> graphs_{};
};

}  // namespace iron_horizon::sim
