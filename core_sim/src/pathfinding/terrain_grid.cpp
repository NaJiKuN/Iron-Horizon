#include "iron_horizon/pathfinding/terrain_grid.hpp"

#include <algorithm>
#include <deque>
#include <limits>

namespace iron_horizon::sim {

TerrainGrid::TerrainGrid(uint16_t width, uint16_t height) noexcept {
    Resize(width, height);
}

bool TerrainGrid::Resize(uint16_t width, uint16_t height) noexcept {
    if (width == 0 || height == 0 || width > 256 || height > 256 ||
        (width % kChunkSizeTiles) != 0 || (height % kChunkSizeTiles) != 0) {
        return false;
    }
    width_ = width;
    height_ = height;
    chunks_x_ = static_cast<uint16_t>(width_ / kChunkSizeTiles);
    chunks_y_ = static_cast<uint16_t>(height_ / kChunkSizeTiles);

    TilePacked4B default_tile{};
    default_tile.SetElevation(0);
    default_tile.SetPassabilityMask(static_cast<uint8_t>(kPassGround | kPassAmphibious | kPassBuildable));
    default_tile.SetClearance(2);
    default_tile.SetSlope(TileSlope::Flat);

    tiles_.assign(TileCount(), default_tile);
    building_occ_.assign(TileCount(), 0U);
    chunk_versions_.assign(ChunkCount(), 1U);
    global_version_ = 1U;
    dam_breached_tick_ = kDamIntactTick;
    active_flood_wave_step_ = 0U;

    RecomputeAllClearance();
    return true;
}

void TerrainGrid::BumpChunkVersionForTile(int32_t tx, int32_t ty) noexcept {
    if (!InBounds(tx, ty)) {
        return;
    }
    const uint32_t cidx = ChunkIndexFromTile(tx, ty);
    ++chunk_versions_[cidx];
    ++global_version_;
}

void TerrainGrid::SetTile(int32_t x, int32_t y, TilePacked4B tile) noexcept {
    if (!InBounds(x, y)) {
        return;
    }
    tiles_[TileIndex(x, y)] = tile;
    BumpChunkVersionForTile(x, y);
    RecomputeClearanceRegion(x - 1, y - 1, x + 1, y + 1);
}

bool TerrainGrid::LoadTiles(std::span<const TilePacked4B> src) noexcept {
    if (src.size() != tiles_.size()) {
        return false;
    }
    std::copy(src.begin(), src.end(), tiles_.begin());
    std::fill(building_occ_.begin(), building_occ_.end(), 0U);
    for (uint32_t& ver : chunk_versions_) {
        ++ver;
    }
    ++global_version_;
    RecomputeAllClearance();
    return true;
}

void TerrainGrid::AddBuildingFootprint(int32_t x0, int32_t y0, int32_t w, int32_t h) noexcept {
    if (w <= 0 || h <= 0) {
        return;
    }
    const int32_t x1 = std::min<int32_t>(width_ - 1, x0 + w - 1);
    const int32_t y1 = std::min<int32_t>(height_ - 1, y0 + h - 1);
    const int32_t sx = std::max<int32_t>(0, x0);
    const int32_t sy = std::max<int32_t>(0, y0);
    if (sx > x1 || sy > y1) {
        return;
    }
    for (int32_t y = sy; y <= y1; ++y) {
        for (int32_t x = sx; x <= x1; ++x) {
            uint8_t& occ = building_occ_[TileIndex(x, y)];
            if (occ < 255U) {
                ++occ;
            }
        }
    }
    const int32_t cx0 = sx / kChunkSizeTiles;
    const int32_t cy0 = sy / kChunkSizeTiles;
    const int32_t cx1 = std::min<int32_t>(chunks_x_ - 1, (x1 + 1) / kChunkSizeTiles);
    const int32_t cy1 = std::min<int32_t>(chunks_y_ - 1, (y1 + 1) / kChunkSizeTiles);
    for (int32_t cy = cy0; cy <= cy1; ++cy) {
        for (int32_t cx = cx0; cx <= cx1; ++cx) {
            ++chunk_versions_[static_cast<uint32_t>(cy) * chunks_x_ + static_cast<uint32_t>(cx)];
        }
    }
    ++global_version_;
    RecomputeClearanceRegion(sx - 1, sy - 1, x1 + 1, y1 + 1);
}

void TerrainGrid::RemoveBuildingFootprint(int32_t x0, int32_t y0, int32_t w, int32_t h) noexcept {
    if (w <= 0 || h <= 0) {
        return;
    }
    const int32_t x1 = std::min<int32_t>(width_ - 1, x0 + w - 1);
    const int32_t y1 = std::min<int32_t>(height_ - 1, y0 + h - 1);
    const int32_t sx = std::max<int32_t>(0, x0);
    const int32_t sy = std::max<int32_t>(0, y0);
    if (sx > x1 || sy > y1) {
        return;
    }
    for (int32_t y = sy; y <= y1; ++y) {
        for (int32_t x = sx; x <= x1; ++x) {
            uint8_t& occ = building_occ_[TileIndex(x, y)];
            if (occ > 0U) {
                --occ;
            }
        }
    }
    const int32_t cx0 = sx / kChunkSizeTiles;
    const int32_t cy0 = sy / kChunkSizeTiles;
    const int32_t cx1 = std::min<int32_t>(chunks_x_ - 1, (x1 + 1) / kChunkSizeTiles);
    const int32_t cy1 = std::min<int32_t>(chunks_y_ - 1, (y1 + 1) / kChunkSizeTiles);
    for (int32_t cy = cy0; cy <= cy1; ++cy) {
        for (int32_t cx = cx0; cx <= cx1; ++cx) {
            ++chunk_versions_[static_cast<uint32_t>(cy) * chunks_x_ + static_cast<uint32_t>(cx)];
        }
    }
    ++global_version_;
    RecomputeClearanceRegion(sx - 1, sy - 1, x1 + 1, y1 + 1);
}

bool TerrainGrid::IsSingleTilePassableRaw(int32_t x, int32_t y,
                                          uint8_t nav_query_mask) const noexcept {
    if (!InBounds(x, y)) {
        return false;
    }
    const uint32_t idx = TileIndex(x, y);
    if (building_occ_[idx] > 0U) {
        return false;
    }
    const TilePacked4B t = tiles_[idx];
    if (t.Slope() == TileSlope::Cliff) {
        return false;
    }

    if (nav_query_mask == kNavQueryInfantry) {
        // Infantry traverses ground passable tiles AND dense rubble/bunker cover tiles.
        if (t.HasPassability(kPassGround)) {
            return true;
        }
        return (t.Cover() == TileCover::Rubble || t.Cover() == TileCover::Bunker) &&
               !t.HasPassability(kPassNaval);
    }

    if (nav_query_mask == kNavQueryGround) {
        // Heavy vehicles require kPassGround and cannot pass Bunker/Civilian cover blocks.
        if (!t.HasPassability(kPassGround)) {
            return false;
        }
        return t.Cover() != TileCover::Bunker && t.Cover() != TileCover::Civilian;
    }

    if (nav_query_mask == kNavQueryNaval) {
        return t.HasPassability(kPassNaval);
    }

    if (nav_query_mask == kNavQueryAmphibious) {
        if (t.HasPassability(kPassAmphibious)) {
            return t.Cover() != TileCover::Bunker && t.Cover() != TileCover::Civilian;
        }
        return t.HasPassability(kPassGround) && t.Cover() != TileCover::Bunker &&
               t.Cover() != TileCover::Civilian;
    }

    return (t.PassabilityMask() & (nav_query_mask & kPassTileMask)) != 0U;
}

bool TerrainGrid::CanFootprintFit(int32_t x, int32_t y, uint8_t nav_query_mask,
                                  uint8_t clearance_tier) const noexcept {
    if (!IsSingleTilePassableRaw(x, y, nav_query_mask)) {
        return false;
    }
    if (clearance_tier <= 1U) {
        return true;
    }
    // Clearance tier 2 (Colossus / Capital Ship): requires a 2x2 passable block
    // anchored at (x, y) .. (x+1, y+1) without sheer elevation cliffs between footprint cells.
    if (!InBounds(x + 1, y + 1)) {
        return false;
    }
    const uint8_t base_elev = tiles_[TileIndex(x, y)].Elevation();
    for (int32_t dy = 0; dy <= 1; ++dy) {
        for (int32_t dx = 0; dx <= 1; ++dx) {
            if (!IsSingleTilePassableRaw(x + dx, y + dy, nav_query_mask)) {
                return false;
            }
            const TilePacked4B& cell = tiles_[TileIndex(x + dx, y + dy)];
            const int32_t elev_diff = static_cast<int32_t>(cell.Elevation()) -
                                      static_cast<int32_t>(base_elev);
            if (elev_diff > 1 || elev_diff < -1) {
                return false;
            }
        }
    }
    return true;
}

void TerrainGrid::RecomputeClearanceRegion(int32_t x0, int32_t y0, int32_t x1,
                                           int32_t y1) noexcept {
    const int32_t sx = std::max<int32_t>(0, x0);
    const int32_t sy = std::max<int32_t>(0, y0);
    const int32_t ex = std::min<int32_t>(width_ - 1, x1);
    const int32_t ey = std::min<int32_t>(height_ - 1, y1);
    if (sx > ex || sy > ey) {
        return;
    }

    for (int32_t y = sy; y <= ey; ++y) {
        for (int32_t x = sx; x <= ex; ++x) {
            TilePacked4B& t = tiles_[TileIndex(x, y)];
            // Primary baked clearance field represents ground/amphibious/naval max fit (0, 1, or 2).
            uint8_t primary_mask = kNavQueryGround;
            if (!t.HasPassability(kPassGround) && t.HasPassability(kPassNaval)) {
                primary_mask = kNavQueryNaval;
            } else if (!t.HasPassability(kPassGround) && t.HasPassability(kPassAmphibious)) {
                primary_mask = kNavQueryAmphibious;
            }

            if (!IsSingleTilePassableRaw(x, y, primary_mask)) {
                t.SetClearance(0);
            } else if (CanFootprintFit(x, y, primary_mask, 2U)) {
                t.SetClearance(2);
            } else {
                t.SetClearance(1);
            }
        }
    }
}

void TerrainGrid::RecomputeAllClearance() noexcept {
    if (width_ == 0 || height_ == 0) {
        return;
    }
    RecomputeClearanceRegion(0, 0, width_ - 1, height_ - 1);
}


bool TerrainGrid::CanTraverseEdge(int32_t x0, int32_t y0, int32_t x1, int32_t y1,
                                  uint8_t nav_query_mask, uint8_t clearance_tier) const noexcept {
    if (!IsTilePassable(x0, y0, nav_query_mask, clearance_tier) ||
        !IsTilePassable(x1, y1, nav_query_mask, clearance_tier)) {
        return false;
    }

    const int32_t dx = x1 - x0;
    const int32_t dy = y1 - y0;
    // Prevent diagonal corner cutting around impassable obstacles.
    if (dx != 0 && dy != 0) {
        if (!IsTilePassable(x0 + dx, y0, nav_query_mask, clearance_tier) ||
            !IsTilePassable(x0, y0 + dy, nav_query_mask, clearance_tier)) {
            return false;
        }
    }

    // Naval ships always stay on elevation 0 water.
    if (nav_query_mask == kNavQueryNaval) {
        return true;
    }

    const TilePacked4B a = tiles_[TileIndex(x0, y0)];
    const TilePacked4B b = tiles_[TileIndex(x1, y1)];
    if (a.Elevation() != b.Elevation()) {
        const int32_t diff = static_cast<int32_t>(a.Elevation()) - static_cast<int32_t>(b.Elevation());
        if (diff > 1 || diff < -1) {
            return false;
        }
        // Changing elevation tier requires a Ramp or intact BridgeDeck on at least one side.
        const bool a_ramp = (a.Slope() == TileSlope::Ramp || a.Slope() == TileSlope::BridgeDeck);
        const bool b_ramp = (b.Slope() == TileSlope::Ramp || b.Slope() == TileSlope::BridgeDeck);
        if (!a_ramp && !b_ramp) {
            return false;
        }
    }
    return true;
}

void TerrainGrid::ConfigureBridgeTile(int32_t x, int32_t y, uint8_t struct_id,
                                      bool water_underneath, uint8_t elevation,
                                      bool intact) noexcept {
    if (!InBounds(x, y)) {
        return;
    }
    TilePacked4B t = tiles_[TileIndex(x, y)];
    t.SetElevation(elevation);
    t.SetHasBridge(true);
    t.SetBridgeIntact(intact);
    t.SetStructId(struct_id);
    t.SetSlope(intact ? TileSlope::BridgeDeck : TileSlope::Flat);

    uint8_t mask = 0U;
    if (intact) {
        mask = static_cast<uint8_t>(mask | kPassGround | kPassAmphibious);
    }
    if (water_underneath) {
        // Dual-layer bridge: ships pass underneath intact bridges AND through destroyed ones;
        // amphibious units can traverse both intact deck and underlying water.
        mask = static_cast<uint8_t>(mask | kPassNaval | kPassAmphibious);
    }
    // Bridges are never buildable.
    t.SetPassabilityMask(mask);
    SetTile(x, y, t);
}

bool TerrainGrid::SetBridgeIntact(uint8_t struct_id, bool intact) noexcept {
    if (struct_id == 0U || struct_id > 15U) {
        return false;
    }
    bool found = false;
    int32_t min_x = width_;
    int32_t min_y = height_;
    int32_t max_x = -1;
    int32_t max_y = -1;

    for (int32_t y = 0; y < height_; ++y) {
        for (int32_t x = 0; x < width_; ++x) {
            TilePacked4B& t = tiles_[TileIndex(x, y)];
            if (t.HasBridge() && t.StructId() == struct_id) {
                found = true;
                t.SetBridgeIntact(intact);
                t.SetSlope(intact ? TileSlope::BridgeDeck : TileSlope::Flat);
                t.SetPassabilityFlag(kPassGround, intact);
                t.SetPassabilityFlag(kPassBuildable, false);
                if (intact) {
                    t.SetPassabilityFlag(kPassAmphibious, true);
                }
                // Note: kPassNaval and underlying kPassAmphibious remain untouched!
                BumpChunkVersionForTile(x, y);
                min_x = std::min(min_x, x);
                min_y = std::min(min_y, y);
                max_x = std::max(max_x, x);
                max_y = std::max(max_y, y);
            }
        }
    }
    if (found) {
        RecomputeClearanceRegion(min_x - 1, min_y - 1, max_x + 1, max_y + 1);
    }
    return found;
}

bool TerrainGrid::IsBridgeIntact(uint8_t struct_id) const noexcept {
    for (const TilePacked4B& t : tiles_) {
        if (t.HasBridge() && t.StructId() == struct_id) {
            return t.IsBridgeIntact();
        }
    }
    return false;
}

void TerrainGrid::BakeFloodBasinWaveSteps(std::span<const TileCoord> breach_origins) noexcept {
    const uint32_t count = TileCount();
    std::vector<uint32_t> dist(count, std::numeric_limits<uint32_t>::max());
    std::deque<TileCoord> queue;

    // Reset previous wave steps on all flood basin tiles.
    for (TilePacked4B& t : tiles_) {
        if (t.IsFloodBasin()) {
            t.SetFloodWaveStep(0U);
        }
    }

    // Sort origins deterministically so BFS traversal is order-independent of caller input.
    std::vector<TileCoord> sorted_origins(breach_origins.begin(), breach_origins.end());
    std::sort(sorted_origins.begin(), sorted_origins.end());

    for (const TileCoord origin : sorted_origins) {
        if (!InBounds(origin.x, origin.y)) {
            continue;
        }
        const uint32_t idx = TileIndex(origin.x, origin.y);
        if (!tiles_[idx].IsFloodBasin() || dist[idx] == 0U) {
            continue;
        }
        dist[idx] = 0U;
        queue.push_back(origin);
    }

    // Fixed 4-neighbor BFS order (N, E, S, W) for strict determinism.
    constexpr int32_t kDx[4] = {0, 1, 0, -1};
    constexpr int32_t kDy[4] = {-1, 0, 1, 0};

    while (!queue.empty()) {
        const TileCoord cur = queue.front();
        queue.pop_front();
        const uint32_t cur_d = dist[TileIndex(cur.x, cur.y)];

        for (int i = 0; i < 4; ++i) {
            const int32_t nx = static_cast<int32_t>(cur.x) + kDx[i];
            const int32_t ny = static_cast<int32_t>(cur.y) + kDy[i];
            if (!InBounds(nx, ny)) {
                continue;
            }
            const uint32_t nidx = TileIndex(nx, ny);
            if (!tiles_[nidx].IsFloodBasin()) {
                continue;
            }
            if (dist[nidx] > cur_d + 1U) {
                dist[nidx] = cur_d + 1U;
                queue.push_back({static_cast<int16_t>(nx), static_cast<int16_t>(ny)});
            }
        }
    }

    // Assign wave step 1..15: 1 chunk (16 tiles) per wave step over 15 steps (240 ticks total).
    for (int32_t y = 0; y < height_; ++y) {
        for (int32_t x = 0; x < width_; ++x) {
            const uint32_t idx = TileIndex(x, y);
            if (!tiles_[idx].IsFloodBasin()) {
                continue;
            }
            if (dist[idx] == std::numeric_limits<uint32_t>::max()) {
                tiles_[idx].SetFloodWaveStep(0U);
            } else {
                const uint32_t step = 1U + (dist[idx] / static_cast<uint32_t>(kChunkSizeTiles));
                const uint8_t clamped =
                    static_cast<uint8_t>(std::min<uint32_t>(step, kFloodMaxWaveSteps));
                tiles_[idx].SetFloodWaveStep(clamped);
            }
        }
    }
}

bool TerrainGrid::TriggerDamBreach(uint32_t current_tick) noexcept {
    if (dam_breached_tick_ != kDamIntactTick) {
        return false;
    }
    dam_breached_tick_ = current_tick;
    active_flood_wave_step_ = 0U;
    return true;
}

void TerrainGrid::ApplyFloodToTile(int32_t x, int32_t y) noexcept {
    TilePacked4B& t = tiles_[TileIndex(x, y)];
    t.SetFlooded(true);
    // Permanently convert flooded basin tiles to Shallow_Amphibious water
    // (unless an intact elevated bridge deck spans above it).
    if (!(t.HasBridge() && t.IsBridgeIntact())) {
        t.SetPassabilityFlag(kPassGround, false);
        t.SetPassabilityFlag(kPassBuildable, false);
        t.SetPassabilityFlag(kPassAmphibious, true);
    }
}

std::vector<TileCoord> TerrainGrid::StepDamFlood(uint32_t current_tick) noexcept {
    std::vector<TileCoord> newly_flooded;
    if (dam_breached_tick_ == kDamIntactTick || current_tick < dam_breached_tick_) {
        return newly_flooded;
    }

    const uint32_t elapsed = current_tick - dam_breached_tick_;
    const uint32_t raw_step = 1U + (elapsed / kFloodTicksPerWaveStep);
    const uint8_t target_step =
        static_cast<uint8_t>(std::min<uint32_t>(raw_step, kFloodMaxWaveSteps));

    if (target_step <= active_flood_wave_step_) {
        return newly_flooded;
    }

    int32_t min_x = width_;
    int32_t min_y = height_;
    int32_t max_x = -1;
    int32_t max_y = -1;

    for (int32_t y = 0; y < height_; ++y) {
        for (int32_t x = 0; x < width_; ++x) {
            const TilePacked4B& t = tiles_[TileIndex(x, y)];
            const uint8_t ws = t.FloodWaveStep();
            if (t.IsFloodBasin() && !t.IsFlooded() && ws > 0U && ws <= target_step) {
                ApplyFloodToTile(x, y);
                BumpChunkVersionForTile(x, y);
                newly_flooded.push_back({static_cast<int16_t>(x), static_cast<int16_t>(y)});
                min_x = std::min(min_x, x);
                min_y = std::min(min_y, y);
                max_x = std::max(max_x, x);
                max_y = std::max(max_y, y);
            }
        }
    }

    active_flood_wave_step_ = target_step;
    if (!newly_flooded.empty()) {
        RecomputeClearanceRegion(min_x - 1, min_y - 1, max_x + 1, max_y + 1);
    }
    return newly_flooded;
}

void TerrainGrid::ReconstructFloodFromBreachTick(uint32_t dam_breached_tick,
                                                 uint32_t current_tick) noexcept {
    dam_breached_tick_ = dam_breached_tick;
    active_flood_wave_step_ = 0U;
    if (dam_breached_tick_ == kDamIntactTick || current_tick < dam_breached_tick_) {
        return;
    }
    const uint32_t elapsed = current_tick - dam_breached_tick_;
    const uint32_t raw_step = 1U + (elapsed / kFloodTicksPerWaveStep);
    const uint8_t target_step =
        static_cast<uint8_t>(std::min<uint32_t>(raw_step, kFloodMaxWaveSteps));

    bool changed = false;
    for (int32_t y = 0; y < height_; ++y) {
        for (int32_t x = 0; x < width_; ++x) {
            const TilePacked4B& t = tiles_[TileIndex(x, y)];
            const uint8_t ws = t.FloodWaveStep();
            if (t.IsFloodBasin() && ws > 0U && ws <= target_step) {
                if (!t.IsFlooded()) {
                    ApplyFloodToTile(x, y);
                    changed = true;
                }
            }
        }
    }
    active_flood_wave_step_ = target_step;
    if (changed) {
        RecomputeAllClearance();
    }
}


FixedVec2 TerrainGrid::TileCenterWorld(int32_t tx, int32_t ty) noexcept {
    // Center of tile (tx, ty) in meters: (tx * 300 + 150) cm
    const int32_t cx_cm = tx * kTileSizeCm + (kTileSizeCm / 2);
    const int32_t cy_cm = ty * kTileSizeCm + (kTileSizeCm / 2);
    return {Fixed64::FromCm(cx_cm), Fixed64::FromCm(cy_cm)};
}

void TerrainGrid::RestoreDynamicState(std::span<const TilePacked4B> tiles,
                                      std::span<const uint8_t> building_occ,
                                      std::span<const uint32_t> chunk_versions,
                                      uint32_t global_version,
                                      uint32_t dam_breached_tick,
                                      uint8_t active_flood_wave_step) noexcept {
    if (tiles.size() != tiles_.size() || building_occ.size() != building_occ_.size() ||
        chunk_versions.size() != chunk_versions_.size()) {
        return;
    }
    std::copy(tiles.begin(), tiles.end(), tiles_.begin());
    std::copy(building_occ.begin(), building_occ.end(), building_occ_.begin());
    std::copy(chunk_versions.begin(), chunk_versions.end(), chunk_versions_.begin());
    global_version_ = global_version;
    dam_breached_tick_ = dam_breached_tick;
    active_flood_wave_step_ = active_flood_wave_step;
}

}  // namespace iron_horizon::sim
