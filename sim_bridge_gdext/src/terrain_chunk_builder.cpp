#include "terrain_chunk_builder.hpp"

#include <godot_cpp/classes/mesh.hpp>
#include <godot_cpp/classes/rendering_server.hpp>
#include <godot_cpp/variant/array.hpp>
#include <godot_cpp/variant/color.hpp>
#include <godot_cpp/variant/packed_color_array.hpp>
#include <godot_cpp/variant/packed_int32_array.hpp>
#include <godot_cpp/variant/packed_vector2_array.hpp>
#include <godot_cpp/variant/packed_vector3_array.hpp>
#include <godot_cpp/variant/plane.hpp>
#include <godot_cpp/variant/transform3d.hpp>
#include <godot_cpp/variant/vector2.hpp>
#include <godot_cpp/variant/vector3.hpp>

namespace iron_horizon::gdext {

namespace {

constexpr float kTileMeters = static_cast<float>(iron_horizon::sim::kTileSizeMeters);
constexpr float kElevStepMeters = 3.0f;

float TileTopHeight(const iron_horizon::sim::TilePacked4B& tile) {
    if (!tile.HasPassability(iron_horizon::sim::kPassGround) &&
        tile.HasPassability(iron_horizon::sim::kPassNaval) && !tile.HasBridge()) {
        return -1.2f;  // Submerged riverbed / sea floor
    }
    return static_cast<float>(tile.Elevation()) * kElevStepMeters;
}

godot::Color EncodeBiomeSplat(const iron_horizon::sim::TilePacked4B& tile) {
    const uint8_t b = tile.BiomeSplat();
    const float var = static_cast<float>(tile.Variation()) / 7.0f;
    // 4-biome RGBA splat weights: R=Grass/Steppe, G=Sand/Desert, B=Cliff/Rock, A=Urban/Road
    if (tile.Slope() == iron_horizon::sim::TileSlope::Cliff) {
        return godot::Color(0.05f, 0.10f, 0.85f, 0.0f);
    }
    switch (b & 0x03U) {
        case 0U:
            return godot::Color(0.82f - 0.12f * var, 0.18f + 0.12f * var, 0.0f, 0.0f);
        case 1U:
            return godot::Color(0.10f, 0.85f - 0.10f * var, 0.05f + 0.10f * var, 0.0f);
        case 2U:
            return godot::Color(0.05f, 0.15f, 0.80f, 0.0f);
        default:
            return godot::Color(0.05f, 0.05f, 0.10f, 0.80f);
    }
}

bool AabbOutsideFrustum(const godot::AABB& aabb,
                        const godot::TypedArray<godot::Plane>& planes) {
    const int64_t count = planes.size();
    for (int64_t i = 0; i < count; ++i) {
        const godot::Plane p = planes[i];
        // Positive vertex in plane normal direction
        godot::Vector3 pv = aabb.position;
        if (p.normal.x >= 0.0f) pv.x += aabb.size.x;
        if (p.normal.y >= 0.0f) pv.y += aabb.size.y;
        if (p.normal.z >= 0.0f) pv.z += aabb.size.z;
        if (p.distance_to(pv) > 0.0f) {
            // Godot Camera3D frustum planes point OUTWARD (distance > 0 is outside).
            return true;
        }
    }
    return false;
}

}  // namespace

TerrainChunkBuilder::~TerrainChunkBuilder() {
    Clear();
}

void TerrainChunkBuilder::Clear() {
    auto* rs = godot::RenderingServer::get_singleton();
    if (rs != nullptr) {
        for (auto& chunk : chunks_) {
            if (chunk.instance_rid.is_valid()) {
                rs->free_rid(chunk.instance_rid);
                chunk.instance_rid = godot::RID();
            }
        }
        if (water_instance_rid_.is_valid()) {
            rs->free_rid(water_instance_rid_);
            water_instance_rid_ = godot::RID();
        }
        if (bridge_instance_rid_.is_valid()) {
            rs->free_rid(bridge_instance_rid_);
            bridge_instance_rid_ = godot::RID();
        }
    }
    chunks_.clear();
    water_mesh_.unref();
    bridge_mesh_.unref();
    has_bridge_geometry_ = false;
}

void TerrainChunkBuilder::Initialize(const iron_horizon::sim::TerrainGrid& terrain,
                                     godot::RID scenario_rid,
                                     const godot::Ref<godot::ShaderMaterial>& terrain_mat,
                                     const godot::Ref<godot::ShaderMaterial>& water_mat,
                                     const godot::Ref<godot::ShaderMaterial>& bridge_mat) {
    Clear();
    scenario_rid_ = scenario_rid;
    terrain_mat_ = terrain_mat;
    water_mat_ = water_mat;
    bridge_mat_ = bridge_mat;

    auto* rs = godot::RenderingServer::get_singleton();
    if (rs == nullptr || !scenario_rid_.is_valid()) {
        return;
    }

    const uint16_t cx_count = terrain.ChunksX();
    const uint16_t cy_count = terrain.ChunksY();
    chunks_.reserve(static_cast<size_t>(cx_count) * cy_count);

    for (uint16_t cy = 0U; cy < cy_count; ++cy) {
        for (uint16_t cx = 0U; cx < cx_count; ++cx) {
            TerrainChunkVisual vis{};
            vis.cx = cx;
            vis.cy = cy;
            const uint32_t cidx = static_cast<uint32_t>(cy) * cx_count + cx;
            vis.built_version = terrain.ChunkVersion(cidx);
            vis.mesh = BuildChunkMesh(terrain, cx, cy);
            if (terrain_mat_.is_valid() && vis.mesh.is_valid() &&
                vis.mesh->get_surface_count() > 0) {
                vis.mesh->surface_set_material(0, terrain_mat_);
            }

            const float x0 = static_cast<float>(cx * iron_horizon::sim::kChunkSizeTiles) * kTileMeters;
            const float z0 = static_cast<float>(cy * iron_horizon::sim::kChunkSizeTiles) * kTileMeters;
            const float span = static_cast<float>(iron_horizon::sim::kChunkSizeTiles) * kTileMeters;
            vis.bounds = godot::AABB(godot::Vector3(x0, -2.0f, z0),
                                     godot::Vector3(span, 14.0f, span));

            vis.instance_rid = rs->instance_create();
            rs->instance_set_scenario(vis.instance_rid, scenario_rid_);
            rs->instance_set_base(vis.instance_rid, vis.mesh->get_rid());
            rs->instance_set_transform(vis.instance_rid, godot::Transform3D());
            rs->instance_set_visible(vis.instance_rid, true);
            chunks_.push_back(std::move(vis));
        }
    }

    // Dynamic water / flood basin plane
    water_mesh_ = BuildWaterPlaneMesh(terrain);
    if (water_mat_.is_valid() && water_mesh_.is_valid() && water_mesh_->get_surface_count() > 0) {
        water_mesh_->surface_set_material(0, water_mat_);
    }
    water_instance_rid_ = rs->instance_create();
    rs->instance_set_scenario(water_instance_rid_, scenario_rid_);
    rs->instance_set_base(water_instance_rid_, water_mesh_->get_rid());
    flood_plane_y_m_ = -0.45f;
    rs->instance_set_transform(
        water_instance_rid_,
        godot::Transform3D(godot::Basis(), godot::Vector3(0.0f, flood_plane_y_m_, 0.0f)));

    // Bridges mesh (intact decks & abutments)
    bridge_mesh_ = BuildBridgeMesh(terrain);
    has_bridge_geometry_ = bridge_mesh_.is_valid() && bridge_mesh_->get_surface_count() > 0;
    if (has_bridge_geometry_) {
        if (bridge_mat_.is_valid()) {
            bridge_mesh_->surface_set_material(0, bridge_mat_);
        }
        bridge_instance_rid_ = rs->instance_create();
        rs->instance_set_scenario(bridge_instance_rid_, scenario_rid_);
        rs->instance_set_base(bridge_instance_rid_, bridge_mesh_->get_rid());
        rs->instance_set_transform(bridge_instance_rid_, godot::Transform3D());
    }

    last_global_version_ = terrain.GlobalTerrainVersion();
}

void TerrainChunkBuilder::SyncDirtyChunks(const iron_horizon::sim::TerrainGrid& terrain) {
    auto* rs = godot::RenderingServer::get_singleton();
    if (rs == nullptr || chunks_.empty()) {
        return;
    }

    // Animate rising flood basin water height smoothly from TilePacked4B flood wave step.
    const float target_flood_y =
        terrain.IsDamBreached()
            ? (-0.45f + 0.95f * (static_cast<float>(terrain.CurrentFloodWaveStep()) / 15.0f))
            : -0.45f;
    if (target_flood_y != flood_plane_y_m_) {
        flood_plane_y_m_ = target_flood_y;
        if (water_instance_rid_.is_valid()) {
            rs->instance_set_transform(
                water_instance_rid_,
                godot::Transform3D(godot::Basis(), godot::Vector3(0.0f, flood_plane_y_m_, 0.0f)));
        }
        if (water_mat_.is_valid()) {
            water_mat_->set_shader_parameter(
                "flood_wave_progress",
                static_cast<float>(terrain.CurrentFloodWaveStep()) / 15.0f);
        }
    }

    if (terrain.GlobalTerrainVersion() == last_global_version_) {
        return;
    }
    last_global_version_ = terrain.GlobalTerrainVersion();

    const uint16_t cx_count = terrain.ChunksX();
    for (auto& chunk : chunks_) {
        const uint32_t cidx = static_cast<uint32_t>(chunk.cy) * cx_count + chunk.cx;
        const uint32_t ver = terrain.ChunkVersion(cidx);
        if (ver != chunk.built_version) {
            chunk.built_version = ver;
            chunk.mesh = BuildChunkMesh(terrain, chunk.cx, chunk.cy);
            if (terrain_mat_.is_valid() && chunk.mesh.is_valid() &&
                chunk.mesh->get_surface_count() > 0) {
                chunk.mesh->surface_set_material(0, terrain_mat_);
            }
            if (chunk.instance_rid.is_valid() && chunk.mesh.is_valid()) {
                rs->instance_set_base(chunk.instance_rid, chunk.mesh->get_rid());
            }
        }
    }

    if (has_bridge_geometry_ && bridge_instance_rid_.is_valid()) {
        bridge_mesh_ = BuildBridgeMesh(terrain);
        if (bridge_mat_.is_valid() && bridge_mesh_.is_valid() &&
            bridge_mesh_->get_surface_count() > 0) {
            bridge_mesh_->surface_set_material(0, bridge_mat_);
        }
        rs->instance_set_base(bridge_instance_rid_, bridge_mesh_->get_rid());
    }
}

uint32_t TerrainChunkBuilder::UpdateFrustumVisibility(
    const godot::TypedArray<godot::Plane>& frustum_planes, bool has_camera) {
    auto* rs = godot::RenderingServer::get_singleton();
    uint32_t draw_calls = 0U;

    for (auto& chunk : chunks_) {
        const bool vis = !has_camera || !AabbOutsideFrustum(chunk.bounds, frustum_planes);
        if (vis != chunk.visible && rs != nullptr && chunk.instance_rid.is_valid()) {
            rs->instance_set_visible(chunk.instance_rid, vis);
        }
        chunk.visible = vis;
        if (vis) {
            ++draw_calls;
        }
    }
    if (water_instance_rid_.is_valid()) {
        ++draw_calls;
    }
    if (has_bridge_geometry_ && bridge_instance_rid_.is_valid()) {
        ++draw_calls;
    }
    return draw_calls;
}

godot::Ref<godot::ArrayMesh> TerrainChunkBuilder::BuildChunkMesh(
    const iron_horizon::sim::TerrainGrid& terrain, uint16_t cx, uint16_t cy) {
    godot::PackedVector3Array verts;
    godot::PackedVector3Array normals;
    godot::PackedVector2Array uvs;
    godot::PackedColorArray colors;
    godot::PackedInt32Array indices;

    const int32_t tx0 = static_cast<int32_t>(cx) * iron_horizon::sim::kChunkSizeTiles;
    const int32_t ty0 = static_cast<int32_t>(cy) * iron_horizon::sim::kChunkSizeTiles;
    const float inv_w = 1.0f / static_cast<float>(terrain.Width());
    const float inv_h = 1.0f / static_cast<float>(terrain.Height());

    auto push_quad = [&](godot::Vector3 p0, godot::Vector3 p1, godot::Vector3 p2, godot::Vector3 p3,
                         godot::Vector3 n, godot::Vector2 uv0, godot::Vector2 uv1,
                         godot::Vector2 uv2, godot::Vector2 uv3, godot::Color col) {
        const int32_t base = static_cast<int32_t>(verts.size());
        verts.push_back(p0);
        verts.push_back(p1);
        verts.push_back(p2);
        verts.push_back(p3);
        for (int i = 0; i < 4; ++i) {
            normals.push_back(n);
            colors.push_back(col);
        }
        uvs.push_back(uv0);
        uvs.push_back(uv1);
        uvs.push_back(uv2);
        uvs.push_back(uv3);
        indices.push_back(base);
        indices.push_back(base + 1);
        indices.push_back(base + 2);
        indices.push_back(base);
        indices.push_back(base + 2);
        indices.push_back(base + 3);
    };

    const godot::Color cliff_col(0.05f, 0.10f, 0.85f, 0.0f);

    for (int32_t ly = 0; ly < iron_horizon::sim::kChunkSizeTiles; ++ly) {
        for (int32_t lx = 0; lx < iron_horizon::sim::kChunkSizeTiles; ++lx) {
            const int32_t tx = tx0 + lx;
            const int32_t ty = ty0 + ly;
            if (!terrain.InBounds(tx, ty)) {
                continue;
            }
            const auto& tile = terrain.At(tx, ty);
            const float y = TileTopHeight(tile);
            const float x0 = static_cast<float>(tx) * kTileMeters;
            const float z0 = static_cast<float>(ty) * kTileMeters;
            const float x1 = x0 + kTileMeters;
            const float z1 = z0 + kTileMeters;

            // Global normalized map UV for seamless 60 FPS FoW texture sampling
            const float u0 = static_cast<float>(tx) * inv_w;
            const float v0 = static_cast<float>(ty) * inv_h;
            const float u1 = static_cast<float>(tx + 1) * inv_w;
            const float v1 = static_cast<float>(ty + 1) * inv_h;

            const godot::Color splat = EncodeBiomeSplat(tile);
            push_quad({x0, y, z0}, {x1, y, z0}, {x1, y, z1}, {x0, y, z1}, {0.0f, 1.0f, 0.0f},
                      {u0, v0}, {u1, v0}, {u1, v1}, {u0, v1}, splat);

            // Deterministic cliff skirts against lower neighbors (+X, -X, +Z, -Z)
            auto add_skirt = [&](int32_t nx, int32_t ny, godot::Vector3 a, godot::Vector3 b,
                                 godot::Vector3 n) {
                const float ny_h =
                    terrain.InBounds(nx, ny) ? TileTopHeight(terrain.At(nx, ny)) : -1.5f;
                if (y - ny_h > 0.1f) {
                    push_quad({a.x, y, a.z}, {b.x, y, b.z}, {b.x, ny_h, b.z}, {a.x, ny_h, a.z}, n,
                              {u0, v0}, {u1, v0}, {u1, v1}, {u0, v1}, cliff_col);
                }
            };
            add_skirt(tx + 1, ty, {x1, 0, z0}, {x1, 0, z1}, {1, 0, 0});
            add_skirt(tx - 1, ty, {x0, 0, z1}, {x0, 0, z0}, {-1, 0, 0});
            add_skirt(tx, ty + 1, {x1, 0, z1}, {x0, 0, z1}, {0, 0, 1});
            add_skirt(tx, ty - 1, {x0, 0, z0}, {x1, 0, z0}, {0, 0, -1});
        }
    }

    godot::Ref<godot::ArrayMesh> mesh;
    mesh.instantiate();
    if (!verts.is_empty()) {
        godot::Array arrays;
        arrays.resize(godot::Mesh::ARRAY_MAX);
        arrays[godot::Mesh::ARRAY_VERTEX] = verts;
        arrays[godot::Mesh::ARRAY_NORMAL] = normals;
        arrays[godot::Mesh::ARRAY_TEX_UV] = uvs;
        arrays[godot::Mesh::ARRAY_COLOR] = colors;
        arrays[godot::Mesh::ARRAY_INDEX] = indices;
        mesh->add_surface_from_arrays(godot::Mesh::PRIMITIVE_TRIANGLES, arrays);
    }
    return mesh;
}

godot::Ref<godot::ArrayMesh> TerrainChunkBuilder::BuildBridgeMesh(
    const iron_horizon::sim::TerrainGrid& terrain) {
    godot::PackedVector3Array verts;
    godot::PackedVector3Array normals;
    godot::PackedVector2Array uvs;
    godot::PackedColorArray colors;
    godot::PackedInt32Array indices;

    const float inv_w = 1.0f / static_cast<float>(terrain.Width());
    const float inv_h = 1.0f / static_cast<float>(terrain.Height());

    for (int32_t ty = 0; ty < terrain.Height(); ++ty) {
        for (int32_t tx = 0; tx < terrain.Width(); ++tx) {
            const auto& tile = terrain.At(tx, ty);
            if (!tile.HasBridge()) {
                continue;
            }
            const float x0 = static_cast<float>(tx) * kTileMeters;
            const float z0 = static_cast<float>(ty) * kTileMeters;
            const float x1 = x0 + kTileMeters;
            const float z1 = z0 + kTileMeters;
            const float deck_y = static_cast<float>(tile.Elevation()) * kElevStepMeters + 0.35f;
            const float u0 = static_cast<float>(tx) * inv_w;
            const float v0 = static_cast<float>(ty) * inv_h;
            const float u1 = static_cast<float>(tx + 1) * inv_w;
            const float v1 = static_cast<float>(ty + 1) * inv_h;

            // Intact bridge = full concrete road deck; destroyed bridge = broken abutment stubs
            const float inset = tile.IsBridgeIntact() ? 0.0f : 0.95f;
            const godot::Color col =
                tile.IsBridgeIntact() ? godot::Color(0.05f, 0.05f, 0.15f, 0.75f)
                                      : godot::Color(0.10f, 0.10f, 0.80f, 0.0f);

            const int32_t base = static_cast<int32_t>(verts.size());
            verts.push_back({x0 + inset, deck_y, z0 + inset});
            verts.push_back({x1 - inset, deck_y, z0 + inset});
            verts.push_back({x1 - inset, deck_y, z1 - inset});
            verts.push_back({x0 + inset, deck_y, z1 - inset});
            for (int i = 0; i < 4; ++i) {
                normals.push_back({0.0f, 1.0f, 0.0f});
                colors.push_back(col);
            }
            uvs.push_back({u0, v0});
            uvs.push_back({u1, v0});
            uvs.push_back({u1, v1});
            uvs.push_back({u0, v1});
            indices.push_back(base);
            indices.push_back(base + 1);
            indices.push_back(base + 2);
            indices.push_back(base);
            indices.push_back(base + 2);
            indices.push_back(base + 3);
        }
    }

    godot::Ref<godot::ArrayMesh> mesh;
    mesh.instantiate();
    if (!verts.is_empty()) {
        godot::Array arrays;
        arrays.resize(godot::Mesh::ARRAY_MAX);
        arrays[godot::Mesh::ARRAY_VERTEX] = verts;
        arrays[godot::Mesh::ARRAY_NORMAL] = normals;
        arrays[godot::Mesh::ARRAY_TEX_UV] = uvs;
        arrays[godot::Mesh::ARRAY_COLOR] = colors;
        arrays[godot::Mesh::ARRAY_INDEX] = indices;
        mesh->add_surface_from_arrays(godot::Mesh::PRIMITIVE_TRIANGLES, arrays);
    }
    return mesh;
}

godot::Ref<godot::ArrayMesh> TerrainChunkBuilder::BuildWaterPlaneMesh(
    const iron_horizon::sim::TerrainGrid& terrain) {
    const float w_m = static_cast<float>(terrain.Width()) * kTileMeters;
    const float h_m = static_cast<float>(terrain.Height()) * kTileMeters;

    godot::PackedVector3Array verts;
    godot::PackedVector3Array normals;
    godot::PackedVector2Array uvs;
    godot::PackedInt32Array indices;

    verts.push_back({0.0f, 0.0f, 0.0f});
    verts.push_back({w_m, 0.0f, 0.0f});
    verts.push_back({w_m, 0.0f, h_m});
    verts.push_back({0.0f, 0.0f, h_m});
    for (int i = 0; i < 4; ++i) {
        normals.push_back({0.0f, 1.0f, 0.0f});
    }
    uvs.push_back({0.0f, 0.0f});
    uvs.push_back({1.0f, 0.0f});
    uvs.push_back({1.0f, 1.0f});
    uvs.push_back({0.0f, 1.0f});
    indices.push_back(0);
    indices.push_back(1);
    indices.push_back(2);
    indices.push_back(0);
    indices.push_back(2);
    indices.push_back(3);

    godot::Ref<godot::ArrayMesh> mesh;
    mesh.instantiate();
    godot::Array arrays;
    arrays.resize(godot::Mesh::ARRAY_MAX);
    arrays[godot::Mesh::ARRAY_VERTEX] = verts;
    arrays[godot::Mesh::ARRAY_NORMAL] = normals;
    arrays[godot::Mesh::ARRAY_TEX_UV] = uvs;
    arrays[godot::Mesh::ARRAY_INDEX] = indices;
    mesh->add_surface_from_arrays(godot::Mesh::PRIMITIVE_TRIANGLES, arrays);
    return mesh;
}

}  // namespace iron_horizon::gdext
