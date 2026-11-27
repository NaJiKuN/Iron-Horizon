/*
 * Vendored xxHash (XXH32 / XXH64) — Clean C11 Implementation for core_sim_third_party
 * Exact Cyan4973 xxHash specification, portable endian-safe Little-Endian loads.
 */
#include "xxhash.h"

#include <stdlib.h>
#include <string.h>

static const uint32_t XXH_PRIME32_1 = 0x9E3779B1U;
static const uint32_t XXH_PRIME32_2 = 0x85EBCA77U;
static const uint32_t XXH_PRIME32_3 = 0xC2B2AE3DU;
static const uint32_t XXH_PRIME32_4 = 0x27D4EB2FU;
static const uint32_t XXH_PRIME32_5 = 0x165667B1U;

static const uint64_t XXH_PRIME64_1 = 0x9E3779B185EBCA87ULL;
static const uint64_t XXH_PRIME64_2 = 0xC2B2AE3D27D4EB4FULL;
static const uint64_t XXH_PRIME64_3 = 0x165667B19E3779F9ULL;
static const uint64_t XXH_PRIME64_4 = 0x85EBCA77C2B2AE63ULL;
static const uint64_t XXH_PRIME64_5 = 0x27D4EB2F165667C5ULL;

static uint32_t xxh_rotl32(uint32_t x, unsigned r) {
    return (x << r) | (x >> (32U - r));
}

static uint64_t xxh_rotl64(uint64_t x, unsigned r) {
    return (x << r) | (x >> (64U - r));
}

static uint32_t xxh_readLE32(const uint8_t* ptr) {
    return ((uint32_t)ptr[0]) |
           ((uint32_t)ptr[1] << 8U) |
           ((uint32_t)ptr[2] << 16U) |
           ((uint32_t)ptr[3] << 24U);
}

static uint64_t xxh_readLE64(const uint8_t* ptr) {
    return ((uint64_t)ptr[0]) |
           ((uint64_t)ptr[1] << 8U) |
           ((uint64_t)ptr[2] << 16U) |
           ((uint64_t)ptr[3] << 24U) |
           ((uint64_t)ptr[4] << 32U) |
           ((uint64_t)ptr[5] << 40U) |
           ((uint64_t)ptr[6] << 48U) |
           ((uint64_t)ptr[7] << 56U);
}

static uint32_t xxh32_round(uint32_t acc, uint32_t input) {
    acc += input * XXH_PRIME32_2;
    acc = xxh_rotl32(acc, 13U);
    acc *= XXH_PRIME32_1;
    return acc;
}

static uint32_t xxh32_avalanche(uint32_t h32) {
    h32 ^= h32 >> 15U;
    h32 *= XXH_PRIME32_2;
    h32 ^= h32 >> 13U;
    h32 *= XXH_PRIME32_3;
    h32 ^= h32 >> 16U;
    return h32;
}

static uint32_t xxh32_finalize(uint32_t h32, const uint8_t* ptr, size_t len) {
    while (len >= 4U) {
        h32 += xxh_readLE32(ptr) * XXH_PRIME32_3;
        h32 = xxh_rotl32(h32, 17U) * XXH_PRIME32_4;
        ptr += 4;
        len -= 4U;
    }
    while (len > 0U) {
        h32 += ((uint32_t)(*ptr)) * XXH_PRIME32_5;
        h32 = xxh_rotl32(h32, 11U) * XXH_PRIME32_1;
        ptr += 1;
        len -= 1U;
    }
    return xxh32_avalanche(h32);
}

static uint64_t xxh64_round(uint64_t acc, uint64_t input) {
    acc += input * XXH_PRIME64_2;
    acc = xxh_rotl64(acc, 31U);
    acc *= XXH_PRIME64_1;
    return acc;
}

static uint64_t xxh64_mergeRound(uint64_t acc, uint64_t val) {
    val = xxh64_round(0ULL, val);
    acc ^= val;
    acc = acc * XXH_PRIME64_1 + XXH_PRIME64_4;
    return acc;
}

static uint64_t xxh64_avalanche(uint64_t h64) {
    h64 ^= h64 >> 33U;
    h64 *= XXH_PRIME64_2;
    h64 ^= h64 >> 29U;
    h64 *= XXH_PRIME64_3;
    h64 ^= h64 >> 32U;
    return h64;
}

