#include <gtest/gtest.h>

#include <array>
#include <cstdint>
#include <vector>

#include "iron_horizon/serialization/lockstep_wire.hpp"

namespace iron_horizon::sim {
namespace {

TEST(LockstepWireTest, WireCommandRoundTrip) {
    // 1. Round-trip all 28 CommandOpcodes (0..27) including DrawFormation 2-endpoint payload.
    std::vector<uint8_t> buf(2048U);

    for (uint8_t raw_op = 0U; raw_op <= kMaxCommandOpcode; ++raw_op) {
        const auto op = static_cast<CommandOpcode>(raw_op);
        std::vector<uint32_t> ids;
        if (op == CommandOpcode::DrawFormation) {
            ids = {101U, 102U, 103U, 104U, 105U};
        } else if (raw_op % 2U == 1U) {
            ids = {7U, 42U};
        }

        CommandHeader hdr{};
        hdr.turn_id = 1000U + raw_op;
        hdr.player_slot = static_cast<uint8_t>(raw_op % 8U);
        hdr.opcode = op;
        hdr.flags = static_cast<uint16_t>(raw_op & 3U);
        hdr.primary_id = 0x11223300U + raw_op;
        hdr.target_entity_id = 0x44556600U + raw_op;
        hdr.target_x_cm = -12345 + static_cast<int32_t>(raw_op) * 300;
        hdr.target_y_cm = 67890 - static_cast<int32_t>(raw_op) * 150;
        hdr.aux_x_cm = 24000 + static_cast<int32_t>(raw_op) * 50;
        hdr.aux_y_cm = -9500 + static_cast<int32_t>(raw_op) * 25;
        hdr.sel_count = static_cast<uint16_t>(ids.size());
        hdr.reserved = 0U;

        const LockstepCommandView view{hdr, ids};
        const size_t written = LockstepWireCodec::SerializeCommand(view, buf);
        ASSERT_EQ(written, kCommandHeaderWireBytes + ids.size() * sizeof(uint32_t));

        OwnedLockstepCommand decoded{};
        size_t consumed = 0U;
        ASSERT_TRUE(LockstepWireCodec::DeserializeCommand(
            std::span<const uint8_t>(buf.data(), written), decoded, consumed));
        EXPECT_EQ(consumed, written);
        EXPECT_EQ(decoded.hdr, hdr);
        EXPECT_EQ(decoded.unit_ids, ids);
    }

    // 2. Maximum selection boundary: sel_count == 200.
    std::vector<uint32_t> max_ids(kMaxCommandSelection);
    for (uint16_t i = 0; i < kMaxCommandSelection; ++i) {
        max_ids[i] = 10000U + i;
    }
    CommandHeader max_hdr{};
    max_hdr.turn_id = 9999U;
    max_hdr.player_slot = 3U;
    max_hdr.opcode = CommandOpcode::DrawFormation;
    max_hdr.target_x_cm = 12000;
    max_hdr.target_y_cm = 24000;
    max_hdr.aux_x_cm = 36000;
    max_hdr.aux_y_cm = 24000;
    max_hdr.sel_count = kMaxCommandSelection;

    const size_t max_written =
        LockstepWireCodec::SerializeCommand({max_hdr, max_ids}, buf);
    ASSERT_EQ(max_written, 36U + 200U * 4U);

    OwnedLockstepCommand max_decoded{};
    size_t max_consumed = 0U;
    ASSERT_TRUE(LockstepWireCodec::DeserializeCommand(
        std::span<const uint8_t>(buf.data(), max_written), max_decoded, max_consumed));
    EXPECT_EQ(max_consumed, 836U);
    EXPECT_EQ(max_decoded.hdr, max_hdr);
    EXPECT_EQ(max_decoded.unit_ids, max_ids);

    // 3. Batch framing round-trip.
    std::array<LockstepCommandView, 2> batch = {{
        {max_hdr, max_ids},
        {CommandHeader{9999U, 1U, CommandOpcode::Surrender, 0U, 0U, 0U, 0, 0, 0, 0, 0U, 0U}, {}},
    }};
    const size_t batch_bytes = LockstepWireCodec::SerializeBatch(batch, buf);
    ASSERT_EQ(batch_bytes, 2U + 836U + 36U);

    std::vector<OwnedLockstepCommand> decoded_batch;
    ASSERT_TRUE(LockstepWireCodec::DeserializeBatch(
        std::span<const uint8_t>(buf.data(), batch_bytes), decoded_batch));
    ASSERT_EQ(decoded_batch.size(), 2U);
    EXPECT_EQ(decoded_batch[0].unit_ids.size(), 200U);
    EXPECT_EQ(decoded_batch[1].hdr.opcode, CommandOpcode::Surrender);

    // 4. Adversarial wire rejection: sel_count = 201, invalid opcode 28, and truncated payload.
    std::vector<uint32_t> over_ids(201U, 1U);
    CommandHeader over_hdr = max_hdr;
    over_hdr.sel_count = 201U;
    EXPECT_EQ(LockstepWireCodec::SerializeCommand({over_hdr, over_ids}, buf), 0U);

    // Corrupt opcode byte on wire to 28 -> must reject.
    buf[5] = 28U;
    EXPECT_FALSE(LockstepWireCodec::DeserializeCommand(
        std::span<const uint8_t>(buf.data(), max_written), max_decoded, max_consumed));

    // Re-serialize valid max_hdr and truncate by 1 byte -> must reject.
    ASSERT_EQ(LockstepWireCodec::SerializeCommand({max_hdr, max_ids}, buf), 836U);
    EXPECT_FALSE(LockstepWireCodec::DeserializeCommand(
        std::span<const uint8_t>(buf.data(), 835U), max_decoded, max_consumed));

    // Corrupt sel_count LE bytes to 201 -> must reject.
    buf[32] = 201U;
    buf[33] = 0U;
    EXPECT_FALSE(LockstepWireCodec::DeserializeCommand(
        std::span<const uint8_t>(buf.data(), 1024U), max_decoded, max_consumed));
}

}  // namespace
}  // namespace iron_horizon::sim
