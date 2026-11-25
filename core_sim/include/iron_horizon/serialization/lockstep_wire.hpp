#pragma once

#include <cstddef>
#include <cstdint>
#include <span>
#include <vector>

namespace iron_horizon::sim {

// Canonical 28 Lockstep Command Opcodes (SPEC.md Section 8).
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
    Surrender = 27,
};

inline constexpr uint8_t kMaxCommandOpcode = static_cast<uint8_t>(CommandOpcode::Surrender);
inline constexpr uint16_t kMaxCommandSelection = 200U;
inline constexpr size_t kCommandHeaderWireBytes = 36U;

// Canonical 36-Byte Wire Command Header (SPEC.md Section 8).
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
static_assert(sizeof(CommandHeader) == 36, "CommandHeader must be exactly 36 bytes");

struct LockstepCommandView {
    CommandHeader hdr{};
    std::span<const uint32_t> unit_ids{};
};

// Owning deserialized command record for wire decoding & turn queuing.
struct OwnedLockstepCommand {
    CommandHeader hdr{};
    std::vector<uint32_t> unit_ids{};

    LockstepCommandView View() const noexcept { return {hdr, unit_ids}; }
};

// Explicit Little-Endian wire codec for CommandHeader (36B) + unit_ids[<=200].
class LockstepWireCodec {
public:
    static bool IsValidOpcode(uint8_t raw_opcode) noexcept {
        return raw_opcode <= kMaxCommandOpcode;
    }

    static size_t SerializedCommandSize(uint16_t sel_count) noexcept {
        return kCommandHeaderWireBytes + static_cast<size_t>(sel_count) * sizeof(uint32_t);
    }

    // Serializes a single LockstepCommandView into dst in Little-Endian wire order.
    // Returns bytes written, or 0 on invalid command / insufficient dst capacity.
    static size_t SerializeCommand(const LockstepCommandView& cmd,
                                   std::span<uint8_t> dst) noexcept;

    // Deserializes a single command from src in Little-Endian wire order.
    // Outputs bytes consumed in bytes_read; returns false on truncation, invalid opcode,
    // or sel_count > kMaxCommandSelection (200).
    static bool DeserializeCommand(std::span<const uint8_t> src, OwnedLockstepCommand& out,
                                   size_t& bytes_read) noexcept;

    // Batch framing: [uint16_t count LE] followed by count serialized commands.
    static size_t SerializeBatch(std::span<const LockstepCommandView> cmds,
                                 std::span<uint8_t> dst) noexcept;
    static bool DeserializeBatch(std::span<const uint8_t> src,
                                 std::vector<OwnedLockstepCommand>& out) noexcept;
};

}  // namespace iron_horizon::sim
