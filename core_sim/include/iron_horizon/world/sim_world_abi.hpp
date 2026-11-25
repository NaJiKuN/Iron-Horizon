#pragma once

#include <cstddef>
#include <cstdint>
#include <span>

#include "iron_horizon/serialization/lockstep_wire.hpp"
#include "iron_horizon/serialization/split_sub_hasher.hpp"

namespace iron_horizon::sim {

// Canonical Render Bridge ABI Contracts (SPEC.md Section 8).
struct RenderEntityPacked {
    uint32_t entity_id{};
    uint16_t archetype_bucket_id{};
    uint8_t owner_slot{};
    uint8_t flags{};  // Bit0: FrozenGhost, Bit1: CloakedFriendly, Bit2: EmpDisabled, Bit3: LowPowerDim
    int32_t pos_x_cm{};
    int32_t pos_y_cm{};
    int32_t pos_z_cm{};
    int16_t hull_yaw_cdeg{};
    int16_t turret_yaw_cdeg{};
    int16_t pitch_cdeg{};
    int16_t roll_cdeg{};
    uint16_t hp_ratio_bps{};
    uint16_t build_progress_bps{};
    uint8_t squad_alive{};
    uint8_t veterancy_rank{};
    uint8_t anim_clip{};
    uint8_t custom_state{};
};

struct SimVfxEvent {
    uint16_t vfx_id{};
    uint8_t owner_slot{};
    uint8_t flags{};
    int32_t x0_cm{};
    int32_t y0_cm{};
    int32_t z0_cm{};
    int32_t x1_cm{};
    int32_t y1_cm{};
    int32_t z1_cm{};
};

struct SimAudioEvent {
    uint16_t cue_id{};
    uint8_t bus_id{};
    uint8_t priority{};
    int32_t x_cm{};
    int32_t y_cm{};
    uint32_t source_entity_id{};
};

struct PlayerHudTelemetry {
    int32_t cash{};
    int32_t power_produced{};
    int32_t power_consumed{};
    uint8_t power_state{};  // 0 = Normal, 1 = LowPower, 2 = TotalBlackout
    uint16_t entity_count{};
    uint16_t entity_cap{};
    uint8_t commander_xp_points{};
    uint8_t active_doctrine_id{};
    uint32_t superweapon_remaining_ticks{};
};

// Pre-allocated once at match start (prev_frame, curr_frame) -> swapped each tick with 0 heap allocs.
struct RenderFrameBuffer {
    uint32_t tick{};
    uint32_t visible_entity_count{};
    uint32_t radar_blip_count{};
    uint32_t vfx_event_count{};
    uint32_t audio_event_count{};
    PlayerHudTelemetry hud{};
    std::span<RenderEntityPacked> entities{};  // Pre-allocated capacity: 1024
    std::span<uint32_t> radar_blips{};         // Pre-allocated capacity: 600
    std::span<uint8_t> fow_r8_grid{};          // Pre-allocated capacity: width * height
    std::span<SimVfxEvent> vfx_events{};       // Pre-allocated capacity: 512
    std::span<SimAudioEvent> audio_events{};   // Pre-allocated capacity: 128
};

class ISimulationWorld {
public:
    virtual ~ISimulationWorld() = default;
    virtual uint32_t CurrentTick() const noexcept = 0;
    virtual void StepTick(std::span<const LockstepCommandView> turn_cmds) noexcept = 0;
    virtual void ExtractRenderState(uint8_t viewer_slot, RenderFrameBuffer& out) const noexcept = 0;
    virtual SplitSubHashes ComputeHashes() const noexcept = 0;
    virtual size_t WriteLz4Snapshot(std::span<uint8_t> dst) const noexcept = 0;
    virtual bool ReadLz4Snapshot(std::span<const uint8_t> src) noexcept = 0;
};

}  // namespace iron_horizon::sim
