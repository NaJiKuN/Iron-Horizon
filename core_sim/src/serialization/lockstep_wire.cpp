#include "iron_horizon/serialization/lockstep_wire.hpp"

namespace iron_horizon::sim {

namespace {

inline void WriteU16LE(uint8_t* p, uint16_t v) noexcept {
    p[0] = static_cast<uint8_t>(v & 0xFFU);
    p[1] = static_cast<uint8_t>((v >> 8) & 0xFFU);
}

inline void WriteU32LE(uint8_t* p, uint32_t v) noexcept {
    p[0] = static_cast<uint8_t>(v & 0xFFU);
    p[1] = static_cast<uint8_t>((v >> 8) & 0xFFU);
    p[2] = static_cast<uint8_t>((v >> 16) & 0xFFU);
    p[3] = static_cast<uint8_t>((v >> 24) & 0xFFU);
}

inline void WriteI32LE(uint8_t* p, int32_t v) noexcept {
    WriteU32LE(p, static_cast<uint32_t>(v));
}

inline uint16_t ReadU16LE(const uint8_t* p) noexcept {
    return static_cast<uint16_t>(static_cast<uint16_t>(p[0]) |
                                 (static_cast<uint16_t>(p[1]) << 8));
}

inline uint32_t ReadU32LE(const uint8_t* p) noexcept {
    return static_cast<uint32_t>(p[0]) | (static_cast<uint32_t>(p[1]) << 8) |
           (static_cast<uint32_t>(p[2]) << 16) | (static_cast<uint32_t>(p[3]) << 24);
}

inline int32_t ReadI32LE(const uint8_t* p) noexcept {
    return static_cast<int32_t>(ReadU32LE(p));
}

}  // namespace

size_t LockstepWireCodec::SerializeCommand(const LockstepCommandView& cmd,
                                           std::span<uint8_t> dst) noexcept {
    const uint8_t raw_op = static_cast<uint8_t>(cmd.hdr.opcode);
    if (!IsValidOpcode(raw_op)) {
        return 0U;
    }
    if (cmd.unit_ids.size() > kMaxCommandSelection) {
        return 0U;
    }
    const uint16_t sel_count = static_cast<uint16_t>(cmd.unit_ids.size());
    if (cmd.hdr.sel_count != 0U && cmd.hdr.sel_count != sel_count) {
        return 0U;
    }

    const size_t total = SerializedCommandSize(sel_count);
    if (dst.size() < total) {
        return 0U;
    }

    uint8_t* p = dst.data();
    WriteU32LE(p + 0, cmd.hdr.turn_id);
    p[4] = cmd.hdr.player_slot;
    p[5] = raw_op;
    WriteU16LE(p + 6, cmd.hdr.flags);
    WriteU32LE(p + 8, cmd.hdr.primary_id);
    WriteU32LE(p + 12, cmd.hdr.target_entity_id);
    WriteI32LE(p + 16, cmd.hdr.target_x_cm);
    WriteI32LE(p + 20, cmd.hdr.target_y_cm);
    WriteI32LE(p + 24, cmd.hdr.aux_x_cm);
    WriteI32LE(p + 28, cmd.hdr.aux_y_cm);
    WriteU16LE(p + 32, sel_count);
    WriteU16LE(p + 34, cmd.hdr.reserved);

    size_t offset = kCommandHeaderWireBytes;
    for (uint16_t i = 0; i < sel_count; ++i) {
        WriteU32LE(p + offset, cmd.unit_ids[i]);
        offset += sizeof(uint32_t);
    }
    return total;
}

bool LockstepWireCodec::DeserializeCommand(std::span<const uint8_t> src, OwnedLockstepCommand& out,
                                           size_t& bytes_read) noexcept {
    bytes_read = 0U;
    if (src.size() < kCommandHeaderWireBytes) {
        return false;
    }

    const uint8_t* p = src.data();
    const uint8_t raw_op = p[5];
    if (!IsValidOpcode(raw_op)) {
        return false;
    }

    const uint16_t sel_count = ReadU16LE(p + 32);
    if (sel_count > kMaxCommandSelection) {
        return false;
    }

    const size_t total = SerializedCommandSize(sel_count);
    if (src.size() < total) {
        return false;
    }

    out.hdr.turn_id = ReadU32LE(p + 0);
    out.hdr.player_slot = p[4];
    out.hdr.opcode = static_cast<CommandOpcode>(raw_op);
    out.hdr.flags = ReadU16LE(p + 6);
    out.hdr.primary_id = ReadU32LE(p + 8);
    out.hdr.target_entity_id = ReadU32LE(p + 12);
    out.hdr.target_x_cm = ReadI32LE(p + 16);
    out.hdr.target_y_cm = ReadI32LE(p + 20);
    out.hdr.aux_x_cm = ReadI32LE(p + 24);
    out.hdr.aux_y_cm = ReadI32LE(p + 28);
    out.hdr.sel_count = sel_count;
    out.hdr.reserved = ReadU16LE(p + 34);

    out.unit_ids.resize(sel_count);
    size_t offset = kCommandHeaderWireBytes;
    for (uint16_t i = 0; i < sel_count; ++i) {
        out.unit_ids[i] = ReadU32LE(p + offset);
        offset += sizeof(uint32_t);
    }

    bytes_read = total;
    return true;
}

size_t LockstepWireCodec::SerializeBatch(std::span<const LockstepCommandView> cmds,
                                         std::span<uint8_t> dst) noexcept {
    if (cmds.size() > 0xFFFFU || dst.size() < sizeof(uint16_t)) {
        return 0U;
    }
    WriteU16LE(dst.data(), static_cast<uint16_t>(cmds.size()));
    size_t offset = sizeof(uint16_t);
    for (const LockstepCommandView& cmd : cmds) {
        const size_t written = SerializeCommand(cmd, dst.subspan(offset));
        if (written == 0U) {
            return 0U;
        }
        offset += written;
    }
    return offset;
}

bool LockstepWireCodec::DeserializeBatch(std::span<const uint8_t> src,
                                         std::vector<OwnedLockstepCommand>& out) noexcept {
    out.clear();
    if (src.size() < sizeof(uint16_t)) {
        return false;
    }
    const uint16_t count = ReadU16LE(src.data());
    out.reserve(count);
    size_t offset = sizeof(uint16_t);
    for (uint16_t i = 0; i < count; ++i) {
        OwnedLockstepCommand cmd{};
        size_t consumed = 0U;
        if (!DeserializeCommand(src.subspan(offset), cmd, consumed)) {
            out.clear();
            return false;
        }
        offset += consumed;
        out.push_back(std::move(cmd));
    }
    return offset == src.size();
}

}  // namespace iron_horizon::sim
