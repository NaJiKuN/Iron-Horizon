#pragma once

#include <cstdint>
#include <functional>
#include <map>
#include <string>
#include <string_view>
#include <variant>
#include <vector>

namespace iron_horizon::sim {

struct JsonValue {
    using Array = std::vector<JsonValue>;
    using Object = std::map<std::string, JsonValue, std::less<>>;
    using Storage = std::variant<std::nullptr_t, bool, int64_t, std::string, Array, Object>;

    Storage data{nullptr};

    JsonValue() = default;
    JsonValue(std::nullptr_t) noexcept : data(nullptr) {}
    explicit JsonValue(bool b) noexcept : data(b) {}
    explicit JsonValue(int64_t v) noexcept : data(v) {}
    explicit JsonValue(std::string s) : data(std::move(s)) {}
    explicit JsonValue(Array a) : data(std::move(a)) {}
    explicit JsonValue(Object o) : data(std::move(o)) {}

    bool IsNull() const noexcept { return std::holds_alternative<std::nullptr_t>(data); }
    bool IsBool() const noexcept { return std::holds_alternative<bool>(data); }
    bool IsInt() const noexcept { return std::holds_alternative<int64_t>(data); }
    bool IsString() const noexcept { return std::holds_alternative<std::string>(data); }
    bool IsArray() const noexcept { return std::holds_alternative<Array>(data); }
    bool IsObject() const noexcept { return std::holds_alternative<Object>(data); }

    bool AsBool(bool fallback = false) const noexcept {
        if (const auto* p = std::get_if<bool>(&data)) {
            return *p;
        }
        return fallback;
    }

    int64_t AsInt(int64_t fallback = 0) const noexcept {
        if (const auto* p = std::get_if<int64_t>(&data)) {
            return *p;
        }
        return fallback;
    }

    std::string_view AsString(std::string_view fallback = {}) const noexcept {
        if (const auto* p = std::get_if<std::string>(&data)) {
            return *p;
        }
        return fallback;
    }

    const Array* AsArray() const noexcept { return std::get_if<Array>(&data); }
    const Object* AsObject() const noexcept { return std::get_if<Object>(&data); }

    const JsonValue* Find(std::string_view key) const noexcept {
        const auto* obj = AsObject();
        if (obj == nullptr) {
            return nullptr;
        }
        const auto it = obj->find(key);
        return it == obj->end() ? nullptr : &it->second;
    }

    bool operator==(const JsonValue& rhs) const = default;
};

struct JsonParseResult {
    bool ok{false};
    JsonValue value{};
    std::string error{};
    uint32_t error_line{0};
    uint32_t error_col{0};
};

// Strict pure-integer RFC 8259 JSON parser:
//  - Supports null, bool, int64_t, UTF-8 string, array, deterministic ordered object (std::map)
//  - Rejects ALL floating-point decimals, scientific notation ('e'/'E'), '-0', leading zeros,
//    int64 overflow, duplicate keys, trailing commas, and excessive nesting (> max_depth).
JsonParseResult ParsePureIntJson(std::string_view input, uint32_t max_depth = 64);

} // namespace iron_horizon::sim
