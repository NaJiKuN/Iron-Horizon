#include "asset_manifest_loader.hpp"

#include <algorithm>
#include <fstream>
#include <sstream>

#include <godot_cpp/classes/file_access.hpp>
#include <godot_cpp/classes/gltf_document.hpp>
#include <godot_cpp/classes/gltf_state.hpp>
#include <godot_cpp/classes/mesh_instance3d.hpp>
#include <godot_cpp/classes/node.hpp>
#include <godot_cpp/classes/project_settings.hpp>
#include <godot_cpp/core/memory.hpp>
#include <godot_cpp/variant/string.hpp>

#include "iron_horizon/data/pure_int_json.hpp"

namespace iron_horizon::gdext {

namespace {

BucketClass ParseBucketClass(std::string_view cls) noexcept {
    if (cls == "infantry") return BucketClass::Infantry;
    if (cls == "light_mbt") return BucketClass::LightMbt;
    if (cls == "heavy_air_ship") return BucketClass::HeavyAirShip;
    if (cls == "building") return BucketClass::Building;
    return BucketClass::LightMbt;
}

godot::Ref<godot::Mesh> FindFirstMeshRecursive(godot::Node* node) {
    if (node == nullptr) {
        return {};
    }
    if (auto* mi = godot::Object::cast_to<godot::MeshInstance3D>(node); mi != nullptr) {
        if (mi->get_mesh().is_valid()) {
            return mi->get_mesh();
        }
    }
    const int32_t child_count = node->get_child_count();
    for (int32_t i = 0; i < child_count; ++i) {
        godot::Ref<godot::Mesh> found = FindFirstMeshRecursive(node->get_child(i));
        if (found.is_valid()) {
            return found;
        }
    }
    return {};
}

std::string ResolveFilesystemPath(const std::string& res_or_abs_path,
                                  const std::string& godot_project_root) {
    if (res_or_abs_path.empty()) {
        return {};
    }
    constexpr std::string_view kResPrefix = "res://";
    if (res_or_abs_path.rfind(kResPrefix, 0) == 0) {
        const std::string rel = res_or_abs_path.substr(kResPrefix.size());
        if (!godot_project_root.empty()) {
            if (godot_project_root.back() == '/') {
                return godot_project_root + rel;
            }
            return godot_project_root + "/" + rel;
        }
        if (godot::ProjectSettings::get_singleton() != nullptr) {
            return std::string(
                godot::ProjectSettings::get_singleton()
                    ->globalize_path(godot::String(res_or_abs_path.c_str()))
                    .utf8()
                    .get_data());
        }
        return rel;
    }
    return res_or_abs_path;
}

}  // namespace

godot::Ref<godot::Mesh> AssetManifestLoader::TryLoadGlbMesh(
    const std::string& res_or_abs_path, const std::string& godot_project_root) {
    if (res_or_abs_path.empty()) {
        return {};
    }
    const std::string fs_path = ResolveFilesystemPath(res_or_abs_path, godot_project_root);
    if (fs_path.empty()) {
        return {};
    }
    std::ifstream probe(fs_path, std::ios::binary);
    if (!probe.good()) {
        return {};
    }
    probe.close();

    godot::Ref<godot::GLTFDocument> doc;
    doc.instantiate();
    godot::Ref<godot::GLTFState> state;
    state.instantiate();

    const godot::Error err = doc->append_from_file(godot::String(fs_path.c_str()), state);
    if (err != godot::OK) {
        return {};
    }
    godot::Node* root = doc->generate_scene(state);
    if (root == nullptr) {
        return {};
    }
    godot::Ref<godot::Mesh> mesh = FindFirstMeshRecursive(root);
    memdelete(root);
    return mesh;
}

bool AssetManifestLoader::LoadManifest(const std::string& manifest_json_path,
                                       const std::string& godot_project_root,
                                       std::string& error_out) {
    entries_.clear();
    glb_hot_swapped_count_ = 0U;
    greybox_fallback_count_ = 0U;

    std::ifstream ifs(manifest_json_path);
    if (!ifs.is_open()) {
        error_out = "Unable to open asset manifest: " + manifest_json_path;
        return false;
    }
    std::ostringstream oss;
    oss << ifs.rdbuf();
    const std::string text = oss.str();

    iron_horizon::sim::JsonParseResult parsed = iron_horizon::sim::PureIntJson::Parse(text);
    if (!parsed.ok || !parsed.root.IsObject()) {
        error_out = "AssetManifest pure-int JSON parse error: " + parsed.error;
        return false;
    }

    if (const auto* caps = parsed.root.Find("bucket_capacities");
        caps != nullptr && caps->IsObject()) {
        if (const auto* v = caps->Find("infantry"); v != nullptr && v->IsInt64()) {
            bucket_capacities_[0] = static_cast<int32_t>(v->AsInt64());
        }
        if (const auto* v = caps->Find("light_mbt"); v != nullptr && v->IsInt64()) {
            bucket_capacities_[1] = static_cast<int32_t>(v->AsInt64());
        }
        if (const auto* v = caps->Find("heavy_air_ship"); v != nullptr && v->IsInt64()) {
            bucket_capacities_[2] = static_cast<int32_t>(v->AsInt64());
        }
        if (const auto* v = caps->Find("building"); v != nullptr && v->IsInt64()) {
            bucket_capacities_[3] = static_cast<int32_t>(v->AsInt64());
        }
    }

    if (const auto* pal = parsed.root.Find("team_palette_okabe_ito_rgb255");
        pal != nullptr && pal->IsArray()) {
        const auto& arr = pal->AsArray();
        for (size_t i = 0; i < arr.size() && i < team_palette_.size(); ++i) {
            if (arr[i].IsArray() && arr[i].AsArray().size() >= 3U) {
                const auto& rgb = arr[i].AsArray();
                team_palette_[i] =
                    godot::Color(static_cast<float>(rgb[0].AsInt64()) / 255.0f,
                                 static_cast<float>(rgb[1].AsInt64()) / 255.0f,
                                 static_cast<float>(rgb[2].AsInt64()) / 255.0f, 1.0f);
            }
        }
    }

    // Build shared RGBA16F VAT texture bundle for infantry squads once at load.
    infantry_vat_ = GreyboxAssetFactory::BuildInfantryVatAsset(GreyboxProfile::InfantryRifle);

    const auto* archetypes = parsed.root.Find("archetypes");
    if (archetypes == nullptr || !archetypes->IsArray()) {
        error_out = "AssetManifest missing archetypes array";
        return false;
    }

    for (const auto& item : archetypes->AsArray()) {
        if (!item.IsObject()) {
            continue;
        }
        ArchetypeAssetEntry entry{};
        if (const auto* id = item.Find("id"); id != nullptr && id->IsString()) {
            entry.id = id->AsString();
        }
        if (const auto* bid = item.Find("archetype_bucket_id"); bid != nullptr && bid->IsInt64()) {
            entry.bucket_id = static_cast<uint16_t>(bid->AsInt64());
        }
        if (const auto* bc = item.Find("bucket_class"); bc != nullptr && bc->IsString()) {
            entry.bucket_class = ParseBucketClass(bc->AsString());
        }
        if (const auto* prof = item.Find("greybox_profile"); prof != nullptr && prof->IsString()) {
            entry.profile = GreyboxAssetFactory::ParseProfile(prof->AsString());
        }
        if (const auto* ht = item.Find("has_turret"); ht != nullptr && ht->IsBool()) {
            entry.has_turret = ht->AsBool();
        }
        if (const auto* sbps = item.Find("scale_bps"); sbps != nullptr && sbps->IsInt64()) {
            entry.scale = static_cast<float>(sbps->AsInt64()) / 10000.0f;
        }
        if (const auto* gp = item.Find("glb_path"); gp != nullptr && gp->IsString()) {
            entry.glb_path = gp->AsString();
        }
        if (const auto* tgp = item.Find("turret_glb_path"); tgp != nullptr && tgp->IsString()) {
            entry.turret_glb_path = tgp->AsString();
        }

        // Layer 2: Attempt hot-swap .glb load via Godot GLTFDocument.
        godot::Ref<godot::Mesh> glb_hull = TryLoadGlbMesh(entry.glb_path, godot_project_root);
        if (glb_hull.is_valid()) {
            entry.hull_mesh = glb_hull;
            entry.loaded_from_glb = true;
            ++glb_hot_swapped_count_;

            if (entry.has_turret) {
                godot::Ref<godot::Mesh> glb_turret =
                    TryLoadGlbMesh(entry.turret_glb_path, godot_project_root);
                if (glb_turret.is_valid()) {
                    entry.turret_mesh = glb_turret;
                } else {
                    const GeneratedMeshPair fallback =
                        GreyboxAssetFactory::BuildArchetypeMesh(entry.profile);
                    entry.turret_mesh = fallback.turret_mesh;
                }
            }
        } else {
            // Layer 1: Silhouette-distinct GreyboxAssetFactory procedural fallback.
            const GeneratedMeshPair generated =
                GreyboxAssetFactory::BuildArchetypeMesh(entry.profile);
            entry.hull_mesh = generated.hull_mesh;
            entry.turret_mesh = generated.turret_mesh;
            entry.uses_vat = generated.uses_vat;
            entry.loaded_from_glb = false;
            ++greybox_fallback_count_;
        }

        entries_.push_back(std::move(entry));
    }

    std::sort(entries_.begin(), entries_.end(),
              [](const ArchetypeAssetEntry& a, const ArchetypeAssetEntry& b) {
                  return a.bucket_id < b.bucket_id;
              });
    return true;
}

const ArchetypeAssetEntry* AssetManifestLoader::FindByBucketId(uint16_t bucket_id) const noexcept {
    auto it = std::lower_bound(
        entries_.begin(), entries_.end(), bucket_id,
        [](const ArchetypeAssetEntry& e, uint16_t id) { return e.bucket_id < id; });
    if (it != entries_.end() && it->bucket_id == bucket_id) {
        return &(*it);
    }
    return nullptr;
}

int32_t AssetManifestLoader::CapacityFor(BucketClass cls) const noexcept {
    return bucket_capacities_[static_cast<size_t>(cls)];
}

godot::Color AssetManifestLoader::TeamColor(uint8_t owner_slot) const noexcept {
    return team_palette_[owner_slot % team_palette_.size()];
}

}  // namespace iron_horizon::gdext
