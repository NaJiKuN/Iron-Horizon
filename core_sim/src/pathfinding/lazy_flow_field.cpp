#include "iron_horizon/pathfinding/lazy_flow_field.hpp"

#include <algorithm>
#include <limits>
#include <queue>
#include <utility>

namespace iron_horizon::sim {

namespace {

// 8-directional neighbor offsets (fixed deterministic order N, NE, E, SE, S, SW, W, NW).
constexpr int32_t kDx[8] = {0, 1, 1, 1, 0, -1, -1, -1};
constexpr int32_t kDy[8] = {-1, -1, 0, 1, 1, 1, 0, -1};
constexpr uint32_t kStepCost[8] = {10U, 14U, 10U, 14U, 10U, 14U, 10U, 14U};

// Exact Q1.14 normalized direction vectors for each of the 8 discrete directions:
// 1.0 == 16384, 1/sqrt(2) == 11585 (floor(16384 / sqrt(2))).
constexpr int16_t kDirX_Q14[8] = {0, 11585, 16384, 11585, 0, -11585, -16384, -11585};
constexpr int16_t kDirY_Q14[8] = {-16384, -11585, 0, 11585, 16384, 11585, 0, -11585};

// Find nearest passable tile to an impassable destination deterministically (expanding ring BFS).
TileCoord SnapDestinationToPassable(const TerrainGrid& grid, TileCoord dest,
                                    uint8_t passability_mask, uint8_t clearance_tier) noexcept {
    if (grid.InBounds(dest.x, dest.y) &&
        grid.IsTilePassable(dest.x, dest.y, passability_mask, clearance_tier)) {
        return dest;
    }
    const int32_t clamped_x = std::clamp<int32_t>(dest.x, 0, grid.Width() - 1);
    const int32_t clamped_y = std::clamp<int32_t>(dest.y, 0, grid.Height() - 1);
    if (grid.IsTilePassable(clamped_x, clamped_y, passability_mask, clearance_tier)) {
        return {static_cast<int16_t>(clamped_x), static_cast<int16_t>(clamped_y)};
    }

    const int32_t max_r = std::max<int32_t>(grid.Width(), grid.Height());
    for (int32_t r = 1; r <= max_r; ++r) {
        int32_t best_dist_sq = std::numeric_limits<int32_t>::max();
        TileCoord best{-1, -1};
        for (int32_t dy = -r; dy <= r; ++dy) {
            for (int32_t dx = -r; dx <= r; ++dx) {
                if (std::max(dx >= 0 ? dx : -dx, dy >= 0 ? dy : -dy) != r) {
                    continue;
                }
                const int32_t nx = clamped_x + dx;
                const int32_t ny = clamped_y + dy;
                if (!grid.InBounds(nx, ny)) {
                    continue;
                }
                if (!grid.IsTilePassable(nx, ny, passability_mask, clearance_tier)) {
                    continue;
                }
                const int32_t d2 = dx * dx + dy * dy;
                if (d2 < best_dist_sq ||
                    (d2 == best_dist_sq &&
                     (ny < best.y || (ny == best.y && nx < best.x)))) {
                    best_dist_sq = d2;
                    best = {static_cast<int16_t>(nx), static_cast<int16_t>(ny)};
                }
            }
        }
        if (best.x >= 0) {
            return best;
        }
    }
    return {-1, -1};
}

}  // namespace

FlowFieldData LazyFlowField::BuildPure(const TerrainGrid& grid, TileCoord destination,
                                       uint8_t passability_mask,
                                       uint8_t clearance_tier) noexcept {
    FlowFieldData field{};
    field.width = grid.Width();
    field.height = grid.Height();
    field.destination = destination;
    field.passability_mask = passability_mask;
    field.clearance_tier = clearance_tier;
    field.chunk_terrain_version = grid.GlobalTerrainVersion();

    const uint32_t count = grid.TileCount();
    field.integration_cost.assign(count, kUnreachableCost);
    field.directions.assign(count, FlowDirPacked{0, 0});

    if (count == 0U) {
        return field;
    }

    const TileCoord snapped =
        SnapDestinationToPassable(grid, destination, passability_mask, clearance_tier);
    if (snapped.x < 0) {
        return field;
    }

    // Precompute flat 1-byte passability map once for O(1) L1 cache lookups during Dijkstra & gradient pass.
    const uint16_t w = grid.Width();
    const uint16_t h = grid.Height();
    const auto tiles = grid.Tiles();
    std::vector<uint8_t> passable(count, 0U);
    for (int32_t y = 0; y < h; ++y) {
        const uint32_t row = static_cast<uint32_t>(y) * w;
        for (int32_t x = 0; x < w; ++x) {
            passable[row + static_cast<uint32_t>(x)] =
                grid.IsTilePassable(x, y, passability_mask, clearance_tier) ? 1U : 0U;
        }
    }

    const bool is_naval = (passability_mask == kNavQueryNaval);
    auto can_edge = [&](int32_t x0, int32_t y0, uint32_t i0, int32_t x1, int32_t y1,
                        uint32_t i1) noexcept -> bool {
        if (passable[i0] == 0U || passable[i1] == 0U) {
            return false;
        }
        const int32_t dx = x1 - x0;
        const int32_t dy = y1 - y0;
        if (dx != 0 && dy != 0) {
            if (passable[static_cast<uint32_t>(y0) * w + static_cast<uint32_t>(x0 + dx)] == 0U ||
                passable[static_cast<uint32_t>(y0 + dy) * w + static_cast<uint32_t>(x0)] == 0U) {
                return false;
            }
        }
        if (is_naval) {
            return true;
        }
        const TilePacked4B a = tiles[i0];
        const TilePacked4B b = tiles[i1];
        if (a.Elevation() != b.Elevation()) {
            const int32_t diff =
                static_cast<int32_t>(a.Elevation()) - static_cast<int32_t>(b.Elevation());
            if (diff > 1 || diff < -1) {
                return false;
            }
            const bool a_ramp =
                (a.Slope() == TileSlope::Ramp || a.Slope() == TileSlope::BridgeDeck);
            const bool b_ramp =
                (b.Slope() == TileSlope::Ramp || b.Slope() == TileSlope::BridgeDeck);
            if (!a_ramp && !b_ramp) {
                return false;
            }
        }
        return true;
    };

    // Deterministic Dial's / Bucket-Queue Dijkstra (all edge weights in {10, 14}).
    constexpr uint32_t kNumBuckets = 32U;
    std::vector<uint32_t> buckets[kNumBuckets];
    for (auto& b : buckets) {
        b.reserve(256U);
    }
    const uint32_t dest_idx = grid.TileIndex(snapped.x, snapped.y);
    field.integration_cost[dest_idx] = 0U;
    buckets[0].push_back(dest_idx);

    uint32_t queued = 1U;
    uint32_t cur_cost = 0U;

    while (queued > 0U) {
        auto& bucket = buckets[cur_cost & (kNumBuckets - 1U)];
        if (bucket.empty()) {
            ++cur_cost;
            continue;
        }
        for (size_t i = 0; i < bucket.size(); ++i) {
            const uint32_t u = bucket[i];
            --queued;
            if (cur_cost > field.integration_cost[u]) {
                continue;
            }
            const int32_t ux = static_cast<int32_t>(u % w);
            const int32_t uy = static_cast<int32_t>(u / w);

            for (int d = 0; d < 8; ++d) {
                const int32_t vx = ux + kDx[d];
                const int32_t vy = uy + kDy[d];
                if (vx < 0 || vy < 0 || vx >= w || vy >= h) {
                    continue;
                }
                const uint32_t v = static_cast<uint32_t>(vy) * w + static_cast<uint32_t>(vx);
                // Reverse traversal: a unit at (vx, vy) moves into (ux, uy).
                if (!can_edge(vx, vy, v, ux, uy, u)) {
                    continue;
                }
                const uint32_t ncost = cur_cost + kStepCost[d];
                if (ncost < field.integration_cost[v]) {
                    field.integration_cost[v] = ncost;
                    buckets[ncost & (kNumBuckets - 1U)].push_back(v);
                    ++queued;
                }
            }
        }
        bucket.clear();
        ++cur_cost;
    }

    // Build pure deterministic direction vectors strictly from lowest-cost traversable neighbor.
    for (int32_t y = 0; y < h; ++y) {
        for (int32_t x = 0; x < w; ++x) {
            const uint32_t idx = static_cast<uint32_t>(y) * w + static_cast<uint32_t>(x);
            const uint32_t my_cost = field.integration_cost[idx];
            if (my_cost == kUnreachableCost || my_cost == 0U) {
                field.directions[idx] = {0, 0};
                continue;
            }

            uint32_t best_cost = my_cost;
            int best_dir = -1;
            for (int d = 0; d < 8; ++d) {
                const int32_t nx = x + kDx[d];
                const int32_t ny = y + kDy[d];
                if (nx < 0 || ny < 0 || nx >= w || ny >= h) {
                    continue;
                }
                const uint32_t nidx = static_cast<uint32_t>(ny) * w + static_cast<uint32_t>(nx);
                const uint32_t nc = field.integration_cost[nidx];
                if (nc < best_cost && can_edge(x, y, idx, nx, ny, nidx)) {
                    best_cost = nc;
                    best_dir = d;
                }
            }

            if (best_dir >= 0) {
                field.directions[idx] = {kDirX_Q14[best_dir], kDirY_Q14[best_dir]};
            }
        }
    }

    return field;
}

size_t LazyFlowField::FindOldestSlotIndex() const noexcept {
    size_t oldest_idx = 0U;
    for (size_t i = 1U; i < cache_.size(); ++i) {
        if (cache_[i].last_used_seq < cache_[oldest_idx].last_used_seq) {
            oldest_idx = i;
        }
    }
    return oldest_idx;
}

const FlowFieldData& LazyFlowField::GetOrBuild(const TerrainGrid& grid, TileCoord destination,
                                               uint8_t passability_mask,
                                               uint8_t clearance_tier) noexcept {
    const int32_t cx = std::clamp<int32_t>(destination.x, 0, grid.Width() - 1);
    const int32_t cy = std::clamp<int32_t>(destination.y, 0, grid.Height() - 1);
    const FlowFieldCacheKey key{
        grid.TileIndex(cx, cy),
        passability_mask,
        clearance_tier,
        grid.GlobalTerrainVersion(),
    };

    for (CacheSlot& slot : cache_) {
        if (slot.key == key) {
            ++cache_hits_;
            slot.last_used_seq = ++access_seq_;
            return slot.data;
        }
    }

    ++cache_misses_;
    FlowFieldData built = BuildPure(grid, {static_cast<int16_t>(cx), static_cast<int16_t>(cy)},
                                    passability_mask, clearance_tier);
    const uint64_t seq = ++access_seq_;

    if (cache_.size() < max_entries_) {
        CacheSlot slot{};
        slot.key = key;
        slot.data = std::move(built);
        slot.last_used_seq = seq;
        cache_.push_back(std::move(slot));
        return cache_.back().data;
    }

    const size_t replace_idx = FindOldestSlotIndex();
    cache_[replace_idx].key = key;
    cache_[replace_idx].data = std::move(built);
    cache_[replace_idx].last_used_seq = seq;
    return cache_[replace_idx].data;
}

FixedVec2 LazyFlowField::SampleDirection(const TerrainGrid& grid, TileCoord from_tile,
                                         TileCoord destination, uint8_t passability_mask,
                                         uint8_t clearance_tier) noexcept {
    if (!grid.InBounds(from_tile.x, from_tile.y)) {
        return FixedVec2::Zero();
    }
    const FlowFieldData& field = GetOrBuild(grid, destination, passability_mask, clearance_tier);
    return field.directions[grid.TileIndex(from_tile.x, from_tile.y)].ToFixedVec2();
}

void LazyFlowField::ClearCache() noexcept {
    cache_.clear();
    access_seq_ = 0U;
    cache_hits_ = 0U;
    cache_misses_ = 0U;
}

}  // namespace iron_horizon::sim
