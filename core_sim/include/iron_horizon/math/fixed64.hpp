#pragma once

#include <array>
#include <bit>
#include <compare>
#include <cstdint>
#include <limits>

namespace iron_horizon::sim {

namespace detail {

consteval std::array<uint16_t, 256> MakeSqrtSeedTable() noexcept {
    std::array<uint16_t, 256> lut{};
    for (uint32_t i = 64U; i < 256U; ++i) {
        // Exact integer seed: floor(sqrt((2*i + 1) * 2^23)) == floor(sqrt((i + 0.5) * 2^56) / 2^16).
        const uint64_t val = static_cast<uint64_t>(2U * i + 1U) << 23;
        uint64_t r = 1ULL << 15;
        for (int k = 0; k < 12; ++k) {
            r = (r + val / r) >> 1;
        }
        lut[i] = static_cast<uint16_t>(r);
    }
    return lut;
}

inline constexpr std::array<uint16_t, 256> kSqrtSeedLut = MakeSqrtSeedTable();

}  // namespace detail

// Saturated Q32.32 Fixed-Point Number.
// Canonical World Scale: kOne (1LL << 32) == 1.0 World Meter == 100 cm.
// 1 Logic Tile == 3.0 Meters == 300 cm; 1 Elevation Tier == 3.0 Meters == 300 cm.
struct Fixed64 {
    int64_t raw{};

    static constexpr int64_t kFracBits = 32;
    static constexpr int64_t kOne = 1LL << 32;
    static constexpr int64_t kHalf = 1LL << 31;
    static constexpr int64_t kMaxRaw = std::numeric_limits<int64_t>::max();
    static constexpr int64_t kMinRaw = std::numeric_limits<int64_t>::min();

    // Canonical mathematical constants in Q32.32 (nearest-integer rounded).
    static constexpr int64_t kPiRaw = 13493037705LL;      // pi * 2^32
    static constexpr int64_t kTwoPiRaw = 26986075409LL;   // 2*pi * 2^32
    static constexpr int64_t kHalfPiRaw = 6746518852LL;   // (pi/2) * 2^32
    static constexpr int64_t kQuarterPiRaw = 3373259426LL;// (pi/4) * 2^32

    static constexpr Fixed64 Zero() noexcept { return {0}; }
    static constexpr Fixed64 One() noexcept { return {kOne}; }
    static constexpr Fixed64 Half() noexcept { return {kHalf}; }
    static constexpr Fixed64 Pi() noexcept { return {kPiRaw}; }
    static constexpr Fixed64 TwoPi() noexcept { return {kTwoPiRaw}; }
    static constexpr Fixed64 HalfPi() noexcept { return {kHalfPiRaw}; }
    static constexpr Fixed64 QuarterPi() noexcept { return {kQuarterPiRaw}; }

    static constexpr Fixed64 FromRaw(int64_t r) noexcept { return {r}; }

    static constexpr Fixed64 FromMeters(int32_t m) noexcept {
        return {static_cast<int64_t>(m) << 32};
    }

    static constexpr Fixed64 FromCm(int32_t cm) noexcept {
        // Exact integer scaling: (cm * 2^32) / 100, using 64-bit safe arithmetic
        // without overflowing int64_t for any int32_t input.
        const bool neg = cm < 0;
        const uint64_t ucm = neg ? (0ULL - static_cast<uint64_t>(static_cast<int64_t>(cm)))
                                 : static_cast<uint64_t>(cm);
        const uint64_t meters = ucm / 100ULL;
        const uint64_t rem_cm = ucm % 100ULL;
        const uint64_t mag = (meters << 32) + ((rem_cm << 32) / 100ULL);
        if (neg) {
            return mag >= 0x8000000000000000ULL
                       ? Fixed64{kMinRaw}
                       : Fixed64{static_cast<int64_t>(0ULL - mag)};
        }
        return mag > 0x7FFFFFFFFFFFFFFFULL ? Fixed64{kMaxRaw}
                                           : Fixed64{static_cast<int64_t>(mag)};
    }

