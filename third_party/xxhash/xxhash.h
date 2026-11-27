/*
 * Vendored xxHash (XXH32 / XXH64) — Clean C11 Implementation for core_sim_third_party
 * Spec-compatible with Cyan4973 xxHash (BSD 2-Clause algorithm specification).
 * NOTE: core_sim links against core_sim_third_party and NEVER defines XXH_INLINE_ALL.
 */
#ifndef IRON_HORIZON_THIRD_PARTY_XXHASH_H
#define IRON_HORIZON_THIRD_PARTY_XXHASH_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define XXH_VERSION_MAJOR    0
#define XXH_VERSION_MINOR    8
#define XXH_VERSION_RELEASE  2
#define XXH_VERSION_NUMBER   (XXH_VERSION_MAJOR * 100 * 100 + XXH_VERSION_MINOR * 100 + XXH_VERSION_RELEASE)

typedef uint32_t XXH32_hash_t;
typedef uint64_t XXH64_hash_t;

typedef enum {
    XXH_OK = 0,
    XXH_ERROR = 1
} XXH_errorcode;

typedef struct {
    unsigned char digest[4];
} XXH32_canonical_t;

typedef struct {
    unsigned char digest[8];
} XXH64_canonical_t;

typedef struct XXH32_state_s {
    uint32_t total_len_32;
    uint32_t large_len;
    uint32_t v[4];
    uint32_t mem32[4];
    uint32_t memsize;
    uint32_t reserved;
} XXH32_state_t;

typedef struct XXH64_state_s {
    uint64_t total_len;
    uint64_t v[4];
    uint64_t mem64[4];
    uint32_t memsize;
    uint32_t reserved32;
    uint64_t reserved64;
} XXH64_state_t;

unsigned XXH_versionNumber(void);

/* One-shot hashing */
XXH32_hash_t XXH32(const void* input, size_t length, XXH32_hash_t seed);
XXH64_hash_t XXH64(const void* input, size_t length, XXH64_hash_t seed);

/* Streaming XXH32 */
XXH32_state_t* XXH32_createState(void);
XXH_errorcode  XXH32_freeState(XXH32_state_t* statePtr);
void           XXH32_copyState(XXH32_state_t* dst_state, const XXH32_state_t* src_state);
XXH_errorcode  XXH32_reset(XXH32_state_t* statePtr, XXH32_hash_t seed);
XXH_errorcode  XXH32_update(XXH32_state_t* statePtr, const void* input, size_t length);
XXH32_hash_t   XXH32_digest(const XXH32_state_t* statePtr);

/* Streaming XXH64 */
XXH64_state_t* XXH64_createState(void);
XXH_errorcode  XXH64_freeState(XXH64_state_t* statePtr);
void           XXH64_copyState(XXH64_state_t* dst_state, const XXH64_state_t* src_state);
XXH_errorcode  XXH64_reset(XXH64_state_t* statePtr, XXH64_hash_t seed);
XXH_errorcode  XXH64_update(XXH64_state_t* statePtr, const void* input, size_t length);
XXH64_hash_t   XXH64_digest(const XXH64_state_t* statePtr);

/* Canonical (big-endian) representation */
void         XXH32_canonicalFromHash(XXH32_canonical_t* dst, XXH32_hash_t hash);
XXH32_hash_t XXH32_hashFromCanonical(const XXH32_canonical_t* src);
void         XXH64_canonicalFromHash(XXH64_canonical_t* dst, XXH64_hash_t hash);
XXH64_hash_t XXH64_hashFromCanonical(const XXH64_canonical_t* src);

#ifdef __cplusplus
}
#endif

#endif /* IRON_HORIZON_THIRD_PARTY_XXHASH_H */
