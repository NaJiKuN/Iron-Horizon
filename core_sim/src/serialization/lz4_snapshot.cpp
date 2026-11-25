#include "iron_horizon/serialization/lz4_snapshot.hpp"

#include <algorithm>
#include <limits>

#include "iron_horizon/serialization/split_sub_hasher.hpp"
#include "lz4.h"

namespace iron_horizon::sim {

namespace {

constexpr uint64_t kSnapshotChecksumSeed = 0x49485A4E534E4150ULL;

inline void PutU32LE(uint8_t* p, uint32_t v) noexcept {
    p[0] = static_cast<uint8_t>(v & 0xFFU);
    p[1] = static_cast<uint8_t>((v >> 8) & 0xFFU);
    p[2] = static_cast<uint8_t>((v >> 16) & 0xFFU);
    p[3] = static_cast<uint8_t>((v >> 24) & 0xFFU);
}

inline void PutU64LE(uint8_t* p, uint64_t v) noexcept {
    for (int i = 0; i < 8; ++i) {
        p[i] = static_cast<uint8_t>((v >> (i * 8)) & 0xFFU);
    }
}

inline uint32_t GetU32LE(const uint8_t* p) noexcept {
    return static_cast<uint32_t>(p[0]) | (static_cast<uint32_t>(p[1]) << 8) |
           (static_cast<uint32_t>(p[2]) << 16) | (static_cast<uint32_t>(p[3]) << 24);
}

inline uint64_t GetU64LE(const uint8_t* p) noexcept {
    uint64_t out = 0ULL;
    for (int i = 0; i < 8; ++i) {
        out |= static_cast<uint64_t>(p[i]) << (i * 8);
    }
    return out;
}

}  // namespace

void BinaryWriter::WriteU16(uint16_t v) noexcept {
    buf_.push_back(static_cast<uint8_t>(v & 0xFFU));
    buf_.push_back(static_cast<uint8_t>((v >> 8) & 0xFFU));
}

void BinaryWriter::WriteI16(int16_t v) noexcept {
    WriteU16(static_cast<uint16_t>(v));
}

void BinaryWriter::WriteU32(uint32_t v) noexcept {
    buf_.push_back(static_cast<uint8_t>(v & 0xFFU));
    buf_.push_back(static_cast<uint8_t>((v >> 8) & 0xFFU));
    buf_.push_back(static_cast<uint8_t>((v >> 16) & 0xFFU));
    buf_.push_back(static_cast<uint8_t>((v >> 24) & 0xFFU));
}

void BinaryWriter::WriteI32(int32_t v) noexcept {
    WriteU32(static_cast<uint32_t>(v));
}

void BinaryWriter::WriteU64(uint64_t v) noexcept {
    for (int i = 0; i < 8; ++i) {
        buf_.push_back(static_cast<uint8_t>((v >> (i * 8)) & 0xFFU));
    }
}

void BinaryWriter::WriteI64(int64_t v) noexcept {
    WriteU64(static_cast<uint64_t>(v));
}

void BinaryWriter::WriteBytes(std::span<const uint8_t> src) noexcept {
    buf_.insert(buf_.end(), src.begin(), src.end());
}

bool BinaryReader::ReadU8(uint8_t& out) noexcept {
    if (Remaining() < 1U) {
        return false;
    }
    out = src_[pos_++];
    return true;
}

bool BinaryReader::ReadU16(uint16_t& out) noexcept {
    if (Remaining() < 2U) {
        return false;
    }
    out = static_cast<uint16_t>(static_cast<uint16_t>(src_[pos_]) |
                                (static_cast<uint16_t>(src_[pos_ + 1U]) << 8));
    pos_ += 2U;
    return true;
}

bool BinaryReader::ReadI16(int16_t& out) noexcept {
    uint16_t u = 0U;
    if (!ReadU16(u)) {
        return false;
    }
    out = static_cast<int16_t>(u);
    return true;
}

bool BinaryReader::ReadU32(uint32_t& out) noexcept {
    if (Remaining() < 4U) {
        return false;
    }
    out = GetU32LE(src_.data() + pos_);
    pos_ += 4U;
    return true;
}

bool BinaryReader::ReadI32(int32_t& out) noexcept {
    uint32_t u = 0U;
    if (!ReadU32(u)) {
        return false;
    }
    out = static_cast<int32_t>(u);
    return true;
}

bool BinaryReader::ReadU64(uint64_t& out) noexcept {
    if (Remaining() < 8U) {
        return false;
    }
    out = GetU64LE(src_.data() + pos_);
    pos_ += 8U;
    return true;
}

bool BinaryReader::ReadI64(int64_t& out) noexcept {
    uint64_t u = 0ULL;
    if (!ReadU64(u)) {
        return false;
    }
    out = static_cast<int64_t>(u);
    return true;
}

bool BinaryReader::ReadBytes(std::span<uint8_t> dst) noexcept {
    if (Remaining() < dst.size()) {
        return false;
    }
    std::copy_n(src_.data() + pos_, dst.size(), dst.data());
    pos_ += dst.size();
    return true;
}

size_t Lz4Snapshot::MaxCompressedSize(size_t uncompressed_size) noexcept {
    if (uncompressed_size > kMaxUncompressedBytes) {
        return 0U;
    }
    const int bound = LZ4_compressBound(static_cast<int>(uncompressed_size));
    if (bound <= 0) {
        return 0U;
    }
    return kHeaderSize + static_cast<size_t>(bound);
}

size_t Lz4Snapshot::Compress(std::span<const uint8_t> raw_payload,
                             std::span<uint8_t> dst) noexcept {
    if (raw_payload.empty() || raw_payload.size() > kMaxUncompressedBytes) {
        return 0U;
    }
    if (dst.size() <= kHeaderSize) {
        return 0U;
    }

    const size_t dst_cap = dst.size() - kHeaderSize;
    const int max_dst =
        dst_cap > static_cast<size_t>(std::numeric_limits<int>::max())
            ? std::numeric_limits<int>::max()
            : static_cast<int>(dst_cap);

    const int compressed = LZ4_compress_default(
        reinterpret_cast<const char*>(raw_payload.data()),
        reinterpret_cast<char*>(dst.data() + kHeaderSize),
        static_cast<int>(raw_payload.size()), max_dst);
    if (compressed <= 0) {
        return 0U;
    }

    const uint64_t checksum = SplitSubHasher::HashBytes(raw_payload, kSnapshotChecksumSeed);
    PutU32LE(dst.data() + 0, kMagic);
    PutU32LE(dst.data() + 4, kFormatVersion);
    PutU32LE(dst.data() + 8, static_cast<uint32_t>(raw_payload.size()));
    PutU32LE(dst.data() + 12, static_cast<uint32_t>(compressed));
    PutU64LE(dst.data() + 16, checksum);

    return kHeaderSize + static_cast<size_t>(compressed);
}

bool Lz4Snapshot::Decompress(std::span<const uint8_t> framed_src,
                             std::vector<uint8_t>& out_payload) noexcept {
    out_payload.clear();
    if (framed_src.size() < kHeaderSize) {
        return false;
    }

    const uint32_t magic = GetU32LE(framed_src.data() + 0);
    const uint32_t version = GetU32LE(framed_src.data() + 4);
    const uint32_t raw_size = GetU32LE(framed_src.data() + 8);
    const uint32_t comp_size = GetU32LE(framed_src.data() + 12);
    const uint64_t expected_checksum = GetU64LE(framed_src.data() + 16);

    if (magic != kMagic || version != kFormatVersion || raw_size == 0U ||
        raw_size > kMaxUncompressedBytes || comp_size == 0U) {
        return false;
    }
    if (framed_src.size() < kHeaderSize + static_cast<size_t>(comp_size)) {
        return false;
    }

    out_payload.resize(raw_size);
    const int decoded = LZ4_decompress_safe(
        reinterpret_cast<const char*>(framed_src.data() + kHeaderSize),
        reinterpret_cast<char*>(out_payload.data()),
        static_cast<int>(comp_size), static_cast<int>(raw_size));
    if (decoded < 0 || static_cast<uint32_t>(decoded) != raw_size) {
        out_payload.clear();
        return false;
    }

    const uint64_t actual_checksum = SplitSubHasher::HashBytes(out_payload, kSnapshotChecksumSeed);
    if (actual_checksum != expected_checksum) {
        out_payload.clear();
        return false;
    }
    return true;
}

}  // namespace iron_horizon::sim