    static constexpr Fixed64 FromBps(int32_t bps) noexcept {
        const bool neg = bps < 0;
        const uint64_t ubps = neg ? (0ULL - static_cast<uint64_t>(static_cast<int64_t>(bps)))
                                  : static_cast<uint64_t>(bps);
        const uint64_t whole = ubps / 10000ULL;
        const uint64_t rem = ubps % 10000ULL;
        const uint64_t mag = (whole << 32) + ((rem << 32) / 10000ULL);
        if (neg) {
            return mag >= 0x8000000000000000ULL
                       ? Fixed64{kMinRaw}
                       : Fixed64{static_cast<int64_t>(0ULL - mag)};
        }
        return mag > 0x7FFFFFFFFFFFFFFFULL ? Fixed64{kMaxRaw}
                                           : Fixed64{static_cast<int64_t>(mag)};
    }

    static constexpr Fixed64 FromRatio(int64_t num, int64_t den) noexcept {
        if (den == 0) {
            return {num < 0 ? kMinRaw : kMaxRaw};
        }
        const bool neg = (num < 0) ^ (den < 0);
        const uint64_t un = num < 0 ? (0ULL - static_cast<uint64_t>(num))
                                    : static_cast<uint64_t>(num);
        const uint64_t ud = den < 0 ? (0ULL - static_cast<uint64_t>(den))
                                    : static_cast<uint64_t>(den);
        const uint64_t whole = un / ud;
        const uint64_t rem = un % ud;
        if (whole > 0x80000000ULL) {
            return {neg ? kMinRaw : kMaxRaw};
        }
        const uint64_t frac = (rem < 0x100000000ULL) ? ((rem << 32) / ud) : DivU64Shift32(rem, ud);
        const uint64_t hi = whole << 32;
        if (frac > std::numeric_limits<uint64_t>::max() - hi) {
            return {neg ? kMinRaw : kMaxRaw};
        }
        const uint64_t mag = hi + frac;
        if (neg) {
            return mag >= 0x8000000000000000ULL
                       ? Fixed64{kMinRaw}
                       : Fixed64{static_cast<int64_t>(0ULL - mag)};
        }
        return mag > 0x7FFFFFFFFFFFFFFFULL ? Fixed64{kMaxRaw}
                                           : Fixed64{static_cast<int64_t>(mag)};
    }

    constexpr int32_t ToCm() const noexcept {
        const Fixed64 scaled = Mul(*this, FromMeters(100));
        const int64_t rounded = (scaled.raw >= 0) ? ((scaled.raw + kHalf) >> 32)
                                                  : -(((-(scaled.raw + 1) + 1) + kHalf) >> 32);
        if (scaled.raw == kMinRaw) {
            return std::numeric_limits<int32_t>::min();
        }
        if (rounded > std::numeric_limits<int32_t>::max()) {
            return std::numeric_limits<int32_t>::max();
        }
        if (rounded < std::numeric_limits<int32_t>::min()) {
            return std::numeric_limits<int32_t>::min();
        }
        return static_cast<int32_t>(rounded);
    }

    constexpr int32_t ToMetersFloor() const noexcept {
        const int64_t m = raw >> 32;
        if (m > std::numeric_limits<int32_t>::max()) {
            return std::numeric_limits<int32_t>::max();
        }
        if (m < std::numeric_limits<int32_t>::min()) {
            return std::numeric_limits<int32_t>::min();
        }
        return static_cast<int32_t>(m);
    }

    static constexpr Fixed64 Add(Fixed64 a, Fixed64 b) noexcept {
        if (b.raw > 0 && a.raw > kMaxRaw - b.raw) {
            return {kMaxRaw};
        }
        if (b.raw < 0 && a.raw < kMinRaw - b.raw) {
            return {kMinRaw};
        }
        return {a.raw + b.raw};
    }

    static constexpr Fixed64 Sub(Fixed64 a, Fixed64 b) noexcept {
        if (b.raw < 0 && a.raw > kMaxRaw + b.raw) {
            return {kMaxRaw};
        }
        if (b.raw > 0 && a.raw < kMinRaw + b.raw) {
            return {kMinRaw};
        }
        return {a.raw - b.raw};
    }

