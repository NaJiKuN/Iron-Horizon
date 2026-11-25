#pragma once

#include <cstdint>
#include <span>
#include <vector>

#include "iron_horizon/math/xoshiro256ss.hpp"
#include "iron_horizon/pathfinding/chunked_hpa.hpp"
#include "iron_horizon/pathfinding/lazy_flow_field.hpp"
#include "iron_horizon/pathfinding/rvo_nonholonomic.hpp"
#include "iron_horizon/pathfinding/terrain_grid.hpp"
#include "iron_horizon/world/sim_world_abi.hpp"

namespace iron_horizon::sim {

// M01 Deterministic Navigation & Terrain Simulation World implementing ISimulationWorld.
// Integrates TerrainGrid, ChunkedHpaStar, stateless LazyFlowField, 2-stage RvoNonHolonomicSystem,
// Xoshiro256ss PRNG, SplitSubHasher, and Lz4Snapshot.
class NavSimWorld final : public ISimulationWorld {
public:
    static constexpr uint32_t kMaxEntities = 600U;

    NavSimWorld() noexcept = default;
    NavSimWorld(uint16_t map_w, uint16_t map_h, uint64_t seed) noexcept;

    bool Initialize(uint16_t map_w, uint16_t map_h, uint64_t seed) noexcept;

    // Entity management (kept sorted by entity_id ASC for strict determinism).
    uint32_t SpawnAgent(NavAgentState agent) noexcept;
    void ClearAgents() noexcept;

    // Direct accessors for M01 setup & testing.
    TerrainGrid& Terrain() noexcept { return terrain_; }
    const TerrainGrid& Terrain() const noexcept { return terrain_; }
    LazyFlowField& FlowFields() noexcept { return flow_field_; }
    ChunkedHpaStar& HpaStar() noexcept { return hpa_; }
    Xoshiro256ss& Prng() noexcept { return prng_; }
    std::span<NavAgentState> Agents() noexcept { return agents_; }
    std::span<const NavAgentState> Agents() const noexcept { return agents_; }

    // ISimulationWorld implementation
    uint32_t CurrentTick() const noexcept override { return tick_; }
    void StepTick(std::span<const LockstepCommandView> turn_cmds) noexcept override;
    void ExtractRenderState(uint8_t viewer_slot, RenderFrameBuffer& out) const noexcept override;
    SplitSubHashes ComputeHashes() const noexcept override;
    size_t WriteLz4Snapshot(std::span<uint8_t> dst) const noexcept override;
    bool ReadLz4Snapshot(std::span<const uint8_t> src) noexcept override;

private:
    void ApplyCommand(const LockstepCommandView& cmd) noexcept;
    NavAgentState* FindAgentById(uint32_t entity_id) noexcept;

    uint32_t tick_{0U};
    uint32_t next_entity_id_{1U};
    Xoshiro256ss prng_{};
    TerrainGrid terrain_{};
    ChunkedHpaStar hpa_{};
    LazyFlowField flow_field_{};
    RvoNonHolonomicSystem rvo_{};
    std::vector<NavAgentState> agents_{};
};

}  // namespace iron_horizon::sim
