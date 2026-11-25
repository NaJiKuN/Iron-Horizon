#pragma once

#include <cstdint>
#include <span>
#include <vector>

#include "iron_horizon/math/fixed64.hpp"
#include "iron_horizon/pathfinding/tile_packed.hpp"

namespace iron_horizon::sim {

// Deterministic chunked 16x16 terrain grid backed by canonical TilePacked4B.
// Supports 128x128, 192x192, 256x256 (or any 16-aligned dimensions up to 256x256).
// Handles:
// - Synchronous O(footprint) clearance (0/1/2) & ChunkTerrainVersion updates.
// - Dual-layer Bridges (Deck passable to Ground/Amphibious while Naval passes underneath;
//   destroying a bridge removes deck Ground passability while keeping Naval & Amphibious water).
// - Deterministic BFS Dam Flood Basin wave (1 chunk = 16 tiles / 15 ticks over 240 ticks),
//   serialized compactly via 4-byte dam_breached_tick_.
class TerrainGrid {
public:
    static constexpr uint32_t kDamIntactTick = 0xFFFFFFFFU;
    static constexpr uint32_t kFloodTicksPerWaveStep = 15U;
    static constexpr uint32_t kFloodMaxWaveSteps = 15U;
    static constexpr uint32_t kFloodTotalDurationTicks = 240U;

    TerrainGrid() noexcept = default;
    TerrainGrid(uint16_t width, uint16_t height) noexcept;

    bool Resize(uint16_t width, uint16_t height) noexcept;

    uint16_t Width() const noexcept { return width_; }
    uint16_t Height() const noexcept { return height_; }
    uint16_t ChunksX() const noexcept { return chunks_x_; }
    uint16_t ChunksY() const noexcept { return chunks_y_; }
    uint32_t TileCount() const noexcept { return static_cast<uint32_t>(width_) * height_; }
    uint32_t ChunkCount() const noexcept { return static_cast<uint32_t>(chunks_x_) * chunks_y_; }

    bool InBounds(int32_t x, int32_t y) const noexcept {
        return x >= 0 && y >= 0 && x < width_ && y < height_;
    }

    uint32_t TileIndex(int32_t x, int32_t y) const noexcept {
        return static_cast<uint32_t>(y) * width_ + static_cast<uint32_t>(x);
    }

    uint32_t ChunkIndexFromTile(int32_t tx, int32_t ty) const noexcept {
        const uint32_t cx = static_cast<uint32_t>(tx) / kChunkSizeTiles;
        const uint32_t cy = static_cast<uint32_t>(ty) / kChunkSizeTiles;
        return cy * chunks_x_ + cx;
    }

    const TilePacked4B& At(int32_t x, int32_t y) const noexcept {
        return tiles_[TileIndex(x, y)];
    }

    std::span<const TilePacked4B> Tiles() const noexcept { return tiles_; }
    std::span<const uint8_t> BuildingOccupancy() const noexcept { return building_occ_; }
    std::span<const uint32_t> ChunkVersions() const noexcept { return chunk_versions_; }

    uint32_t ChunkVersion(uint32_t chunk_idx) const noexcept {
        return chunk_idx < chunk_versions_.size() ? chunk_versions_[chunk_idx] : 0U;
    }

    // Monotonic deterministic terrain version folded from chunk updates.
    uint32_t GlobalTerrainVersion() const noexcept { return global_version_; }

    // Mutates a single tile and synchronously updates clearance & chunk versions in O(1).
    void SetTile(int32_t x, int32_t y, TilePacked4B tile) noexcept;

    // Bulk load raw TilePacked4B buffer (e.g. map load or snapshot restore) and recompute clearance.
    bool LoadTiles(std::span<const TilePacked4B> src) noexcept;

    // Dynamic structure occupancy (add/remove footprint without destroying underlying terrain).
    void AddBuildingFootprint(int32_t x0, int32_t y0, int32_t w, int32_t h) noexcept;
    void RemoveBuildingFootprint(int32_t x0, int32_t y0, int32_t w, int32_t h) noexcept;

    // Synchronous O(footprint) clearance recomputation for [x0..x1] x [y0..y1].
    void RecomputeClearanceRegion(int32_t x0, int32_t y0, int32_t x1, int32_t y1) noexcept;
    void RecomputeAllClearance() noexcept;