    static constexpr Fixed64 Neg(Fixed64 a) noexcept {
        if (a.raw == kMinRaw) {
            return {kMaxRaw};
        }
        return {-a.raw};
    }

    static constexpr Fixed64 Abs(Fixed64 a) noexcept {
        if (a.raw == kMinRaw) {
            return {kMaxRaw};
        }
        return {a.raw < 0 ? -a.raw : a.raw};
    }

    static constexpr Fixed64 Min(Fixed64 a, Fixed64 b) noexcept {
        return a.raw < b.raw ? a : b;
    }

    static constexpr Fixed64 Max(Fixed64 a, Fixed64 b) noexcept {
        return a.raw > b.raw ? a : b;
    }

    static constexpr Fixed64 Clamp(Fixed64 v, Fixed64 lo, Fixed64 hi) noexcept {
        return v.raw < lo.raw ? lo : (v.raw > hi.raw ? hi : v);
    }

    // Portable 64-bit split-limb saturated multiply (always compiled for bit-identity verification).
    static constexpr Fixed64 MulPortable(Fixed64 a, Fixed64 b) noexcept {
        const bool neg = (a.raw < 0) ^ (b.raw < 0);
        const int64_t clamp_val = neg ? kMinRaw : kMaxRaw;
        const uint64_t ua = a.raw < 0 ? 0ULL - static_cast<uint64_t>(a.raw)
                                      : static_cast<uint64_t>(a.raw);
        const uint64_t ub = b.raw < 0 ? 0ULL - static_cast<uint64_t>(b.raw)
                                      : static_cast<uint64_t>(b.raw);

        const uint64_t a_hi = ua >> 32;
        const uint64_t a_lo = ua & 0xFFFFFFFFULL;
        const uint64_t b_hi = ub >> 32;
        const uint64_t b_lo = ub & 0xFFFFFFFFULL;

        const uint64_t p_hh = a_hi * b_hi;
        if (p_hh > 0x80000000ULL) {
            return {clamp_val};
        }
        uint64_t res = p_hh << 32;
        const uint64_t p_hl = a_hi * b_lo;
        const uint64_t p_lh = a_lo * b_hi;
        const uint64_t p_ll_hi = (a_lo * b_lo) >> 32;

        if (p_hl > std::numeric_limits<uint64_t>::max() - res) {
            return {clamp_val};
        }
        res += p_hl;
        if (p_lh > std::numeric_limits<uint64_t>::max() - res) {
            return {clamp_val};
        }
        res += p_lh;
        if (p_ll_hi > std::numeric_limits<uint64_t>::max() - res) {
            return {clamp_val};
        }
        res += p_ll_hi;

        if (neg) {
            return res >= 0x8000000000000000ULL
                       ? Fixed64{clamp_val}
                       : Fixed64{static_cast<int64_t>(0ULL - res)};
        }
        return res > 0x7FFFFFFFFFFFFFFFULL ? Fixed64{clamp_val}
                                           : Fixed64{static_cast<int64_t>(res)};
    }

