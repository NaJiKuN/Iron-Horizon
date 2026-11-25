#pragma once

#include <cstdint>
#include <span>
#include <vector>

#include "iron_horizon/math/fixed64.hpp"
#include "iron_horizon/pathfinding/lazy_flow_field.hpp"
#include "iron_horizon/pathfinding/terrain_grid.hpp"

namespace iron_horizon::sim {

enum class LocomotionMode : uint8_t {
    Infantry = 0,          // Agile omnidirectional turn, zero reverse penalty
    Tracked = 1,           // Pivot-in-place + 55% reverse speed on short rear maneuvers
    SoftAckermann = 2,     // Speed-coupled steering radius with low-speed maneuver assist
    SoftHydrodynamic = 3,  // High-inertia naval momentum + rudder + slow bow-thruster
    Hovercraft = 4,        // Amphibious drift blending thrust with lateral momentum
};

// Complete deterministic navigation/kinematic state for a simulated agent.
// Every mutable field is explicitly serialized inside Lz4Snapshot.
struct NavAgentState {
    uint32_t entity_id{};
    uint8_t owner_slot{};
    uint8_t passability_mask{kNavQueryGround};
    uint8_t clearance_tier{1U};
    uint8_t rvo_mass{2U};  // Mass classes: 1 (Infantry), 2 (Light), 4 (MBT), 6 (Harvester), 8 (Colossus)
    LocomotionMode locomotion{LocomotionMode::Tracked};

    FixedVec2 pos{};             // World position in meters (Q32.32)
    FixedVec2 vel{};             // Current velocity in m/s (Q32.32)
    int16_t yaw_cdeg{};          // Heading in centidegrees (-18000, +18000]
    int16_t angular_vel_cdeg{};  // Current yaw rate in cdeg/tick (used by SoftHydrodynamic)

    Fixed64 radius{};            // Collision radius in meters (e.g. 0.45m .. 2.2m)
    Fixed64 max_speed{};         // Max forward speed in m/s
    Fixed64 accel{};             // Acceleration in m/s^2
    int16_t max_turn_cdeg_per_tick{};  // Max heading rate per 50ms tick

    bool has_goal{false};
    FixedVec2 goal_pos{};
    TileCoord goal_tile{};

    // 20-tick stuck-nudge recovery state (serialized for snapshot bit-identity).
    uint8_t stuck_ticks{0U};
    uint8_t nudge_ticks_remaining{0U};
    int8_t nudge_dir_sign{1};
    uint8_t reserved_pad{0U};
    FixedVec2 progress_anchor{};
};

// 2-Stage Non-Holonomic RVO Navigation System:
// Stage 1: LazyFlowField preferred velocity -> mass-weighted ORCA/RVO (1/2/4/8) -> static-obstacle projection.
// Stage 2: Non-holonomic heading/throttle controller (Infantry / Tracked / SoftAckermann /
//          SoftHydrodynamic / Hovercraft) + 20-tick stuck-nudge deadlock recovery.
class RvoNonHolonomicSystem {
public:
    static constexpr int32_t kTickRateHz = 20;
    static constexpr uint8_t kStuckCheckTicks = 20U;
    static constexpr uint8_t kNudgeDurationTicks = 10U;
    static constexpr size_t kMaxNeighbors = 6U;

    RvoNonHolonomicSystem() noexcept = default;

    // Steps all agents deterministically for 1 simulation tick (50 ms).
    // Agents slice is assumed sorted by entity_id ASC (or deterministic order).
    void StepTick(uint32_t current_tick, const TerrainGrid& grid, LazyFlowField& flow_field,
                  std::span<NavAgentState> agents) noexcept;

private:
    struct OrcaLine {
        FixedVec2 point{};
        FixedVec2 dir{};  // Unit direction; feasible half-plane lies to the LEFT of dir (Cross(dir, v - point) >= 0)
    };

    void RebuildSpatialGrid(const TerrainGrid& grid, std::span<const NavAgentState> agents) noexcept;

    FixedVec2 ComputePreferredVelocity(const TerrainGrid& grid, LazyFlowField& flow_field,
                                       const NavAgentState& agent) const noexcept;

    FixedVec2 SolveMassWeightedRvo(size_t self_idx, const NavAgentState& self, FixedVec2 v_pref,
                                   std::span<const NavAgentState> agents) const noexcept;

    FixedVec2 ProjectStaticObstacles(const TerrainGrid& grid, const NavAgentState& self,
                                     FixedVec2 desired_vel) const noexcept;

    void ApplyNonHolonomicStage2(uint32_t current_tick, const TerrainGrid& grid,
                                 NavAgentState& agent, FixedVec2 target_vel) const noexcept;

    static bool SolveLinearProgram1(std::span<const OrcaLine> lines, size_t line_no,
                                    Fixed64 radius, FixedVec2 opt_vel, bool dir_opt,
                                    FixedVec2& result) noexcept;
    static size_t SolveLinearProgram2(std::span<const OrcaLine> lines, Fixed64 radius,
                                      FixedVec2 opt_vel, bool dir_opt,
                                      FixedVec2& result) noexcept;
    static void SolveLinearProgram3(std::span<const OrcaLine> lines, size_t num_obst_lines,
                                    size_t begin_line, Fixed64 radius,
                                    FixedVec2& result) noexcept;

    struct SpatialAgentEntry {
        int64_t x_raw{};
        int64_t y_raw{};
        uint32_t entity_id{};
        uint32_t orig_idx{};
        uint8_t passability_mask{};
    };

    // Zero-alloc per-tick contiguous CSR spatial hash grid (cell = 5.0 meters).
    uint16_t grid_cells_x_{0};
    uint16_t grid_cells_y_{0};
    std::vector<uint32_t> cell_offsets_{};
    std::vector<uint32_t> cell_cursor_{};
    std::vector<uint32_t> agent_cell_idx_{};
    std::vector<SpatialAgentEntry> sorted_agents_{};
    std::vector<FixedVec2> stage1_velocities_{};
};

}  // namespace iron_horizon::sim
