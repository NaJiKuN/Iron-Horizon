#include "iron_horizon/world/nav_sim_world.hpp"

#include <algorithm>

#include "iron_horizon/serialization/lz4_snapshot.hpp"

namespace iron_horizon::sim {

NavSimWorld::NavSimWorld(uint16_t map_w, uint16_t map_h, uint64_t seed) noexcept {
    Initialize(map_w, map_h, seed);
}

bool NavSimWorld::Initialize(uint16_t map_w, uint16_t map_h, uint64_t seed) noexcept {
    if (!terrain_.Resize(map_w, map_h)) {
        return false;
    }
    tick_ = 0U;
    next_entity_id_ = 1U;
    prng_.Seed(seed);
    hpa_.ClearCache();
    flow_field_.ClearCache();
    agents_.clear();
    agents_.reserve(kMaxEntities);
    return true;
}

uint32_t NavSimWorld::SpawnAgent(NavAgentState agent) noexcept {
    if (agents_.size() >= kMaxEntities) {
        return 0U;
    }
    if (agent.entity_id == 0U) {
        agent.entity_id = next_entity_id_++;
    } else if (agent.entity_id >= next_entity_id_) {
        next_entity_id_ = agent.entity_id + 1U;
    }
    agent.progress_anchor = agent.pos;
    agents_.push_back(agent);
    std::sort(agents_.begin(), agents_.end(),
              [](const NavAgentState& a, const NavAgentState& b) {
                  return a.entity_id < b.entity_id;
              });
    return agent.entity_id;
}

void NavSimWorld::ClearAgents() noexcept {
    agents_.clear();
}

NavAgentState* NavSimWorld::FindAgentById(uint32_t entity_id) noexcept {
    const auto it = std::lower_bound(
        agents_.begin(), agents_.end(), entity_id,
        [](const NavAgentState& a, uint32_t id) { return a.entity_id < id; });
    if (it != agents_.end() && it->entity_id == entity_id) {
        return &(*it);
    }
    return nullptr;
}

void NavSimWorld::ApplyCommand(const LockstepCommandView& cmd) noexcept {
    switch (cmd.hdr.opcode) {
        case CommandOpcode::Move:
        case CommandOpcode::AttackMove: {
            const FixedVec2 dest{Fixed64::FromCm(cmd.hdr.target_x_cm),
                                 Fixed64::FromCm(cmd.hdr.target_y_cm)};
            const TileCoord dest_tile = TerrainGrid::WorldToTile(dest);
            for (const uint32_t uid : cmd.unit_ids) {
                NavAgentState* ag = FindAgentById(uid);
                if (ag == nullptr || ag->owner_slot != cmd.hdr.player_slot) {
                    continue;
                }
                ag->has_goal = true;
                ag->goal_pos = dest;
                ag->goal_tile = dest_tile;
                ag->stuck_ticks = 0U;
                ag->nudge_ticks_remaining = 0U;
                ag->progress_anchor = ag->pos;
            }
            break;
        }
        case CommandOpcode::DrawFormation: {
            if (cmd.unit_ids.empty()) {
                break;
            }
            const FixedVec2 p0{Fixed64::FromCm(cmd.hdr.target_x_cm),
                               Fixed64::FromCm(cmd.hdr.target_y_cm)};
            const FixedVec2 p1{Fixed64::FromCm(cmd.hdr.aux_x_cm),
                               Fixed64::FromCm(cmd.hdr.aux_y_cm)};
            const size_t n = cmd.unit_ids.size();
            for (size_t i = 0; i < n; ++i) {
                NavAgentState* ag = FindAgentById(cmd.unit_ids[i]);
                if (ag == nullptr || ag->owner_slot != cmd.hdr.player_slot) {
                    continue;
                }
                FixedVec2 slot_pos = p0;
                if (n > 1U) {
                    const Fixed64 t = Fixed64::FromRatio(static_cast<int64_t>(i),
                                                         static_cast<int64_t>(n - 1U));
                    slot_pos = p0 + (p1 - p0) * t;
                }
                ag->has_goal = true;
                ag->goal_pos = slot_pos;
                ag->goal_tile = TerrainGrid::WorldToTile(slot_pos);
                ag->stuck_ticks = 0U;
                ag->nudge_ticks_remaining = 0U;
                ag->progress_anchor = ag->pos;
            }
            break;
        }
        case CommandOpcode::Stop: {
            for (const uint32_t uid : cmd.unit_ids) {
                NavAgentState* ag = FindAgentById(uid);
                if (ag == nullptr || ag->owner_slot != cmd.hdr.player_slot) {
                    continue;
                }
                ag->has_goal = false;
                ag->stuck_ticks = 0U;
                ag->nudge_ticks_remaining = 0U;
            }
            break;
        }
        default:
            break;
    }
}

void NavSimWorld::StepTick(std::span<const LockstepCommandView> turn_cmds) noexcept {
    for (const LockstepCommandView& cmd : turn_cmds) {
        ApplyCommand(cmd);
    }

    if (terrain_.IsDamBreached()) {
        (void)terrain_.StepDamFlood(tick_);
    }

    rvo_.StepTick(tick_, terrain_, flow_field_, agents_);
    ++tick_;
}

void NavSimWorld::ExtractRenderState(uint8_t viewer_slot,
                                     RenderFrameBuffer& out) const noexcept {
    (void)viewer_slot;
    out.tick = tick_;
    out.radar_blip_count = 0U;
    out.vfx_event_count = 0U;
    out.audio_event_count = 0U;
    out.hud = PlayerHudTelemetry{};
    out.hud.entity_count = static_cast<uint16_t>(agents_.size());
    out.hud.entity_cap = static_cast<uint16_t>(kMaxEntities);

    const size_t emit_count = std::min(agents_.size(), out.entities.size());
    out.visible_entity_count = static_cast<uint32_t>(emit_count);

    for (size_t i = 0; i < emit_count; ++i) {
        const NavAgentState& ag = agents_[i];
        const TileCoord tc = TerrainGrid::WorldToTile(ag.pos);
        const int32_t elev_cm =
            terrain_.InBounds(tc.x, tc.y)
                ? static_cast<int32_t>(terrain_.At(tc.x, tc.y).Elevation()) * kElevationStepCm
                : 0;

        RenderEntityPacked packed{};
        packed.entity_id = ag.entity_id;
        packed.archetype_bucket_id = static_cast<uint16_t>(ag.locomotion);
        packed.owner_slot = ag.owner_slot;
        packed.pos_x_cm = ag.pos.x.ToCm();
        packed.pos_y_cm = ag.pos.y.ToCm();
        packed.pos_z_cm = elev_cm;
        packed.hull_yaw_cdeg = ag.yaw_cdeg;
        packed.turret_yaw_cdeg = ag.yaw_cdeg;
        packed.hp_ratio_bps = 10000U;
        packed.build_progress_bps = 10000U;
        packed.squad_alive = 1U;
        out.entities[i] = packed;
    }
}

SplitSubHashes NavSimWorld::ComputeHashes() const noexcept {
    SplitSubHashes h{};
    h.entities = SplitSubHasher::HashNavAgents(agents_);
    h.economy = SplitSubHasher::HashBytes({}, SplitSubHasher::kSeedEconomy);
    h.projectiles = SplitSubHasher::HashBytes({}, SplitSubHasher::kSeedProjectiles);
    h.sensors = SplitSubHasher::HashBytes({}, SplitSubHasher::kSeedSensors);
    h.prng = SplitSubHasher::HashPrng(prng_);
    h.terrain = SplitSubHasher::HashTerrain(terrain_);
    h.world = SplitSubHasher::CombineWorldHash(tick_, h);
    return h;
}

size_t NavSimWorld::WriteLz4Snapshot(std::span<uint8_t> dst) const noexcept {
    BinaryWriter w;
    const size_t est_size = 64U + terrain_.TileCount() * 5U + terrain_.ChunkCount() * 4U +
                            agents_.size() * 112U;
    w.Reserve(est_size);

    // 1. Header & PRNG state
    w.WriteU32(tick_);
    w.WriteU32(next_entity_id_);
    for (const uint64_t s : prng_.State()) {
        w.WriteU64(s);
    }

    // 2. TerrainGrid state (TilePacked4B + occupancy + chunk versions + 4-byte dam_breached_tick)
    w.WriteU16(terrain_.Width());
    w.WriteU16(terrain_.Height());
    w.WriteU32(terrain_.GlobalTerrainVersion());
    w.WriteU32(terrain_.DamBreachedTick());
    w.WriteU8(terrain_.CurrentFloodWaveStep());

    for (const TilePacked4B& t : terrain_.Tiles()) {
        w.WriteU8(t.nav_elev);
        w.WriteU8(t.biome_slope);
        w.WriteU8(t.cover_flood);
        w.WriteU8(t.res_bridge);
    }
    w.WriteBytes(terrain_.BuildingOccupancy());
    for (const uint32_t v : terrain_.ChunkVersions()) {
        w.WriteU32(v);
    }

    // 3. Agents (sorted by entity_id ASC)
    w.WriteU32(static_cast<uint32_t>(agents_.size()));
    for (const NavAgentState& a : agents_) {
        w.WriteU32(a.entity_id);
        w.WriteU8(a.owner_slot);
        w.WriteU8(a.passability_mask);
        w.WriteU8(a.clearance_tier);
        w.WriteU8(a.rvo_mass);
        w.WriteU8(static_cast<uint8_t>(a.locomotion));
        w.WriteI64(a.pos.x.raw);
        w.WriteI64(a.pos.y.raw);
        w.WriteI64(a.vel.x.raw);
        w.WriteI64(a.vel.y.raw);
        w.WriteI16(a.yaw_cdeg);
        w.WriteI16(a.angular_vel_cdeg);
        w.WriteI64(a.radius.raw);
        w.WriteI64(a.max_speed.raw);
        w.WriteI64(a.accel.raw);
        w.WriteI16(a.max_turn_cdeg_per_tick);
        w.WriteU8(a.has_goal ? 1U : 0U);
        w.WriteI64(a.goal_pos.x.raw);
        w.WriteI64(a.goal_pos.y.raw);
        w.WriteI16(a.goal_tile.x);
        w.WriteI16(a.goal_tile.y);
        w.WriteU8(a.stuck_ticks);
        w.WriteU8(a.nudge_ticks_remaining);
        w.WriteU8(static_cast<uint8_t>(a.nudge_dir_sign));
        w.WriteI64(a.progress_anchor.x.raw);
        w.WriteI64(a.progress_anchor.y.raw);
    }

    return Lz4Snapshot::Compress(w.Data(), dst);
}

bool NavSimWorld::ReadLz4Snapshot(std::span<const uint8_t> src) noexcept {
    std::vector<uint8_t> raw;
    if (!Lz4Snapshot::Decompress(src, raw)) {
        return false;
    }

    BinaryReader r(raw);
    uint32_t new_tick = 0U;
    uint32_t new_next_id = 0U;
    Xoshiro256ss::StateArray prng_state{};

    if (!r.ReadU32(new_tick) || !r.ReadU32(new_next_id)) {
        return false;
    }
    for (uint64_t& s : prng_state) {
        if (!r.ReadU64(s)) {
            return false;
        }
    }

    uint16_t map_w = 0U;
    uint16_t map_h = 0U;
    uint32_t global_ver = 0U;
    uint32_t dam_tick = TerrainGrid::kDamIntactTick;
    uint8_t flood_step = 0U;

    if (!r.ReadU16(map_w) || !r.ReadU16(map_h) || !r.ReadU32(global_ver) ||
        !r.ReadU32(dam_tick) || !r.ReadU8(flood_step)) {
        return false;
    }

    TerrainGrid restored_terrain;
    if (!restored_terrain.Resize(map_w, map_h)) {
        return false;
    }

    const uint32_t tile_count = restored_terrain.TileCount();
    const uint32_t chunk_count = restored_terrain.ChunkCount();

    std::vector<TilePacked4B> tiles(tile_count);
    for (TilePacked4B& t : tiles) {
        if (!r.ReadU8(t.nav_elev) || !r.ReadU8(t.biome_slope) || !r.ReadU8(t.cover_flood) ||
            !r.ReadU8(t.res_bridge)) {
            return false;
        }
    }

    std::vector<uint8_t> occ(tile_count);
    if (!r.ReadBytes(occ)) {
        return false;
    }

    std::vector<uint32_t> chunk_vers(chunk_count);
    for (uint32_t& v : chunk_vers) {
        if (!r.ReadU32(v)) {
            return false;
        }
    }

    uint32_t agent_count = 0U;
    if (!r.ReadU32(agent_count) || agent_count > kMaxEntities) {
        return false;
    }

    std::vector<NavAgentState> restored_agents(agent_count);
    for (NavAgentState& a : restored_agents) {
        uint8_t loco = 0U;
        uint8_t has_goal = 0U;
        uint8_t nudge_sign = 0U;
        if (!r.ReadU32(a.entity_id) || !r.ReadU8(a.owner_slot) ||
            !r.ReadU8(a.passability_mask) || !r.ReadU8(a.clearance_tier) ||
            !r.ReadU8(a.rvo_mass) || !r.ReadU8(loco) || !r.ReadI64(a.pos.x.raw) ||
            !r.ReadI64(a.pos.y.raw) || !r.ReadI64(a.vel.x.raw) || !r.ReadI64(a.vel.y.raw) ||
            !r.ReadI16(a.yaw_cdeg) || !r.ReadI16(a.angular_vel_cdeg) ||
            !r.ReadI64(a.radius.raw) || !r.ReadI64(a.max_speed.raw) ||
            !r.ReadI64(a.accel.raw) || !r.ReadI16(a.max_turn_cdeg_per_tick) ||
            !r.ReadU8(has_goal) || !r.ReadI64(a.goal_pos.x.raw) || !r.ReadI64(a.goal_pos.y.raw) ||
            !r.ReadI16(a.goal_tile.x) || !r.ReadI16(a.goal_tile.y) ||
            !r.ReadU8(a.stuck_ticks) || !r.ReadU8(a.nudge_ticks_remaining) ||
            !r.ReadU8(nudge_sign) || !r.ReadI64(a.progress_anchor.x.raw) ||
            !r.ReadI64(a.progress_anchor.y.raw)) {
            return false;
        }
        a.locomotion = static_cast<LocomotionMode>(loco);
        a.has_goal = has_goal != 0U;
        a.nudge_dir_sign = static_cast<int8_t>(nudge_sign);
    }

    if (!r.AtEnd()) {
        return false;
    }

    restored_terrain.RestoreDynamicState(tiles, occ, chunk_vers, global_ver, dam_tick, flood_step);

    // Commit atomically; intentionally clear flow-field and HPA* caches to prove
    // cold rebuilt caches produce bit-for-bit identical simulation hashes vs warm caches!
    tick_ = new_tick;
    next_entity_id_ = new_next_id;
    prng_.SetState(prng_state);
    terrain_ = std::move(restored_terrain);
    agents_ = std::move(restored_agents);
    hpa_.ClearCache();
    flow_field_.ClearCache();
    return true;
}

}  // namespace iron_horizon::sim
