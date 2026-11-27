/*
 * Vendored LZ4 Block Codec — Clean C11 Implementation for core_sim_third_party
 * Standard LZ4 Block Format (RFC-compatible with Yann Collet LZ4 block specification).
 */
#ifndef IRON_HORIZON_THIRD_PARTY_LZ4_H
#define IRON_HORIZON_THIRD_PARTY_LZ4_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define LZ4_VERSION_MAJOR    1
#define LZ4_VERSION_MINOR    9
#define LZ4_VERSION_RELEASE  4
#define LZ4_VERSION_NUMBER   (LZ4_VERSION_MAJOR * 100 * 100 + LZ4_VERSION_MINOR * 100 + LZ4_VERSION_RELEASE)

#define LZ4_MAX_INPUT_SIZE   0x7E000000
#define LZ4_COMPRESSBOUND(isize) ((unsigned)(isize) > (unsigned)LZ4_MAX_INPUT_SIZE ? 0 : (isize) + ((isize) / 255) + 16)

int LZ4_versionNumber(void);
int LZ4_compressBound(int inputSize);

/*
 * Compresses 'srcSize' bytes from 'src' into 'dst' (capacity 'dstCapacity').
 * Returns compressed size in bytes, or 0 on error / insufficient output buffer.
 */
int LZ4_compress_default(const char* src, char* dst, int srcSize, int dstCapacity);

/*
 * Decompresses 'compressedSize' bytes from 'src' into 'dst' (capacity 'dstCapacity').
 * Fully bounds-checked against corrupted/malicious streams.
 * Returns number of decompressed bytes, or < 0 on corruption / buffer overflow.
 */
int LZ4_decompress_safe(const char* src, char* dst, int compressedSize, int dstCapacity);

#ifdef __cplusplus
}
#endif

#endif /* IRON_HORIZON_THIRD_PARTY_LZ4_H */
