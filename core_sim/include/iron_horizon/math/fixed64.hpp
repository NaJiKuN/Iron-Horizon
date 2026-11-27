#pragma once

#include <bit>
#include <compare>
#include <cstdint>
#include <limits>

namespace iron_horizon::sim {

// Saturated Q32.32 Fixed-Point Number (Bit-identical across __int128 fast path & portable 64-bit limbs)
// Canonical World Scale: 1.0 Fixed64 (kOne = 1LL << 32) == 1.0 World Meter == 100 cm.
struct Fixed64 {
    int64_t raw{};

    static constexpr int64_t kOne = 1LL << 32;
    static constexpr int64_t kHalf = 1LL << 31;
    static constexpr int64_t kMinRaw = std::numeric_limits<int64_t>::min();
    static constexpr int64_t kMaxRaw = std::numeric_limits<int64_t>::max();

    // Canonical Q32.32 constants rounded to nearest 2^-32
    static constexpr int64_t kPiRaw = 13493037705LL;      // round(pi * 2^32)
    static constexpr int64_t kTwoPiRaw = 26986075409LL;   // round(2*pi * 2^32)
    static constexpr int64_t kHalfPiRaw = 6746518852LL;   // round((pi/2) * 2^32)
    static constexpr int64_t kQuarterPiRaw = 3373259426LL;// round((pi/4) * 2^32)

    static constexpr Fixed64 FromRaw(int64_t r) noexcept { return {r}; }
    static constexpr Fixed64 Zero() noexcept { return {0}; }
    static constexpr Fixed64 One() noexcept { return {kOne}; }
    static constexpr Fixed64 Half() noexcept { return {kHalf}; }
    static constexpr Fixed64 Pi() noexcept { return {kPiRaw}; }
    static constexpr Fixed64 TwoPi() noexcept { return {kTwoPiRaw}; }
    static constexpr Fixed64 HalfPi() noexcept { return {kHalfPiRaw}; }
    static constexpr Fixed64 QuarterPi() noexcept { return {kQuarterPiRaw}; }

    static constexpr Fixed64 FromMeters(int32_t m) noexcept {
        return {static_cast<int64_t>(m) << 32};
    }

    static constexpr Fixed64 FromCm(int32_t cm) noexcept {
        return {(static_cast<int64_t>(cm) << 32) / 100LL};
    }

    static constexpr Fixed64 FromBps(int32_t bps) noexcept {
        return {(static_cast<int64_t>(bps) << 32) / 10000LL};
    }

    constexpr int32_t ToMetersTrunc() const noexcept {
        return static_cast<int32_t>(raw / kOne);
    }

    constexpr int32_t ToCmTrunc() const noexcept {
        const Fixed64 cm_scaled = Mul(*this, FromMeters(100));
        return static_cast<int32_t>(cm_scaled.raw / kOne);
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
        return a.raw < 0 ? Neg(a) : a;
    }

    static constexpr Fixed64 Min(Fixed64 a, Fixed64 b) noexcept {
        return a.raw < b.raw ? a : b;
    }

    static constexpr Fixed64 Max(Fixed64 a, Fixed64 b) noexcept {
        return a.raw > b.raw ? a : b;
    }

    static constexpr Fixed64 Clamp(Fixed64 v, Fixed64 lo, Fixed64 hi) noexcept {
        return Min(Max(v, lo), hi);
    }

    // Portable 64-bit split-limb saturated Q32.32 multiply (always compiled for bit-identity verification)
    static constexpr Fixed64 MulPortable(Fixed64 a, Fixed64 b) noexcept {
        const bool neg = (a.raw < 0) ^ (b.raw < 0);
        const int64_t clamp_val = neg ? kMinRaw : kMaxRaw;
        const uint64_t ua = a.raw < 0 ? 0ULL - static_cast<uint64_t>(a.raw) : static_cast<uint64_t>(a.raw);
        const uint64_t ub = b.raw < 0 ? 0ULL - static_cast<uint64_t>(b.raw) : static_cast<uint64_t>(b.raw);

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
        return res > 0x7FFFFFFFFFFFFFFFULL ? Fixed64{clamp_val} : Fixed64{static_cast<int64_t>(res)};
    }

#if defined(__SIZEOF_INT128__)
    __extension__ using UInt128 = unsigned __int128;

    static constexpr Fixed64 MulFast(Fixed64 a, Fixed64 b) noexcept {
        const bool neg = (a.raw < 0) ^ (b.raw < 0);
        const int64_t clamp_val = neg ? kMinRaw : kMaxRaw;
        const uint64_t ua = a.raw < 0 ? 0ULL - static_cast<uint64_t>(a.raw) : static_cast<uint64_t>(a.raw);
        const uint64_t ub = b.raw < 0 ? 0ULL - static_cast<uint64_t>(b.raw) : static_cast<uint64_t>(b.raw);
        const UInt128 prod = (static_cast<UInt128>(ua) * static_cast<UInt128>(ub)) >> 32;
        if (neg) {
            return prod >= 0x8000000000000000ULL
                       ? Fixed64{clamp_val}
                       : Fixed64{static_cast<int64_t>(0ULL - static_cast<uint64_t>(prod))};
        }
        return prod > 0x7FFFFFFFFFFFFFFFULL
                   ? Fixed64{clamp_val}
                   : Fixed64{static_cast<int64_t>(prod)};
    }
#endif

