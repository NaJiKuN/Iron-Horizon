#pragma once

#include <cstdint>
#include <vector>

#include <godot_cpp/classes/array_mesh.hpp>
#include <godot_cpp/classes/shader_material.hpp>
#include <godot_cpp/variant/aabb.hpp>
#include <godot_cpp/classes/ref.hpp>
#include <godot_cpp/variant/rid.hpp>

#include "iron_horizon/pathfinding/terrain_grid.hpp"

namespace iron_horizon::gdext {

struct TerrainChunkVisual {
    uint16_t cx{0U};
    uint16_t cy{0U};
    uint32_t built_version{0U};
    godot::AABB bounds{};
    godot::Ref<godot::ArrayMesh> mesh{};
    godot::RID instance_rid{};
    bool visible{true};
};

// Builds deterministic 16x16 chunk 3D meshes directly from canonical TilePacked4B
// (Elevation Tiers 0..3 at 3.0m, vertical cliff skirts, 4-biome splat weights,
// intact/destroyed bridge deck & abutments, and dynamic rising flood-water plane).
class TerrainChunkBuilder {
public:
    TerrainChunkBuilder() = default;
    ~TerrainChunkBuilder();

    void Clear();

    void Initialize(const iron_horizon::sim::TerrainGrid& terrain, godot::RID scenario_rid,
                    const godot::Ref<godot::ShaderMaterial>& terrain_mat,
                    const godot::Ref<godot::ShaderMaterial>& water_mat,
                    const godot::Ref<godot::ShaderMaterial>& bridge_mat);

    // Incrementally rebuilds only chunks whose ChunkTerrainVersion changed (e.g. bridge destroyed, flood).
    void SyncDirtyChunks(const iron_horizon::sim::TerrainGrid& terrain);

    // Updates chunk frustum visibility and returns count of visible terrain + water + bridge draw calls.
    uint32_t UpdateFrustumVisibility(const godot::TypedArray<godot::Plane>& frustum_planes,
                                     bool has_camera);

    float FloodPlaneHeightMeters() const noexcept { return flood_plane_y_m_; }
    uint32_t TotalChunkCount() const noexcept { return static_cast<uint32_t>(chunks_.size()); }

private:
    static godot::Ref<godot::ArrayMesh> BuildChunkMesh(
        const iron_horizon::sim::TerrainGrid& terrain, uint16_t cx, uint16_t cy);
    static godot::Ref<godot::ArrayMesh> BuildBridgeMesh(
        const iron_horizon::sim::TerrainGrid& terrain);
    static godot::Ref<godot::ArrayMesh> BuildWaterPlaneMesh(
        const iron_horizon::sim::TerrainGrid& terrain);

    godot::RID scenario_rid_{};
    godot::Ref<godot::ShaderMaterial> terrain_mat_{};
    godot::Ref<godot::ShaderMaterial> water_mat_{};
    godot::Ref<godot::ShaderMaterial> bridge_mat_{};

    std::vector<TerrainChunkVisual> chunks_{};
    godot::Ref<godot::ArrayMesh> water_mesh_{};
    godot::RID water_instance_rid_{};
    godot::Ref<godot::ArrayMesh> bridge_mesh_{};
    godot::RID bridge_instance_rid_{};
    bool has_bridge_geometry_{false};
    float flood_plane_y_m_{-0.55f};
    uint32_t last_global_version_{0U};
};

}  // namespace iron_horizon::gdext
