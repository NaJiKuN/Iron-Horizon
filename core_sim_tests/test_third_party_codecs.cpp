#include <gtest/gtest.h>

#include <array>
#include <cstdint>
#include <cstring>
#include <vector>

#include "iron_horizon/math/xoshiro256ss.hpp"
#include "lz4.h"
#include "xxhash.h"

namespace iron_horizon::sim {
namespace {

TEST(ThirdPartyCodecsTest, XxHashOfficialReferenceVectorsAndStreaming) {
    // Official Cyan4973 xxHash sanity buffer generator (xxhsum / sanity_test_vectors.h):
    //   uint64_t byteGen = PRIME32_1;
    //   buf[i] = (uint8_t)(byteGen >> 56); byteGen *= PRIME64_1;
    constexpr std::size_t kSanityLen = 2243U;
    constexpr uint32_t kPrime32 = 0x9E3779B1U;
    constexpr uint64_t kPrime64 = 0x9E3779B185EBCA87ULL;
    std::vector<uint8_t> sanity(kSanityLen);
    uint64_t byte_gen = kPrime32;
    for (std::size_t i = 0; i < kSanityLen; ++i) {
        sanity[i] = static_cast<uint8_t>(byte_gen >> 56U);
        byte_gen *= kPrime64;
    }

    // Official XXH32 spec vectors
    EXPECT_EQ(XXH32(nullptr, 0U, 0U), 0x02CC5D05U);
    EXPECT_EQ(XXH32(nullptr, 0U, kPrime32), 0x36B78AE7U);
    EXPECT_EQ(XXH32("a", 1U, 0U), 0x550D7456U);
    EXPECT_EQ(XXH32("abc", 3U, 0U), 0x32D153FFU);
    EXPECT_EQ(XXH32("The quick brown fox jumps over the lazy dog", 43U, 0U), 0xE85EA4DEU);
    EXPECT_EQ(XXH32(sanity.data(), 1U, 0U), 0xCF65B03EU);
    EXPECT_EQ(XXH32(sanity.data(), 4U, 0U), 0xA4957822U);
    EXPECT_EQ(XXH32(sanity.data(), 14U, 0U), 0xB4EDF2ACU);
    EXPECT_EQ(XXH32(sanity.data(), 222U, 0U), 0xF5BDB5BEU);

    // Official XXH64 spec vectors
    EXPECT_EQ(XXH64(nullptr, 0U, 0ULL), 0xEF46DB3751D8E999ULL);
    EXPECT_EQ(XXH64(nullptr, 0U, kPrime32), 0xAC75FDA2929B17EFULL);
    EXPECT_EQ(XXH64("a", 1U, 0ULL), 0xD24EC4F1A98C6E5BULL);
    EXPECT_EQ(XXH64("abc", 3U, 0ULL), 0x44BC2CF5AD770999ULL);
    EXPECT_EQ(XXH64("The quick brown fox jumps over the lazy dog", 43U, 0ULL), 0x0B242D361FDA71BCULL);
    EXPECT_EQ(XXH64(sanity.data(), 1U, 0ULL), 0xE934A84ADB052768ULL);
    EXPECT_EQ(XXH64(sanity.data(), 4U, 0ULL), 0xE244DDBCF81E29E4ULL);
    EXPECT_EQ(XXH64(sanity.data(), 14U, 0ULL), 0xB89B3598E0BD0A0AULL);
    EXPECT_EQ(XXH64(sanity.data(), 222U, 0ULL), 0x06CC5BD930BCEC3AULL);

    // Verify streaming XXH64 matches one-shot across varied chunk sizes
    const XXH64_hash_t full_hash = XXH64(sanity.data(), sanity.size(), 0xDEADBEEFULL);
    for (const std::size_t chunk : {std::size_t{1}, std::size_t{7}, std::size_t{31}, std::size_t{32}, std::size_t{33}, std::size_t{128}}) {
        XXH64_state_t state{};
        ASSERT_EQ(XXH64_reset(&state, 0xDEADBEEFULL), XXH_OK);
        std::size_t pos = 0U;
        while (pos < sanity.size()) {
            const std::size_t take = (sanity.size() - pos < chunk) ? (sanity.size() - pos) : chunk;
            ASSERT_EQ(XXH64_update(&state, sanity.data() + pos, take), XXH_OK);
            pos += take;
        }
        EXPECT_EQ(XXH64_digest(&state), full_hash) << "Streaming mismatch for chunk=" << chunk;
    }

    // Verify canonical round-trip
    XXH64_canonical_t canon{};
    XXH64_canonicalFromHash(&canon, full_hash);
    EXPECT_EQ(XXH64_hashFromCanonical(&canon), full_hash);
}

TEST(ThirdPartyCodecsTest, Lz4BlockCodecRoundTripAndCorruptionSafety) {
    // 1. Repetitive snapshot-like payload (must compress substantially)
    std::vector<char> repetitive(131072U);
    for (std::size_t i = 0; i < repetitive.size(); ++i) {
        repetitive[i] = static_cast<char>((i % 64U < 48U) ? (i % 16U) : ((i / 64U) & 0xFFU));
    }
    const int bound = LZ4_compressBound(static_cast<int>(repetitive.size()));
    ASSERT_GT(bound, 0);
    std::vector<char> compressed(static_cast<std::size_t>(bound));
    const int comp_sz = LZ4_compress_default(
        repetitive.data(), compressed.data(), static_cast<int>(repetitive.size()), bound);
    ASSERT_GT(comp_sz, 0);
    EXPECT_LT(comp_sz, static_cast<int>(repetitive.size() / 4U));

    std::vector<char> restored(repetitive.size(), 0);
    const int decomp_sz = LZ4_decompress_safe(
        compressed.data(), restored.data(), comp_sz, static_cast<int>(restored.size()));
    ASSERT_EQ(decomp_sz, static_cast<int>(repetitive.size()));
    EXPECT_EQ(restored, repetitive);

    // 2. Small & incompressible pseudo-random payloads
    Xoshiro256ss rng(0x51A050A7ULL);
    for (const std::size_t sz : {std::size_t{1}, std::size_t{4}, std::size_t{11}, std::size_t{12}, std::size_t{65}, std::size_t{4096}}) {
        std::vector<char> src(sz);
        for (std::size_t i = 0; i < sz; ++i) {
            src[i] = static_cast<char>(rng.NextU32() & 0xFFU);
        }
        const int b = LZ4_compressBound(static_cast<int>(sz));
        std::vector<char> dst(static_cast<std::size_t>(b));
        const int c = LZ4_compress_default(src.data(), dst.data(), static_cast<int>(sz), b);
        ASSERT_GT(c, 0) << "Failed compress for sz=" << sz;
        std::vector<char> out(sz, 0);
        const int d = LZ4_decompress_safe(dst.data(), out.data(), c, static_cast<int>(sz));
        ASSERT_EQ(d, static_cast<int>(sz)) << "Failed decompress for sz=" << sz;
        EXPECT_EQ(out, src);
    }

    // 3. Corrupted streams must safely fail (< 0) without buffer overflow
    std::array<char, 64> out_buf{};
    // Token claims 15+ literals with truncated input
    const std::array<char, 2> bad_trunc = {static_cast<char>(0xF0), static_cast<char>(0xFF)};
    EXPECT_LT(LZ4_decompress_safe(bad_trunc.data(), out_buf.data(), 2, 64), 0);

    // Offset == 0 is invalid in LZ4
    const std::array<char, 4> bad_zero_off = {0x10, 'A', 0x00, 0x00};
    EXPECT_LT(LZ4_decompress_safe(bad_zero_off.data(), out_buf.data(), 4, 64), 0);

    // Offset beyond output start
    const std::array<char, 4> bad_oob_off = {0x10, 'A', 0x05, 0x00};
    EXPECT_LT(LZ4_decompress_safe(bad_oob_off.data(), out_buf.data(), 4, 64), 0);
}

} // namespace
} // namespace iron_horizon::sim
