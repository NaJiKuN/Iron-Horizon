#include "iron_horizon/serialization/split_sub_hasher.hpp"

#include <array>

#include "xxhash.h"

namespace iron_horizon::sim {

namespace {

inline void AppendU8(std::vector<uint8_t>& buf, uint8_t v) noexcept {
    buf.push_back(v);
}

inline void AppendU16LE(std::vector<uint8_t>& buf, uint16_t v) noexcept {
    buf.push_back(static_cast<uint8_t>(v & 0xFFU));
    buf.push_back(static_cast<uint8_t>((v >> 8) & 0xFFU));
}

inline void AppendU32LE(std::vector<uint8_t>& buf, uint32_t v) noexcept {
    buf.push_back(static_cast<uint8_t>(v & 0xFFU));
    buf.push_back(static_cast<uint8_t>((v >> 8) & 0xFFU));
    buf.push_back(static_cast<uint8_t>((v >> 16) & 0xFFU));
    buf.push_back(static_cast<uint8_t>((v >> 24) & 0xFFU));
}

inline void AppendU64LE(std::vector<uint8_t>& buf, uint64_t v) noexcept {
    for (int i = 0; i < 8; ++i) {
        buf.push_back(static_cast<uint8_t>((v >> (i * 8)) & 0xFFU));
    }
}

inline void AppendI16LE(std::vector<uint8_t>& buf, int16_t v) noexcept {
    AppendU16LE(buf, static_cast<uint16_t>(v));
}

inline void AppendI64LE(std::vector<uint8_t>& buf, int64_t v) noexcept {
    AppendU64LE(buf, static_cast<uint64_t>(v));
}

}  // namespace

uint64_t SplitSubHasher::HashBytes(std::span<const uint8_t> data, uint64_t seed) noexcept {
    return static_cast<uint64_t>(XXH64(data.data(), data.size(), seed));
}

uint64_t SplitSubHasher::HashNavAgents(std::span<const NavAgentState> agents) noexcept {
    std::vector<uint8_t> buf;
    buf.reserve(4U + agents.size() * 96U);
    AppendU32LE(buf, static_cast<uint32_t>(agents.size()));

    for (const NavAgentState& a : agents) {
        AppendU32LE(buf, a.entity_id);
        AppendU8(buf, a.owner_slot);
        AppendU8(buf, a.passability_mask);
        AppendU8(buf, a.clearance_tier);
        AppendU8(buf, a.rvo_mass);
        AppendU8(buf, static_cast<uint8_t>(a.locomotion));
        AppendI64LE(buf, a.pos.x.raw);
        AppendI64LE(buf, a.pos.y.raw);
        AppendI64LE(buf, a.vel.x.raw);
        AppendI64LE(buf, a.vel.y.raw);
        AppendI16LE(buf, a.yaw_cdeg);
        AppendI16LE(buf, a.angular_vel_cdeg);
        AppendI64LE(buf, a.radius.raw);
        AppendI64LE(buf, a.max_speed.raw);
        AppendI64LE(buf, a.accel.raw);
        AppendI16LE(buf, a.max_turn_cdeg_per_tick);
        AppendU8(buf, a.has_goal ? 1U : 0U);
        AppendI64LE(buf, a.goal_pos.x.raw);
        AppendI64LE(buf, a.goal_pos.y.raw);
        AppendI16LE(buf, a.goal_tile.x);
        AppendI16LE(buf, a.goal_tile.y);
        AppendU8(buf, a.stuck_ticks);
        AppendU8(buf, a.nudge_ticks_remaining);
        AppendU8(buf, static_cast<uint8_t>(a.nudge_dir_sign));
        AppendI64LE(buf, a.progress_anchor.x.raw);
        AppendI64LE(buf, a.progress_anchor.y.raw);
    }

    return HashBytes(buf, kSeedEntities);
}

uint64_t SplitSubHasher::HashTerrain(const TerrainGrid& grid) noexcept {
    XXH64_state_t* state = XXH64_createState();
    if (state == nullptr) {
        return 0ULL;
    }
    XXH64_reset(state, kSeedTerrain);

    std::vector<uint8_t> hdr;
    hdr.reserve(16U);
    AppendU16LE(hdr, grid.Width());
    AppendU16LE(hdr, grid.Height());
    AppendU32LE(hdr, grid.GlobalTerrainVersion());
    AppendU32LE(hdr, grid.DamBreachedTick());
    AppendU8(hdr, grid.CurrentFloodWaveStep());
    XXH64_update(state, hdr.data(), hdr.size());

    const auto tiles = grid.Tiles();
    if (!tiles.empty()) {
        XXH64_update(state, tiles.data(), tiles.size() * sizeof(TilePacked4B));
    }

    const auto occ = grid.BuildingOccupancy();
    if (!occ.empty()) {
        XXH64_update(state, occ.data(), occ.size());
    }

    std::vector<uint8_t> ver_buf;
    const auto versions = grid.ChunkVersions();
    ver_buf.reserve(versions.size() * 4U);
    for (const uint32_t v : versions) {
        AppendU32LE(ver_buf, v);
    }
    if (!ver_buf.empty()) {
        XXH64_update(state, ver_buf.data(), ver_buf.size());
    }

    const uint64_t digest = static_cast<uint64_t>(XXH64_digest(state));
    XXH64_freeState(state);
    return digest;
}

uint64_t SplitSubHasher::HashPrng(const Xoshiro256ss& prng) noexcept {
    std::vector<uint8_t> buf;
    buf.reserve(32U);
    for (const uint64_t s : prng.State()) {
        AppendU64LE(buf, s);
    }
    return HashBytes(buf, kSeedPrng);
}

uint64_t SplitSubHasher::CombineWorldHash(uint32_t tick, const SplitSubHashes& sub) noexcept {
    std::vector<uint8_t> buf;
    buf.reserve(52U);
    AppendU32LE(buf, tick);
    AppendU64LE(buf, sub.entities);
    AppendU64LE(buf, sub.economy);
    AppendU64LE(buf, sub.projectiles);
    AppendU64LE(buf, sub.sensors);
    AppendU64LE(buf, sub.prng);
    AppendU64LE(buf, sub.terrain);
    return HashBytes(buf, kSeedWorld);
}

}  // namespace iron_horizon::sim
