#pragma once

#include <cstddef>
#include <cstdint>
#include <span>

namespace iron_horizon::sim {

// Canonical 28 Lockstep Command Opcodes (docs/SPEC.md v4.1 Section 8)
enum class CommandOpcode : uint8_t {
    NoOp = 0,
    Move = 1,
    AttackMove = 2,
    AttackEntity = 3,
    AttackGhostFootprint = 4,
    AttackGround = 5,
    DrawFormation = 6,
    Stop = 7,
    SetStance = 8,
    RetreatToRepair = 9,
    InteractTarget = 10,
    Evacuate = 11,
    UseUnitAbility = 12,
    ToggleEmcon = 13,
    ToggleOvercharge = 14,
    DeployOrPackMcr = 15,
    PlaceScaffold = 16,
    CancelScaffold = 17,
    SellStructure = 18,
    EnqueueOrCancelUnit = 19,
    SetRallyPoint = 20,
    BuyBuildingUpgrade = 21,
    ResearchDoctrine = 22,
    CastGeneralPower = 23,
    LaunchSuperweapon = 24,
    TacticalPing = 25,
    PauseOrResume = 26,
    Surrender = 27
};

inline constexpr uint8_t kCommandOpcodeCount = 28U;
inline constexpr uint16_t kMaxPlayerSelection = 200U;
inline constexpr std::size_t kCommandHeaderWireSize = 36U;
inline constexpr std::size_t kMaxCommandWireSize =
    kCommandHeaderWireSize + static_cast<std::size_t>(kMaxPlayerSelection) * sizeof(uint32_t);
inline constexpr std::size_t kTurnBatchHeaderWireSize = 8U;

// CommandHeader flag bit masks
inline constexpr uint16_t kCmdFlagAppendWaypoint = 1U << 0U;
inline constexpr uint16_t kCmdFlagPerBuildingRallyOrToggle = 1U << 1U;

// Canonical 36-Byte Wire Command Header (docs/SPEC.md v4.1 Section 8)
struct CommandHeader {
    uint32_t turn_id{};
    uint8_t player_slot{};
    CommandOpcode opcode{CommandOpcode::NoOp};
    uint16_t flags{};            // Bit 0: AppendWaypoint, Bit 1: PerBuildingRallyOverride / Toggle
    uint32_t primary_id{};       // Building EntityId, Prototype HashId, or Upgrade/Power HashId
    uint32_t target_entity_id{}; // Validated against (Visual | Radar) for enemy targets; else NoOp
    int32_t target_x_cm{};       // Move / PlaceScaffold / AttackGround / DrawFormation start X
    int32_t target_y_cm{};       // Move / PlaceScaffold / AttackGround / DrawFormation start Y
    int32_t aux_x_cm{};          // DrawFormation end X, PlaceScaffold facing (0..3), or queue_delta
    int32_t aux_y_cm{};          // DrawFormation end Y, Stance enum, or Ability slot
    uint16_t sel_count{};        // 0..200 selected uint32_t unit IDs immediately following on wire
    uint16_t reserved{};

    constexpr bool operator==(const CommandHeader&) const noexcept = default;
};
static_assert(sizeof(CommandHeader) == 36);

struct LockstepCommandView {
    CommandHeader hdr{};
    std::span<const uint32_t> unit_ids{};
};

enum class WireStatus : uint8_t {
    Ok = 0,
    BufferTooSmall = 1,
    InvalidOpcode = 2,
    SelectionCountExceeded = 3,
    SelectionCountMismatch = 4,
    TruncatedPayload = 5,
    OutputCapacityExceeded = 6
};

constexpr bool IsValidCommandOpcode(uint8_t raw_opcode) noexcept {
    return raw_opcode < kCommandOpcodeCount;
}

constexpr std::size_t CommandWireSize(uint16_t sel_count) noexcept {
    return kCommandHeaderWireSize + static_cast<std::size_t>(sel_count) * sizeof(uint32_t);
}

// Zero-allocation Little-Endian serializer for a single LockstepCommandView.
// Writes exact byte count to 'bytes_written' on success.
WireStatus SerializeCommand(const LockstepCommandView& cmd,
                            std::span<uint8_t> dst,
                            std::size_t& bytes_written) noexcept;

// Zero-allocation Little-Endian deserializer for a single LockstepCommandView.
// Populates 'out_hdr', copies up to sel_count unit IDs into 'unit_id_scratch',
// sets 'out_view' referencing 'unit_id_scratch', and sets 'bytes_consumed'.
WireStatus DeserializeCommand(std::span<const uint8_t> src,
                              CommandHeader& out_hdr,
                              std::span<uint32_t> unit_id_scratch,
                              LockstepCommandView& out_view,
                              std::size_t& bytes_consumed) noexcept;

// Zero-allocation Little-Endian turn batch framing:
// [turn_id: u32 LE][cmd_count: u16 LE][reserved: u16 LE][cmd_0 ... cmd_{n-1}]
WireStatus SerializeTurnBatch(uint32_t turn_id,
                              std::span<const LockstepCommandView> cmds,
                              std::span<uint8_t> dst,
                              std::size_t& bytes_written) noexcept;

WireStatus DeserializeTurnBatch(std::span<const uint8_t> src,
                                uint32_t& out_turn_id,
                                std::span<CommandHeader> hdr_scratch,
                                std::span<uint32_t> unit_id_scratch,
                                std::span<LockstepCommandView> out_views,
                                std::size_t& out_cmd_count,
                                std::size_t& bytes_consumed) noexcept;

} // namespace iron_horizon::sim