    // Portable 64-bit binary long-division saturated divide (always compiled for bit-identity).
    static constexpr Fixed64 DivPortable(Fixed64 a, Fixed64 b) noexcept {
        const bool neg = (a.raw < 0) ^ (b.raw < 0);
        const int64_t clamp_val = neg ? kMinRaw : kMaxRaw;
        if (b.raw == 0) {
            return {clamp_val};
        }
        const uint64_t ua = a.raw < 0 ? 0ULL - static_cast<uint64_t>(a.raw)
                                      : static_cast<uint64_t>(a.raw);
        const uint64_t ub = b.raw < 0 ? 0ULL - static_cast<uint64_t>(b.raw)
                                      : static_cast<uint64_t>(b.raw);

        uint64_t rem = ua >> 32;
        uint64_t lo = ua << 32;
        uint64_t q = 0;
        if (rem >= ub) {
            return {clamp_val};
        }
        for (int i = 0; i < 64; ++i) {
            const uint64_t hi_bit = rem >> 63;
            rem = (rem << 1) | (lo >> 63);
            lo <<= 1;
            q <<= 1;
            if (hi_bit != 0 || rem >= ub) {
                rem -= ub;
                q |= 1ULL;
            }
        }
        if (neg) {
            return q >= 0x8000000000000000ULL
                       ? Fixed64{clamp_val}
                       : Fixed64{static_cast<int64_t>(0ULL - q)};
        }
        return q > 0x7FFFFFFFFFFFFFFFULL ? Fixed64{clamp_val}
                                         : Fixed64{static_cast<int64_t>(q)};
    }

#if defined(__SIZEOF_INT128__)
    static constexpr Fixed64 MulInt128(Fixed64 a, Fixed64 b) noexcept {
        const bool neg = (a.raw < 0) ^ (b.raw < 0);
        const int64_t clamp_val = neg ? kMinRaw : kMaxRaw;
        const uint64_t ua = a.raw < 0 ? 0ULL - static_cast<uint64_t>(a.raw)
                                      : static_cast<uint64_t>(a.raw);
        const uint64_t ub = b.raw < 0 ? 0ULL - static_cast<uint64_t>(b.raw)
                                      : static_cast<uint64_t>(b.raw);
        const unsigned __int128 prod =
            (static_cast<unsigned __int128>(ua) * static_cast<unsigned __int128>(ub)) >> 32;
        if (neg) {
            return prod >= 0x8000000000000000ULL
                       ? Fixed64{clamp_val}
                       : Fixed64{static_cast<int64_t>(0ULL - static_cast<uint64_t>(prod))};
        }
        return prod > 0x7FFFFFFFFFFFFFFFULL ? Fixed64{clamp_val}
                                            : Fixed64{static_cast<int64_t>(prod)};
    }

    static constexpr Fixed64 DivInt128(Fixed64 a, Fixed64 b) noexcept {
        const bool neg = (a.raw < 0) ^ (b.raw < 0);
        const int64_t clamp_val = neg ? kMinRaw : kMaxRaw;
        if (b.raw == 0) {
            return {clamp_val};
        }
        const uint64_t ua = a.raw < 0 ? 0ULL - static_cast<uint64_t>(a.raw)
                                      : static_cast<uint64_t>(a.raw);
        const uint64_t ub = b.raw < 0 ? 0ULL - static_cast<uint64_t>(b.raw)
                                      : static_cast<uint64_t>(b.raw);
        // Immediate overflow check: (ua << 32) / ub >= 2^64 iff (ua >> 32) >= ub.
        if ((ua >> 32) >= ub) {
            return {clamp_val};
        }

        uint64_t q = 0;
        if (ua < 0x100000000ULL) {
            q = (ua << 32) / ub;
        } else if (ub <= 0x1000000000000ULL) {
            // Exact 64-bit hardware division split (zero __udivti3 calls for all game values <= 65536m):
            // ua = whole * ub + rem (rem < ub <= 2^48), so rem << 16 and r1 << 16 never overflow uint64_t.
            uint64_t whole = 0;
            uint64_t rem = ua;
            if (ua >= ub) {
                whole = ua / ub;
                rem = ua % ub;
                if (whole > 0x80000000ULL) {
                    return {clamp_val};
                }
            }
            uint64_t frac = 0;
            if (rem < 0x100000000ULL) {
                frac = (rem << 32) / ub;
            } else {
                const uint64_t q1 = (rem << 16) / ub;
                const uint64_t r1 = (rem << 16) % ub;
                const uint64_t q0 = (r1 << 16) / ub;
                frac = (q1 << 16) + q0;
            }
            const uint64_t hi = whole << 32;
            if (frac > std::numeric_limits<uint64_t>::max() - hi) {
                return {clamp_val};
            }
            q = hi + frac;
        } else {
            const unsigned __int128 q128 = (static_cast<unsigned __int128>(ua) << 32) / ub;
            if (q128 > std::numeric_limits<uint64_t>::max()) {
                return {clamp_val};
            }
            q = static_cast<uint64_t>(q128);
        }

        if (neg) {
            return q >= 0x8000000000000000ULL
                       ? Fixed64{clamp_val}
                       : Fixed64{static_cast<int64_t>(0ULL - q)};
        }
        return q > 0x7FFFFFFFFFFFFFFFULL ? Fixed64{clamp_val}
                                         : Fixed64{static_cast<int64_t>(q)};
    }
#endif

