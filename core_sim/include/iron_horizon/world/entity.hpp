#pragma once

#include <array>
#include <cstdint>

#include "iron_horizon/data/faction_registry.hpp"
#include "iron_horizon/math/fixed64.hpp"
#include "iron_horizon/pathfinding/rvo_nonholonomic.hpp"
#include "iron_horizon/pathfinding/terrain_grid.hpp"

namespace iron_horizon::sim {

enum class UnitStance : uint8_t {
    Aggressive = 0,
    Guard = 1,
    HoldFire = 2,
    HoldPosition = 3,
};

enum class HarvesterState : uint8_t {
    Idle = 0,
    MovingToNode = 1,
    Gathering = 2,
    MovingToRefinery = 3,
    DockingWait = 4,
    Unloading = 5,
};

enum class AirfieldUnitState : uint8_t {
    None = 0,
    Parked = 1,
    Takeoff = 2,
    Sortie = 3,
    Returning = 4,
    OrphanLoiter = 5,
};

// Complete deterministic simulation entity (<=2 native weapons + Fireport Proxy).
// Every mutable field is explicitly serialized inside Lz4Snapshot.
struct Entity {
    static constexpr size_t kMaxEmbarked = 4U;
    static constexpr uint8_t kMaxVeterancyRank = 3U;

    uint32_t entity_id{0U};
    uint32_t def_hash{0U};
    uint16_t archetype_bucket_id{0U};
    uint8_t owner_slot{0U};
    bool is_structure{false};
    bool is_vital{false};
    bool alive{true};

    // Spatial / kinematic state
    FixedVec2 pos{};
    FixedVec2 vel{};
    int32_t pos_z_cm{0};
    int16_t hull_yaw_cdeg{0};
    int16_t turret_yaw_cdeg{0};
    int16_t pitch_cdeg{0};
    int16_t roll_cdeg{0};
    AltitudeLayer altitude_layer{AltitudeLayer::Ground};
    LocomotionMode locomotion{LocomotionMode::Infantry};
    uint8_t passability_mask{kNavQueryGround};
    uint8_t clearance_tier{1U};
    uint8_t rvo_mass{2U};
    Fixed64 radius{};
    Fixed64 max_speed{};
    Fixed64 accel{};
    int16_t max_turn_cdeg_per_tick{1800};

    // Navigation & stuck-nudge state
    bool has_goal{false};
    bool attack_move{false};
    FixedVec2 goal_pos{};
    TileCoord goal_tile{};
    uint8_t stuck_ticks{0U};
    uint8_t nudge_ticks_remaining{0U};
    int8_t nudge_dir_sign{1};
    FixedVec2 progress_anchor{};

    // Structure footprint anchor (for structures only)
    TileCoord footprint_origin{};
    uint8_t footprint_w{1U};
    uint8_t footprint_h{1U};

    // Combat, squad & veterancy
    int32_t hp{100};
    int32_t max_hp{100};
    uint8_t squad_alive{1U};
    uint8_t squad_max{1U};
    uint8_t veterancy_rank{0U};  // 0=Rookie, 1=Veteran, 2=Elite, 3=Heroic
    int32_t xp_value_killed{0};
    int32_t cost_value{0};
    uint8_t salvage_tier{0U};
    UnitStance stance{UnitStance::Aggressive};

    std::array<uint16_t, EntityDef::kMaxNativeWeapons> weapon_cooldown{0U, 0U};
    std::array<uint8_t, EntityDef::kMaxNativeWeapons> ammo{0U, 0U};
    uint16_t intercept_cooldown{0U};
    uint32_t target_entity_id{0U};
    bool attack_ground_active{false};
    FixedVec2 attack_ground_pos{};
    bool ghost_attack_active{false};
    FixedVec2 ghost_attack_pos{};
    TileCoord ghost_attack_tile{};

    // Status timers (all serialized)
    uint16_t aps_cooldown_ticks{0U};
    uint16_t emp_disabled_ticks{0U};
    uint16_t emp_grace_ticks{0U};
    uint16_t emp_slow_ticks{0U};
    int32_t emp_slow_mult_bps{10000};
    uint16_t target_mark_ticks{0U};
    int32_t target_mark_bonus_bps{0};
    uint16_t cyber_override_ticks{0U};
    uint8_t original_owner_slot{0U};
    uint32_t last_damaged_tick{0U};
    uint16_t battery_remaining_ticks{0U};
    uint16_t drone_spawn_cooldown{0U};

    // Stealth & toggle states
    bool is_cloaked{false};
    uint16_t fire_reveal_ticks{0U};
    bool emcon_active{false};
    bool overcharge_active{false};
    uint8_t anim_clip{0U};
    uint8_t custom_state{0U};