    // Exact passability check for (passability_mask, clearance_tier) at tile (x, y).
    bool IsTilePassable(int32_t x, int32_t y, uint8_t nav_query_mask,
                        uint8_t clearance_tier) const noexcept {
        if (!InBounds(x, y)) {
            return false;
        }
        const uint8_t needed_clr = clearance_tier <= 1U ? 1U : 2U;
        const TilePacked4B t = tiles_[TileIndex(x, y)];
        if (nav_query_mask == kNavQueryGround) {
            return t.HasPassability(kPassGround) && t.Clearance() >= needed_clr;
        }
        if ((nav_query_mask == kNavQueryInfantry || nav_query_mask == kNavQueryAmphibious) &&
            t.HasPassability(kPassGround) && t.Clearance() >= needed_clr) {
            return true;
        }
        return CanFootprintFit(x, y, nav_query_mask, clearance_tier);
    }

    // Elevation transition check between adjacent tiles (allows flat same-elevation, Ramp, or BridgeDeck).
    bool CanTraverseEdge(int32_t x0, int32_t y0, int32_t x1, int32_t y1,
                         uint8_t nav_query_mask, uint8_t clearance_tier) const noexcept;

    // Dual-layer Bridges:
    // Configure a bridge segment with struct_id in [1..15]. Underlying water preserves Naval/Amphibious.
    void ConfigureBridgeTile(int32_t x, int32_t y, uint8_t struct_id, bool water_underneath,
                             uint8_t elevation, bool intact) noexcept;
    bool SetBridgeIntact(uint8_t struct_id, bool intact) noexcept;
    bool IsBridgeIntact(uint8_t struct_id) const noexcept;

    // Dam & Deterministic BFS Flood Basin:
    // Marks basin tiles & runs deterministic BFS from breach_origins to assign wave_step [1..15]
    // (16 Manhattan/BFS tiles per step => 1 chunk / 15 ticks over 240 ticks).
    void BakeFloodBasinWaveSteps(std::span<const TileCoord> breach_origins) noexcept;

    // Breaches the dam at current_tick (stored in 4 bytes: dam_breached_tick_).
    bool TriggerDamBreach(uint32_t current_tick) noexcept;

    // Advances deterministic flood wave for current_tick.
    // Returns newly flooded tile coordinates in deterministic row-major order.
    std::vector<TileCoord> StepDamFlood(uint32_t current_tick) noexcept;

    // Rebuilds flood state deterministically from 4-byte dam_breached_tick_ and current_tick
    // (used when verifying 4-byte dam_breached_tick serialization).
    void ReconstructFloodFromBreachTick(uint32_t dam_breached_tick, uint32_t current_tick) noexcept;

    uint32_t DamBreachedTick() const noexcept { return dam_breached_tick_; }
    bool IsDamBreached() const noexcept { return dam_breached_tick_ != kDamIntactTick; }
    uint8_t CurrentFloodWaveStep() const noexcept { return active_flood_wave_step_; }

    // World coordinate <-> Tile coordinate helpers (1 tile == 3.0 meters).
    static TileCoord WorldToTile(FixedVec2 pos_m) noexcept {
        const int32_t mx = pos_m.x.ToMetersFloor();
        const int32_t my = pos_m.y.ToMetersFloor();
        const int32_t tx = mx >= 0 ? (mx / kTileSizeMeters) : ((mx - (kTileSizeMeters - 1)) / kTileSizeMeters);
        const int32_t ty = my >= 0 ? (my / kTileSizeMeters) : ((my - (kTileSizeMeters - 1)) / kTileSizeMeters);
        return {static_cast<int16_t>(tx), static_cast<int16_t>(ty)};
    }
    static FixedVec2 TileCenterWorld(int32_t tx, int32_t ty) noexcept;

    // Snapshot helpers for dynamic state restoration.
    void RestoreDynamicState(std::span<const TilePacked4B> tiles,
                             std::span<const uint8_t> building_occ,
                             std::span<const uint32_t> chunk_versions,
                             uint32_t global_version,
                             uint32_t dam_breached_tick,
                             uint8_t active_flood_wave_step) noexcept;

private:
    bool IsSingleTilePassableRaw(int32_t x, int32_t y, uint8_t nav_query_mask) const noexcept;
    bool CanFootprintFit(int32_t x, int32_t y, uint8_t nav_query_mask,
                         uint8_t clearance_tier) const noexcept;
    void BumpChunkVersionForTile(int32_t tx, int32_t ty) noexcept;
    void ApplyFloodToTile(int32_t x, int32_t y) noexcept;

    uint16_t width_{0};
    uint16_t height_{0};
    uint16_t chunks_x_{0};
    uint16_t chunks_y_{0};

    std::vector<TilePacked4B> tiles_{};
    std::vector<uint8_t> building_occ_{};
    std::vector<uint32_t> chunk_versions_{};
    uint32_t global_version_{1U};

    // Compact 4-byte dynamic dam breach timestamp (kDamIntactTick if intact).
    uint32_t dam_breached_tick_{kDamIntactTick};
    uint8_t active_flood_wave_step_{0U};
};

}  // namespace iron_horizon::sim
