#include <gtest/gtest.h>

#include <array>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <limits>
#include <vector>

#include "alloc_counter.hpp"

#include "iron_horizon/math/fixed64.hpp"
#include "iron_horizon/math/lut_trig.hpp"
#include "iron_horizon/math/math_kernels.hpp"
#include "iron_horizon/math/xoshiro256ss.hpp"

namespace iron_horizon::sim {
namespace {

constexpr double kTwoPi = 6.283185307179586476925286766559;
constexpr double kRadToCdeg = 18000.0 / 3.14159265358979323846;

TEST(Fixed64MathTest, Fixed64FastVsPortableBitIdentity) {
    // 1. Exhaustive boundary & edge-case matrix
    const std::vector<int64_t> boundaries = {
        std::numeric_limits<int64_t>::min(),
        std::numeric_limits<int64_t>::min() + 1,
        -(Fixed64::kOne * 1000000LL),
        -(Fixed64::kOne * 2LL),
        -Fixed64::kOne,
        -Fixed64::kHalf,
        -1LL,
        0LL,
        1LL,
        Fixed64::FromBps(1).raw,
        Fixed64::FromCm(1).raw,
        Fixed64::kHalf,
        Fixed64::kOne,
        Fixed64::kOne + 1LL,
        Fixed64::kOne * 2LL,
        0x7FFFFFFFLL,
        0x80000000LL,
        0x0000000100000000LL,
        0x7FFFFFFF00000000LL,
        -0x7FFFFFFF00000000LL,
        Fixed64::FromMeters(1000000).raw,
        std::numeric_limits<int64_t>::max() - 1,
        std::numeric_limits<int64_t>::max(),
    };

    for (const int64_t ra : boundaries) {
        for (const int64_t rb : boundaries) {
            const Fixed64 a = Fixed64::FromRaw(ra);
            const Fixed64 b = Fixed64::FromRaw(rb);
#if defined(__SIZEOF_INT128__)
            EXPECT_EQ(Fixed64::MulFast(a, b).raw, Fixed64::MulPortable(a, b).raw)
                << "Mul mismatch for a=" << ra << " b=" << rb;
            EXPECT_EQ(Fixed64::DivFast(a, b).raw, Fixed64::DivPortable(a, b).raw)
                << "Div mismatch for a=" << ra << " b=" << rb;
#endif
            EXPECT_EQ(Fixed64::Mul(a, b).raw, Fixed64::MulPortable(a, b).raw);
            EXPECT_EQ(Fixed64::Div(a, b).raw, Fixed64::DivPortable(a, b).raw);
        }
    }

    // 2. 150,000 randomized pairs (full 64-bit, medium-range, and fractional regimes)
    Xoshiro256ss rng(0xCAFEBABE13370001ULL);
    for (int i = 0; i < 150000; ++i) {
        int64_t ra = 0;
        int64_t rb = 0;
        if (i < 60000) {
            ra = static_cast<int64_t>(rng.NextU64());
            rb = static_cast<int64_t>(rng.NextU64());
        } else if (i < 110000) {
            // Medium gameplay scale [-10000m, +10000m] with fractional parts
            ra = rng.NextIntRange(-(10000LL << 32), (10000LL << 32));
            rb = rng.NextIntRange(-(10000LL << 32), (10000LL << 32));
        } else {
            // Sub-meter / overflow-edge division ratios
            ra = rng.NextIntRange(-Fixed64::kOne * 16LL, Fixed64::kOne * 16LL);
            rb = rng.NextIntRange(-Fixed64::kOne, Fixed64::kOne);
        }
        const Fixed64 a = Fixed64::FromRaw(ra);
        const Fixed64 b = Fixed64::FromRaw(rb);
#if defined(__SIZEOF_INT128__)
        ASSERT_EQ(Fixed64::MulFast(a, b).raw, Fixed64::MulPortable(a, b).raw)
            << "Random Mul mismatch at iter " << i << " a=" << ra << " b=" << rb;
        ASSERT_EQ(Fixed64::DivFast(a, b).raw, Fixed64::DivPortable(a, b).raw)
            << "Random Div mismatch at iter " << i << " a=" << ra << " b=" << rb;
#endif
    }

    // 3. Saturated arithmetic checks
    EXPECT_EQ(Fixed64::Add(Fixed64::FromRaw(Fixed64::kMaxRaw), Fixed64::One()).raw, Fixed64::kMaxRaw);
    EXPECT_EQ(Fixed64::Add(Fixed64::FromRaw(Fixed64::kMinRaw), -Fixed64::One()).raw, Fixed64::kMinRaw);
    EXPECT_EQ(Fixed64::Sub(Fixed64::FromRaw(Fixed64::kMinRaw), Fixed64::One()).raw, Fixed64::kMinRaw);
    EXPECT_EQ(Fixed64::Sub(Fixed64::Zero(), Fixed64::FromRaw(Fixed64::kMinRaw)).raw, Fixed64::kMaxRaw);
    EXPECT_EQ(Fixed64::Neg(Fixed64::FromRaw(Fixed64::kMinRaw)).raw, Fixed64::kMaxRaw);
    EXPECT_EQ(Fixed64::Div(Fixed64::FromMeters(5), Fixed64::Zero()).raw, Fixed64::kMaxRaw);
    EXPECT_EQ(Fixed64::Div(Fixed64::FromMeters(-5), Fixed64::Zero()).raw, Fixed64::kMinRaw);
    EXPECT_EQ(Fixed64::Div(Fixed64::Zero(), Fixed64::Zero()).raw, Fixed64::kMaxRaw);

    // 4. Unit conversions
    EXPECT_EQ(Fixed64::FromMeters(3).raw, 3LL << 32);
    EXPECT_EQ(Fixed64::FromCm(300).raw, 3LL << 32);
    EXPECT_EQ(Fixed64::FromBps(10000).raw, Fixed64::kOne);
    EXPECT_EQ(Fixed64::FromBps(5000).raw, Fixed64::kHalf);
    EXPECT_EQ(Fixed64::FromMeters(3).ToCmTrunc(), 300);

    // 5. CLZ Sqrt exact floor invariant: r^2 <= x*2^32 < (r+1)^2
    EXPECT_EQ(Fixed64::Sqrt(Fixed64::Zero()).raw, 0);
    EXPECT_EQ(Fixed64::Sqrt(Fixed64::FromMeters(-9)).raw, 0);
    EXPECT_EQ(Fixed64::Sqrt(Fixed64::FromRaw(1)).raw, 1LL << 16);
    EXPECT_EQ(Fixed64::Sqrt(Fixed64::One()).raw, Fixed64::kOne);
    EXPECT_EQ(Fixed64::Sqrt(Fixed64::FromMeters(9)).raw, Fixed64::FromMeters(3).raw);
    EXPECT_EQ(Fixed64::Sqrt(Fixed64::FromMeters(10000)).raw, Fixed64::FromMeters(100).raw);

#if defined(__SIZEOF_INT128__)
    for (int i = 0; i < 25000; ++i) {
        const int64_t rx = static_cast<int64_t>(rng.NextU64() & 0x7FFFFFFFFFFFFFFFULL);
        const Fixed64 s = Fixed64::Sqrt(Fixed64::FromRaw(rx));
        const unsigned __int128 target = static_cast<unsigned __int128>(static_cast<uint64_t>(rx)) << 32;
        const unsigned __int128 r = static_cast<unsigned __int128>(static_cast<uint64_t>(s.raw));
        ASSERT_LE(r * r, target);
        ASSERT_GT((r + 1) * (r + 1), target);
    }
#endif
}

TEST(Fixed64MathTest, LutTrigSinCosAndAtan2Accuracy) {
    // 1. Verify all 4096 entries of kSinLut against IEEE double std::sin within 2 ULP of Q32.32
    for (int32_t i = 0; i < LutTrig::kLutSize; ++i) {
        const double expected = std::sin(kTwoPi * static_cast<double>(i) / 4096.0);
        const double actual = static_cast<double>(LutTrig::SinIndex(i).raw) / static_cast<double>(Fixed64::kOne);
        ASSERT_NEAR(actual, expected, 1.0e-9) << "SinLut error at idx=" << i;
    }

    // 2. Verify SinCdeg / CosCdeg across full negative and positive wraps
    for (int32_t cdeg = -72000; cdeg <= 72000; cdeg += 19) {
        const double rad = static_cast<double>(cdeg) / kRadToCdeg;
        const double sin_a = static_cast<double>(LutTrig::SinCdeg(cdeg).raw) / static_cast<double>(Fixed64::kOne);
        const double cos_a = static_cast<double>(LutTrig::CosCdeg(cdeg).raw) / static_cast<double>(Fixed64::kOne);
        ASSERT_NEAR(sin_a, std::sin(rad), 2.0e-5) << "SinCdeg at cdeg=" << cdeg;
        ASSERT_NEAR(cos_a, std::cos(rad), 2.0e-5) << "CosCdeg at cdeg=" << cdeg;
    }

    // 3. Verify SinRad / CosRad
    for (int i = -200; i <= 200; ++i) {
        const Fixed64 r = Fixed64::FromBps(i * 314);
        const double rd = static_cast<double>(r.raw) / static_cast<double>(Fixed64::kOne);
        const double sa = static_cast<double>(LutTrig::SinRad(r).raw) / static_cast<double>(Fixed64::kOne);
        const double ca = static_cast<double>(LutTrig::CosRad(r).raw) / static_cast<double>(Fixed64::kOne);
        ASSERT_NEAR(sa, std::sin(rd), 2.0e-5);
        ASSERT_NEAR(ca, std::cos(rd), 2.0e-5);
    }

    // 4. Verify Atan2 cardinal directions and extremes
    EXPECT_EQ(LutTrig::Atan2Cdeg(Fixed64::Zero(), Fixed64::Zero()), 0);
    EXPECT_EQ(LutTrig::Atan2Cdeg(Fixed64::Zero(), Fixed64::One()), 0);
    EXPECT_EQ(LutTrig::Atan2Cdeg(Fixed64::One(), Fixed64::One()), 4500);
    EXPECT_EQ(LutTrig::Atan2Cdeg(Fixed64::One(), Fixed64::Zero()), 9000);
    EXPECT_EQ(LutTrig::Atan2Cdeg(Fixed64::One(), -Fixed64::One()), 13500);
    EXPECT_EQ(LutTrig::Atan2Cdeg(Fixed64::Zero(), -Fixed64::One()), 18000);
    EXPECT_EQ(LutTrig::Atan2Cdeg(-Fixed64::One(), -Fixed64::One()), -13500);
    EXPECT_EQ(LutTrig::Atan2Cdeg(-Fixed64::One(), Fixed64::Zero()), -9000);
    EXPECT_EQ(LutTrig::Atan2Cdeg(-Fixed64::One(), Fixed64::One()), -4500);

    // Extreme INT64_MIN / INT64_MAX inputs must not overflow
    EXPECT_EQ(LutTrig::Atan2Cdeg(Fixed64::FromRaw(Fixed64::kMinRaw), Fixed64::FromRaw(Fixed64::kMinRaw)), -13500);
    EXPECT_EQ(LutTrig::Atan2Cdeg(Fixed64::FromRaw(Fixed64::kMaxRaw), Fixed64::FromRaw(Fixed64::kMaxRaw)), 4500);

    // 5. Randomized 8-octant Atan2 accuracy check
    Xoshiro256ss rng(0xABCD1234567890EFULL);
    for (int i = 0; i < 15000; ++i) {
        const Fixed64 dy = Fixed64::FromRaw(rng.NextIntRange(-Fixed64::FromMeters(5000).raw, Fixed64::FromMeters(5000).raw));
        const Fixed64 dx = Fixed64::FromRaw(rng.NextIntRange(-Fixed64::FromMeters(5000).raw, Fixed64::FromMeters(5000).raw));
        if (dx.raw == 0 && dy.raw == 0) {
            continue;
        }
        const double ref_rad = std::atan2(static_cast<double>(dy.raw), static_cast<double>(dx.raw));
        const double ref_cdeg = ref_rad * kRadToCdeg;
        const int16_t got_cdeg = LutTrig::Atan2Cdeg(dy, dx);
        double diff_cdeg = std::fabs(static_cast<double>(got_cdeg) - ref_cdeg);
        if (diff_cdeg > 18000.0) {
            diff_cdeg = 36000.0 - diff_cdeg;
        }
        ASSERT_LE(diff_cdeg, 1.5) << "Atan2Cdeg error for dy=" << dy.raw << " dx=" << dx.raw;

        const double got_rad =
            static_cast<double>(LutTrig::Atan2Rad(dy, dx).raw) / static_cast<double>(Fixed64::kOne);
        double diff_rad = std::fabs(got_rad - ref_rad);
        if (diff_rad > 3.14159265358979323846) {
            diff_rad = kTwoPi - diff_rad;
        }
        ASSERT_LE(diff_rad, 5.0e-5) << "Atan2Rad error for dy=" << dy.raw << " dx=" << dx.raw;
    }
}

TEST(Fixed64MathTest, Xoshiro256ssSerializationAndDeterminism) {
    Xoshiro256ss a(42ULL);
    for (int i = 0; i < 100; ++i) {
        (void)a.NextU64();
    }

    std::array<uint8_t, Xoshiro256ss::kSerializedSize> bytes{};
    a.Serialize(bytes);

    Xoshiro256ss b(99999ULL);
    b.Deserialize(bytes);
    EXPECT_EQ(a.GetState(), b.GetState());

    for (int i = 0; i < 1000; ++i) {
        EXPECT_EQ(a.NextU64(), b.NextU64());
    }

    for (int i = 0; i < 5000; ++i) {
        const uint64_t r = a.NextRange(17ULL);
        EXPECT_LT(r, 17ULL);
        const Fixed64 f = a.NextFixed01();
        EXPECT_GE(f.raw, 0);
        EXPECT_LT(f.raw, Fixed64::kOne);
    }
}

TEST(Fixed64MathTest, GoldenCrossArchChecksum) {
    // Golden reference hash locked across x86_64 and arm64 CI runners
    constexpr uint64_t kExpectedGoldenMathXxh64 = 0x1DAF05EE458011D6ULL;
    const test::ScopedAllocCounter alloc_guard;
    const uint64_t h1 = ComputeGoldenMathChecksum(0x123456789ABCDEF0ULL, 10000U);
    const uint64_t h2 = ComputeGoldenMathChecksum(0x123456789ABCDEF0ULL, 10000U);
    EXPECT_EQ(alloc_guard.AllocationsSinceStart(), 0U);
    EXPECT_EQ(h1, kExpectedGoldenMathXxh64);
    EXPECT_EQ(h2, kExpectedGoldenMathXxh64);
    std::printf("[GOLDEN_MATH_XXH64] 0x%016llX\n", static_cast<unsigned long long>(h1));
}

} // namespace
} // namespace iron_horizon::sim