static uint64_t xxh64_finalize(uint64_t h64, const uint8_t* ptr, size_t len) {
    while (len >= 8U) {
        uint64_t const k1 = xxh64_round(0ULL, xxh_readLE64(ptr));
        h64 ^= k1;
        h64 = xxh_rotl64(h64, 27U) * XXH_PRIME64_1 + XXH_PRIME64_4;
        ptr += 8;
        len -= 8U;
    }
    if (len >= 4U) {
        h64 ^= ((uint64_t)xxh_readLE32(ptr)) * XXH_PRIME64_1;
        h64 = xxh_rotl64(h64, 23U) * XXH_PRIME64_2 + XXH_PRIME64_3;
        ptr += 4;
        len -= 4U;
    }
    while (len > 0U) {
        h64 ^= ((uint64_t)(*ptr)) * XXH_PRIME64_5;
        h64 = xxh_rotl64(h64, 11U) * XXH_PRIME64_1;
        ptr += 1;
        len -= 1U;
    }
    return xxh64_avalanche(h64);
}

unsigned XXH_versionNumber(void) {
    return XXH_VERSION_NUMBER;
}

XXH32_hash_t XXH32(const void* input, size_t len, XXH32_hash_t seed) {
    const uint8_t* p = (const uint8_t*)input;
    const uint8_t* const bEnd = p + len;
    uint32_t h32;

    if (len >= 16U) {
        const uint8_t* const limit = bEnd - 16;
        uint32_t v1 = seed + XXH_PRIME32_1 + XXH_PRIME32_2;
        uint32_t v2 = seed + XXH_PRIME32_2;
        uint32_t v3 = seed + 0U;
        uint32_t v4 = seed - XXH_PRIME32_1;

        do {
            v1 = xxh32_round(v1, xxh_readLE32(p));
            p += 4;
            v2 = xxh32_round(v2, xxh_readLE32(p));
            p += 4;
            v3 = xxh32_round(v3, xxh_readLE32(p));
            p += 4;
            v4 = xxh32_round(v4, xxh_readLE32(p));
            p += 4;
        } while (p <= limit);

        h32 = xxh_rotl32(v1, 1U) + xxh_rotl32(v2, 7U) + xxh_rotl32(v3, 12U) + xxh_rotl32(v4, 18U);
    } else {
        h32 = seed + XXH_PRIME32_5;
    }

    h32 += (uint32_t)len;
    return xxh32_finalize(h32, p, (size_t)(bEnd - p));
}

XXH64_hash_t XXH64(const void* input, size_t len, XXH64_hash_t seed) {
    const uint8_t* p = (const uint8_t*)input;
    const uint8_t* const bEnd = p + len;
    uint64_t h64;

    if (len >= 32U) {
        const uint8_t* const limit = bEnd - 32;
        uint64_t v1 = seed + XXH_PRIME64_1 + XXH_PRIME64_2;
        uint64_t v2 = seed + XXH_PRIME64_2;
        uint64_t v3 = seed + 0ULL;
        uint64_t v4 = seed - XXH_PRIME64_1;

        do {
            v1 = xxh64_round(v1, xxh_readLE64(p));
            p += 8;
            v2 = xxh64_round(v2, xxh_readLE64(p));
            p += 8;
            v3 = xxh64_round(v3, xxh_readLE64(p));
            p += 8;
            v4 = xxh64_round(v4, xxh_readLE64(p));
            p += 8;
        } while (p <= limit);

        h64 = xxh_rotl64(v1, 1U) + xxh_rotl64(v2, 7U) + xxh_rotl64(v3, 12U) + xxh_rotl64(v4, 18U);
        h64 = xxh64_mergeRound(h64, v1);
        h64 = xxh64_mergeRound(h64, v2);
        h64 = xxh64_mergeRound(h64, v3);
        h64 = xxh64_mergeRound(h64, v4);
    } else {
        h64 = seed + XXH_PRIME64_5;
    }

    h64 += (uint64_t)len;
    return xxh64_finalize(h64, p, (size_t)(bEnd - p));
}

XXH32_state_t* XXH32_createState(void) {
    return (XXH32_state_t*)malloc(sizeof(XXH32_state_t));
}

XXH_errorcode XXH32_freeState(XXH32_state_t* statePtr) {
    free(statePtr);
    return XXH_OK;
}

void XXH32_copyState(XXH32_state_t* dst_state, const XXH32_state_t* src_state) {
    memcpy(dst_state, src_state, sizeof(XXH32_state_t));
}

XXH_errorcode XXH32_reset(XXH32_state_t* statePtr, XXH32_hash_t seed) {
    if (statePtr == NULL) {
        return XXH_ERROR;
    }
    memset(statePtr, 0, sizeof(*statePtr));
    statePtr->v[0] = seed + XXH_PRIME32_1 + XXH_PRIME32_2;
    statePtr->v[1] = seed + XXH_PRIME32_2;
    statePtr->v[2] = seed + 0U;
    statePtr->v[3] = seed - XXH_PRIME32_1;
    return XXH_OK;
}

