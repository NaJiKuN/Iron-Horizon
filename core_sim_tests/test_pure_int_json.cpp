#include <gtest/gtest.h>

#include <cstdint>
#include <limits>
#include <string>
#include <vector>

#include "iron_horizon/data/pure_int_json.hpp"

namespace iron_horizon::sim {
namespace {

TEST(PureIntJsonTest, PureIntJsonRejectsFloats) {
    const std::vector<std::string> forbidden_inputs = {
        R"(1.5)",
        R"(-0.5)",
        R"(0.0)",
        R"(-0)",
        R"(.5)",
        R"(1.)",
        R"(1e3)",
        R"(1E3)",
        R"(1e-3)",
        R"(1e+3)",
        R"({"speed": 1.5})",
        R"({"range": 1e3})",
        R"({"nested": {"arr": [1, 2, 3.0]}})",
        R"({"leading_zero": 01})",
        R"({"overflow_pos": 9223372036854775808})",
        R"({"overflow_neg": -9223372036854775809})",
        R"({"dup": 1, "dup": 2})",
        R"({"trailing": 1,})",
        R"([1, 2,])",
        R"({"a": 1} extra)",
        R"({"bad_surrogate": "\uD800"})",
    };

    for (const std::string& input : forbidden_inputs) {
        const JsonParseResult res = ParsePureIntJson(input);
        EXPECT_FALSE(res.ok) << "Expected parser to reject invalid/float JSON: " << input;
        EXPECT_FALSE(res.error.empty()) << "Expected non-empty error for: " << input;
    }
}

TEST(PureIntJsonTest, AcceptsNestedIntegerSchemasAndBalanceMatrix) {
    constexpr const char* kBalanceSnippet = R"({
      "schema_version": 4,
      "tile_size_cm": 300,
      "elevation_step_cm": 300,
      "global_multiplier_clamp_bps": [2500, 22500],
      "directional_armor_bps": {
        "front": 10000,
        "side": 12500,
        "rear": 15000,
        "top_attack": 12500
      },
      "limits": {
        "min_i64": -9223372036854775808,
        "max_i64": 9223372036854775807,
        "zero": 0,
        "flag_true": true,
        "flag_false": false,
        "empty": null,
        "string_with_float": "1.5e3 is allowed inside a string",
        "escaped_utf8": "A\u0042\u0627\uD83D\uDE80"
      }
    })";

    const JsonParseResult res = ParsePureIntJson(kBalanceSnippet);
    ASSERT_TRUE(res.ok) << res.error << " at line " << res.error_line << " col " << res.error_col;
    ASSERT_TRUE(res.value.IsObject());

    EXPECT_EQ(res.value.Find("schema_version")->AsInt(), 4);
    EXPECT_EQ(res.value.Find("tile_size_cm")->AsInt(), 300);

    const auto* clamp_arr = res.value.Find("global_multiplier_clamp_bps")->AsArray();
    ASSERT_NE(clamp_arr, nullptr);
    ASSERT_EQ(clamp_arr->size(), 2U);
    EXPECT_EQ((*clamp_arr)[0].AsInt(), 2500);
    EXPECT_EQ((*clamp_arr)[1].AsInt(), 22500);

    const auto* dir_obj = res.value.Find("directional_armor_bps");
    ASSERT_NE(dir_obj, nullptr);
    EXPECT_EQ(dir_obj->Find("rear")->AsInt(), 15000);

    const auto* limits = res.value.Find("limits");
    ASSERT_NE(limits, nullptr);
    EXPECT_EQ(limits->Find("min_i64")->AsInt(), std::numeric_limits<int64_t>::min());
    EXPECT_EQ(limits->Find("max_i64")->AsInt(), std::numeric_limits<int64_t>::max());
    EXPECT_EQ(limits->Find("zero")->AsInt(), 0);
    EXPECT_TRUE(limits->Find("flag_true")->AsBool());
    EXPECT_FALSE(limits->Find("flag_false")->AsBool(true));
    EXPECT_TRUE(limits->Find("empty")->IsNull());
    EXPECT_EQ(limits->Find("string_with_float")->AsString(), "1.5e3 is allowed inside a string");
    EXPECT_EQ(limits->Find("escaped_utf8")->AsString(), "AB\xD8\xA7\xF0\x9F\x9A\x80");

    // Verify deterministic lexicographical key order (std::map, zero unordered_map)
    const auto* dir_map = dir_obj->AsObject();
    ASSERT_NE(dir_map, nullptr);
    std::vector<std::string> keys;
    for (const auto& [k, v] : *dir_map) {
        (void)v;
        keys.push_back(k);
    }
    const std::vector<std::string> expected_order = {"front", "rear", "side", "top_attack"};
    EXPECT_EQ(keys, expected_order);
}

TEST(PureIntJsonTest, RejectsExcessiveNestingDepth) {
    std::string deep(100U, '[');
    deep.append(100U, ']');
    const JsonParseResult res = ParsePureIntJson(deep, 64U);
    EXPECT_FALSE(res.ok);
}

} // namespace
} // namespace iron_horizon::sim
