#pragma once

#include <array>
#include <cstdint>
#include <string>
#include <vector>

#include <godot_cpp/classes/mesh.hpp>
#include <godot_cpp/variant/color.hpp>
#include <godot_cpp/classes/ref.hpp>

#include "greybox_asset_factory.hpp"

namespace iron_horizon::gdext {

enum class BucketClass : uint8_t {
    Infantry = 0,      // Pre-allocated capacity 256
    LightMbt = 1,      // Pre-allocated capacity 128
    HeavyAirShip = 2,  // Pre-allocated capacity 64
    Building = 3,      // Pre-allocated capacity 64
};

struct ArchetypeAssetEntry {
    std::string id{};
    uint16_t bucket_id{0U};
    BucketClass bucket_class{BucketClass::LightMbt};
    GreyboxProfile profile{GreyboxProfile::MbtTracked};
    bool has_turret{false};
    float scale{1.0f};
    std::string glb_path{};
    std::string turret_glb_path{};
    bool loaded_from_glb{false};

    godot::Ref<godot::Mesh> hull_mesh{};
    godot::Ref<godot::Mesh> turret_mesh{};
    bool uses_vat{false};
};

// Loads pure-integer data/asset_manifest.json and resolves each archetype either from an
// external .glb via Godot's GLTFDocument (Layer 2 hot-swap) or GreyboxAssetFactory (Layer 1).
class AssetManifestLoader {
public:
    bool LoadManifest(const std::string& manifest_json_path,
                      const std::string& godot_project_root,
                      std::string& error_out);

    const ArchetypeAssetEntry* FindByBucketId(uint16_t bucket_id) const noexcept;
    const std::vector<ArchetypeAssetEntry>& Entries() const noexcept { return entries_; }

    int32_t CapacityFor(BucketClass cls) const noexcept;
    godot::Color TeamColor(uint8_t owner_slot) const noexcept;

    uint32_t GlbHotSwappedCount() const noexcept { return glb_hot_swapped_count_; }
    uint32_t GreyboxFallbackCount() const noexcept { return greybox_fallback_count_; }
    const InfantryVatBundle& SharedInfantryVat() const noexcept { return infantry_vat_; }

private:
    static godot::Ref<godot::Mesh> TryLoadGlbMesh(const std::string& res_or_abs_path,
                                                  const std::string& godot_project_root);

    std::array<int32_t, 4> bucket_capacities_{256, 128, 64, 64};
    std::array<godot::Color, 4> team_palette_{
        godot::Color(0.0f, 114.0f / 255.0f, 178.0f / 255.0f, 1.0f),
        godot::Color(213.0f / 255.0f, 94.0f / 255.0f, 0.0f, 1.0f),
        godot::Color(0.0f, 158.0f / 255.0f, 115.0f / 255.0f, 1.0f),
        godot::Color(204.0f / 255.0f, 121.0f / 255.0f, 167.0f / 255.0f, 1.0f),
    };
    std::vector<ArchetypeAssetEntry> entries_{};
    InfantryVatBundle infantry_vat_{};
    uint32_t glb_hot_swapped_count_{0U};
    uint32_t greybox_fallback_count_{0U};
};

}  // namespace iron_horizon::gdext
