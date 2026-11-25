#pragma once

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <span>
#include <vector>

namespace iron_horizon::sim {

// Deterministic EntityId-sorted dense Sparse-Set (zero std::unordered_map, zero pointer sorting).
// Iteration order is strictly EntityId ASC; lookup by EntityId is O(1) via sparse index table.
template <typename T>
class SparseSet {
public:
    static constexpr uint32_t kInvalidIndex = 0xFFFFFFFFU;

    SparseSet() noexcept = default;

    void Clear() noexcept {
        dense_.clear();
        sparse_.clear();
    }

    void Reserve(size_t capacity) noexcept { dense_.reserve(capacity); }

    bool Contains(uint32_t entity_id) const noexcept {
        return entity_id < sparse_.size() && sparse_[entity_id] != kInvalidIndex;
    }

    T* Find(uint32_t entity_id) noexcept {
        if (!Contains(entity_id)) {
            return nullptr;
        }
        return &dense_[sparse_[entity_id]];
    }

    const T* Find(uint32_t entity_id) const noexcept {
        if (!Contains(entity_id)) {
            return nullptr;
        }
        return &dense_[sparse_[entity_id]];
    }

    // Inserts or replaces an entity while preserving strict EntityId ASC order in dense_.
    T& Emplace(uint32_t entity_id, const T& value) noexcept {
        if (entity_id >= sparse_.size()) {
            sparse_.resize(static_cast<size_t>(entity_id) + 1U, kInvalidIndex);
        }
        if (sparse_[entity_id] != kInvalidIndex) {
            dense_[sparse_[entity_id]] = value;
            return dense_[sparse_[entity_id]];
        }

        // Fast path: monotonic EntityId appends directly to back in O(1).
        if (dense_.empty() || dense_.back().entity_id < entity_id) {
            const uint32_t idx = static_cast<uint32_t>(dense_.size());
            dense_.push_back(value);
            sparse_[entity_id] = idx;
            return dense_.back();
        }

        // Out-of-order insert (e.g. snapshot restore): maintain strict EntityId ASC order.
        const auto it = std::lower_bound(
            dense_.begin(), dense_.end(), entity_id,
            [](const T& elem, uint32_t id) { return elem.entity_id < id; });
        const size_t insert_idx = static_cast<size_t>(it - dense_.begin());
        dense_.insert(it, value);
        for (size_t i = insert_idx; i < dense_.size(); ++i) {
            sparse_[dense_[i].entity_id] = static_cast<uint32_t>(i);
        }
        return dense_[insert_idx];
    }

    bool Erase(uint32_t entity_id) noexcept {
        if (!Contains(entity_id)) {
            return false;
        }
        const size_t idx = sparse_[entity_id];
        dense_.erase(dense_.begin() + static_cast<std::ptrdiff_t>(idx));
        sparse_[entity_id] = kInvalidIndex;
        for (size_t i = idx; i < dense_.size(); ++i) {
            sparse_[dense_[i].entity_id] = static_cast<uint32_t>(i);
        }
        return true;
    }

    size_t Size() const noexcept { return dense_.size(); }
    bool Empty() const noexcept { return dense_.empty(); }

    std::span<T> Dense() noexcept { return dense_; }
    std::span<const T> Dense() const noexcept { return dense_; }

    T& operator[](size_t dense_idx) noexcept { return dense_[dense_idx]; }
    const T& operator[](size_t dense_idx) const noexcept { return dense_[dense_idx]; }

private:
    std::vector<T> dense_{};
    std::vector<uint32_t> sparse_{};
};

}  // namespace iron_horizon::sim