XXH_errorcode XXH32_update(XXH32_state_t* state, const void* input, size_t len) {
    if (state == NULL) {
        return XXH_ERROR;
    }
    if (input == NULL) {
        return len == 0U ? XXH_OK : XXH_ERROR;
    }
    const uint8_t* p = (const uint8_t*)input;
    const uint8_t* const bEnd = p + len;

    state->total_len_32 += (uint32_t)len;
    state->large_len |= (uint32_t)((len >= 16U) | (state->total_len_32 >= 16U));

    if (state->memsize + len < 16U) {
        memcpy((uint8_t*)state->mem32 + state->memsize, input, len);
        state->memsize += (uint32_t)len;
        return XXH_OK;
    }

    if (state->memsize > 0U) {
        memcpy((uint8_t*)state->mem32 + state->memsize, input, 16U - state->memsize);
        const uint8_t* p32 = (const uint8_t*)state->mem32;
        state->v[0] = xxh32_round(state->v[0], xxh_readLE32(p32));
        state->v[1] = xxh32_round(state->v[1], xxh_readLE32(p32 + 4));
        state->v[2] = xxh32_round(state->v[2], xxh_readLE32(p32 + 8));
        state->v[3] = xxh32_round(state->v[3], xxh_readLE32(p32 + 12));
        p += 16U - state->memsize;
        state->memsize = 0U;
    }

    if (p <= bEnd - 16) {
        const uint8_t* const limit = bEnd - 16;
        uint32_t v1 = state->v[0];
        uint32_t v2 = state->v[1];
        uint32_t v3 = state->v[2];
        uint32_t v4 = state->v[3];
        do {
            v1 = xxh32_round(v1, xxh_readLE32(p));
            p += 4;
            v2 = xxh32_round(v2, xxh_readLE32(p));
            p += 4;
            v3 = xxh32_round(v3, xxh_readLE32(p));
            p += 4;
            v4 = xxh32_round(v4, xxh_readLE32(p));
            p += 4;
        } while (p <= limit);
        state->v[0] = v1;
        state->v[1] = v2;
        state->v[2] = v3;
        state->v[3] = v4;
    }

    if (p < bEnd) {
        memcpy(state->mem32, p, (size_t)(bEnd - p));
        state->memsize = (uint32_t)(bEnd - p);
    }

    return XXH_OK;
}

XXH32_hash_t XXH32_digest(const XXH32_state_t* state) {
    uint32_t h32;
    if (state->large_len) {
        h32 = xxh_rotl32(state->v[0], 1U) + xxh_rotl32(state->v[1], 7U) +
              xxh_rotl32(state->v[2], 12U) + xxh_rotl32(state->v[3], 18U);
    } else {
        h32 = state->v[2] + XXH_PRIME32_5;
    }
    h32 += state->total_len_32;
    return xxh32_finalize(h32, (const uint8_t*)state->mem32, state->memsize);
}

XXH64_state_t* XXH64_createState(void) {
    return (XXH64_state_t*)malloc(sizeof(XXH64_state_t));
}

XXH_errorcode XXH64_freeState(XXH64_state_t* statePtr) {
    free(statePtr);
    return XXH_OK;
}

void XXH64_copyState(XXH64_state_t* dst_state, const XXH64_state_t* src_state) {
    memcpy(dst_state, src_state, sizeof(XXH64_state_t));
}

XXH_errorcode XXH64_reset(XXH64_state_t* statePtr, XXH64_hash_t seed) {
    if (statePtr == NULL) {
        return XXH_ERROR;
    }
    memset(statePtr, 0, sizeof(*statePtr));
    statePtr->v[0] = seed + XXH_PRIME64_1 + XXH_PRIME64_2;
    statePtr->v[1] = seed + XXH_PRIME64_2;
    statePtr->v[2] = seed + 0ULL;
    statePtr->v[3] = seed - XXH_PRIME64_1;
    return XXH_OK;
}

