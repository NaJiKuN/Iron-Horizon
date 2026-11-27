#pragma once

#include <cstdint>

namespace iron_horizon::sim {

// Out-of-line deterministic math kernel benchmark/golden checksum for cross-architecture
// (x86_64 == arm64) verification and Zero-FP machine-code coverage inside libcore_sim.a.
uint64_t ComputeGoldenMathChecksum(uint64_t seed, uint32_t iterations) noexcept;

} // namespace iron_horizon::sim
