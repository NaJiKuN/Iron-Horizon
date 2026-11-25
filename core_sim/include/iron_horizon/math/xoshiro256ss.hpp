#pragma once

#include <array>
#include <bit>
#include <cstdint>

#include "iron_horizon/math/fixed64.hpp"

namespace iron_horizon::sim {

// Deterministic Xoshiro256** PRNG with SplitMix64 seeding and explicit state serialization.
class Xoshiro256ss {
public:
    using StateArray = std::array<uint64_t, 4>;

    constexpr Xoshiro256ss() noexcept { Seed(0x9E3779B97F4A7C15ULL); }
    explicit constexpr Xoshiro256ss(uint64_t seed) noexcept { Seed(seed); }

    constexpr void Seed(uint64_t seed) noexcept {
        uint64_t z = seed;
        for (uint64_t& slot : state_) {
            slot = SplitMix64Next(z);
        }
        // Ensure non-zero state invariant even for pathological seeds.
        if ((state_[0] | state_[1] | state_[2] | state_[3]) == 0ULL) {
            state_[0] = 0x9E3779B97F4A7C15ULL;
        }
    }

    constexpr uint64_t NextU64() noexcept {
        const uint64_t result = std::rotl(state_[1] * 5ULL, 7) * 9ULL;
        const uint64_t t = state_[1] << 17;

        state_[2] ^= state_[0];
        state_[3] ^= state_[1];
        state_[1] ^= state_[2];
        state_[0] ^= state_[3];

        state_[2] ^= t;
        state_[3] = std::rotl(state_[3], 45);
        return result;
    }

    constexpr uint32_t NextU32() noexcept {
        return static_cast<uint32_t>(NextU64() >> 32);
    }

    // Unbiased uniform integer in [0, bound). Returns 0 if bound == 0.
    constexpr uint32_t NextRange(uint32_t bound) noexcept {
        if (bound <= 1U) {
            return 0U;
        }
        const uint32_t threshold = (0U - bound) % bound;
        for (;;) {
            const uint32_t r = NextU32();
            if (r >= threshold) {
                return r % bound;
            }
        }
    }

    constexpr int32_t NextSignedRange(int32_t min_inclusive, int32_t max_inclusive) noexcept {
        if (max_inclusive <= min_inclusive) {
            return min_inclusive;
        }
        const uint64_t span = static_cast<uint64_t>(static_cast<int64_t>(max_inclusive) -
                                                    static_cast<int64_t>(min_inclusive)) + 1ULL;
        const uint32_t offset = NextRange(static_cast<uint32_t>(span));
        return static_cast<int32_t>(static_cast<int64_t>(min_inclusive) +
                                    static_cast<int64_t>(offset));
    }

    // Uniform Q32.32 Fixed64 in [0.0, 1.0).
    constexpr Fixed64 NextFixed01() noexcept {
        return Fixed64::FromRaw(static_cast<int64_t>(NextU64() >> 32));
    }

    constexpr const StateArray& State() const noexcept { return state_; }
    constexpr void SetState(const StateArray& s) noexcept { state_ = s; }

private:
    static constexpr uint64_t SplitMix64Next(uint64_t& x) noexcept {
        uint64_t z = (x += 0x9E3779B97F4A7C15ULL);
        z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9ULL;
        z = (z ^ (z >> 27)) * 0x94D049BB133111EBULL;
        return z ^ (z >> 31);
    }

    StateArray state_{};
};

}  // namespace iron_horizon::sim
