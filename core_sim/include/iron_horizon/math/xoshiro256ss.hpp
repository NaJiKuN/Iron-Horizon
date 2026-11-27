#pragma once

#include <array>
#include <bit>
#include <cstddef>
#include <cstdint>
#include <span>

#include "iron_horizon/math/fixed64.hpp"

namespace iron_horizon::sim {

// Deterministic Xoshiro256** PRNG with SplitMix64 seeding and explicit Little-Endian state serialization.
class Xoshiro256ss {
public:
    static constexpr std::size_t kSerializedSize = 32;

    struct State {
        std::array<uint64_t, 4> s{};
        constexpr bool operator==(const State&) const noexcept = default;
    };

    constexpr Xoshiro256ss() noexcept { Seed(0x9E3779B97F4A7C15ULL); }
    constexpr explicit Xoshiro256ss(uint64_t seed) noexcept { Seed(seed); }
    constexpr explicit Xoshiro256ss(State state) noexcept : state_(state) { EnsureNonZero(); }

    constexpr void Seed(uint64_t seed) noexcept {
        uint64_t z = seed;
        for (uint64_t& lane : state_.s) {
            lane = SplitMix64(z);
        }
        EnsureNonZero();
    }

    constexpr uint64_t NextU64() noexcept {
        const uint64_t result = std::rotl(state_.s[1] * 5ULL, 7) * 9ULL;
        const uint64_t t = state_.s[1] << 17;

        state_.s[2] ^= state_.s[0];
        state_.s[3] ^= state_.s[1];
        state_.s[1] ^= state_.s[2];
        state_.s[0] ^= state_.s[3];

        state_.s[2] ^= t;
        state_.s[3] = std::rotl(state_.s[3], 45);
        return result;
    }

    constexpr uint32_t NextU32() noexcept {
        return static_cast<uint32_t>(NextU64() >> 32);
    }

    // Unbiased uniform integer in [0, bound) via rejection sampling (zero floats)
    constexpr uint64_t NextRange(uint64_t bound) noexcept {
        if (bound <= 1ULL) {
            return 0ULL;
        }
        const uint64_t threshold = (0ULL - bound) % bound;
        for (;;) {
            const uint64_t r = NextU64();
            if (r >= threshold) {
                return r % bound;
            }
        }
    }

    constexpr int64_t NextIntRange(int64_t min_inclusive, int64_t max_inclusive) noexcept {
        if (max_inclusive <= min_inclusive) {
            return min_inclusive;
        }
        const uint64_t span =
            static_cast<uint64_t>(max_inclusive) - static_cast<uint64_t>(min_inclusive);
        if (span == std::numeric_limits<uint64_t>::max()) {
            return static_cast<int64_t>(NextU64());
        }
        return static_cast<int64_t>(
            static_cast<uint64_t>(min_inclusive) + NextRange(span + 1ULL));
    }

    // Uniform Q32.32 Fixed64 in [0, 1)
    constexpr Fixed64 NextFixed01() noexcept {
        return Fixed64::FromRaw(static_cast<int64_t>(NextU64() >> 32));
    }

    constexpr const State& GetState() const noexcept { return state_; }

    constexpr void SetState(const State& state) noexcept {
        state_ = state;
        EnsureNonZero();
    }

    // Little-Endian 32-byte state serialization (zero heap allocations)
    constexpr void Serialize(std::span<uint8_t, kSerializedSize> out) const noexcept {
        for (std::size_t i = 0; i < 4; ++i) {
            const uint64_t v = state_.s[i];
            const std::size_t off = i * 8U;
            out[off + 0U] = static_cast<uint8_t>((v >> 0U) & 0xFFULL);
            out[off + 1U] = static_cast<uint8_t>((v >> 8U) & 0xFFULL);
            out[off + 2U] = static_cast<uint8_t>((v >> 16U) & 0xFFULL);
            out[off + 3U] = static_cast<uint8_t>((v >> 24U) & 0xFFULL);
            out[off + 4U] = static_cast<uint8_t>((v >> 32U) & 0xFFULL);
            out[off + 5U] = static_cast<uint8_t>((v >> 40U) & 0xFFULL);
            out[off + 6U] = static_cast<uint8_t>((v >> 48U) & 0xFFULL);
            out[off + 7U] = static_cast<uint8_t>((v >> 56U) & 0xFFULL);
        }
    }

    constexpr void Deserialize(std::span<const uint8_t, kSerializedSize> in) noexcept {
        for (std::size_t i = 0; i < 4; ++i) {
            const std::size_t off = i * 8U;
            state_.s[i] =
                (static_cast<uint64_t>(in[off + 0U]) << 0U) |
                (static_cast<uint64_t>(in[off + 1U]) << 8U) |
                (static_cast<uint64_t>(in[off + 2U]) << 16U) |
                (static_cast<uint64_t>(in[off + 3U]) << 24U) |
                (static_cast<uint64_t>(in[off + 4U]) << 32U) |
                (static_cast<uint64_t>(in[off + 5U]) << 40U) |
                (static_cast<uint64_t>(in[off + 6U]) << 48U) |
                (static_cast<uint64_t>(in[off + 7U]) << 56U);
        }
        EnsureNonZero();
    }

private:
    static constexpr uint64_t SplitMix64(uint64_t& x) noexcept {
        x += 0x9E3779B97F4A7C15ULL;
        uint64_t z = x;
        z = (z ^ (z >> 30U)) * 0xBF58476D1CE4E5B9ULL;
        z = (z ^ (z >> 27U)) * 0x94D049BB133111EBULL;
        return z ^ (z >> 31U);
    }

    constexpr void EnsureNonZero() noexcept {
        if ((state_.s[0] | state_.s[1] | state_.s[2] | state_.s[3]) == 0ULL) {
            state_.s[0] = 0x9E3779B97F4A7C15ULL;
        }
    }

    State state_{};
};

} // namespace iron_horizon::sim
