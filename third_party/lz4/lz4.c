/*
 * Vendored LZ4 Block Codec — Clean C11 Implementation for core_sim_third_party
 * Implements the canonical LZ4 Block Format (literals + 16-bit LE back-references).
 * Strict bounds checks, zero heap allocations, endian-independent, UB-free.
 */
#include "lz4.h"

#include <string.h>

#define LZ4_HASHLOG      12U
#define LZ4_HASHTABLE_SZ (1U << LZ4_HASHLOG)
#define LZ4_MINMATCH     4
#define LZ4_LASTLITERALS 5
#define LZ4_MFLIMIT      12
#define LZ4_MAX_DISTANCE 65535

static uint32_t lz4_read32(const uint8_t* p) {
    uint32_t v;
    memcpy(&v, p, sizeof(v));
    return v;
}

static uint32_t lz4_hash4(uint32_t seq) {
    return (seq * 2654435761U) >> (32U - LZ4_HASHLOG);
}

static uint16_t lz4_readLE16(const uint8_t* p) {
    return (uint16_t)(((uint16_t)p[0]) | ((uint16_t)p[1] << 8U));
}

static void lz4_writeLE16(uint8_t* p, uint16_t v) {
    p[0] = (uint8_t)(v & 0xFFU);
    p[1] = (uint8_t)((v >> 8U) & 0xFFU);
}

int LZ4_versionNumber(void) {
    return LZ4_VERSION_NUMBER;
}

int LZ4_compressBound(int inputSize) {
    if (inputSize < 0 || inputSize > LZ4_MAX_INPUT_SIZE) {
        return 0;
    }
    return LZ4_COMPRESSBOUND(inputSize);
}

static int lz4_write_length_ext(uint8_t** op, uint8_t* oend, size_t extra) {
    while (extra >= 255U) {
        if (*op >= oend) {
            return 0;
        }
        *(*op)++ = 255U;
        extra -= 255U;
    }
    if (*op >= oend) {
        return 0;
    }
    *(*op)++ = (uint8_t)extra;
    return 1;
}

int LZ4_compress_default(const char* src, char* dst, int srcSize, int dstCapacity) {
    if (srcSize < 0 || srcSize > LZ4_MAX_INPUT_SIZE || dstCapacity < 0) {
        return 0;
    }
    if (srcSize == 0) {
        return 0;
    }
    if (src == NULL || dst == NULL) {
        return 0;
    }

    const uint8_t* const ibase = (const uint8_t*)src;
    const uint8_t* const iend = ibase + srcSize;
    const uint8_t* const mflimit = (srcSize >= LZ4_MFLIMIT) ? (iend - LZ4_MFLIMIT) : ibase;
    const uint8_t* const matchlimit = (srcSize >= LZ4_LASTLITERALS) ? (iend - LZ4_LASTLITERALS) : ibase;

    uint8_t* op = (uint8_t*)dst;
    uint8_t* const oend = op + dstCapacity;

    /* Stack-allocated 16 KB hash table storing offsets relative to ibase (0xFFFFFFFF = empty) */
    uint32_t hash_table[LZ4_HASHTABLE_SZ];
    memset(hash_table, 0xFF, sizeof(hash_table));

    const uint8_t* ip = ibase;
    const uint8_t* anchor = ibase;

    if (srcSize >= LZ4_MFLIMIT) {
        /* Prime first hash entry */
        hash_table[lz4_hash4(lz4_read32(ip))] = 0U;
        ip++;

        while (ip <= mflimit) {
            uint32_t const seq = lz4_read32(ip);
            uint32_t const h = lz4_hash4(seq);
            uint32_t const ref_off = hash_table[h];
            uint32_t const cur_off = (uint32_t)(ip - ibase);
            hash_table[h] = cur_off;

            if (ref_off == 0xFFFFFFFFU || (cur_off - ref_off) > (uint32_t)LZ4_MAX_DISTANCE) {
                ip++;
                continue;
            }

            const uint8_t* ref = ibase + ref_off;
            if (lz4_read32(ref) != seq) {
                ip++;
                continue;
            }

            /* Extend match backwards if possible (for better compression ratio) */
            while (ip > anchor && ref > ibase && ip[-1] == ref[-1]) {
                ip--;
                ref--;
            }

            /* Emit token + literals */
            size_t const lit_len = (size_t)(ip - anchor);
            if (op >= oend) {
                return 0;
            }
            uint8_t* const token = op++;

            if (lit_len >= 15U) {
                *token = 0xF0U;
                if (!lz4_write_length_ext(&op, oend, lit_len - 15U)) {
                    return 0;
                }
            } else {
                *token = (uint8_t)(lit_len << 4U);
            }

            if ((size_t)(oend - op) < lit_len) {
                return 0;
            }
            if (lit_len > 0U) {
                memcpy(op, anchor, lit_len);
                op += lit_len;
            }

            /* Emit 16-bit LE match offset */
            uint16_t const offset = (uint16_t)(ip - ref);
            if ((size_t)(oend - op) < 2U) {
                return 0;
            }
            lz4_writeLE16(op, offset);
            op += 2;

            /* Extend match forwards up to matchlimit */
            ip += LZ4_MINMATCH;
            ref += LZ4_MINMATCH;
            const uint8_t* const match_start = ip;
            while (ip < matchlimit && *ip == *ref) {
                ip++;
                ref++;
            }
            size_t const match_ext = (size_t)(ip - match_start);

            if (match_ext >= 15U) {
                *token |= 0x0FU;
                if (!lz4_write_length_ext(&op, oend, match_ext - 15U)) {
                    return 0;
                }
            } else {
                *token |= (uint8_t)match_ext;
            }

            anchor = ip;

            /* Update hash table at ip - 2 if within safe range */
            if (ip <= mflimit) {
                const uint8_t* prev = ip - 2;
                hash_table[lz4_hash4(lz4_read32(prev))] = (uint32_t)(prev - ibase);
            }
        }
    }

    /* Emit final literals sequence (no match follows) */
    size_t const last_lits = (size_t)(iend - anchor);
    if (op >= oend) {
        return 0;
    }
    uint8_t* const last_token = op++;
    if (last_lits >= 15U) {
        *last_token = 0xF0U;
        if (!lz4_write_length_ext(&op, oend, last_lits - 15U)) {
            return 0;
        }
    } else {
        *last_token = (uint8_t)(last_lits << 4U);
    }

    if ((size_t)(oend - op) < last_lits) {
        return 0;
    }
    if (last_lits > 0U) {
        memcpy(op, anchor, last_lits);
        op += last_lits;
    }

    return (int)(op - (uint8_t*)dst);
}

