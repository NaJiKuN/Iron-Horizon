#pragma once

#include <array>
#include <cstdint>
#include <span>
#include <string>
#include <string_view>
#include <vector>

#include "iron_horizon/combat/airfield_fsm.hpp"
#include "iron_horizon/combat/ballistics_384.hpp"
#include "iron_horizon/combat/per_player_ghost_map.hpp"
#include "iron_horizon/combat/sensor_grid_4hz.hpp"
#include "iron_horizon/data/balance_matrix.hpp"
#include "iron_horizon/data/faction_registry.hpp"
#include "iron_horizon/math/xoshiro256ss.hpp"
#include "iron_horizon/pathfinding/chunked_hpa.hpp"
#include "iron_horizon/pathfinding/lazy_flow_field.hpp"
#include "iron_horizon/pathfinding/rvo_nonholonomic.hpp"
#include "iron_horizon/pathfinding/terrain_grid.hpp"
#include "iron_horizon/serialization/lockstep_wire.hpp"
#include "iron_horizon/serialization/lz4_snapshot.hpp"
#include "iron_horizon/serialization/render_state_view.hpp"
#include "iron_horizon/serialization/visibility_command_gate.hpp"
#include "iron_horizon/world/economy_production.hpp"
#include "iron_horizon/world/entity.hpp"
#include "iron_horizon/world/sim_world_abi.hpp"
#include "iron_horizon/world/sparse_set.hpp"

namespace iron_horizon::sim {

// Complete deterministic pure-C++20 RTS simulation world implementing ISimulationWorld.
// Zero float/double, zero hardcoded factions, zero heap allocations in ExtractRenderState.
class SimWorld final : public ISimulationWorld {
public:
    static constexpr size_t kMaxVfxEvents = 512U;
    static constexpr size_t kMaxAudioEvents = 128U;
    static constexpr uint32_t kSnapshotMagic = 0x49485357U;  // "IHSW"
    static constexpr uint16_t kSnapshotVersion = 2U;

    SimWorld() noexcept;
    ~SimWorld() override = default;

    // Initializes map dimensions, PRNG seed, and clears all runtime state.
    bool Initialize(uint16_t width, uint16_t height, uint64_t prng_seed) noexcept;

    // Loads canonical balance matrix and faction pack JSON strings.
    bool LoadBalanceMatrixJson(std::string_view json_text, std::string& error_out) noexcept;
    bool LoadFactionPackJson(std::string_view json_text, std::string& error_out) noexcept;

    // Match setup helpers.
    void ConfigurePlayer(uint8_t player_slot, uint32_t faction_hash,
                         uint32_t sub_commander_hash = 0U,
                         int32_t starting_cash = EconomyProduction::kStartingCash) noexcept;
    void AddSupplyNode(TileCoord tile, int32_t remaining_cash) noexcept;
    void RebuildNavigationGraph() noexcept;

    // Spawns an entity (unit or structure/scaffold) and returns its deterministic EntityId.
    uint32_t SpawnEntity(uint8_t owner_slot, uint32_t def_hash, FixedVec2 pos,
                         bool as_scaffold = false, TileCoord footprint_origin = {-1, -1}) noexcept;
    void DestroyEntity(uint32_t entity_id) noexcept;

    // Force immediate 4 Hz sensor & ghost synchronization (useful right after initial match setup).
    void RefreshSensorsNow() noexcept;

    // ISimulationWorld overrides.
    uint32_t CurrentTick() const noexcept override { return current_tick_; }
    void StepTick(std::span<const LockstepCommandView> turn_cmds) noexcept override;
    void ExtractRenderState(uint8_t viewer_slot, RenderFrameBuffer& out) const noexcept override;
    SplitSubHashes ComputeHashes() const noexcept override;
    size_t WriteLz4Snapshot(std::span<uint8_t> dst) const noexcept override;
    bool ReadLz4Snapshot(std::span<const uint8_t> src) noexcept override;

