#pragma once

#include <array>
#include <cstddef>
#include <cstdint>

#include "iron_horizon/math/fixed64.hpp"

namespace iron_horizon::sim {

// Pure-integer deterministic trigonometry:
//  - 4096-entry Q32.32 Sin/Cos LUT covering [0, 2*pi)
//  - 1025-entry octant-reduced Atan2 LUT returning int16_t centidegrees [-18000, 18000] or Fixed64 radians
// All tables are synthesized at compile time via pure 64-bit integer Q4.60 arithmetic (0 floats).
namespace detail {

inline constexpr uint64_t kQ60One = 1ULL << 60;
inline constexpr uint64_t kQ60Pi = 3622009729038561421ULL;         // round(pi * 2^60)
inline constexpr uint64_t kQ60HalfPi = 1811004864519280711ULL;     // round((pi/2) * 2^60)
inline constexpr uint64_t kQ60QuarterPi = 905502432259640355ULL;   // round((pi/4) * 2^60)

// Portable 64x64 -> Q60 rounded multiply for inputs < 2^61
consteval uint64_t MulQ60(uint64_t a, uint64_t b) noexcept {
    const uint64_t a_hi = a >> 32;
    const uint64_t a_lo = a & 0xFFFFFFFFULL;
    const uint64_t b_hi = b >> 32;
    const uint64_t b_lo = b & 0xFFFFFFFFULL;

    const uint64_t p_ll = a_lo * b_lo;
    const uint64_t p_hl = a_hi * b_lo;
    const uint64_t p_lh = a_lo * b_hi;
    const uint64_t p_hh = a_hi * b_hi;

    const uint64_t mid = (p_ll >> 32) + (p_hl & 0xFFFFFFFFULL) + (p_lh & 0xFFFFFFFFULL);
    const uint64_t lo = (p_ll & 0xFFFFFFFFULL) | (mid << 32);
    const uint64_t hi = p_hh + (p_hl >> 32) + (p_lh >> 32) + (mid >> 32);

    uint64_t res = (hi << 4) | (lo >> 60);
    if (((lo >> 59) & 1ULL) != 0ULL) {
        ++res;
    }
    return res;
}

// Portable Q60 division: returns round((num * 2^60) / den) for 0 <= num < den < 2^62
consteval uint64_t DivQ60(uint64_t num, uint64_t den) noexcept {
#if defined(__SIZEOF_INT128__)
    __extension__ using U128 = unsigned __int128;
    const U128 scaled = (static_cast<U128>(num) << 60) + static_cast<U128>(den >> 1);
    return static_cast<uint64_t>(scaled / static_cast<U128>(den));
#else
    uint64_t rem = num;
    uint64_t q = 0ULL;
    for (int i = 0; i < 60; ++i) {
        rem <<= 1;
        q <<= 1;
        if (rem >= den) {
            rem -= den;
            q |= 1ULL;
        }
    }
    if ((rem << 1) >= den) {
        ++q;
    }
    return q;
#endif
}

// Fast exact Q60 square root for x in [1.0, 2.0] (i.e. [2^60, 2^61]) via 6-step Newton-Raphson
consteval uint64_t SqrtQ60(uint64_t x_q60) noexcept {
    // Initial guess: 1 + (x - 1) / 2 is within 0.086 of sqrt(x) on [1, 2];
    // 6 Newton iterations double precision from 4 bits -> >200 bits (exact to 60 bits).
    uint64_t y = kQ60One + ((x_q60 - kQ60One) >> 1);
    for (int i = 0; i < 6; ++i) {
        const uint64_t q = DivQ60(x_q60, y);
        y = (y + q) >> 1;
    }
    return y;
}

// Compute sin(x) in Q60 for x in [0, pi/4] via 7-term alternating Taylor series
consteval uint64_t SinQ60Octant(uint64_t x) noexcept {
    const uint64_t x2 = MulQ60(x, x);
    uint64_t term = x;
    uint64_t sum = x;
    for (uint64_t k = 1; k <= 7; ++k) {
        const uint64_t d1 = 2ULL * k;
        const uint64_t d2 = 2ULL * k + 1ULL;
        term = MulQ60(term, x2) / (d1 * d2);
        if ((k & 1ULL) != 0ULL) {
            sum -= term;
        } else {
            sum += term;
        }
    }
    return sum;
}

// Compute cos(x) in Q60 for x in [0, pi/4] via 7-term alternating Taylor series
consteval uint64_t CosQ60Octant(uint64_t x) noexcept {
    const uint64_t x2 = MulQ60(x, x);
    uint64_t term = kQ60One;
    uint64_t sum = kQ60One;
    for (uint64_t k = 1; k <= 7; ++k) {
        const uint64_t d1 = 2ULL * k - 1ULL;
        const uint64_t d2 = 2ULL * k;
        term = MulQ60(term, x2) / (d1 * d2);
        if ((k & 1ULL) != 0ULL) {
            sum -= term;
        } else {
            sum += term;
        }
    }
    return sum;
}

consteval int64_t Q60ToQ32Rounded(uint64_t v_q60) noexcept {
    return static_cast<int64_t>((v_q60 + (1ULL << 27)) >> 28);
}

// Compute atan(t) in Q60 for t in [0, 1] using two half-angle reductions:
// t1 = t / (1 + sqrt(1 + t^2)), t2 = t1 / (1 + sqrt(1 + t1^2)) -> |t2| <= 0.19891
// atan(t) = 4 * (t2 - t2^3/3 + t2^5/5 - ... + t2^17/17)
consteval uint64_t AtanQ60Unit(uint64_t t_q60) noexcept {
    if (t_q60 == 0ULL) {
        return 0ULL;
    }
    if (t_q60 == kQ60One) {
        return kQ60QuarterPi;
    }
    uint64_t t = t_q60;
    for (int step = 0; step < 2; ++step) {
        const uint64_t t2 = MulQ60(t, t);
        const uint64_t denom = kQ60One + SqrtQ60(kQ60One + t2);
        t = DivQ60(t, denom);
    }
    const uint64_t t2 = MulQ60(t, t);
    uint64_t pow_t = t;
    uint64_t sum = t;
    for (uint64_t k = 1; k <= 8; ++k) {
        pow_t = MulQ60(pow_t, t2);
        const uint64_t term = pow_t / (2ULL * k + 1ULL);
        if ((k & 1ULL) != 0ULL) {
            sum -= term;
        } else {
            sum += term;
        }
    }
    return sum << 2;
}

consteval std::array<int64_t, 4096> BuildSinLut4096() noexcept {
    std::array<int64_t, 4096> lut{};
    // First quadrant [0..1024]: split at 512 (pi/4) using SinQ60Octant and CosQ60Octant
    constexpr uint64_t kStepQ = kQ60HalfPi / 1024ULL;
    constexpr uint64_t kStepR = kQ60HalfPi % 1024ULL;
    std::array<int64_t, 1025> q1{};
    q1[0] = 0;
    q1[1024] = Fixed64::kOne;
    for (std::size_t i = 1; i < 1024; ++i) {
        if (i <= 512) {
            const uint64_t idx = static_cast<uint64_t>(i);
            const uint64_t x = kStepQ * idx + (kStepR * idx + 512ULL) / 1024ULL;
            q1[i] = Q60ToQ32Rounded(SinQ60Octant(x));
        } else {
            const uint64_t comp = static_cast<uint64_t>(1024U - i);
            const uint64_t x = kStepQ * comp + (kStepR * comp + 512ULL) / 1024ULL;
            q1[i] = Q60ToQ32Rounded(CosQ60Octant(x));
        }
    }
    for (std::size_t i = 0; i < 1024; ++i) {
        lut[i] = q1[i];
        lut[1024 + i] = q1[1024 - i];
        lut[2048 + i] = -q1[i];
        lut[3072 + i] = -q1[1024 - i];
    }
    return lut;
}

consteval std::array<int64_t, 1025> BuildAtanRadLut1025() noexcept {
    std::array<int64_t, 1025> lut{};
    for (std::size_t i = 0; i <= 1024; ++i) {
        const uint64_t t_q60 = static_cast<uint64_t>(i) << 50; // (i / 1024) * 2^60
        lut[i] = Q60ToQ32Rounded(AtanQ60Unit(t_q60));
    }
    return lut;
}

consteval std::array<int32_t, 1025> BuildAtanCdegLutFromRad(
    const std::array<int64_t, 1025>& rad_lut) noexcept {
    // Convert Q32.32 radians -> centidegrees * 256: round(rad * 4608000 / pi)
    // Max rad_lut[i] <= pi/4 * 2^32 (~3.37e9), * 4608000 (~1.55e16) < UINT64_MAX (zero overflow).
    std::array<int32_t, 1025> lut{};
    constexpr uint64_t kPiQ32 = static_cast<uint64_t>(Fixed64::kPiRaw);
    for (std::size_t i = 0; i <= 1024; ++i) {
        const uint64_t r = static_cast<uint64_t>(rad_lut[i]);
        const uint64_t cdeg_x256 = (r * 4608000ULL + (kPiQ32 >> 1)) / kPiQ32;
        lut[i] = static_cast<int32_t>(cdeg_x256);
    }
    return lut;
}

// Compute floor((num << 32) / den) for 0 <= num <= den (both uint64_t, den > 0)
constexpr uint64_t RatioQ32(uint64_t num, uint64_t den) noexcept {
    if (num == 0ULL) {
        return 0ULL;
    }
    if (num >= den) {
        return 1ULL << 32;
    }
    // Scale down both num and den if num >= 2^31 so (num << 1) never overflows 64 bits
    const int lz = std::countl_zero(den);
    uint64_t a = num;
    uint64_t b = den;
    if (lz == 0) {
        a >>= 1;
        b >>= 1;
    }
    uint64_t rem = a;
    uint64_t q = 0ULL;
    for (int i = 0; i < 32; ++i) {
        rem <<= 1;
        q <<= 1;
        if (rem >= b) {
            rem -= b;
            q |= 1ULL;
        }
    }
    return q;
}

} // namespace detail

struct LutTrig {
    static constexpr int32_t kLutSize = 4096;
    static constexpr int32_t kLutMask = 4095;
    static constexpr int32_t kQuarterTurn = 1024;
    static constexpr int32_t kAtanLutSize = 1025;
    static constexpr int32_t kFullCircleCdeg = 36000;
    static constexpr int32_t kHalfCircleCdeg = 18000;
    static constexpr int32_t kRightAngleCdeg = 9000;