int LZ4_decompress_safe(const char* src, char* dst, int compressedSize, int dstCapacity) {
    if (compressedSize < 0 || dstCapacity < 0) {
        return -1;
    }
    if (compressedSize == 0) {
        return 0;
    }
    if (src == NULL || dst == NULL) {
        return -1;
    }

    const uint8_t* ip = (const uint8_t*)src;
    const uint8_t* const iend = ip + compressedSize;
    uint8_t* op = (uint8_t*)dst;
    uint8_t* const obase = op;
    uint8_t* const oend = op + dstCapacity;

    while (ip < iend) {
        uint8_t const token = *ip++;

        /* Decode literal length */
        size_t lit_len = (size_t)(token >> 4U);
        if (lit_len == 15U) {
            uint8_t s;
            do {
                if (ip >= iend) {
                    return -1;
                }
                s = *ip++;
                if (lit_len > (size_t)(oend - op)) {
                    return -1;
                }
                lit_len += s;
            } while (s == 255U);
        }

        if (lit_len > (size_t)(iend - ip) || lit_len > (size_t)(oend - op)) {
            return -1;
        }
        if (lit_len > 0U) {
            memcpy(op, ip, lit_len);
            ip += lit_len;
            op += lit_len;
        }

        /* End of block is valid immediately after literals */
        if (ip == iend) {
            break;
        }

        /* Decode 16-bit LE offset */
        if ((size_t)(iend - ip) < 2U) {
            return -1;
        }
        uint16_t const offset = lz4_readLE16(ip);
        ip += 2;

        if (offset == 0U || (size_t)offset > (size_t)(op - obase)) {
            return -1;
        }

        /* Decode match length */
        size_t match_len = (size_t)(token & 0x0FU) + LZ4_MINMATCH;
        if ((token & 0x0FU) == 15U) {
            uint8_t s;
            do {
                if (ip >= iend) {
                    return -1;
                }
                s = *ip++;
                if (match_len > (size_t)(oend - op)) {
                    return -1;
                }
                match_len += s;
            } while (s == 255U);
        }

        if (match_len > (size_t)(oend - op)) {
            return -1;
        }

        /* Copy match byte-by-byte when overlapping (e.g. RLE offset == 1), memcpy otherwise */
        const uint8_t* match = op - offset;
        if ((size_t)offset >= match_len) {
            memcpy(op, match, match_len);
            op += match_len;
        } else {
            for (size_t k = 0; k < match_len; ++k) {
                op[k] = match[k];
            }
            op += match_len;
        }
    }

    return (int)(op - obase);
}