    static constexpr Fixed64 Mul(Fixed64 a, Fixed64 b) noexcept {
#if defined(__SIZEOF_INT128__)
        return MulFast(a, b);
#else
        return MulPortable(a, b);
#endif
    }

    // Portable 64-bit saturated Q32.32 division (always compiled for bit-identity verification)
    static constexpr Fixed64 DivPortable(Fixed64 a, Fixed64 b) noexcept {
        const bool neg = (a.raw < 0) ^ (b.raw < 0);
        const int64_t clamp_val = neg ? kMinRaw : kMaxRaw;
        if (b.raw == 0) {
            return {clamp_val};
        }
        const uint64_t ua = a.raw < 0 ? 0ULL - static_cast<uint64_t>(a.raw) : static_cast<uint64_t>(a.raw);
        const uint64_t ub = b.raw < 0 ? 0ULL - static_cast<uint64_t>(b.raw) : static_cast<uint64_t>(b.raw);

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
            if (hi_bit != 0ULL || rem >= ub) {
                rem -= ub;
                q |= 1ULL;
            }
        }
        if (neg) {
            return q >= 0x8000000000000000ULL
                       ? Fixed64{clamp_val}
                       : Fixed64{static_cast<int64_t>(0ULL - q)};
        }
        return q > 0x7FFFFFFFFFFFFFFFULL ? Fixed64{clamp_val} : Fixed64{static_cast<int64_t>(q)};
    }

#if defined(__SIZEOF_INT128__)
    static constexpr Fixed64 DivFast(Fixed64 a, Fixed64 b) noexcept {
        const bool neg = (a.raw < 0) ^ (b.raw < 0);
        const int64_t clamp_val = neg ? kMinRaw : kMaxRaw;
        if (b.raw == 0) {
            return {clamp_val};
        }
        const uint64_t ua = a.raw < 0 ? 0ULL - static_cast<uint64_t>(a.raw) : static_cast<uint64_t>(a.raw);
        const uint64_t ub = b.raw < 0 ? 0ULL - static_cast<uint64_t>(b.raw) : static_cast<uint64_t>(b.raw);
        const UInt128 q128 = (static_cast<UInt128>(ua) << 32) / ub;
        if (neg) {
            return q128 >= 0x8000000000000000ULL
                       ? Fixed64{clamp_val}
                       : Fixed64{static_cast<int64_t>(0ULL - static_cast<uint64_t>(q128))};
        }
        return q128 > 0x7FFFFFFFFFFFFFFFULL
                   ? Fixed64{clamp_val}
                   : Fixed64{static_cast<int64_t>(q128)};
    }
#endif

    static constexpr Fixed64 Div(Fixed64 a, Fixed64 b) noexcept {
#if defined(__SIZEOF_INT128__)
        return DivFast(a, b);
#else
        return DivPortable(a, b);
#endif
    }

    // CLZ-accelerated exact floor Q32.32 square root (SPEC v4.1)
    static constexpr Fixed64 Sqrt(Fixed64 x) noexcept {
        if (x.raw <= 0) {
            return {0};
        }
        uint64_t hi = static_cast<uint64_t>(x.raw) >> 32;
        uint64_t lo = static_cast<uint64_t>(x.raw) << 32;
        int iters = 64;
        if (hi == 0ULL) {
            hi = lo;
            lo = 0ULL;
            iters = 32;
        }
        const int skip_pairs = std::countl_zero(hi) / 2;
        if (skip_pairs > 0) {
            const int shift = skip_pairs * 2;
            hi = (hi << shift) | (lo >> (64 - shift));
            lo <<= shift;
            iters -= skip_pairs;
        }
        uint64_t rem = 0ULL;
        uint64_t root = 0ULL;
        for (int i = 0; i < iters; ++i) {
            rem = (rem << 2) | (hi >> 62);
            hi = (hi << 2) | (lo >> 62);
            lo <<= 2;
            const uint64_t cand = (root << 2) | 1ULL;
            root <<= 1;
            if (rem >= cand) {
                rem -= cand;
                root |= 1ULL;
            }
        }
        return {static_cast<int64_t>(root)};
    }

    constexpr Fixed64 operator-() const noexcept { return Neg(*this); }
    constexpr Fixed64 operator+(Fixed64 rhs) const noexcept { return Add(*this, rhs); }
    constexpr Fixed64 operator-(Fixed64 rhs) const noexcept { return Sub(*this, rhs); }
    constexpr Fixed64 operator*(Fixed64 rhs) const noexcept { return Mul(*this, rhs); }
    constexpr Fixed64 operator/(Fixed64 rhs) const noexcept { return Div(*this, rhs); }

    constexpr Fixed64& operator+=(Fixed64 rhs) noexcept {
        *this = Add(*this, rhs);
        return *this;
    }
    constexpr Fixed64& operator-=(Fixed64 rhs) noexcept {
        *this = Sub(*this, rhs);
        return *this;
    }
    constexpr Fixed64& operator*=(Fixed64 rhs) noexcept {
        *this = Mul(*this, rhs);
        return *this;
    }
    constexpr Fixed64& operator/=(Fixed64 rhs) noexcept {
        *this = Div(*this, rhs);
        return *this;
    }

    constexpr bool operator==(const Fixed64& rhs) const noexcept = default;
    constexpr auto operator<=>(const Fixed64& rhs) const noexcept = default;
};

static_assert(sizeof(Fixed64) == 8);

} // namespace iron_horizon::sim
