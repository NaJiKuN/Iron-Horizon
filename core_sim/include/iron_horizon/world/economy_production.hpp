#pragma once

#include <array>
#include <cstdint>
#include <span>
#include <vector>

#include "iron_horizon/combat/ballistics_384.hpp"
#include "iron_horizon/combat/sensor_grid_4hz.hpp"
#include "iron_horizon/data/balance_matrix.hpp"
#include "iron_horizon/data/faction_registry.hpp"
#include "iron_horizon/pathfinding/terrain_grid.hpp"
#include "iron_horizon/serialization/lz4_snapshot.hpp"
#include "iron_horizon/world/entity.hpp"
#include "iron_horizon/world/sim_world_abi.hpp"
#include "iron_horizon/world/sparse_set.hpp"

namespace iron_horizon::sim {

struct EconomyCallbacks {
    uint32_t (*spawn_entity)(void* user, uint8_t owner_slot, uint32_t def_hash, FixedVec2 pos,
                             bool as_scaffold, TileCoord footprint_origin){nullptr};
    void (*destroy_entity)(void* user, uint32_t entity_id){nullptr};
    void (*on_vfx)(void* user, const SimVfxEvent& ev){nullptr};
    void (*on_audio)(void* user, const SimAudioEvent& ev){nullptr};
    void* user{nullptr};
};

struct SupplyNode {
    TileCoord tile{};
    FixedVec2 pos{};
    int32_t remaining_cash{36000};
    std::array<uint32_t, 3> active_harvesters{0U, 0U, 0U};  // Max 3 concurrent gather slots
};

struct ProductionOrder {
    uint32_t def_hash{0U};
    uint16_t total_ticks{100U};
    uint16_t remaining_ticks{100U};
    int32_t total_cost{0};
    int32_t paid_so_far{0};
};

struct BuildingProdQueue {
    static constexpr size_t kMaxQueueDepth = 5U;
    uint32_t building_id{0U};
    uint8_t owner_slot{0U};
    std::array<ProductionOrder, kMaxQueueDepth> orders{};
    uint8_t count{0U};

    uint32_t TotalRemainingTicks() const noexcept {
        uint32_t sum = 0U;
        for (uint8_t i = 0U; i < count; ++i) {
            sum += orders[i].remaining_ticks;
        }
        return sum;
    }
};

struct GeneralPowerCooldown {
    uint32_t power_hash{0U};
    uint16_t remaining_ticks{0U};
};

struct PlayerEconomyState {
    static constexpr size_t kMaxTunnelPocket = 12U;
    static constexpr size_t kMaxPowerSlots = 8U;
    static constexpr uint16_t kAntiHideTicks = 1800U;      // 90s zero-structure reveal
    static constexpr uint16_t kInfiltratePowerTicks = 350U;
    static constexpr uint16_t kInfiltrateRevealTicks = 400U;
    static constexpr uint16_t kInfiltrateProdTicks = 2400U;

    int32_t cash{5000};
    int32_t power_produced{0};
    int32_t power_consumed{0};
    uint8_t power_state{0U};  // 0=Normal, 1=LowPower (<100%), 2=TotalBlackout (<50% or infiltrated)
    uint16_t blackout_infiltrate_ticks{0U};
    uint16_t infiltrated_reveal_ticks{0U};
    uint16_t veteran_production_ticks{0U};

    uint32_t faction_hash{0U};
    uint32_t sub_commander_hash{0U};
    uint32_t active_doctrine_hash{0U};
    uint8_t active_doctrine_id{0U};
    uint32_t doctrine_research_hash{0U};
    uint16_t doctrine_remaining_ticks{0U};

    int32_t commander_xp_accum{0};
    uint8_t commander_xp_points{0U};
    std::array<GeneralPowerCooldown, kMaxPowerSlots> power_cooldowns{};

    uint32_t superweapon_entity_id{0U};
    uint32_t superweapon_remaining_ticks{0U};

    std::array<FixedVec2, 4> category_rally_points{};
    std::array<bool, 4> has_category_rally{false, false, false, false};

    std::array<uint32_t, kMaxTunnelPocket> tunnel_pocket_ids{};
    uint8_t tunnel_pocket_count{0U};
    uint8_t tunnel_weight_used{0U};