    static inline constexpr std::array<int64_t, 4096> kSinLut = detail::BuildSinLut4096();
    static inline constexpr std::array<int64_t, 1025> kAtanRadLut = detail::BuildAtanRadLut1025();
    static inline constexpr std::array<int32_t, 1025> kAtanCdegX256Lut =
        detail::BuildAtanCdegLutFromRad(kAtanRadLut);

    // Direct 4096-entry LUT lookup (wrapping index modulo 4096)
    static constexpr Fixed64 SinIndex(int32_t idx) noexcept {
        return Fixed64::FromRaw(kSinLut[static_cast<std::size_t>(idx & kLutMask)]);
    }

    static constexpr Fixed64 CosIndex(int32_t idx) noexcept {
        return Fixed64::FromRaw(kSinLut[static_cast<std::size_t>((idx + kQuarterTurn) & kLutMask)]);
    }

    // Linearly interpolated Sin/Cos from centidegrees (36000 cdeg == 360 degrees)
    static constexpr Fixed64 SinCdeg(int32_t cdeg) noexcept {
        int32_t norm = cdeg % kFullCircleCdeg;
        if (norm < 0) {
            norm += kFullCircleCdeg;
        }
        // Map [0, 36000) -> [0, 4096 * 65536) using exact 64-bit integer scaling
        const uint64_t scaled = (static_cast<uint64_t>(norm) * 4096ULL * 65536ULL) / 36000ULL;
        const std::size_t idx0 = static_cast<std::size_t>((scaled >> 16) & 4095ULL);
        const std::size_t idx1 = (idx0 + 1U) & 4095U;
        const int64_t frac = static_cast<int64_t>(scaled & 0xFFFFULL);
        const int64_t v0 = kSinLut[idx0];
        const int64_t v1 = kSinLut[idx1];
        return Fixed64::FromRaw(v0 + (((v1 - v0) * frac) >> 16));
    }