    static constexpr Fixed64 Mul(Fixed64 a, Fixed64 b) noexcept {
#if defined(__SIZEOF_INT128__) && !defined(IRON_HORIZON_FORCE_PORTABLE_FIXED64)
        return MulInt128(a, b);
#else
        return MulPortable(a, b);
#endif
    }

    static constexpr Fixed64 Div(Fixed64 a, Fixed64 b) noexcept {
#if defined(__SIZEOF_INT128__) && !defined(IRON_HORIZON_FORCE_PORTABLE_FIXED64)
        return DivInt128(a, b);
#else
        return DivPortable(a, b);
#endif
    }

    // Portable CLZ-accelerated bit-exact Q32.32 square root: floor(sqrt(x * 2^32)).
    static constexpr Fixed64 SqrtPortable(Fixed64 x) noexcept {
        if (x.raw <= 0) {
            return {0};
        }
        uint64_t hi = static_cast<uint64_t>(x.raw) >> 32;
        uint64_t lo = static_cast<uint64_t>(x.raw) << 32;
        int iters = 64;
        if (hi == 0) {
            hi = lo;
            lo = 0;
            iters = 32;
        }
        const int skip_pairs = std::countl_zero(hi) / 2;
        if (skip_pairs > 0) {
            const int shift = skip_pairs * 2;
            hi = (hi << shift) | (lo >> (64 - shift));
            lo <<= shift;
            iters -= skip_pairs;
        }
        uint64_t rem = 0;
        uint64_t root = 0;
        for (int i = 0; i < iters; ++i) {
            rem = (rem << 2) | (hi >> 62);
            hi = (hi << 2) | (lo >> 62);
            lo <<= 2;
            const uint64_t cand = (root << 2) | 1ULL;
            root <<= 1;
            const uint64_t mask = 0ULL - static_cast<uint64_t>(rem >= cand);
            rem -= cand & mask;
            root |= mask & 1ULL;
        }
        return {static_cast<int64_t>(root)};
    }

#if defined(__SIZEOF_INT128__)
    // Fast CLZ + LUT + 2-step 64-bit integer Newton-Raphson Q32.32 sqrt, bit-identical to SqrtPortable.
    static constexpr Fixed64 SqrtInt128(Fixed64 x) noexcept {
        if (x.raw <= 0) {
            return {0};
        }
        const uint64_t u = static_cast<uint64_t>(x.raw);
        const int lz = std::countl_zero(u);
        const int shift = lz & ~1;
        const uint64_t un = u << shift;  // Normalized into [2^62, 2^64).

        // LUT gives initial relative error <= 0.39%; 2 pure-integer Newton steps converge to ±1 of sqrt(un).
        uint64_t r = static_cast<uint64_t>(detail::kSqrtSeedLut[un >> 56]) << 16;
        r = (r + un / r) >> 1;
        r = (r + un / r) >> 1;

        const unsigned __int128 target = static_cast<unsigned __int128>(u) << 32;
        const int target_shift = 16 - (shift >> 1);
        uint64_t root = 0;
        if (target_shift <= 0) {
            root = r >> (-target_shift);
        } else {
            root = r << target_shift;
            const unsigned __int128 sq = static_cast<unsigned __int128>(root) * root;
            if (sq > target) {
                const unsigned __int128 diff = sq - target;
                const uint64_t delta = static_cast<uint64_t>(diff >> 1) / root;
                root -= delta;
            } else if (sq < target) {
                const unsigned __int128 diff = target - sq;
                const uint64_t delta = static_cast<uint64_t>(diff >> 1) / root;
                root += delta;
            }
        }

        // Exact final adjustment guarantees root^2 <= (u << 32) < (root + 1)^2.
        while (static_cast<unsigned __int128>(root) * root > target) {
            --root;
        }
        while (static_cast<unsigned __int128>(root + 1ULL) * (root + 1ULL) <= target) {
            ++root;
        }
        return {static_cast<int64_t>(root)};
    }
#endif