    uint16_t zero_structure_ticks{0U};
    uint16_t late_econ_accum_ticks{0U};
    bool active_in_match{false};
    bool eliminated{false};
    bool surrendered{false};
};

// Complete deterministic Economy, Power, Auto-Scaffold, Harvester 2-Bay Docking,
// Production Auto Round-Robin, Tunnel Network, Superweapons, Doctrines & Victory system.
class EconomyProduction {
public:
    static constexpr int32_t kStartingCash = 5000;
    static constexpr int32_t kScaffoldDownPaymentBps = 1500;   // 15% immediate down-payment
    static constexpr int32_t kCancelRefundBps = 8000;          // 80% refund of paid_so_far * HP ratio
    static constexpr int32_t kSellRefundBps = 5000;            // 50% refund of cost * HP ratio
    static constexpr int32_t kBridgeRepairCost = 500;          // $500 / 12s bridge repair
    static constexpr uint16_t kBridgeRepairTicks = 240U;       // 12s @ 20 Hz
    static constexpr uint16_t kTunnelDrillTicks = 280U;        // 14s forward seismic drill
    static constexpr uint16_t kTunnelExitThrottleTicks = 12U;  // 1 entity / 12t per mouth
    static constexpr uint8_t kMaxTunnelWeightSlots = 12U;
    static constexpr uint16_t kEntityCapPerPlayer = 300U;

    EconomyProduction() noexcept = default;

    void Clear() noexcept;
    void InitPlayer(uint8_t player_slot, uint32_t faction_hash, uint32_t sub_commander_hash,
                    int32_t starting_cash = kStartingCash) noexcept;
    void AddSupplyNode(TileCoord tile, int32_t remaining_cash) noexcept;

    PlayerEconomyState& Player(uint8_t slot) noexcept { return players_[slot]; }
    const PlayerEconomyState& Player(uint8_t slot) const noexcept { return players_[slot]; }

    std::array<uint8_t, kMaxPlayers> PowerStates() const noexcept {
        return {players_[0].power_state, players_[1].power_state, players_[2].power_state,
                players_[3].power_state};
    }

    uint8_t GlobalRevealedPlayerMask() const noexcept { return global_revealed_mask_; }
    bool IsMatchOver() const noexcept { return match_over_; }
    uint8_t WinnerSlot() const noexcept { return winner_slot_; }

    const std::vector<SupplyNode>& SupplyNodes() const noexcept { return supply_nodes_; }
    const std::vector<BuildingProdQueue>& ProductionQueues() const noexcept { return prod_queues_; }

    // Checks Tech Tree prerequisites for player_slot.
    bool HasPrerequisites(uint8_t player_slot, const EntityDef& def,
                          const SparseSet<Entity>& entities) const noexcept;

    // Effective cost with Sub-Commander multiplier (validated [8500, 11500] bps).
    int32_t EffectiveCost(uint8_t player_slot, int32_t base_cost,
                          const FactionRegistry& registry) const noexcept;

    // Effective combat DPS/HP/Speed multipliers from Doctrine + Sub-Commander.
    int32_t PlayerDpsBonusBps(uint8_t player_slot, const FactionRegistry& registry) const noexcept;
    int32_t PlayerSpeedBonusBps(uint8_t player_slot,
                                const FactionRegistry& registry) const noexcept;
    uint16_t PlayerFireRevealTicks(uint8_t player_slot, uint16_t base_ticks,
                                   const FactionRegistry& registry) const noexcept;

    // Commands:
    uint32_t PlaceScaffold(uint8_t player_slot, uint32_t def_hash, TileCoord origin,
                           const FactionRegistry& registry, const TerrainGrid& terrain,
                           const SensorGrid4Hz& sensors, const SparseSet<Entity>& entities,
                           const EconomyCallbacks& cb) noexcept;

    bool CancelScaffold(uint8_t player_slot, uint32_t scaffold_id, SparseSet<Entity>& entities,
                        TerrainGrid& terrain, const EconomyCallbacks& cb) noexcept;

    bool SellStructure(uint8_t player_slot, uint32_t building_id, SparseSet<Entity>& entities,
                       TerrainGrid& terrain, const FactionRegistry& registry,
                       const EconomyCallbacks& cb) noexcept;

    bool EnqueueUnit(uint8_t player_slot, uint32_t unit_def_hash, const FactionRegistry& registry,
                     const SparseSet<Entity>& entities) noexcept;

    bool CancelUnitOrder(uint8_t player_slot, uint32_t unit_def_hash) noexcept;

    void SetRallyPoint(uint8_t player_slot, uint32_t building_or_cat_id, bool per_building_override,
                       FixedVec2 rally_pos, SparseSet<Entity>& entities) noexcept;

    bool ToggleOvercharge(uint8_t player_slot, uint32_t building_id,
                          SparseSet<Entity>& entities) noexcept;

    bool DeployOrPackMcr(uint8_t player_slot, uint32_t entity_id, SparseSet<Entity>& entities,
                         const FactionRegistry& registry) noexcept;