    static constexpr Fixed64 CosCdeg(int32_t cdeg) noexcept {
        return SinCdeg(cdeg + kRightAngleCdeg);
    }

    // Linearly interpolated Sin/Cos from Fixed64 radians
    static constexpr Fixed64 SinRad(Fixed64 rad) noexcept {
        int64_t r = rad.raw % Fixed64::kTwoPiRaw;
        if (r < 0) {
            r += Fixed64::kTwoPiRaw;
        }
        // Map r in [0, kTwoPiRaw) -> [0, 4096 * 65536)
        // Since r < 2.7e10 and 4096*65536 = 2^28, (r * 2^28) < 2^63 -> zero overflow in uint64_t!
        const uint64_t scaled =
            (static_cast<uint64_t>(r) << 28) / static_cast<uint64_t>(Fixed64::kTwoPiRaw);
        const std::size_t idx0 = static_cast<std::size_t>((scaled >> 16) & 4095ULL);
        const std::size_t idx1 = (idx0 + 1U) & 4095U;
        const int64_t frac = static_cast<int64_t>(scaled & 0xFFFFULL);
        const int64_t v0 = kSinLut[idx0];
        const int64_t v1 = kSinLut[idx1];
        return Fixed64::FromRaw(v0 + (((v1 - v0) * frac) >> 16));
    }

