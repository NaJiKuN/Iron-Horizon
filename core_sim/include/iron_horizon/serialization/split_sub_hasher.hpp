#pragma once

#include <cstddef>
#include <cstdint>
#include <span>

#include "iron_horizon/math/xoshiro256ss.hpp"
#include "iron_horizon/pathfinding/rvo_nonholonomic.hpp"
#include "iron_horizon/pathfinding/terrain_grid.hpp"

namespace iron_horizon::sim {

// Canonical SplitSubHashes struct (SPEC.md Section 8).
struct SplitSubHashes {
    uint64_t world{};
    uint64_t entities{};
    uint64_t economy{};
    uint64_t projectiles{};
    uint64_t sensors{};
    uint64_t prng{};
    uint64_t terrain{};

    constexpr bool operator==(const SplitSubHashes&) const noexcept = default;
};

// Domain-separated XXHash64 helper backed by audited vendored third_party/xxhash.
class SplitSubHasher {
public:
    static constexpr uint64_t kSeedWorld = 0x4948574F524C4401ULL;
    static constexpr uint64_t kSeedEntities = 0x4948454E54495402ULL;
    static constexpr uint64_t kSeedEconomy = 0x494845434F4E4F03ULL;
    static constexpr uint64_t kSeedProjectiles = 0x494850524F4A4504ULL;
    static constexpr uint64_t kSeedSensors = 0x494853454E534F05ULL;
    static constexpr uint64_t kSeedPrng = 0x494850524E475306ULL;
    static constexpr uint64_t kSeedTerrain = 0x4948544552524107ULL;

    static uint64_t HashBytes(std::span<const uint8_t> data, uint64_t seed) noexcept;

    static uint64_t HashNavAgents(std::span<const NavAgentState> agents) noexcept;
    static uint64_t HashTerrain(const TerrainGrid& grid) noexcept;
    static uint64_t HashPrng(const Xoshiro256ss& prng) noexcept;

    // Combines tick + all 6 subsystem hashes into the canonical world hash.
    static uint64_t CombineWorldHash(uint32_t tick, const SplitSubHashes& sub) noexcept;
};

}  // namespace iron_horizon::sim