    bool StartBridgeRepair(uint8_t player_slot, uint32_t engineer_id, uint8_t bridge_struct_id,
                           SparseSet<Entity>& entities, const FactionRegistry& registry,
                           const TerrainGrid& terrain) noexcept;

    bool ExecuteEngineerCapture(uint8_t player_slot, uint32_t engineer_id, uint32_t target_id,
                                SparseSet<Entity>& entities, const FactionRegistry& registry,
                                const EconomyCallbacks& cb) noexcept;

    bool ExecuteInfiltration(uint8_t player_slot, uint32_t infiltrator_id, uint32_t target_id,
                             SparseSet<Entity>& entities, const FactionRegistry& registry,
                             const EconomyCallbacks& cb) noexcept;

    bool EnterTunnelNetwork(uint8_t player_slot, uint32_t unit_id, uint32_t tunnel_id,
                            SparseSet<Entity>& entities, const FactionRegistry& registry) noexcept;

    bool ExitTunnelNetwork(uint8_t player_slot, uint32_t tunnel_id, SparseSet<Entity>& entities,
                           const FactionRegistry& registry) noexcept;

    bool ResearchDoctrine(uint8_t player_slot, uint32_t doctrine_hash,
                          const FactionRegistry& registry) noexcept;

    bool CastGeneralPower(uint32_t current_tick, uint8_t player_slot, uint32_t power_hash,
                          FixedVec2 target_pos, const FactionRegistry& registry,
                          const SensorGrid4Hz& sensors, const BalanceMatrix& balance,
                          const TerrainGrid& terrain, SparseSet<Entity>& entities,
                          Ballistics384& ballistics, const EconomyCallbacks& cb) noexcept;

    bool LaunchSuperweapon(uint32_t current_tick, uint8_t player_slot, FixedVec2 target_pos,
                           FixedVec2 aux_pos, const FactionRegistry& registry,
                           const BalanceMatrix& balance, const TerrainGrid& terrain,
                           SparseSet<Entity>& entities, Ballistics384& ballistics,
                           const EconomyCallbacks& cb) noexcept;

    void SurrenderPlayer(uint8_t player_slot) noexcept;

    void AwardKillXp(uint8_t killer_slot, int32_t victim_cost) noexcept;
    void OnEntityDestroyed(const Entity& victim, SparseSet<Entity>& entities,
                           const FactionRegistry& registry) noexcept;

    // Main per-tick economy, power, scaffold, production, harvester, MCR, bridge, tunnel & victory step.
    void StepTick(uint32_t current_tick, const FactionRegistry& registry, TerrainGrid& terrain,
                  SparseSet<Entity>& entities, const EconomyCallbacks& cb) noexcept;

    // Helper: weight slot cost for HFS Tunnel Network (Infantry=1, Light=1, MBT=2, Colossus=4).
    static uint8_t TunnelWeightFor(const EntityDef& def) noexcept;

    void Serialize(BinaryWriter& w) const noexcept;
    bool Deserialize(BinaryReader& r) noexcept;
    uint64_t ComputeHash() const noexcept;

private:
    void RecomputePower(const SparseSet<Entity>& entities,
                        const FactionRegistry& registry) noexcept;
    void StepScaffoldsAndProduction(const FactionRegistry& registry, SparseSet<Entity>& entities,
                                    const EconomyCallbacks& cb) noexcept;
    void StepHarvesters(const FactionRegistry& registry, SparseSet<Entity>& entities) noexcept;
    void StepMcrAndBridgeRepair(const FactionRegistry& registry, TerrainGrid& terrain,
                                SparseSet<Entity>& entities, const EconomyCallbacks& cb) noexcept;
    void StepVictoryAndAntiHide(const SparseSet<Entity>& entities) noexcept;

    BuildingProdQueue* FindOrCreateQueue(uint32_t building_id, uint8_t owner_slot) noexcept;
    void RemoveQueueForBuilding(uint32_t building_id) noexcept;
    void ReleaseHarvesterFromNode(uint32_t harvester_id) noexcept;
    void ReleaseHarvesterFromDock(uint32_t harvester_id, SparseSet<Entity>& entities) noexcept;
    FixedVec2 ResolveSpawnRallyPos(uint8_t owner_slot, const Entity& producer,
                                   ProductionCategory cat) const noexcept;
    int32_t PowerSpeedMultiplierBps(uint8_t power_state) const noexcept;

    std::array<PlayerEconomyState, kMaxPlayers> players_{};
    std::vector<SupplyNode> supply_nodes_{};
    std::vector<BuildingProdQueue> prod_queues_{};
    uint8_t global_revealed_mask_{0U};
    bool match_over_{false};
    uint8_t winner_slot_{0xFFU};
};

}  // namespace iron_horizon::sim