XXH_errorcode XXH64_update(XXH64_state_t* state, const void* input, size_t len) {
    if (state == NULL) {
        return XXH_ERROR;
    }
    if (input == NULL) {
        return len == 0U ? XXH_OK : XXH_ERROR;
    }
    const uint8_t* p = (const uint8_t*)input;
    const uint8_t* const bEnd = p + len;

    state->total_len += (uint64_t)len;

    if (state->memsize + len < 32U) {
        memcpy((uint8_t*)state->mem64 + state->memsize, input, len);
        state->memsize += (uint32_t)len;
        return XXH_OK;
    }

    if (state->memsize > 0U) {
        memcpy((uint8_t*)state->mem64 + state->memsize, input, 32U - state->memsize);
        const uint8_t* p64 = (const uint8_t*)state->mem64;
        state->v[0] = xxh64_round(state->v[0], xxh_readLE64(p64));
        state->v[1] = xxh64_round(state->v[1], xxh_readLE64(p64 + 8));
        state->v[2] = xxh64_round(state->v[2], xxh_readLE64(p64 + 16));
        state->v[3] = xxh64_round(state->v[3], xxh_readLE64(p64 + 24));
        p += 32U - state->memsize;
        state->memsize = 0U;
    }

    if (p + 32 <= bEnd) {
        const uint8_t* const limit = bEnd - 32;
        uint64_t v1 = state->v[0];
        uint64_t v2 = state->v[1];
        uint64_t v3 = state->v[2];
        uint64_t v4 = state->v[3];
        do {
            v1 = xxh64_round(v1, xxh_readLE64(p));
            p += 8;
            v2 = xxh64_round(v2, xxh_readLE64(p));
            p += 8;
            v3 = xxh64_round(v3, xxh_readLE64(p));
            p += 8;
            v4 = xxh64_round(v4, xxh_readLE64(p));
            p += 8;
        } while (p <= limit);
        state->v[0] = v1;
        state->v[1] = v2;
        state->v[2] = v3;
        state->v[3] = v4;
    }

    if (p < bEnd) {
        memcpy(state->mem64, p, (size_t)(bEnd - p));
        state->memsize = (uint32_t)(bEnd - p);
    }

    return XXH_OK;
}

XXH64_hash_t XXH64_digest(const XXH64_state_t* state) {
    uint64_t h64;
    if (state->total_len >= 32ULL) {
        uint64_t const v1 = state->v[0];
        uint64_t const v2 = state->v[1];
        uint64_t const v3 = state->v[2];
        uint64_t const v4 = state->v[3];
        h64 = xxh_rotl64(v1, 1U) + xxh_rotl64(v2, 7U) + xxh_rotl64(v3, 12U) + xxh_rotl64(v4, 18U);
        h64 = xxh64_mergeRound(h64, v1);
        h64 = xxh64_mergeRound(h64, v2);
        h64 = xxh64_mergeRound(h64, v3);
        h64 = xxh64_mergeRound(h64, v4);
    } else {
        h64 = state->v[2] + XXH_PRIME64_5;
    }
    h64 += state->total_len;
    return xxh64_finalize(h64, (const uint8_t*)state->mem64, state->memsize);
}

void XXH32_canonicalFromHash(XXH32_canonical_t* dst, XXH32_hash_t hash) {
    dst->digest[0] = (unsigned char)((hash >> 24U) & 0xFFU);
    dst->digest[1] = (unsigned char)((hash >> 16U) & 0xFFU);
    dst->digest[2] = (unsigned char)((hash >> 8U) & 0xFFU);
    dst->digest[3] = (unsigned char)(hash & 0xFFU);
}

XXH32_hash_t XXH32_hashFromCanonical(const XXH32_canonical_t* src) {
    return ((XXH32_hash_t)src->digest[0] << 24U) |
           ((XXH32_hash_t)src->digest[1] << 16U) |
           ((XXH32_hash_t)src->digest[2] << 8U) |
           ((XXH32_hash_t)src->digest[3]);
}

void XXH64_canonicalFromHash(XXH64_canonical_t* dst, XXH64_hash_t hash) {
    dst->digest[0] = (unsigned char)((hash >> 56U) & 0xFFU);
    dst->digest[1] = (unsigned char)((hash >> 48U) & 0xFFU);
    dst->digest[2] = (unsigned char)((hash >> 40U) & 0xFFU);
    dst->digest[3] = (unsigned char)((hash >> 32U) & 0xFFU);
    dst->digest[4] = (unsigned char)((hash >> 24U) & 0xFFU);
    dst->digest[5] = (unsigned char)((hash >> 16U) & 0xFFU);
    dst->digest[6] = (unsigned char)((hash >> 8U) & 0xFFU);
    dst->digest[7] = (unsigned char)(hash & 0xFFU);
}

XXH64_hash_t XXH64_hashFromCanonical(const XXH64_canonical_t* src) {
    return ((XXH64_hash_t)src->digest[0] << 56U) |
           ((XXH64_hash_t)src->digest[1] << 48U) |
           ((XXH64_hash_t)src->digest[2] << 40U) |
           ((XXH64_hash_t)src->digest[3] << 32U) |
           ((XXH64_hash_t)src->digest[4] << 24U) |
           ((XXH64_hash_t)src->digest[5] << 16U) |
           ((XXH64_hash_t)src->digest[6] << 8U) |
           ((XXH64_hash_t)src->digest[7]);
}
