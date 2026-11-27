#include "alloc_counter.hpp"

#include <cstdlib>
#include <new>

void* operator new(std::size_t size) {
    iron_horizon::test::GlobalNewCount().fetch_add(1U, std::memory_order_relaxed);
    void* p = std::malloc(size == 0U ? 1U : size);
    if (p == nullptr) {
        throw std::bad_alloc();
    }
    return p;
}

void* operator new[](std::size_t size) {
    iron_horizon::test::GlobalNewCount().fetch_add(1U, std::memory_order_relaxed);
    void* p = std::malloc(size == 0U ? 1U : size);
    if (p == nullptr) {
        throw std::bad_alloc();
    }
    return p;
}

void operator delete(void* ptr) noexcept {
    std::free(ptr);
}

void operator delete[](void* ptr) noexcept {
    std::free(ptr);
}

void operator delete(void* ptr, std::size_t) noexcept {
    std::free(ptr);
}

void operator delete[](void* ptr, std::size_t) noexcept {
    std::free(ptr);
}
