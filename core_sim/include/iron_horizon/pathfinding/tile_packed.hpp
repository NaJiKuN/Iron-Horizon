#pragma once

#include <cstdint>

namespace iron_horizon::sim {

// Tile scale constants (SPEC.md Section 0 & 1):
// 1 Logic Tile == 3.0 Meters == 300 cm; 1 Elevation Tier == 3.0 Meters == 300 cm.
inline constexpr int32_t kTileSizeCm = 300;
inline constexpr int32_t kTileSizeMeters = 3;
inline constexpr int32_t kElevationStepCm = 300;
inline constexpr int32_t kChunkSizeTiles = 16;

// Passability flags packed in TilePacked4B::nav_elev bits [2..5].
inline constexpr uint8_t kPassGround = 1U << 0;
inline constexpr uint8_t kPassNaval = 1U << 1;
inline constexpr uint8_t kPassAmphibious = 1U << 2;
inline constexpr uint8_t kPassBuildable = 1U << 3;
inline constexpr uint8_t kPassTileMask = 0x0FU;

// Extended 8-bit navigation domain query masks (used by HPA*, LazyFlowField, RVO).
// Bits [0..3] align directly with TilePacked4B passability flags; bit 4 marks infantry cover traversal.
inline constexpr uint8_t kNavQueryGround = kPassGround;
inline constexpr uint8_t kNavQueryNaval = kPassNaval;
inline constexpr uint8_t kNavQueryAmphibious = kPassAmphibious;
inline constexpr uint8_t kNavQueryInfantry = static_cast<uint8_t>(kPassGround | (1U << 4));

enum class TileSlope : uint8_t {
    Flat = 0,
    Ramp = 1,
    Cliff = 2,
    BridgeDeck = 3,
};

enum class TileCover : uint8_t {
    None = 0,
    Rubble = 1,
    Bunker = 2,
    Civilian = 3,
};

enum class TileResourceType : uint8_t {
    None = 0,
    Standard = 1,
    Rich = 2,
    Tech = 3,
};

struct TileCoord {
    int16_t x{};
    int16_t y{};

    constexpr bool operator==(const TileCoord&) const noexcept = default;
    constexpr auto operator<=>(const TileCoord&) const noexcept = default;
};

// Canonical 4-Byte Packed Tile Layout (SPEC.md Section 8 — shared bit-for-bit with Godot Terrain).
struct TilePacked4B {
    uint8_t nav_elev{};     // [0..1] elevation(0..3), [2..5] passability(G/N/A/Build), [6..7] clearance(0..2)
    uint8_t biome_slope{};  // [0..2] biome_splat(0..7), [3..4] slope(Flat/Ramp/Cliff/BridgeDeck), [5..7] var(0..7)
    uint8_t cover_flood{};  // [0..1] cover(None/Rubble/Bunker/Civ), [2] flood_basin, [3] flooded, [4..7] wave_step
    uint8_t res_bridge{};   // [0..1] res_type(None/Std/Rich/Tech), [2] has_bridge, [3] intact, [4..7] struct_id

    constexpr bool operator==(const TilePacked4B&) const noexcept = default;

    // --- nav_elev accessors ---
    constexpr uint8_t Elevation() const noexcept { return static_cast<uint8_t>(nav_elev & 0x03U); }
    constexpr void SetElevation(uint8_t elev) noexcept {
        nav_elev = static_cast<uint8_t>((nav_elev & ~0x03U) | (elev & 0x03U));
    }

    constexpr uint8_t PassabilityMask() const noexcept {
        return static_cast<uint8_t>((nav_elev >> 2) & 0x0FU);
    }
    constexpr void SetPassabilityMask(uint8_t mask) noexcept {
        nav_elev = static_cast<uint8_t>((nav_elev & ~0x3CU) | ((mask & 0x0FU) << 2));
    }
    constexpr bool HasPassability(uint8_t flag) const noexcept {
        return (PassabilityMask() & flag) != 0U;
    }
    constexpr void SetPassabilityFlag(uint8_t flag, bool enabled) noexcept {
        uint8_t m = PassabilityMask();
        if (enabled) {
            m = static_cast<uint8_t>(m | (flag & 0x0FU));
        } else {
            m = static_cast<uint8_t>(m & ~(flag & 0x0FU));
        }
        SetPassabilityMask(m);
    }

