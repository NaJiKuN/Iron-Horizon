#include "iron_horizon/math/math_kernels.hpp"

#include <array>
#include <cstddef>
#include <cstdint>

#include "iron_horizon/math/fixed64.hpp"
#include "iron_horizon/math/lut_trig.hpp"
#include "iron_horizon/math/xoshiro256ss.hpp"
#include "xxhash.h"

namespace iron_horizon::sim {

namespace {

void AppendLE64(std::array<uint8_t, 8>& buf, uint64_t v) noexcept {
    buf[0] = static_cast<uint8_t>((v >> 0U) & 0xFFULL);
    buf[1] = static_cast<uint8_t>((v >> 8U) & 0xFFULL);
    buf[2] = static_cast<uint8_t>((v >> 16U) & 0xFFULL);
    buf[3] = static_cast<uint8_t>((v >> 24U) & 0xFFULL);
    buf[4] = static_cast<uint8_t>((v >> 32U) & 0xFFULL);
    buf[5] = static_cast<uint8_t>((v >> 40U) & 0xFFULL);
    buf[6] = static_cast<uint8_t>((v >> 48U) & 0xFFULL);
    buf[7] = static_cast<uint8_t>((v >> 56U) & 0xFFULL);
}

} // namespace

uint64_t ComputeGoldenMathChecksum(uint64_t seed, uint32_t iterations) noexcept {
    Xoshiro256ss rng(seed);
    XXH64_state_t state{};
    XXH64_reset(&state, 0x49524F4E484F5249ULL);

    std::array<uint8_t, 8> le_buf{};
    for (uint32_t i = 0; i < iterations; ++i) {
        const Fixed64 a = Fixed64::FromRaw(static_cast<int64_t>(rng.NextU64()));
        const Fixed64 b = Fixed64::FromRaw(static_cast<int64_t>(rng.NextU64()));

        const Fixed64 prod = Fixed64::Mul(a, b);
        const Fixed64 quot = Fixed64::Div(a, b);
        const Fixed64 root = Fixed64::Sqrt(Fixed64::Abs(a));

        const int32_t angle_cdeg = static_cast<int32_t>(rng.NextIntRange(-72000, 72000));
        const Fixed64 s = LutTrig::SinCdeg(angle_cdeg);
        const Fixed64 c = LutTrig::CosCdeg(angle_cdeg);
        const int16_t atan_c = LutTrig::Atan2Cdeg(a, b);
        const Fixed64 atan_r = LutTrig::Atan2Rad(a, b);

        const std::array<uint64_t, 7> vals = {
            static_cast<uint64_t>(prod.raw),
            static_cast<uint64_t>(quot.raw),
            static_cast<uint64_t>(root.raw),
            static_cast<uint64_t>(s.raw),
            static_cast<uint64_t>(c.raw),
            static_cast<uint64_t>(static_cast<uint16_t>(atan_c)),
            static_cast<uint64_t>(atan_r.raw),
        };
        for (const uint64_t v : vals) {
            AppendLE64(le_buf, v);
            XXH64_update(&state, le_buf.data(), le_buf.size());
        }
    }

    std::array<uint8_t, Xoshiro256ss::kSerializedSize> prng_bytes{};
    rng.Serialize(prng_bytes);
    XXH64_update(&state, prng_bytes.data(), prng_bytes.size());
    return XXH64_digest(&state);
}

} // namespace iron_horizon::sim
