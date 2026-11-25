#pragma once

#include <cstdint>

#include "iron_horizon/world/sim_world_abi.hpp"

namespace iron_horizon::sim {

// Canonical RenderEntityPacked::flags bit definitions (SPEC.md Section 8).
inline constexpr uint8_t kRenderFlagFrozenGhost = 1U << 0;     // Bit 0: FrozenGhost
inline constexpr uint8_t kRenderFlagCloakedFriendly = 1U << 1; // Bit 1: CloakedFriendly
inline constexpr uint8_t kRenderFlagEmpDisabled = 1U << 2;     // Bit 2: EmpDisabled / -15 deg Droop
inline constexpr uint8_t kRenderFlagLowPowerDim = 1U << 3;     // Bit 3: LowPowerDim (50% energy dim, no droop)

// Canonical R8 Fog-of-War texture levels (SPEC.md Section 3.2).
inline constexpr uint8_t kFowR8Shroud = 0U;
inline constexpr uint8_t kFowR8Explored = 128U;
inline constexpr uint8_t kFowR8Visual = 255U;

// Canonical packed radar blip encoding: [0..8] x_tile, [9..17] y_tile, [18..23] blip_type, [24..27] owner_slot.
constexpr uint32_t PackRadarBlip(uint16_t tx, uint16_t ty, uint8_t blip_type,
                                 uint8_t owner_slot) noexcept {
    return (static_cast<uint32_t>(tx & 0x1FFU)) |
           (static_cast<uint32_t>(ty & 0x1FFU) << 9) |
           (static_cast<uint32_t>(blip_type & 0x3FU) << 18) |
           (static_cast<uint32_t>(owner_slot & 0x0FU) << 24);
}

}  // namespace iron_horizon::sim
