#include <gtest/gtest.h>

#include <limits>
#include <string>

#include "iron_horizon/data/pure_int_json.hpp"

namespace iron_horizon::sim {
namespace {

TEST(PureIntJsonTest, PureIntJsonRejectsFloats) {
    // Reject floating-point decimals and scientific notation in every position.
    EXPECT_FALSE(PureIntJson::Parse("1.5").ok);
    EXPECT_FALSE(PureIntJson::Parse("-0.0").ok);
    EXPECT_FALSE(PureIntJson::Parse("1.0").ok);
    EXPECT_FALSE(PureIntJson::Parse("1e3").ok);
    EXPECT_FALSE(PureIntJson::Parse("1E3").ok);
    EXPECT_FALSE(PureIntJson::Parse("-2e-1").ok);
    EXPECT_FALSE(PureIntJson::Parse(R"({"damage_bps": 10000, "bad": 1.5})").ok);
    EXPECT_FALSE(PureIntJson::Parse(R"({"arr": [1, 2, 1e3]})").ok);

    // Reject leading zeros, overflow, duplicate keys, and trailing garbage.
    EXPECT_FALSE(PureIntJson::Parse("01").ok);
    EXPECT_FALSE(PureIntJson::Parse("9223372036854775808").ok);
    EXPECT_FALSE(PureIntJson::Parse("-9223372036854775809").ok);
    EXPECT_FALSE(PureIntJson::Parse(R"({"k": 1, "k": 2})").ok);
    EXPECT_FALSE(PureIntJson::Parse(R"({"k": 1} trailing)").ok);
}

TEST(PureIntJsonTest, AcceptsNestedPureIntegerSchema) {
    const std::string doc = R"({
        "schema_version": 4,
        "tile_size_cm": 300,
        "min_i64": -9223372036854775808,
        "max_i64": 9223372036854775807,
        "flags": {
            "enabled": true,
            "legacy": false,
            "empty": null,
            "label": "Aegis \"Helion\" \u0041"
        },
        "damage_matrix_bps": {
            "SmallArms_MG": [15000, 8000, 3000, 6500, 3000, 6000, 3000]
        }
    })";

    const JsonParseResult res = PureIntJson::Parse(doc);
    ASSERT_TRUE(res.ok) << res.error;
    ASSERT_TRUE(res.root.IsObject());

    const JsonValue* ver = res.root.Find("schema_version");
    ASSERT_NE(ver, nullptr);
    EXPECT_EQ(ver->AsInt64(), 4LL);

    const JsonValue* min_v = res.root.Find("min_i64");
    const JsonValue* max_v = res.root.Find("max_i64");
    ASSERT_NE(min_v, nullptr);
    ASSERT_NE(max_v, nullptr);
    EXPECT_EQ(min_v->AsInt64(), std::numeric_limits<int64_t>::min());
    EXPECT_EQ(max_v->AsInt64(), std::numeric_limits<int64_t>::max());

    const JsonValue* flags = res.root.Find("flags");
    ASSERT_NE(flags, nullptr);
    ASSERT_TRUE(flags->IsObject());
    EXPECT_TRUE(flags->Find("enabled")->AsBool());
    EXPECT_FALSE(flags->Find("legacy")->AsBool());
    EXPECT_TRUE(flags->Find("empty")->IsNull());
    EXPECT_EQ(flags->Find("label")->AsString(), "Aegis \"Helion\" A");

    const JsonValue* mat = res.root.Find("damage_matrix_bps");
    ASSERT_NE(mat, nullptr);
    const JsonValue* mg = mat->Find("SmallArms_MG");
    ASSERT_NE(mg, nullptr);
    ASSERT_EQ(mg->AsArray().size(), 7U);
    EXPECT_EQ(mg->AsArray()[0].AsInt64(), 15000LL);
    EXPECT_EQ(mg->AsArray()[6].AsInt64(), 3000LL);
}

}  // namespace
}  // namespace iron_horizon::sim
