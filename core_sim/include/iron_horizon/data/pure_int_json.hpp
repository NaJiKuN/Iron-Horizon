#pragma once

#include <cstdint>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace iron_horizon::sim {

enum class JsonType : uint8_t {
    Null = 0,
    Bool = 1,
    Int64 = 2,
    String = 3,
    Array = 4,
    Object = 5,
};

// Pure-integer deterministic JSON DOM value.
// Uses deterministic sorted key-value vectors for objects (zero std::unordered_map, zero floats).
class JsonValue {
public:
    using ArrayType = std::vector<JsonValue>;
    using ObjectEntry = std::pair<std::string, JsonValue>;
    using ObjectType = std::vector<ObjectEntry>;

    JsonValue() noexcept = default;
    static JsonValue MakeNull() noexcept { return JsonValue{}; }
    static JsonValue MakeBool(bool v) noexcept;
    static JsonValue MakeInt64(int64_t v) noexcept;
    static JsonValue MakeString(std::string v) noexcept;
    static JsonValue MakeArray(ArrayType v) noexcept;
    static JsonValue MakeObject(ObjectType v) noexcept;

    JsonType Type() const noexcept { return type_; }
    bool IsNull() const noexcept { return type_ == JsonType::Null; }
    bool IsBool() const noexcept { return type_ == JsonType::Bool; }
    bool IsInt64() const noexcept { return type_ == JsonType::Int64; }
    bool IsString() const noexcept { return type_ == JsonType::String; }
    bool IsArray() const noexcept { return type_ == JsonType::Array; }
    bool IsObject() const noexcept { return type_ == JsonType::Object; }

    bool AsBool(bool fallback = false) const noexcept {
        return type_ == JsonType::Bool ? bool_val_ : fallback;
    }
    int64_t AsInt64(int64_t fallback = 0) const noexcept {
        return type_ == JsonType::Int64 ? int_val_ : fallback;
    }
    const std::string& AsString() const noexcept { return str_val_; }
    const ArrayType& AsArray() const noexcept { return array_val_; }
    const ObjectType& AsObject() const noexcept { return object_val_; }

    const JsonValue* Find(std::string_view key) const noexcept;
    bool HasKey(std::string_view key) const noexcept { return Find(key) != nullptr; }

private:
    JsonType type_{JsonType::Null};
    bool bool_val_{false};
    int64_t int_val_{0};
    std::string str_val_{};
    ArrayType array_val_{};
    ObjectType object_val_{};
};

struct JsonParseResult {
    bool ok{false};
    JsonValue root{};
    std::string error{};
    uint32_t error_line{1};
    uint32_t error_column{1};
};

// Strict pure-integer JSON parser.
// Rejects any floating-point literal ('.') or scientific notation ('e'/'E'),
// out-of-range int64 numbers, duplicate object keys, and excessive nesting depth.
class PureIntJson {
public:
    static constexpr uint32_t kMaxDepth = 64;
    static JsonParseResult Parse(std::string_view input) noexcept;
};

}  // namespace iron_horizon::sim
