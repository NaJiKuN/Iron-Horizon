#include "iron_horizon/serialization/lockstep_wire.hpp"

#include <cstddef>
#include <cstdint>
#include <limits>
#include <span>

namespace iron_horizon::sim {

namespace {

void WriteLE16(uint8_t* p, uint16_t v) noexcept {
    p[0] = static_cast<uint8_t>((v >> 0U) & 0xFFU);
    p[1] = static_cast<uint8_t>((v >> 8U) & 0xFFU);
}

void WriteLE32(uint8_t* p, uint32_t v) noexcept {
    p[0] = static_cast<uint8_t>((v >> 0U) & 0xFFU);
    p[1] = static_cast<uint8_t>((v >> 8U) & 0xFFU);
    p[2] = static_cast<uint8_t>((v >> 16U) & 0xFFU);
    p[3] = static_cast<uint8_t>((v >> 24U) & 0xFFU);
}

void WriteLEI32(uint8_t* p, int32_t v) noexcept {
    WriteLE32(p, static_cast<uint32_t>(v));
}

uint16_t ReadLE16(const uint8_t* p) noexcept {
    return static_cast<uint16_t>(
        static_cast<uint16_t>(p[0]) |
        static_cast<uint16_t>(static_cast<uint16_t>(p[1]) << 8U));
}

uint32_t ReadLE32(const uint8_t* p) noexcept {
    return (static_cast<uint32_t>(p[0]) << 0U) |
           (static_cast<uint32_t>(p[1]) << 8U) |
           (static_cast<uint32_t>(p[2]) << 16U) |
           (static_cast<uint32_t>(p[3]) << 24U);
}

int32_t ReadLEI32(const uint8_t* p) noexcept {
    return static_cast<int32_t>(ReadLE32(p));
}

} // namespace

WireStatus SerializeCommand(const LockstepCommandView& cmd,
                            std::span<uint8_t> dst,
                            std::size_t& bytes_written) noexcept {
    bytes_written = 0U;

    const uint8_t raw_op = static_cast<uint8_t>(cmd.hdr.opcode);
    if (!IsValidCommandOpcode(raw_op)) {
        return WireStatus::InvalidOpcode;
    }
    if (cmd.hdr.sel_count > kMaxPlayerSelection || cmd.unit_ids.size() > kMaxPlayerSelection) {
        return WireStatus::SelectionCountExceeded;
    }
    if (static_cast<std::size_t>(cmd.hdr.sel_count) != cmd.unit_ids.size()) {
        return WireStatus::SelectionCountMismatch;
    }

    const std::size_t required = CommandWireSize(cmd.hdr.sel_count);
    if (dst.size() < required) {
        return WireStatus::BufferTooSmall;
    }

    uint8_t* const out = dst.data();
    WriteLE32(out + 0U, cmd.hdr.turn_id);
    out[4U] = cmd.hdr.player_slot;
    out[5U] = raw_op;
    WriteLE16(out + 6U, cmd.hdr.flags);
    WriteLE32(out + 8U, cmd.hdr.primary_id);
    WriteLE32(out + 12U, cmd.hdr.target_entity_id);
    WriteLEI32(out + 16U, cmd.hdr.target_x_cm);
    WriteLEI32(out + 20U, cmd.hdr.target_y_cm);
    WriteLEI32(out + 24U, cmd.hdr.aux_x_cm);
    WriteLEI32(out + 28U, cmd.hdr.aux_y_cm);
    WriteLE16(out + 32U, cmd.hdr.sel_count);
    WriteLE16(out + 34U, cmd.hdr.reserved);

    std::size_t offset = kCommandHeaderWireSize;
    for (const uint32_t unit_id : cmd.unit_ids) {
        WriteLE32(out + offset, unit_id);
        offset += sizeof(uint32_t);
    }

    bytes_written = required;
    return WireStatus::Ok;
}

WireStatus DeserializeCommand(std::span<const uint8_t> src,
                              CommandHeader& out_hdr,
                              std::span<uint32_t> unit_id_scratch,
                              LockstepCommandView& out_view,
                              std::size_t& bytes_consumed) noexcept {
    bytes_consumed = 0U;
    out_hdr = CommandHeader{};
    out_view = LockstepCommandView{};

    if (src.size() < kCommandHeaderWireSize) {
        return WireStatus::TruncatedPayload;
    }

    const uint8_t* const in = src.data();
    const uint8_t raw_op = in[5U];
    if (!IsValidCommandOpcode(raw_op)) {
        return WireStatus::InvalidOpcode;
    }

    const uint16_t sel_count = ReadLE16(in + 32U);
    if (sel_count > kMaxPlayerSelection) {
        return WireStatus::SelectionCountExceeded;
    }

    const std::size_t required = CommandWireSize(sel_count);
    if (src.size() < required) {
        return WireStatus::TruncatedPayload;
    }
    if (unit_id_scratch.size() < static_cast<std::size_t>(sel_count)) {
        return WireStatus::OutputCapacityExceeded;
    }

    out_hdr.turn_id = ReadLE32(in + 0U);
    out_hdr.player_slot = in[4U];
    out_hdr.opcode = static_cast<CommandOpcode>(raw_op);
    out_hdr.flags = ReadLE16(in + 6U);
    out_hdr.primary_id = ReadLE32(in + 8U);
    out_hdr.target_entity_id = ReadLE32(in + 12U);
    out_hdr.target_x_cm = ReadLEI32(in + 16U);
    out_hdr.target_y_cm = ReadLEI32(in + 20U);
    out_hdr.aux_x_cm = ReadLEI32(in + 24U);
    out_hdr.aux_y_cm = ReadLEI32(in + 28U);
    out_hdr.sel_count = sel_count;
    out_hdr.reserved = ReadLE16(in + 34U);

    std::size_t offset = kCommandHeaderWireSize;
    for (std::size_t i = 0U; i < static_cast<std::size_t>(sel_count); ++i) {
        unit_id_scratch[i] = ReadLE32(in + offset);
        offset += sizeof(uint32_t);
    }

    out_view.hdr = out_hdr;
    out_view.unit_ids = unit_id_scratch.subspan(0U, static_cast<std::size_t>(sel_count));
    bytes_consumed = required;
    return WireStatus::Ok;
}

WireStatus SerializeTurnBatch(uint32_t turn_id,
                              std::span<const LockstepCommandView> cmds,
                              std::span<uint8_t> dst,
                              std::size_t& bytes_written) noexcept {
    bytes_written = 0U;
    if (cmds.size() > static_cast<std::size_t>(std::numeric_limits<uint16_t>::max())) {
        return WireStatus::OutputCapacityExceeded;
    }
    if (dst.size() < kTurnBatchHeaderWireSize) {
        return WireStatus::BufferTooSmall;
    }

    WriteLE32(dst.data() + 0U, turn_id);
    WriteLE16(dst.data() + 4U, static_cast<uint16_t>(cmds.size()));
    WriteLE16(dst.data() + 6U, 0U);

    std::size_t cursor = kTurnBatchHeaderWireSize;
    for (const LockstepCommandView& cmd : cmds) {
        std::size_t cmd_bytes = 0U;
        const WireStatus st = SerializeCommand(cmd, dst.subspan(cursor), cmd_bytes);
        if (st != WireStatus::Ok) {
            return st;
        }
        cursor += cmd_bytes;
    }

    bytes_written = cursor;
    return WireStatus::Ok;
}

WireStatus DeserializeTurnBatch(std::span<const uint8_t> src,
                                uint32_t& out_turn_id,
                                std::span<CommandHeader> hdr_scratch,
                                std::span<uint32_t> unit_id_scratch,
                                std::span<LockstepCommandView> out_views,
                                std::size_t& out_cmd_count,
                                std::size_t& bytes_consumed) noexcept {
    out_turn_id = 0U;
    out_cmd_count = 0U;
    bytes_consumed = 0U;

    if (src.size() < kTurnBatchHeaderWireSize) {
        return WireStatus::TruncatedPayload;
    }

    out_turn_id = ReadLE32(src.data() + 0U);
    const std::size_t cmd_count = static_cast<std::size_t>(ReadLE16(src.data() + 4U));
    if (cmd_count > hdr_scratch.size() || cmd_count > out_views.size()) {
        return WireStatus::OutputCapacityExceeded;
    }

    std::size_t cursor = kTurnBatchHeaderWireSize;
    std::size_t uid_cursor = 0U;
    for (std::size_t i = 0U; i < cmd_count; ++i) {
        std::size_t consumed = 0U;
        const WireStatus st = DeserializeCommand(
            src.subspan(cursor),
            hdr_scratch[i],
            unit_id_scratch.subspan(uid_cursor),
            out_views[i],
            consumed);
        if (st != WireStatus::Ok) {
            return st;
        }
        cursor += consumed;
        uid_cursor += out_views[i].unit_ids.size();
    }

    out_cmd_count = cmd_count;
    bytes_consumed = cursor;
    return WireStatus::Ok;
}

} // namespace iron_horizon::sim
