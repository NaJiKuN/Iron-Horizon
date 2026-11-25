#pragma once

#include <array>
#include <cstdint>
#include <span>
#include <vector>

#include "iron_horizon/data/faction_registry.hpp"
#include "iron_horizon/pathfinding/terrain_grid.hpp"
#include "iron_horizon/serialization/lz4_snapshot.hpp"
#include "iron_horizon/world/entity.hpp"
#include "iron_horizon/world/sparse_set.hpp"

namespace iron_horizon::sim {

inline constexpr uint8_t kMaxPlayers = 4U;

// SensorGrid4Hz per-tile bitmask flags.
inline constexpr uint8_t kSensorExplored = 1U << 0;       // Sticky explored shroud
inline constexpr uint8_t kSensorVisual = 1U << 1;         // Live optical sight
inline constexpr uint8_t kSensorRadar = 1U << 2;          // Active radar coverage
inline constexpr uint8_t kSensorThermal = 1U << 3;        // Thermal / firing signature
inline constexpr uint8_t kSensorEwJammed = 1U << 4;       // Jammed by enemy EW aura
inline constexpr uint8_t kSensorDetectStealth = 1U << 5;  // Dedicated detector (8..10 tiles)

enum class VisibilityLevel : uint8_t {
    Hidden = 0,
    RadarBlip = 1,
    Visual = 2,
};

struct SmokeZoneRef {
    FixedVec2 pos{};
    int32_t radius_cm{0};
    bool blocks_los{false};
};

// Deterministic 4 Hz per-player sensor & fog-of-war grid.
// Handles Visual / Radar / Thermal / EW_Jam / DetectStealth bitmasks,
// high-ground (+15% sight / +10% weapon range), LOS occlusion, and stealth rules.
class SensorGrid4Hz {
public:
    static constexpr uint32_t kUpdateIntervalTicks = 5U;  // 20 Hz / 5 == 4 Hz
    static constexpr int32_t kHighGroundSightBonusBps = 11500;
    static constexpr int32_t kHighGroundRangeBonusBps = 11000;

    SensorGrid4Hz() noexcept = default;

    void Resize(uint16_t width, uint16_t height) noexcept;
    void Clear() noexcept;

    uint16_t Width() const noexcept { return width_; }
    uint16_t Height() const noexcept { return height_; }
    uint32_t TileCount() const noexcept { return static_cast<uint32_t>(width_) * height_; }

    // Runs 4 Hz update (every 5 ticks, or when force == true).
    void StepUpdate(uint32_t current_tick, bool force, const TerrainGrid& terrain,
                    const SparseSet<Entity>& entities, const FactionRegistry& registry,
                    const std::array<uint8_t, kMaxPlayers>& player_power_state,
                    std::span<const SmokeZoneRef> smoke_zones) noexcept;

    // Grants temporary live Visual reveal (e.g., ReconSweep or StrategyCenter infiltration).
    void StampTemporaryReveal(uint8_t player_slot, FixedVec2 center, int32_t radius_cm,
                              bool reveal_stealth) noexcept;
    void RevealEntireMapForPlayer(uint8_t player_slot) noexcept;

    uint8_t TileMask(uint8_t player_slot, int32_t tx, int32_t ty) const noexcept;
    bool IsTileVisual(uint8_t player_slot, int32_t tx, int32_t ty) const noexcept {
        return (TileMask(player_slot, tx, ty) & kSensorVisual) != 0U;
    }
    bool IsTileExplored(uint8_t player_slot, int32_t tx, int32_t ty) const noexcept {
        return (TileMask(player_slot, tx, ty) & kSensorExplored) != 0U;
    }
    bool IsTileRadar(uint8_t player_slot, int32_t tx, int32_t ty) const noexcept {
        const uint8_t m = TileMask(player_slot, tx, ty);
        return (m & kSensorRadar) != 0U && (m & kSensorEwJammed) == 0U;
    }

    // Evaluates exact visibility of target entity from viewer_slot's perspective.
    // Respects optical_stealth, radar_stealth, fire_reveal_ticks, <=2.5t proximity reveal,
    // 8..10t detector aura, EW jamming, LowPower/Blackout radar loss, and anti-hide global reveal.
    VisibilityLevel QueryEntityVisibility(uint8_t viewer_slot, const Entity& target,
                                          const SparseSet<Entity>& entities,
                                          const FactionRegistry& registry,
                                          uint8_t global_revealed_player_mask) const noexcept;

    // High-ground +10% weapon range bonus (SPEC.md).
    static int32_t EffectiveWeaponRangeCm(const Entity& attacker, const Entity& target,
                                          int32_t base_range_cm,
                                          const TerrainGrid& terrain) noexcept;

    // Integer Bresenham LOS occlusion check (elevation cliffs, blocking buildings, smoke zones).
    static bool HasLineOfSight(const TerrainGrid& terrain, TileCoord from, TileCoord to,
                               uint8_t observer_elev,
                               std::span<const SmokeZoneRef> smoke_zones) noexcept;

    // Zero-allocation R8 FoW export into pre-allocated RenderFrameBuffer::fow_r8_grid.
    void ExportFowR8(uint8_t viewer_slot, std::span<uint8_t> out_r8) const noexcept;

    // Snapshot & hash helpers.
    void Serialize(BinaryWriter& w) const noexcept;
    bool Deserialize(BinaryReader& r) noexcept;
    uint64_t ComputeHash() const noexcept;

    std::span<const uint8_t> RawPlayerGrid(uint8_t player_slot) const noexcept {
        return player_slot < kMaxPlayers ? grids_[player_slot] : std::span<const uint8_t>{};
    }

private:
    void StampCircle(uint8_t player_slot, const TerrainGrid& terrain, TileCoord origin,
                     int32_t radius_cm, uint8_t bit_flag, bool check_los, uint8_t observer_elev,
                     bool high_ground_bonus,
                     std::span<const SmokeZoneRef> smoke_zones) noexcept;

    uint16_t width_{0};
    uint16_t height_{0};
    std::array<std::vector<uint8_t>, kMaxPlayers> grids_{};
    uint32_t cached_terrain_version_{0U};
    uint8_t cached_max_elev_{3U};
    bool cached_has_buildings_{true};
};

}  // namespace iron_horizon::sim