    // Direct subsystem accessors for tests & inspection.
    TerrainGrid& Terrain() noexcept { return terrain_; }
    const TerrainGrid& Terrain() const noexcept { return terrain_; }
    BalanceMatrix& Balance() noexcept { return balance_; }
    const BalanceMatrix& Balance() const noexcept { return balance_; }
    FactionRegistry& Registry() noexcept { return registry_; }
    const FactionRegistry& Registry() const noexcept { return registry_; }
    SparseSet<Entity>& Entities() noexcept { return entities_; }
    const SparseSet<Entity>& Entities() const noexcept { return entities_; }
    SensorGrid4Hz& Sensors() noexcept { return sensors_; }
    const SensorGrid4Hz& Sensors() const noexcept { return sensors_; }
    PerPlayerGhostMap& Ghosts() noexcept { return ghosts_; }
    const PerPlayerGhostMap& Ghosts() const noexcept { return ghosts_; }
    Ballistics384& Ballistics() noexcept { return ballistics_; }
    const Ballistics384& Ballistics() const noexcept { return ballistics_; }
    EconomyProduction& Economy() noexcept { return economy_; }
    const EconomyProduction& Economy() const noexcept { return economy_; }
    const Xoshiro256ss& Prng() const noexcept { return prng_; }
    bool IsPaused() const noexcept { return paused_; }
    uint32_t RejectedCommandCount() const noexcept { return rejected_cmd_count_; }

private:
    static constexpr size_t kSpatialGridDim = 32U;
    static constexpr size_t kSpatialCells = kSpatialGridDim * kSpatialGridDim;
    static constexpr size_t kMaxSpatialEntities = 2048U;

    void DispatchGatedCommand(const GatedCommand& gc,
                              std::span<const uint32_t> unit_ids) noexcept;
    void StepStatusTimersAndStealth() noexcept;
    void StepNavigation() noexcept;
    void RebuildCombatSpatialGrid() noexcept;
    void StepCombatAndFireports() noexcept;
    void StepGhostAttackResolution() noexcept;
    void PurgeDeadEntities() noexcept;

    uint32_t FindBestTargetFor(const Entity& attacker, const EntityDef& adef,
                               const WeaponDef& weapon) const noexcept;
    static bool HasEnergyWeapon(const EntityDef& def) noexcept;

    // Static callbacks bridged into Ballistics384 & EconomyProduction.
    static void OnVfxThunk(void* user, const SimVfxEvent& ev) noexcept;
    static void OnAudioThunk(void* user, const SimAudioEvent& ev) noexcept;
    static void OnEntityKilledThunk(void* user, uint32_t victim_id, uint32_t killer_id,
                                    uint8_t killer_slot) noexcept;
    static uint32_t SpawnEntityThunk(void* user, uint8_t owner_slot, uint32_t def_hash,
                                     FixedVec2 pos, bool as_scaffold,
                                     TileCoord footprint_origin) noexcept;
    static void DestroyEntityThunk(void* user, uint32_t entity_id) noexcept;

    void PushVfxEvent(const SimVfxEvent& ev) noexcept;
    void PushAudioEvent(const SimAudioEvent& ev) noexcept;

    uint64_t ComputeEntitiesHash() const noexcept;
    void SerializeEntities(BinaryWriter& w) const noexcept;
    bool DeserializeEntities(BinaryReader& r) noexcept;

    uint32_t current_tick_{0U};
    uint32_t next_entity_id_{1U};
    uint32_t rejected_cmd_count_{0U};
    bool paused_{false};
    bool hpa_dirty_{true};

    Xoshiro256ss prng_{0x123456789ABCDEF0ULL};
    TerrainGrid terrain_{};
    ChunkedHpaStar hpa_star_{};
    LazyFlowField flow_field_{64U};
    RvoNonHolonomicSystem rvo_{};

    BalanceMatrix balance_{};
    FactionRegistry registry_{};
    SparseSet<Entity> entities_{};
    SensorGrid4Hz sensors_{};
    PerPlayerGhostMap ghosts_{};
    Ballistics384 ballistics_{};
    EconomyProduction economy_{};

    // Pre-allocated per-tick event buffers (zero heap allocation in StepTick/ExtractRenderState).
    std::array<SimVfxEvent, kMaxVfxEvents> vfx_events_{};
    uint32_t vfx_count_{0U};
    std::array<SimAudioEvent, kMaxAudioEvents> audio_events_{};
    uint32_t audio_count_{0U};

    // Pre-allocated scratch buffers for RVO & spatial combat lookup.
    std::vector<NavAgentState> nav_agents_{};
    std::vector<uint32_t> nav_entity_ids_{};
    std::vector<uint32_t> pending_destroy_ids_{};
    std::array<int32_t, kSpatialCells> spatial_head_{};
    std::array<int32_t, kMaxSpatialEntities> spatial_next_{};
    std::array<uint32_t, kMaxSpatialEntities> spatial_eid_{};
    uint32_t spatial_count_{0U};
};

}  // namespace iron_horizon::sim
