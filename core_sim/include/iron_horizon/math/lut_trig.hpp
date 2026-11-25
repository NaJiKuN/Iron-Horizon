#pragma once

#include <cstdint>

#include "iron_horizon/math/fixed64.hpp"

namespace iron_horizon::sim {

// Pure-integer deterministic fixed-point trigonometry:
// - 4096-entry Sin/Cos lookup table (full [0, 2*pi) revolution) with linear interpolation.
// - Octant-reduced Atan2(dy, dx) with 1025-entry [0, 1] table.
// - Centidegree angle convention: 1 degree == 100 cdeg; full circle == 36000 cdeg;
//   signed angle range == [-18000, +18000] cdeg.
class LutTrig {
public:
    static constexpr int32_t kSinTableSize = 4096;
    static constexpr int32_t kSinTableMask = kSinTableSize - 1;
    static constexpr int32_t kCosOffset = kSinTableSize / 4;  // 1024 = pi/2
    static constexpr int32_t kAtanTableSize = 1025;           // [0..1024] -> [0.0..1.0]

    static constexpr int32_t kFullCircleCdeg = 36000;
    static constexpr int32_t kHalfCircleCdeg = 18000;
    static constexpr int32_t kQuarterCircleCdeg = 9000;

    // Sin/Cos from Fixed64 radians (any signed range, wrapped to [0, 2*pi)).
    static Fixed64 Sin(Fixed64 radians) noexcept;
    static Fixed64 Cos(Fixed64 radians) noexcept;

    // Sin/Cos from centidegrees (100 cdeg == 1 degree).
    static Fixed64 SinCdeg(int32_t cdeg) noexcept;
    static Fixed64 CosCdeg(int32_t cdeg) noexcept;

    // Unit direction vector for angle in centidegrees (Cos, Sin).
    static FixedVec2 UnitDirCdeg(int32_t cdeg) noexcept;

    // Octant-reduced Atan2(dy, dx) returning Fixed64 radians in [-pi, pi].
    static Fixed64 Atan2Rad(Fixed64 dy, Fixed64 dx) noexcept;

    // Octant-reduced Atan2(dy, dx) returning int16_t centidegrees in [-18000, 18000].
    static int16_t Atan2Cdeg(Fixed64 dy, Fixed64 dx) noexcept;

    // Wrap centidegrees into (-18000, +18000].
    static constexpr int16_t WrapCdeg(int32_t cdeg) noexcept {
        int32_t wrapped = cdeg % kFullCircleCdeg;
        if (wrapped > kHalfCircleCdeg) {
            wrapped -= kFullCircleCdeg;
        } else if (wrapped <= -kHalfCircleCdeg) {
            wrapped += kFullCircleCdeg;
        }
        return static_cast<int16_t>(wrapped);
    }

    // Shortest signed angular delta (target - current) in (-18000, +18000].
    static constexpr int16_t ShortestDeltaCdeg(int32_t current_cdeg, int32_t target_cdeg) noexcept {
        return WrapCdeg(target_cdeg - current_cdeg);
    }

    // Convert radians to centidegrees and vice versa using pure Fixed64 math.
    static int16_t RadToCdeg(Fixed64 radians) noexcept;
    static Fixed64 CdegToRad(int32_t cdeg) noexcept;

    // Direct table inspection (primarily for tests/verification).
    static int64_t RawSinTableEntry(int32_t index) noexcept;
};

}  // namespace iron_horizon::sim
