#pragma once

#include <array>
#include <cstdint>
#include <span>
#include <vector>

#include "iron_horizon/combat/sensor_grid_4hz.hpp"
#include "iron_horizon/serialization/lz4_snapshot.hpp"
#include "iron_horizon/world/entity.hpp"
#include "iron_horizon/world/sparse_set.hpp"

namespace iron_horizon::sim {

// Frozen snapshot of a scouted enemy structure.
// Updates STRICTLY when its tile is inside viewer_slot's live Visual bitmask — zero FoW leak!
struct FrozenGhost {
    uint32_t entity_id{0U};
    uint32_t def_hash{0U};
    uint16_t archetype_bucket_id{0U};
    uint8_t owner_slot{0U};
    uint8_t footprint_w{1U};
    uint8_t footprint_h{1U};
    int32_t pos_x_cm{0};
    int32_t pos_y_cm{0};
    int32_t pos_z_cm{0};
    int16_t hull_yaw_cdeg{0};
    uint16_t hp_ratio_bps{10000U};
    uint16_t build_progress_bps{10000U};
    TileCoord anchor_tile{};
};

// Per-player deterministic Frozen Ghost registry (sorted by entity_id ASC, zero std::unordered_map).
class PerPlayerGhostMap {
public:
    PerPlayerGhostMap() noexcept = default;

    void Clear() noexcept;

    // Synchronizes each player's FrozenGhost list strictly against live Visual tiles.
    // Never clears or updates a ghost whose tile is currently outside live Visual!
    void UpdateFromVisual(const SensorGrid4Hz& sensors, const SparseSet<Entity>& entities) noexcept;

    std::span<const FrozenGhost> GhostsFor(uint8_t viewer_slot) const noexcept {
        return viewer_slot < kMaxPlayers ? ghosts_[viewer_slot] : std::span<const FrozenGhost>{};
    }

    // Looks up whether viewer_slot currently remembers a FrozenGhost near (x_cm, y_cm).
    const FrozenGhost* FindGhostNear(uint8_t viewer_slot, int32_t x_cm, int32_t y_cm,
                                     int32_t max_dist_cm = 450) const noexcept;

    const FrozenGhost* FindGhostById(uint8_t viewer_slot, uint32_t entity_id) const noexcept;

    void Serialize(BinaryWriter& w) const noexcept;
    bool Deserialize(BinaryReader& r) noexcept;
    uint64_t ComputeHash() const noexcept;

private:
    std::array<std::vector<FrozenGhost>, kMaxPlayers> ghosts_{};
};

}  // namespace iron_horizon::sim