    constexpr uint8_t Clearance() const noexcept {
        return static_cast<uint8_t>((nav_elev >> 6) & 0x03U);
    }
    constexpr void SetClearance(uint8_t clr) noexcept {
        nav_elev = static_cast<uint8_t>((nav_elev & ~0xC0U) | ((clr & 0x03U) << 6));
    }

    // --- biome_slope accessors ---
    constexpr uint8_t BiomeSplat() const noexcept {
        return static_cast<uint8_t>(biome_slope & 0x07U);
    }
    constexpr void SetBiomeSplat(uint8_t biome) noexcept {
        biome_slope = static_cast<uint8_t>((biome_slope & ~0x07U) | (biome & 0x07U));
    }

    constexpr TileSlope Slope() const noexcept {
        return static_cast<TileSlope>((biome_slope >> 3) & 0x03U);
    }
    constexpr void SetSlope(TileSlope s) noexcept {
        biome_slope =
            static_cast<uint8_t>((biome_slope & ~0x18U) | ((static_cast<uint8_t>(s) & 0x03U) << 3));
    }

    constexpr uint8_t Variation() const noexcept {
        return static_cast<uint8_t>((biome_slope >> 5) & 0x07U);
    }
    constexpr void SetVariation(uint8_t var) noexcept {
        biome_slope = static_cast<uint8_t>((biome_slope & ~0xE0U) | ((var & 0x07U) << 5));
    }

    // --- cover_flood accessors ---
    constexpr TileCover Cover() const noexcept {
        return static_cast<TileCover>(cover_flood & 0x03U);
    }
    constexpr void SetCover(TileCover c) noexcept {
        cover_flood = static_cast<uint8_t>((cover_flood & ~0x03U) | (static_cast<uint8_t>(c) & 0x03U));
    }

    constexpr bool IsFloodBasin() const noexcept { return (cover_flood & (1U << 2)) != 0U; }
    constexpr void SetFloodBasin(bool v) noexcept {
        cover_flood = v ? static_cast<uint8_t>(cover_flood | (1U << 2))
                        : static_cast<uint8_t>(cover_flood & ~(1U << 2));
    }

    constexpr bool IsFlooded() const noexcept { return (cover_flood & (1U << 3)) != 0U; }
    constexpr void SetFlooded(bool v) noexcept {
        cover_flood = v ? static_cast<uint8_t>(cover_flood | (1U << 3))
                        : static_cast<uint8_t>(cover_flood & ~(1U << 3));
    }

    constexpr uint8_t FloodWaveStep() const noexcept {
        return static_cast<uint8_t>((cover_flood >> 4) & 0x0FU);
    }
    constexpr void SetFloodWaveStep(uint8_t step) noexcept {
        cover_flood = static_cast<uint8_t>((cover_flood & ~0xF0U) | ((step & 0x0FU) << 4));
    }

    // --- res_bridge accessors ---
    constexpr TileResourceType ResourceType() const noexcept {
        return static_cast<TileResourceType>(res_bridge & 0x03U);
    }
    constexpr void SetResourceType(TileResourceType rt) noexcept {
        res_bridge = static_cast<uint8_t>((res_bridge & ~0x03U) | (static_cast<uint8_t>(rt) & 0x03U));
    }

    constexpr bool HasBridge() const noexcept { return (res_bridge & (1U << 2)) != 0U; }
    constexpr void SetHasBridge(bool v) noexcept {
        res_bridge = v ? static_cast<uint8_t>(res_bridge | (1U << 2))
                       : static_cast<uint8_t>(res_bridge & ~(1U << 2));
    }

    constexpr bool IsBridgeIntact() const noexcept { return (res_bridge & (1U << 3)) != 0U; }
    constexpr void SetBridgeIntact(bool v) noexcept {
        res_bridge = v ? static_cast<uint8_t>(res_bridge | (1U << 3))
                       : static_cast<uint8_t>(res_bridge & ~(1U << 3));
    }

    constexpr uint8_t StructId() const noexcept {
        return static_cast<uint8_t>((res_bridge >> 4) & 0x0FU);
    }
    constexpr void SetStructId(uint8_t id) noexcept {
        res_bridge = static_cast<uint8_t>((res_bridge & ~0xF0U) | ((id & 0x0FU) << 4));
    }
};

static_assert(sizeof(TilePacked4B) == 4, "TilePacked4B must be exactly 4 bytes");

}  // namespace iron_horizon::sim
