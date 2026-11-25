#include <gtest/gtest.h>

#include <cmath>
#include <cstdint>
#include <limits>
#include <vector>

#include "iron_horizon/math/fixed64.hpp"
#include "iron_horizon/math/lut_trig.hpp"
#include "iron_horizon/math/xoshiro256ss.hpp"

namespace iron_horizon::sim {
namespace {

TEST(Fixed64Test, Fixed64FastVsPortableBitIdentity) {
    const std::vector<int64_t> boundaries = {
        0LL,
        1LL,
        -1LL,
        2LL,
        -2LL,
        Fixed64::kHalf,
        -Fixed64::kHalf,
        Fixed64::kOne,
        -Fixed64::kOne,
        Fixed64::kOne - 1LL,
        -(Fixed64::kOne - 1LL),
        Fixed64::kOne + 1LL,
        -(Fixed64::kOne + 1LL),
        Fixed64::FromMeters(1000).raw,
        -Fixed64::FromMeters(1000).raw,
        Fixed64::FromMeters(65536).raw,
        -Fixed64::FromMeters(65536).raw,
        Fixed64::FromMeters(1000000).raw,
        -Fixed64::FromMeters(1000000).raw,
        static_cast<int64_t>(0x00000000FFFFFFFFULL),
        -static_cast<int64_t>(0x00000000FFFFFFFFULL),
        static_cast<int64_t>(0x7FFFFFFF00000000ULL),
        -static_cast<int64_t>(0x7FFFFFFF00000000ULL),
        std::numeric_limits<int64_t>::max(),
        std::numeric_limits<int64_t>::max() - 1LL,
        std::numeric_limits<int64_t>::min(),
        std::numeric_limits<int64_t>::min() + 1LL,
    };

#if defined(__SIZEOF_INT128__)
    for (const int64_t a_raw : boundaries) {
        for (const int64_t b_raw : boundaries) {
            const Fixed64 a{a_raw};
            const Fixed64 b{b_raw};
            const Fixed64 m_fast = Fixed64::MulInt128(a, b);
            const Fixed64 m_port = Fixed64::MulPortable(a, b);
            ASSERT_EQ(m_fast.raw, m_port.raw)
                << "Mul mismatch for a=" << a_raw << " b=" << b_raw;

            const Fixed64 d_fast = Fixed64::DivInt128(a, b);
            const Fixed64 d_port = Fixed64::DivPortable(a, b);
            ASSERT_EQ(d_fast.raw, d_port.raw)
                << "Div mismatch for a=" << a_raw << " b=" << b_raw;
        }
    }

    // 150,000 randomized pairs across multiple magnitude scales (small fractions, normal, overflow).
    Xoshiro256ss rng(0xDEADBEEFCAFEBABEULL);
    for (int i = 0; i < 150000; ++i) {
        int64_t a_raw = static_cast<int64_t>(rng.NextU64());
        int64_t b_raw = static_cast<int64_t>(rng.NextU64());
        const int mode = i % 5;
        if (mode == 0) {
            // Sub-unit negative/positive fractions
            a_raw >>= 30;
            b_raw >>= 30;
        } else if (mode == 1) {
            // Normal world-coordinate range (-8192m .. +8192m)
            a_raw >>= 18;
            b_raw >>= 18;
        } else if (mode == 2) {
            // Boundary overflow stress
            a_raw >>= 2;
            b_raw >>= 20;
        } else if (mode == 3) {
            // Tiny divisor stress
            b_raw >>= 52;
        }
        // mode == 4: full 64-bit unrestricted random bit patterns

        const Fixed64 a{a_raw};
        const Fixed64 b{b_raw};
        ASSERT_EQ(Fixed64::MulInt128(a, b).raw, Fixed64::MulPortable(a, b).raw)
            << "Random Mul mismatch iter=" << i << " a=" << a_raw << " b=" << b_raw;
        ASSERT_EQ(Fixed64::DivInt128(a, b).raw, Fixed64::DivPortable(a, b).raw)
            << "Random Div mismatch iter=" << i << " a=" << a_raw << " b=" << b_raw;
    }
#else
    GTEST_SKIP() << "__int128 unavailable on this compiler; portable path exercised directly.";
#endif
}

TEST(Fixed64Test, ClzSqrtExactness) {
    EXPECT_EQ(Fixed64::Sqrt(Fixed64::Zero()).raw, 0LL);
    EXPECT_EQ(Fixed64::Sqrt(Fixed64::FromMeters(-5)).raw, 0LL);
    EXPECT_EQ(Fixed64::Sqrt(Fixed64::One()).raw, Fixed64::kOne);
    EXPECT_EQ(Fixed64::Sqrt(Fixed64::FromMeters(4)).raw, Fixed64::FromMeters(2).raw);
    EXPECT_EQ(Fixed64::Sqrt(Fixed64::FromMeters(9)).raw, Fixed64::FromMeters(3).raw);
    EXPECT_EQ(Fixed64::Sqrt(Fixed64::FromCm(25)).raw, Fixed64::FromCm(50).raw);

    // Verify floor(sqrt(x * 2^32)) invariant across 10,000 positive values including INT64_MAX.
    Xoshiro256ss rng(0x123456789ABCDEF0ULL);
    for (int i = 0; i < 10000; ++i) {
        int64_t raw = static_cast<int64_t>(rng.NextU64() & 0x7FFFFFFFFFFFFFFFULL);
        if (i == 0) {
            raw = std::numeric_limits<int64_t>::max();
        } else if (i == 1) {
            raw = 1LL;
        } else if (i < 2000) {
            raw >>= 32;
            if (raw == 0) {
                raw = 1;
            }
        }
        const Fixed64 x{raw};
        const Fixed64 r = Fixed64::Sqrt(x);
        ASSERT_GE(r.raw, 0LL);
#if defined(__SIZEOF_INT128__)
        ASSERT_EQ(Fixed64::SqrtInt128(x).raw, Fixed64::SqrtPortable(x).raw)
            << "SqrtInt128 vs SqrtPortable mismatch for raw=" << raw;
        const unsigned __int128 n = static_cast<unsigned __int128>(static_cast<uint64_t>(raw)) << 32;
        const unsigned __int128 r_sq =
            static_cast<unsigned __int128>(static_cast<uint64_t>(r.raw)) *
            static_cast<unsigned __int128>(static_cast<uint64_t>(r.raw));
        const unsigned __int128 r1_sq =
            static_cast<unsigned __int128>(static_cast<uint64_t>(r.raw) + 1ULL) *
            static_cast<unsigned __int128>(static_cast<uint64_t>(r.raw) + 1ULL);
        ASSERT_LE(r_sq, n) << "Sqrt too large for raw=" << raw;
        ASSERT_GT(r1_sq, n) << "Sqrt too small for raw=" << raw;
#endif
    }
}

TEST(LutTrigTest, SinCosAndOctantAtan2Accuracy) {
    // Exact cardinal points
    EXPECT_EQ(LutTrig::SinCdeg(0).raw, 0LL);
    EXPECT_EQ(LutTrig::CosCdeg(0).raw, Fixed64::kOne);
    EXPECT_EQ(LutTrig::SinCdeg(9000).raw, Fixed64::kOne);
    EXPECT_EQ(LutTrig::CosCdeg(9000).raw, 0LL);
    EXPECT_EQ(LutTrig::SinCdeg(18000).raw, 0LL);
    EXPECT_EQ(LutTrig::CosCdeg(18000).raw, -Fixed64::kOne);
    EXPECT_EQ(LutTrig::SinCdeg(27000).raw, -Fixed64::kOne);
    EXPECT_EQ(LutTrig::CosCdeg(27000).raw, 0LL);

    constexpr double kInvOne = 1.0 / static_cast<double>(Fixed64::kOne);
    constexpr double kPi = 3.14159265358979323846;

    // Sweep full revolution in centidegrees and radians.
    for (int cdeg = -36000; cdeg <= 72000; cdeg += 37) {
        const double rad = static_cast<double>(cdeg) * kPi / 18000.0;
        const double got_s = static_cast<double>(LutTrig::SinCdeg(cdeg).raw) * kInvOne;
        const double got_c = static_cast<double>(LutTrig::CosCdeg(cdeg).raw) * kInvOne;
        EXPECT_NEAR(got_s, std::sin(rad), 1e-5) << "SinCdeg error at cdeg=" << cdeg;
        EXPECT_NEAR(got_c, std::cos(rad), 1e-5) << "CosCdeg error at cdeg=" << cdeg;
    }

    // Octant-reduced Atan2 across all 8 octants + extreme coordinates.
    EXPECT_EQ(LutTrig::Atan2Cdeg(Fixed64::Zero(), Fixed64::Zero()), 0);
    EXPECT_EQ(LutTrig::Atan2Cdeg(Fixed64::Zero(), Fixed64::One()), 0);
    EXPECT_EQ(LutTrig::Atan2Cdeg(Fixed64::One(), Fixed64::One()), 4500);
    EXPECT_EQ(LutTrig::Atan2Cdeg(Fixed64::One(), Fixed64::Zero()), 9000);
    EXPECT_EQ(LutTrig::Atan2Cdeg(Fixed64::Zero(), -Fixed64::One()), 18000);
    EXPECT_EQ(LutTrig::Atan2Cdeg(-Fixed64::One(), Fixed64::Zero()), -9000);
    EXPECT_EQ(LutTrig::Atan2Cdeg(-Fixed64::One(), Fixed64::One()), -4500);

    for (int deg = -179; deg <= 180; ++deg) {
        const double rad = static_cast<double>(deg) * kPi / 180.0;
        const Fixed64 dx = Fixed64::FromRaw(static_cast<int64_t>(std::llround(std::cos(rad) * 100.0 * static_cast<double>(Fixed64::kOne))));
        const Fixed64 dy = Fixed64::FromRaw(static_cast<int64_t>(std::llround(std::sin(rad) * 100.0 * static_cast<double>(Fixed64::kOne))));

        const double got_rad = static_cast<double>(LutTrig::Atan2Rad(dy, dx).raw) * kInvOne;
        EXPECT_NEAR(got_rad, rad, 1e-4) << "Atan2Rad error at deg=" << deg;

        const int16_t got_cdeg = LutTrig::Atan2Cdeg(dy, dx);
        EXPECT_LE(std::abs(static_cast<int>(got_cdeg) - deg * 100), 1)
            << "Atan2Cdeg error at deg=" << deg;
    }
}

}  // namespace
}  // namespace iron_horizon::sim
