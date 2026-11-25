#pragma once

#include <cstdint>
#include <vector>

#include "iron_horizon/math/fixed64.hpp"
#include "iron_horizon/pathfinding/terrain_grid.hpp"

namespace iron_horizon::sim {

// Stateless Flow-Field Cache Key (SPEC.md Section 1 Invariant 2):
// Strictly keyed by (DestinationTile, PassabilityMask, ClearanceTier, ChunkTerrainVersion).
// Zero history state, zero PRNG, zero cross-domain contamination.
struct FlowFieldCacheKey {
    uint32_t destination_tile{};
    uint8_t passability_mask{};
    uint8_t clearance_tier{};
    uint32_t chunk_terrain_version{};

    constexpr auto operator<=>(const FlowFieldCacheKey&) const noexcept = default;
    constexpr bool operator==(const FlowFieldCacheKey&) const noexcept = default;
};

// Compact deterministic flow vector per tile (Q1.14 signed unit direction: 16384 == 1.0).
struct FlowDirPacked {
    int16_t dx_q14{};
    int16_t dy_q14{};

    constexpr bool operator==(const FlowDirPacked&) const noexcept = default;
    constexpr bool IsZero() const noexcept { return dx_q14 == 0 && dy_q14 == 0; }

    FixedVec2 ToFixedVec2() const noexcept {
        return {Fixed64::FromRaw(static_cast<int64_t>(dx_q14) << 18),
                Fixed64::FromRaw(static_cast<int64_t>(dy_q14) << 18)};
    }
};

struct FlowFieldData {
    uint16_t width{};
    uint16_t height{};
    TileCoord destination{};
    uint8_t passability_mask{};
    uint8_t clearance_tier{};
    uint32_t chunk_terrain_version{};
    std::vector<uint32_t> integration_cost{};
    std::vector<FlowDirPacked> directions{};
};

// Stateless Deterministic LazyFlowField Cache.
// Guarantees that:
// 1. Any flow field is a pure mathematical function of (Dest, Passability, Clearance, TerrainVersion).
// 2. Warm cached fields are bit-for-bit identical to cold rebuilt fields (safe across Lz4Snapshot reload).
// 3. Distinct domains (Ships, Infantry, Clearance-1 Tanks, Clearance-2 Colossi) targeting the
//    exact same DestinationTile NEVER share or contaminate cached entries.
class LazyFlowField {
public:
    static constexpr size_t kDefaultMaxEntries = 64U;
    static constexpr uint32_t kUnreachableCost = 0xFFFFFFFFU;

    explicit LazyFlowField(size_t max_entries = kDefaultMaxEntries) noexcept
        : max_entries_(max_entries > 0U ? max_entries : 1U) {
        cache_.reserve(max_entries_);
    }

    // Retrieves cached flow field or builds it deterministically if missing.
    const FlowFieldData& GetOrBuild(const TerrainGrid& grid, TileCoord destination,
                                    uint8_t passability_mask,
                                    uint8_t clearance_tier) noexcept;

    // Samples the normalized FixedVec2 direction at tile (tx, ty).
    FixedVec2 SampleDirection(const TerrainGrid& grid, TileCoord from_tile, TileCoord destination,
                              uint8_t passability_mask, uint8_t clearance_tier) noexcept;

    // Pure stateless builder (bypasses cache — useful for cold vs warm verification).
    static FlowFieldData BuildPure(const TerrainGrid& grid, TileCoord destination,
                                   uint8_t passability_mask, uint8_t clearance_tier) noexcept;

    void ClearCache() noexcept;
    size_t CacheSize() const noexcept { return cache_.size(); }
    uint64_t CacheHits() const noexcept { return cache_hits_; }
    uint64_t CacheMisses() const noexcept { return cache_misses_; }

private:
    struct CacheSlot {
        FlowFieldCacheKey key{};
        FlowFieldData data{};
        uint64_t last_used_seq{0U};
    };

    size_t FindOldestSlotIndex() const noexcept;

    size_t max_entries_{kDefaultMaxEntries};
    uint64_t access_seq_{0U};
    uint64_t cache_hits_{0U};
    uint64_t cache_misses_{0U};
    std::vector<CacheSlot> cache_{};
};

}  // namespace iron_horizon::sim