    static constexpr Fixed64 CosRad(Fixed64 rad) noexcept {
        return SinRad(Fixed64::Add(rad, Fixed64::HalfPi()));
    }

    // Octant-reduced Atan2 returning int16_t centidegrees in [-18000, 18000]
    static constexpr int16_t Atan2Cdeg(Fixed64 dy, Fixed64 dx) noexcept {
        if (dx.raw == 0 && dy.raw == 0) {
            return 0;
        }
        const uint64_t ux =
            dx.raw < 0 ? 0ULL - static_cast<uint64_t>(dx.raw) : static_cast<uint64_t>(dx.raw);
        const uint64_t uy =
            dy.raw < 0 ? 0ULL - static_cast<uint64_t>(dy.raw) : static_cast<uint64_t>(dy.raw);

        const bool steep = uy > ux;
        const uint64_t min_v = steep ? ux : uy;
        const uint64_t max_v = steep ? uy : ux;

        const uint64_t ratio_q32 = detail::RatioQ32(min_v, max_v);
        const std::size_t idx = static_cast<std::size_t>(ratio_q32 >> 22); // 0..1024
        int32_t base_x256 = 0;
        if (idx >= 1024U) {
            base_x256 = kAtanCdegX256Lut[1024];
        } else {
            const int64_t frac = static_cast<int64_t>(ratio_q32 & ((1ULL << 22) - 1ULL));
            const int64_t v0 = kAtanCdegX256Lut[idx];
            const int64_t v1 = kAtanCdegX256Lut[idx + 1U];
            base_x256 = static_cast<int32_t>(v0 + (((v1 - v0) * frac) >> 22));
        }

        int32_t angle_cdeg = (base_x256 + 128) >> 8;
        if (steep) {
            angle_cdeg = kRightAngleCdeg - angle_cdeg;
        }
        if (dx.raw < 0) {
            angle_cdeg = kHalfCircleCdeg - angle_cdeg;
        }
        if (dy.raw < 0) {
            angle_cdeg = -angle_cdeg;
        }
        return static_cast<int16_t>(angle_cdeg);
    }

    // Octant-reduced Atan2 returning Fixed64 radians in [-Pi, Pi]
    static constexpr Fixed64 Atan2Rad(Fixed64 dy, Fixed64 dx) noexcept {
        if (dx.raw == 0 && dy.raw == 0) {
            return Fixed64::Zero();
        }
        const uint64_t ux =
            dx.raw < 0 ? 0ULL - static_cast<uint64_t>(dx.raw) : static_cast<uint64_t>(dx.raw);
        const uint64_t uy =
            dy.raw < 0 ? 0ULL - static_cast<uint64_t>(dy.raw) : static_cast<uint64_t>(dy.raw);

        const bool steep = uy > ux;
        const uint64_t min_v = steep ? ux : uy;
        const uint64_t max_v = steep ? uy : ux;

        const uint64_t ratio_q32 = detail::RatioQ32(min_v, max_v);
        const std::size_t idx = static_cast<std::size_t>(ratio_q32 >> 22);
        int64_t base_rad = 0;
        if (idx >= 1024U) {
            base_rad = kAtanRadLut[1024];
        } else {
            const int64_t frac = static_cast<int64_t>(ratio_q32 & ((1ULL << 22) - 1ULL));
            const int64_t v0 = kAtanRadLut[idx];
            const int64_t v1 = kAtanRadLut[idx + 1U];
            base_rad = v0 + (((v1 - v0) * frac) >> 22);
        }

        int64_t angle_rad = steep ? (Fixed64::kHalfPiRaw - base_rad) : base_rad;
        if (dx.raw < 0) {
            angle_rad = Fixed64::kPiRaw - angle_rad;
        }
        if (dy.raw < 0) {
            angle_rad = -angle_rad;
        }
        return Fixed64::FromRaw(angle_rad);
    }
};

} // namespace iron_horizon::sim
