#include <gtest/gtest.h>

#include <array>
#include <cstddef>
#include <cstdint>
#include <vector>

#include "alloc_counter.hpp"
#include "iron_horizon/serialization/lockstep_wire.hpp"

namespace iron_horizon::sim {
namespace {

TEST(LockstepWireTest, WireCommandRoundTrip) {
    static_assert(sizeof(CommandHeader) == 36U);
    static_assert(kCommandOpcodeCount == 28U);
    static_assert(kMaxPlayerSelection == 200U);

    // 1. Round-trip all 28 opcodes with varying selection counts (including 0, 1, and max 200)
    std::array<uint8_t, kMaxCommandWireSize> wire_buf{};
    std::array<uint32_t, kMaxPlayerSelection> src_units{};
    std::array<uint32_t, kMaxPlayerSelection> dst_units{};

    for (uint8_t op_idx = 0U; op_idx < kCommandOpcodeCount; ++op_idx) {
        const auto opcode = static_cast<CommandOpcode>(op_idx);
        const uint16_t sel_count =
            (opcode == CommandOpcode::DrawFormation)
                ? kMaxPlayerSelection
                : static_cast<uint16_t>((static_cast<uint32_t>(op_idx) * 13U) % (kMaxPlayerSelection + 1U));

        for (uint16_t u = 0U; u < sel_count; ++u) {
            src_units[u] = 0x10000000U + static_cast<uint32_t>(op_idx) * 1000U + static_cast<uint32_t>(u);
        }

        CommandHeader hdr{};
        hdr.turn_id = 100000U + op_idx;
        hdr.player_slot = static_cast<uint8_t>(op_idx % 8U);
        hdr.opcode = opcode;
        hdr.flags = (op_idx % 2U == 0U) ? kCmdFlagAppendWaypoint : kCmdFlagPerBuildingRallyOrToggle;
        hdr.primary_id = 0xAABBCC00U | op_idx;
        hdr.target_entity_id = 0x55443300U | op_idx;
        hdr.target_x_cm = -123456 + static_cast<int32_t>(op_idx) * 300;
        hdr.target_y_cm = 654321 - static_cast<int32_t>(op_idx) * 300;
        hdr.aux_x_cm = (opcode == CommandOpcode::DrawFormation) ? 987654 : -42;
        hdr.aux_y_cm = (opcode == CommandOpcode::DrawFormation) ? -876543 : 7;
        hdr.sel_count = sel_count;
        hdr.reserved = 0U;

        const LockstepCommandView in_view{
            hdr, std::span<const uint32_t>(src_units.data(), sel_count)};

        std::size_t written = 0U;
        ASSERT_EQ(SerializeCommand(in_view, wire_buf, written), WireStatus::Ok)
            << "Serialize failed for opcode " << static_cast<int>(op_idx);
        ASSERT_EQ(written, CommandWireSize(sel_count));

        CommandHeader out_hdr{};
        LockstepCommandView out_view{};
        std::size_t consumed = 0U;
        ASSERT_EQ(DeserializeCommand(
                      std::span<const uint8_t>(wire_buf.data(), written),
                      out_hdr,
                      dst_units,
                      out_view,
                      consumed),
                  WireStatus::Ok)
            << "Deserialize failed for opcode " << static_cast<int>(op_idx);

        EXPECT_EQ(consumed, written);
        EXPECT_EQ(out_hdr, hdr);
        EXPECT_EQ(out_view.hdr, hdr);
        ASSERT_EQ(out_view.unit_ids.size(), static_cast<std::size_t>(sel_count));
        for (uint16_t u = 0U; u < sel_count; ++u) {
            EXPECT_EQ(out_view.unit_ids[u], src_units[u]);
        }
    }

    // 2. Verify explicit Little-Endian wire layout on DrawFormation with sel_count == 200
    CommandHeader draw_hdr{};
    draw_hdr.turn_id = 0x01020304U;
    draw_hdr.player_slot = 0x05U;
    draw_hdr.opcode = CommandOpcode::DrawFormation; // 6
    draw_hdr.flags = 0x0708U;
    draw_hdr.primary_id = 0x11223344U;
    draw_hdr.target_entity_id = 0x55667788U;
    draw_hdr.target_x_cm = 0x01000200;
    draw_hdr.target_y_cm = -1;
    draw_hdr.aux_x_cm = 12000;
    draw_hdr.aux_y_cm = -24000;
    draw_hdr.sel_count = 200U;
    draw_hdr.reserved = 0U;
    for (uint16_t i = 0U; i < 200U; ++i) {
        src_units[i] = 0xA0B0C000U + i;
    }

    std::size_t written = 0U;
    ASSERT_EQ(SerializeCommand(
                  LockstepCommandView{draw_hdr, src_units}, wire_buf, written),
              WireStatus::Ok);
    ASSERT_EQ(written, 36U + 200U * 4U);
    // Little-Endian byte check for turn_id = 0x01020304
    EXPECT_EQ(wire_buf[0], 0x04U);
    EXPECT_EQ(wire_buf[1], 0x03U);
    EXPECT_EQ(wire_buf[2], 0x02U);
    EXPECT_EQ(wire_buf[3], 0x01U);
    EXPECT_EQ(wire_buf[4], 0x05U);
    EXPECT_EQ(wire_buf[5], static_cast<uint8_t>(CommandOpcode::DrawFormation));
    EXPECT_EQ(wire_buf[6], 0x08U);
    EXPECT_EQ(wire_buf[7], 0x07U);
    // First unit_id = 0xA0B0C000
    EXPECT_EQ(wire_buf[36], 0x00U);
    EXPECT_EQ(wire_buf[37], 0xC0U);
    EXPECT_EQ(wire_buf[38], 0xB0U);
    EXPECT_EQ(wire_buf[39], 0xA0U);
}

TEST(LockstepWireTest, RejectsMalformedWirePayloads) {
    std::array<uint8_t, kMaxCommandWireSize> wire_buf{};
    std::array<uint32_t, kMaxPlayerSelection> scratch{};
    CommandHeader out_hdr{};
    LockstepCommandView out_view{};
    std::size_t bytes = 0U;

    // Invalid opcode on serialize
    CommandHeader bad_op{};
    bad_op.opcode = static_cast<CommandOpcode>(28U);
    EXPECT_EQ(SerializeCommand(LockstepCommandView{bad_op, {}}, wire_buf, bytes),
              WireStatus::InvalidOpcode);

    // Selection count > 200 on serialize
    CommandHeader over_sel{};
    over_sel.opcode = CommandOpcode::Move;
    over_sel.sel_count = 201U;
    EXPECT_EQ(SerializeCommand(LockstepCommandView{over_sel, {}}, wire_buf, bytes),
              WireStatus::SelectionCountExceeded);

    // Selection count mismatch between header and span
    CommandHeader mismatch{};
    mismatch.opcode = CommandOpcode::Move;
    mismatch.sel_count = 2U;
    std::array<uint32_t, 1> one_unit{77U};
    EXPECT_EQ(SerializeCommand(LockstepCommandView{mismatch, one_unit}, wire_buf, bytes),
              WireStatus::SelectionCountMismatch);

    // Truncated header on deserialize
    EXPECT_EQ(DeserializeCommand(
                  std::span<const uint8_t>(wire_buf.data(), 35U), out_hdr, scratch, out_view, bytes),
              WireStatus::TruncatedPayload);

    // Corrupted opcode on wire
    wire_buf.fill(0U);
    wire_buf[5] = 28U;
    EXPECT_EQ(DeserializeCommand(
                  std::span<const uint8_t>(wire_buf.data(), 36U), out_hdr, scratch, out_view, bytes),
              WireStatus::InvalidOpcode);

    // Corrupted sel_count = 201 on wire
    wire_buf.fill(0U);
    wire_buf[5] = static_cast<uint8_t>(CommandOpcode::Move);
    wire_buf[32] = 201U;
    wire_buf[33] = 0U;
    EXPECT_EQ(DeserializeCommand(wire_buf, out_hdr, scratch, out_view, bytes),
              WireStatus::SelectionCountExceeded);

    // Truncated unit_id payload on wire
    wire_buf[32] = 5U;
    EXPECT_EQ(DeserializeCommand(
                  std::span<const uint8_t>(wire_buf.data(), 36U + 4U * 4U),
                  out_hdr,
                  scratch,
                  out_view,
                  bytes),
              WireStatus::TruncatedPayload);
}

TEST(LockstepWireTest, TurnBatchZeroAllocRoundTrip) {
    std::array<uint32_t, 3> units_a = {10U, 20U, 30U};
    std::array<uint32_t, 2> units_b = {99U, 100U};

    CommandHeader h0{};
    h0.turn_id = 55U;
    h0.player_slot = 0U;
    h0.opcode = CommandOpcode::AttackMove;
    h0.target_x_cm = 4500;
    h0.target_y_cm = 9000;
    h0.sel_count = 3U;

    CommandHeader h1{};
    h1.turn_id = 55U;
    h1.player_slot = 1U;
    h1.opcode = CommandOpcode::DrawFormation;
    h1.target_x_cm = 1200;
    h1.target_y_cm = 2400;
    h1.aux_x_cm = 3600;
    h1.aux_y_cm = 4800;
    h1.sel_count = 2U;

    std::array<LockstepCommandView, 2> in_cmds = {
        LockstepCommandView{h0, units_a},
        LockstepCommandView{h1, units_b},
    };

    std::array<uint8_t, 2048> batch_buf{};
    std::size_t written = 0U;
    uint32_t out_turn = 0U;
    std::array<CommandHeader, 8> hdr_scratch{};
    std::array<uint32_t, 64> uid_scratch{};
    std::array<LockstepCommandView, 8> out_views{};
    std::size_t out_count = 0U;
    std::size_t consumed = 0U;

    const test::ScopedAllocCounter alloc_guard;
    ASSERT_EQ(SerializeTurnBatch(55U, in_cmds, batch_buf, written), WireStatus::Ok);
    ASSERT_EQ(written, kTurnBatchHeaderWireSize + CommandWireSize(3U) + CommandWireSize(2U));

    ASSERT_EQ(DeserializeTurnBatch(
                  std::span<const uint8_t>(batch_buf.data(), written),
                  out_turn,
                  hdr_scratch,
                  uid_scratch,
                  out_views,
                  out_count,
                  consumed),
              WireStatus::Ok);
    EXPECT_EQ(alloc_guard.AllocationsSinceStart(), 0U);
    EXPECT_EQ(out_turn, 55U);
    EXPECT_EQ(out_count, 2U);
    EXPECT_EQ(consumed, written);
    EXPECT_EQ(out_views[0].hdr, h0);
    EXPECT_EQ(out_views[1].hdr, h1);
    ASSERT_EQ(out_views[0].unit_ids.size(), 3U);
    EXPECT_EQ(out_views[0].unit_ids[2], 30U);
    ASSERT_EQ(out_views[1].unit_ids.size(), 2U);
    EXPECT_EQ(out_views[1].unit_ids[1], 100U);
}

} // namespace
} // namespace iron_horizon::sim