    static constexpr Fixed64 Sqrt(Fixed64 x) noexcept {
#if defined(__SIZEOF_INT128__) && !defined(IRON_HORIZON_FORCE_PORTABLE_FIXED64)
        return SqrtInt128(x);
#else
        return SqrtPortable(x);
#endif
    }

    constexpr Fixed64 operator+(Fixed64 rhs) const noexcept { return Add(*this, rhs); }
    constexpr Fixed64 operator-(Fixed64 rhs) const noexcept { return Sub(*this, rhs); }
    constexpr Fixed64 operator-() const noexcept { return Neg(*this); }
    constexpr Fixed64 operator*(Fixed64 rhs) const noexcept { return Mul(*this, rhs); }
    constexpr Fixed64 operator/(Fixed64 rhs) const noexcept { return Div(*this, rhs); }

    constexpr Fixed64& operator+=(Fixed64 rhs) noexcept { *this = Add(*this, rhs); return *this; }
    constexpr Fixed64& operator-=(Fixed64 rhs) noexcept { *this = Sub(*this, rhs); return *this; }
    constexpr Fixed64& operator*=(Fixed64 rhs) noexcept { *this = Mul(*this, rhs); return *this; }
    constexpr Fixed64& operator/=(Fixed64 rhs) noexcept { *this = Div(*this, rhs); return *this; }

    constexpr auto operator<=>(const Fixed64& rhs) const noexcept = default;
    constexpr bool operator==(const Fixed64& rhs) const noexcept = default;

private:
    static constexpr uint64_t DivU64Shift32(uint64_t rem_in, uint64_t den) noexcept {
        uint64_t rem = rem_in >> 32;
        uint64_t lo = rem_in << 32;
        uint64_t q = 0;
        for (int i = 0; i < 64; ++i) {
            const uint64_t hi_bit = rem >> 63;
            rem = (rem << 1) | (lo >> 63);
            lo <<= 1;
            q <<= 1;
            if (hi_bit != 0 || rem >= den) {
                rem -= den;
                q |= 1ULL;
            }
        }
        return q;
    }
};

struct FixedVec2 {
    Fixed64 x{};
    Fixed64 y{};

    static constexpr FixedVec2 Zero() noexcept { return {Fixed64::Zero(), Fixed64::Zero()}; }

    constexpr FixedVec2 operator+(FixedVec2 rhs) const noexcept { return {x + rhs.x, y + rhs.y}; }
    constexpr FixedVec2 operator-(FixedVec2 rhs) const noexcept { return {x - rhs.x, y - rhs.y}; }
    constexpr FixedVec2 operator-() const noexcept { return {-x, -y}; }
    constexpr FixedVec2 operator*(Fixed64 s) const noexcept { return {x * s, y * s}; }
    constexpr FixedVec2 operator/(Fixed64 s) const noexcept { return {x / s, y / s}; }
    constexpr bool operator==(const FixedVec2& rhs) const noexcept = default;

    static constexpr Fixed64 Dot(FixedVec2 a, FixedVec2 b) noexcept {
        return Fixed64::Add(Fixed64::Mul(a.x, b.x), Fixed64::Mul(a.y, b.y));
    }

    static constexpr Fixed64 Cross(FixedVec2 a, FixedVec2 b) noexcept {
        return Fixed64::Sub(Fixed64::Mul(a.x, b.y), Fixed64::Mul(a.y, b.x));
    }

    constexpr Fixed64 LengthSq() const noexcept { return Dot(*this, *this); }

    constexpr Fixed64 Length() const noexcept { return Fixed64::Sqrt(LengthSq()); }

    constexpr FixedVec2 Normalized() const noexcept {
        const Fixed64 len = Length();
        if (len.raw <= 0) {
            return Zero();
        }
        return {Fixed64::Div(x, len), Fixed64::Div(y, len)};
    }

    static constexpr Fixed64 DistSq(FixedVec2 a, FixedVec2 b) noexcept {
        return (a - b).LengthSq();
    }

    static constexpr Fixed64 Dist(FixedVec2 a, FixedVec2 b) noexcept {
        return (a - b).Length();
    }
};

}  // namespace iron_horizon::sim