    // Construction / Auto-Scaffold state
    bool scaffold_active{false};
    uint8_t scaffold_line{0U};
    uint16_t build_progress_bps{10000U};  // 1500..10000
    int32_t paid_so_far{0};
    bool is_tunnel_drill_scaffold{false};

    // Per-building rally point override
    bool has_rally_override{false};
    FixedVec2 rally_override_pos{};

    // Harvester docking & gathering state
    HarvesterState harvester_state{HarvesterState::Idle};
    int32_t harvester_cargo{0};
    uint16_t harvester_gather_ticks{0U};
    uint32_t harvester_refinery_id{0U};
    TileCoord harvester_node_tile{-1, -1};
    uint8_t assigned_dock_bay{0xFFU};

    // Transport / Fireport Proxy / Tunnel pocket
    uint32_t transport_parent_id{0U};
    std::array<uint32_t, kMaxEmbarked> embarked_ids{0U, 0U, 0U, 0U};
    uint8_t embarked_count{0U};
    bool in_tunnel_network{false};

    // Airfield 4-pad 5-state FSM
    uint32_t airfield_home_id{0U};
    uint8_t airfield_pad_index{0xFFU};
    AirfieldUnitState airfield_state{AirfieldUnitState::None};
    uint16_t airfield_timer_ticks{0U};
    FixedVec2 loiter_anchor{};

    // Bridge repair / MCR pack-unpack / Capture
    uint8_t bridge_repair_struct_id{0U};
    uint16_t bridge_repair_ticks{0U};
    bool mcr_transforming{false};
    uint16_t mcr_transform_ticks{0U};
    uint32_t interact_target_id{0U};

    // Refinery 2-bay dock occupancy (for refinery structures)
    std::array<uint32_t, 2> refinery_dock_occupants{0U, 0U};
    // Airfield 4-pad occupancy (for airfield structures)
    std::array<uint32_t, 4> airfield_pad_occupants{0U, 0U, 0U, 0U};
    // Tunnel mouth exit throttle timer (1 entity / 12t per mouth)
    uint16_t tunnel_exit_cooldown{0U};

    // Veterancy stat helpers (SPEC.md Section 4.5: +10/20/30% DPS, +10/15/25% HP, +0/4/8% Speed).
    int32_t VeterancyDpsBps() const noexcept {
        static constexpr int32_t kDps[4] = {10000, 11000, 12000, 13000};
        return kDps[veterancy_rank <= 3U ? veterancy_rank : 3U];
    }
    int32_t VeterancySpeedBps() const noexcept {
        static constexpr int32_t kSpd[4] = {10000, 10000, 10400, 10800};
        return kSpd[veterancy_rank <= 3U ? veterancy_rank : 3U];
    }
    static int32_t VeterancyHpBps(uint8_t rank) noexcept {
        static constexpr int32_t kHp[4] = {10000, 11000, 11500, 12500};
        return kHp[rank <= 3U ? rank : 3U];
    }

    // Recomputes squad_alive proportionally to hp / max_hp while keeping >=1 while alive.
    void SyncSquadAlive() noexcept {
        if (!alive || hp <= 0) {
            squad_alive = 0U;
            return;
        }
        if (squad_max <= 1U || max_hp <= 0) {
            squad_alive = 1U;
            return;
        }
        const int64_t scaled =
            (static_cast<int64_t>(hp) * squad_max + max_hp - 1LL) / max_hp;
        squad_alive = static_cast<uint8_t>(
            scaled < 1LL ? 1LL : (scaled > squad_max ? squad_max : scaled));
    }

    // Awards kill XP (in cost-value units) and promotes Veterancy rank 0..3.
    void AddKillXp(int32_t victim_cost) noexcept {
        if (victim_cost <= 0 || cost_value <= 0 || !alive) {
            return;
        }
        xp_value_killed += victim_cost;
        uint8_t new_rank = 0U;
        if (xp_value_killed >= cost_value * 5) {
            new_rank = 3U;
        } else if (xp_value_killed * 2 >= cost_value * 5) {
            new_rank = 2U;
        } else if (xp_value_killed >= cost_value) {
            new_rank = 1U;
        }
        if (new_rank > veterancy_rank) {
            const int32_t old_mult = VeterancyHpBps(veterancy_rank);
            const int32_t new_mult = VeterancyHpBps(new_rank);
            const int32_t base_hp = static_cast<int32_t>(
                (static_cast<int64_t>(max_hp) * 10000LL) / old_mult);
            const int32_t new_max = static_cast<int32_t>(
                (static_cast<int64_t>(base_hp) * new_mult) / 10000LL);
            const int32_t bonus_hp = new_max > max_hp ? (new_max - max_hp) : 0;
            max_hp = new_max;
            hp = hp + bonus_hp > max_hp ? max_hp : hp + bonus_hp;
            veterancy_rank = new_rank;
            SyncSquadAlive();
        }
    }
};

}  // namespace iron_horizon::sim
