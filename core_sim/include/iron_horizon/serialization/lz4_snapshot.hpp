#pragma once

#include <cstddef>
#include <cstdint>
#include <span>
#include <vector>

namespace iron_horizon::sim {

// Explicit Little-Endian deterministic binary writer/reader for Lz4Snapshot payloads.
class BinaryWriter {
public:
    BinaryWriter() noexcept = default;
    void Reserve(size_t bytes) noexcept { buf_.reserve(bytes); }

    void WriteU8(uint8_t v) noexcept { buf_.push_back(v); }
    void WriteU16(uint16_t v) noexcept;
    void WriteI16(int16_t v) noexcept;
    void WriteU32(uint32_t v) noexcept;
    void WriteI32(int32_t v) noexcept;
    void WriteU64(uint64_t v) noexcept;
    void WriteI64(int64_t v) noexcept;
    void WriteBytes(std::span<const uint8_t> src) noexcept;

    std::span<const uint8_t> Data() const noexcept { return buf_; }
    size_t Size() const noexcept { return buf_.size(); }

private:
    std::vector<uint8_t> buf_{};
};

class BinaryReader {
public:
    explicit BinaryReader(std::span<const uint8_t> src) noexcept : src_(src) {}

    bool ReadU8(uint8_t& out) noexcept;
    bool ReadU16(uint16_t& out) noexcept;
    bool ReadI16(int16_t& out) noexcept;
    bool ReadU32(uint32_t& out) noexcept;
    bool ReadI32(int32_t& out) noexcept;
    bool ReadU64(uint64_t& out) noexcept;
    bool ReadI64(int64_t& out) noexcept;
    bool ReadBytes(std::span<uint8_t> dst) noexcept;

    size_t Remaining() const noexcept { return src_.size() - pos_; }
    bool AtEnd() const noexcept { return pos_ == src_.size(); }

private:
    std::span<const uint8_t> src_{};
    size_t pos_{0U};
};

// Framed LZ4 snapshot container using audited vendored third_party/lz4 & third_party/xxhash.
// Wire Header (24 bytes Little-Endian):
//   [0..3]   Magic "IHZN" (0x4E5A4849 LE)
//   [4..7]   Format version (1)
//   [8..11]  Uncompressed payload size (bytes)
//   [12..15] Compressed payload size (bytes)
//   [16..23] XXHash64 checksum of uncompressed payload
class Lz4Snapshot {
public:
    static constexpr uint32_t kMagic = 0x4E5A4849U;  // "IHZN"
    static constexpr uint32_t kFormatVersion = 1U;
    static constexpr size_t kHeaderSize = 24U;
    static constexpr uint32_t kMaxUncompressedBytes = 32U * 1024U * 1024U;

    // Worst-case destination buffer size needed for Compress().
    static size_t MaxCompressedSize(size_t uncompressed_size) noexcept;

    // Compresses raw_payload into framed LZ4 snapshot inside dst.
    // Returns total bytes written (header + compressed payload), or 0 on error.
    static size_t Compress(std::span<const uint8_t> raw_payload,
                           std::span<uint8_t> dst) noexcept;

    // Validates header, decompresses LZ4 payload, and verifies XXHash64 integrity.
    static bool Decompress(std::span<const uint8_t> framed_src,
                           std::vector<uint8_t>& out_payload) noexcept;
};

}  // namespace iron_horizon::sim
