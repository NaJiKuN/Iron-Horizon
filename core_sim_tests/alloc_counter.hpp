#pragma once

#include <atomic>
#include <cstddef>
#include <new>

namespace iron_horizon::test {

// Deterministic thread-safe allocation counter for proving strictly 0 heap allocations
// inside hot simulation / wire / render-extraction loops.
inline std::atomic<std::size_t>& GlobalNewCount() noexcept {
    static std::atomic<std::size_t> count{0U};
    return count;
}

class ScopedAllocCounter {
public:
    ScopedAllocCounter() noexcept
        : start_(GlobalNewCount().load(std::memory_order_relaxed)) {}

    std::size_t AllocationsSinceStart() const noexcept {
        return GlobalNewCount().load(std::memory_order_relaxed) - start_;
    }

private:
    std::size_t start_;
};

} // namespace iron_horizon::test
