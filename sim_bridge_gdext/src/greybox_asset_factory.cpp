#include "greybox_asset_factory.hpp"

#include <cmath>
#include <vector>

#include <godot_cpp/classes/image.hpp>
#include <godot_cpp/classes/mesh.hpp>
#include <godot_cpp/variant/array.hpp>
#include <godot_cpp/variant/color.hpp>
#include <godot_cpp/variant/packed_byte_array.hpp>
#include <godot_cpp/variant/packed_color_array.hpp>
#include <godot_cpp/variant/packed_int32_array.hpp>
#include <godot_cpp/variant/packed_vector2_array.hpp>
#include <godot_cpp/variant/packed_vector3_array.hpp>
#include <godot_cpp/variant/vector2.hpp>
#include <godot_cpp/variant/vector3.hpp>

namespace iron_horizon::gdext {

namespace {

// Vertex PartMask encoding:
// UV2.x = PartId: 0.00 = Hull/Static, 0.25 = Tread/Wheel, 0.50 = SpinRadar/Rotor/Turbine,
//                 0.75 = Barrel/Launcher (recoil + -15 deg droop), 1.00 = EmissiveCore
// UV2.y = Normalized local pivot Y in [0, 1] (maps [-2.0m, +4.0m])
// COLOR = Neutral white * baked ambient occlusion [0.5, 1.0] (multiplies cleanly with MultiMesh team tint)
constexpr float kPartHull = 0.0f;
constexpr float kPartTread = 0.25f;
constexpr float kPartSpin = 0.50f;
constexpr float kPartBarrel = 0.75f;
constexpr float kPartEmissive = 1.00f;

float EncodePivotY(float y) {
    const float n = (y + 2.0f) / 6.0f;
    return n < 0.0f ? 0.0f : (n > 1.0f ? 1.0f : n);
}

struct MeshBuilder {
    godot::PackedVector3Array verts{};
    godot::PackedVector3Array normals{};
    godot::PackedVector2Array uvs{};
    godot::PackedVector2Array uv2s{};
    godot::PackedColorArray colors{};
    godot::PackedInt32Array indices{};

    void AddBox(godot::Vector3 center, godot::Vector3 size, float part_id,
                godot::Vector3 pivot = godot::Vector3(0.0f, 0.0f, 0.0f), float ao = 1.0f) {
        const float hx = size.x * 0.5f;
        const float hy = size.y * 0.5f;
        const float hz = size.z * 0.5f;
        const godot::Color col(ao, ao, ao, 1.0f);
        const godot::Vector2 part_uv2(part_id, EncodePivotY(pivot.y));

        struct Face {
            godot::Vector3 n;
            godot::Vector3 v[4];
        };
        const Face faces[6] = {
            {{0, 0, 1}, {{-hx, -hy, hz}, {hx, -hy, hz}, {hx, hy, hz}, {-hx, hy, hz}}},
            {{0, 0, -1}, {{hx, -hy, -hz}, {-hx, -hy, -hz}, {-hx, hy, -hz}, {hx, hy, -hz}}},
            {{1, 0, 0}, {{hx, -hy, hz}, {hx, -hy, -hz}, {hx, hy, -hz}, {hx, hy, hz}}},
            {{-1, 0, 0}, {{-hx, -hy, -hz}, {-hx, -hy, hz}, {-hx, hy, hz}, {-hx, hy, -hz}}},
            {{0, 1, 0}, {{-hx, hy, hz}, {hx, hy, hz}, {hx, hy, -hz}, {-hx, hy, -hz}}},
            {{0, -1, 0}, {{-hx, -hy, -hz}, {hx, -hy, -hz}, {hx, -hy, hz}, {-hx, -hy, hz}}},
        };
        const godot::Vector2 face_uv[4] = {{0, 0}, {1, 0}, {1, 1}, {0, 1}};

        for (const Face& f : faces) {
            const int32_t base = static_cast<int32_t>(verts.size());
            for (int i = 0; i < 4; ++i) {
                verts.push_back(center + f.v[i]);
                normals.push_back(f.n);
                uvs.push_back(face_uv[i]);
                uv2s.push_back(part_uv2);
                colors.push_back(col);
            }
            indices.push_back(base);
            indices.push_back(base + 1);
            indices.push_back(base + 2);
            indices.push_back(base);
            indices.push_back(base + 2);
            indices.push_back(base + 3);
        }
    }

    void AddBeveledWedge(godot::Vector3 center, godot::Vector3 size, float top_scale_x,
                         float top_scale_z, float part_id,
                         godot::Vector3 pivot = godot::Vector3(0.0f, 0.0f, 0.0f), float ao = 1.0f) {
        const float hx = size.x * 0.5f;
        const float hy = size.y * 0.5f;
        const float hz = size.z * 0.5f;
        const float tx = hx * top_scale_x;
        const float tz = hz * top_scale_z;
        const godot::Color col(ao, ao, ao, 1.0f);
        const godot::Vector2 part_uv2(part_id, EncodePivotY(pivot.y));

        const godot::Vector3 b0(-hx, -hy, hz);
        const godot::Vector3 b1(hx, -hy, hz);
        const godot::Vector3 b2(hx, -hy, -hz);
        const godot::Vector3 b3(-hx, -hy, -hz);
        const godot::Vector3 t0(-tx, hy, tz);
        const godot::Vector3 t1(tx, hy, tz);
        const godot::Vector3 t2(tx, hy, -tz);
        const godot::Vector3 t3(-tx, hy, -tz);

        auto push_quad = [&](godot::Vector3 p0, godot::Vector3 p1, godot::Vector3 p2,
                             godot::Vector3 p3) {
            godot::Vector3 n = (p1 - p0).cross(p2 - p0).normalized();
            if (n.length_squared() < 1e-6f) {
                n = godot::Vector3(0.0f, 1.0f, 0.0f);
            }
            const int32_t base = static_cast<int32_t>(verts.size());
            verts.push_back(center + p0);
            verts.push_back(center + p1);
            verts.push_back(center + p2);
            verts.push_back(center + p3);
            for (int i = 0; i < 4; ++i) {
                normals.push_back(n);
                uv2s.push_back(part_uv2);
                colors.push_back(col);
            }
            uvs.push_back({0, 0});
            uvs.push_back({1, 0});
            uvs.push_back({1, 1});
            uvs.push_back({0, 1});
            indices.push_back(base);
            indices.push_back(base + 1);
            indices.push_back(base + 2);
            indices.push_back(base);
            indices.push_back(base + 2);
            indices.push_back(base + 3);
        };

        push_quad(b0, b1, t1, t0);  // front sloped glacis
        push_quad(b2, b3, t3, t2);  // rear
        push_quad(b1, b2, t2, t1);  // right
        push_quad(b3, b0, t0, t3);  // left
        push_quad(t0, t1, t2, t3);  // top
        push_quad(b3, b2, b1, b0);  // bottom
    }

    godot::Ref<godot::ArrayMesh> Finalize() const {
        godot::Ref<godot::ArrayMesh> mesh;
        mesh.instantiate();
        godot::Array arrays;
        arrays.resize(godot::Mesh::ARRAY_MAX);
        arrays[godot::Mesh::ARRAY_VERTEX] = verts;
        arrays[godot::Mesh::ARRAY_NORMAL] = normals;
        arrays[godot::Mesh::ARRAY_TEX_UV] = uvs;
        arrays[godot::Mesh::ARRAY_TEX_UV2] = uv2s;
        arrays[godot::Mesh::ARRAY_COLOR] = colors;
        arrays[godot::Mesh::ARRAY_INDEX] = indices;
        mesh->add_surface_from_arrays(godot::Mesh::PRIMITIVE_TRIANGLES, arrays);
        return mesh;
    }
};

// Half-float (IEEE 754 binary16) encoder for RGBA16F VAT textures.
uint16_t FloatToHalf(float value) {
    uint32_t bits = 0U;
    static_assert(sizeof(float) == sizeof(uint32_t));
    __builtin_memcpy(&bits, &value, sizeof(bits));
    const uint32_t sign = (bits >> 16) & 0x8000U;
    int32_t exp = static_cast<int32_t>((bits >> 23) & 0xFFU) - 127 + 15;
    uint32_t mant = bits & 0x007FFFFFU;
    if (exp <= 0) {
        if (exp < -10) {
            return static_cast<uint16_t>(sign);
        }
        mant = (mant | 0x00800000U) >> (1 - exp);
        return static_cast<uint16_t>(sign | (mant >> 13));
    }
    if (exp >= 31) {
        return static_cast<uint16_t>(sign | 0x7C00U);
    }
    return static_cast<uint16_t>(sign | (static_cast<uint32_t>(exp) << 10) | (mant >> 13));
}

void WriteRgba16fPixel(uint8_t* dst, float r, float g, float b, float a) {
    const uint16_t vals[4] = {FloatToHalf(r), FloatToHalf(g), FloatToHalf(b), FloatToHalf(a)};
    __builtin_memcpy(dst, vals, sizeof(vals));
}

}  // namespace

GreyboxProfile GreyboxAssetFactory::ParseProfile(std::string_view name) noexcept {
    if (name == "infantry_rifle") return GreyboxProfile::InfantryRifle;
    if (name == "infantry_atgm") return GreyboxProfile::InfantryAtgm;
    if (name == "infantry_engineer") return GreyboxProfile::InfantryEngineer;
    if (name == "infantry_stealth") return GreyboxProfile::InfantryStealth;
    if (name == "light_rover") return GreyboxProfile::LightRover;
    if (name == "mbt_tracked") return GreyboxProfile::MbtTracked;
    if (name == "harvester") return GreyboxProfile::Harvester;
    if (name == "artillery_mlrs") return GreyboxProfile::ArtilleryMlrs;
    if (name == "strike_jet") return GreyboxProfile::StrikeJet;
    if (name == "gunship") return GreyboxProfile::Gunship;
    if (name == "mcr_vehicle") return GreyboxProfile::McrVehicle;
    if (name == "building_hq") return GreyboxProfile::BuildingHq;
    if (name == "building_power") return GreyboxProfile::BuildingPower;
    if (name == "building_refinery") return GreyboxProfile::BuildingRefinery;
    if (name == "building_barracks") return GreyboxProfile::BuildingBarracks;
    if (name == "building_war_factory") return GreyboxProfile::BuildingWarFactory;
    if (name == "building_airfield") return GreyboxProfile::BuildingAirfield;
    if (name == "turret_ciws") return GreyboxProfile::TurretCiws;
    if (name == "turret_sam") return GreyboxProfile::TurretSam;
    if (name == "fpv_swarm") return GreyboxProfile::FpvSwarm;
    return GreyboxProfile::MbtTracked;
}

GeneratedMeshPair GreyboxAssetFactory::BuildArchetypeMesh(GreyboxProfile profile) {
    GeneratedMeshPair out{};
    MeshBuilder hull{};
    MeshBuilder turret{};
    bool has_turret = false;

    switch (profile) {
        case GreyboxProfile::InfantryRifle:
        case GreyboxProfile::InfantryAtgm:
        case GreyboxProfile::InfantryEngineer:
        case GreyboxProfile::InfantryStealth: {
            out.uses_vat = true;
            const InfantryVatBundle vat = BuildInfantryVatAsset(profile);
            out.hull_mesh = vat.mesh;
            return out;
        }
        case GreyboxProfile::MbtTracked: {
            has_turret = true;
            // Hull: sloped glacis + twin armored tracks + engine grille
            hull.AddBeveledWedge({0.0f, 0.45f, 0.0f}, {1.50f, 0.55f, 2.55f}, 0.85f, 0.80f,
                                 kPartHull);
            hull.AddBox({-0.86f, 0.30f, 0.0f}, {0.34f, 0.56f, 2.65f}, kPartTread, {0, 0, 0}, 0.8f);
            hull.AddBox({0.86f, 0.30f, 0.0f}, {0.34f, 0.56f, 2.65f}, kPartTread, {0, 0, 0}, 0.8f);
            hull.AddBox({0.0f, 0.72f, -0.82f}, {1.10f, 0.16f, 0.55f}, kPartEmissive);

            // Turret: beveled bustle + long 120mm cannon barrel w/ pivot for recoil & droop
            turret.AddBeveledWedge({0.0f, 0.96f, -0.10f}, {1.25f, 0.44f, 1.45f}, 0.78f, 0.78f,
                                   kPartHull);
            turret.AddBox({0.0f, 0.98f, 1.30f}, {0.16f, 0.16f, 1.85f}, kPartBarrel,
                          {0.0f, 0.98f, 0.45f});
            turret.AddBox({0.35f, 1.24f, -0.35f}, {0.22f, 0.12f, 0.22f}, kPartEmissive);
            break;
        }
        case GreyboxProfile::LightRover: {
            has_turret = true;
            hull.AddBeveledWedge({0.0f, 0.42f, 0.0f}, {1.15f, 0.45f, 2.05f}, 0.76f, 0.72f,
                                 kPartHull);
            for (float z : {-0.70f, 0.0f, 0.70f}) {
                hull.AddBox({-0.66f, 0.24f, z}, {0.20f, 0.46f, 0.46f}, kPartTread, {0, 0, 0}, 0.8f);
                hull.AddBox({0.66f, 0.24f, z}, {0.20f, 0.46f, 0.46f}, kPartTread, {0, 0, 0}, 0.8f);
            }
            turret.AddBox({0.0f, 0.80f, 0.05f}, {0.58f, 0.30f, 0.70f}, kPartHull);
            turret.AddBox({0.0f, 0.82f, 0.75f}, {0.10f, 0.10f, 0.95f}, kPartBarrel,
                          {0.0f, 0.82f, 0.32f});
            // Spinning EW radar dish
            turret.AddBox({0.0f, 1.18f, -0.25f}, {0.72f, 0.18f, 0.14f}, kPartSpin,
                          {0.0f, 1.18f, -0.25f});
            break;
        }
        case GreyboxProfile::Harvester: {
            hull.AddBeveledWedge({0.0f, 0.52f, 0.10f}, {1.65f, 0.65f, 2.85f}, 0.88f, 0.88f,
                                 kPartHull);
            hull.AddBox({-0.96f, 0.34f, 0.0f}, {0.36f, 0.62f, 2.75f}, kPartTread, {0, 0, 0}, 0.8f);
            hull.AddBox({0.96f, 0.34f, 0.0f}, {0.36f, 0.62f, 2.75f}, kPartTread, {0, 0, 0}, 0.8f);
            // Rear ore hopper + front armored scoop
            hull.AddBox({0.0f, 1.05f, -0.55f}, {1.40f, 0.62f, 1.45f}, kPartEmissive);
            hull.AddBox({0.0f, 0.32f, 1.65f}, {1.85f, 0.44f, 0.42f}, kPartHull);
            break;
        }
        case GreyboxProfile::ArtilleryMlrs: {
            has_turret = true;
            hull.AddBeveledWedge({0.0f, 0.48f, 0.0f}, {1.45f, 0.56f, 2.65f}, 0.85f, 0.85f,
                                 kPartHull);
            hull.AddBox({-0.84f, 0.30f, 0.0f}, {0.32f, 0.56f, 2.55f}, kPartTread, {0, 0, 0}, 0.8f);
            hull.AddBox({0.84f, 0.30f, 0.0f}, {0.32f, 0.56f, 2.55f}, kPartTread, {0, 0, 0}, 0.8f);
            // Elevated MLRS rocket rack
            turret.AddBox({0.0f, 1.16f, -0.25f}, {1.15f, 0.62f, 1.65f}, kPartBarrel,
                          {0.0f, 0.85f, -0.55f});
            turret.AddBox({0.0f, 1.50f, -0.10f}, {0.85f, 0.14f, 0.35f}, kPartEmissive);
            break;
        }
        case GreyboxProfile::StrikeJet: {
            // Swept-wing supersonic strike jet
            hull.AddBeveledWedge({0.0f, 0.25f, 0.20f}, {0.72f, 0.38f, 3.20f}, 0.55f, 0.70f,
                                 kPartHull);
            hull.AddBeveledWedge({0.0f, 0.22f, -0.20f}, {3.40f, 0.12f, 1.35f}, 0.42f, 0.52f,
                                 kPartHull);
            hull.AddBox({-0.46f, 0.60f, -1.15f}, {0.10f, 0.58f, 0.72f}, kPartHull);
            hull.AddBox({0.46f, 0.60f, -1.15f}, {0.10f, 0.58f, 0.72f}, kPartHull);
            hull.AddBox({0.0f, 0.24f, -1.45f}, {0.52f, 0.22f, 0.28f}, kPartEmissive);
            break;
        }
        case GreyboxProfile::Gunship:
        case GreyboxProfile::FpvSwarm: {
            const float s = (profile == GreyboxProfile::FpvSwarm) ? 0.45f : 1.0f;
            hull.AddBeveledWedge({0.0f, 0.35f * s, 0.0f}, {0.95f * s, 0.55f * s, 2.40f * s},
                                 0.65f, 0.72f, kPartHull);
            hull.AddBox({0.0f, 0.35f * s, 0.10f * s}, {2.20f * s, 0.14f * s, 0.55f * s}, kPartHull);
            // Main spinning rotor blades
            hull.AddBox({0.0f, 0.85f * s, 0.10f * s}, {3.20f * s, 0.06f * s, 0.18f * s}, kPartSpin,
                        {0.0f, 0.85f * s, 0.10f * s});
            hull.AddBox({0.0f, 0.85f * s, 0.10f * s}, {0.18f * s, 0.06f * s, 3.20f * s}, kPartSpin,
                        {0.0f, 0.85f * s, 0.10f * s});
            hull.AddBox({0.0f, 0.42f * s, 0.88f * s}, {0.55f * s, 0.26f * s, 0.45f * s},
                        kPartEmissive);
            break;
        }
        case GreyboxProfile::McrVehicle: {
            hull.AddBeveledWedge({0.0f, 0.68f, 0.0f}, {2.25f, 0.92f, 3.50f}, 0.85f, 0.86f,
                                 kPartHull);
            hull.AddBox({-1.26f, 0.40f, 0.0f}, {0.42f, 0.74f, 3.40f}, kPartTread, {0, 0, 0}, 0.8f);
            hull.AddBox({1.26f, 0.40f, 0.0f}, {0.42f, 0.74f, 3.40f}, kPartTread, {0, 0, 0}, 0.8f);
            hull.AddBox({0.0f, 1.38f, -0.55f}, {1.60f, 0.52f, 1.65f}, kPartEmissive);
            hull.AddBox({0.0f, 1.95f, -0.60f}, {1.15f, 0.22f, 0.18f}, kPartSpin,
                        {0.0f, 1.95f, -0.60f});
            break;
        }
        case GreyboxProfile::BuildingHq: {
            // 3x3 tile (9x9m) tiered command fortress + spinning comms dish
            hull.AddBeveledWedge({0.0f, 1.10f, 0.0f}, {7.8f, 2.2f, 7.8f}, 0.82f, 0.82f, kPartHull);
            hull.AddBeveledWedge({0.0f, 2.70f, -0.8f}, {4.4f, 1.4f, 4.2f}, 0.78f, 0.78f, kPartHull);
            hull.AddBox({0.0f, 3.85f, -0.8f}, {2.4f, 0.32f, 0.32f}, kPartSpin, {0.0f, 3.85f, -0.8f});
            hull.AddBox({0.0f, 2.35f, 2.2f}, {3.6f, 0.45f, 1.2f}, kPartEmissive);
            break;
        }
        case GreyboxProfile::BuildingPower: {
            // 2x2 tile (6x6m) reactor + spinning turbine ring
            hull.AddBox({0.0f, 0.65f, 0.0f}, {5.2f, 1.3f, 5.2f}, kPartHull);
            hull.AddBeveledWedge({-1.2f, 2.1f, -0.6f}, {2.0f, 2.4f, 2.0f}, 0.72f, 0.72f, kPartHull);
            hull.AddBeveledWedge({1.2f, 2.1f, -0.6f}, {2.0f, 2.4f, 2.0f}, 0.72f, 0.72f, kPartHull);
            hull.AddBox({0.0f, 2.4f, 1.2f}, {2.2f, 0.45f, 0.45f}, kPartSpin, {0.0f, 2.4f, 1.2f});
            hull.AddBox({0.0f, 1.65f, 1.2f}, {2.8f, 0.65f, 1.3f}, kPartEmissive);
            break;
        }
        case GreyboxProfile::BuildingRefinery: {
            // 3x2 tile (9x6m) smelter hall + twin docking apron + silo
            hull.AddBox({0.0f, 0.90f, -0.6f}, {8.0f, 1.8f, 4.2f}, kPartHull);
            hull.AddBox({-2.4f, 2.45f, -0.9f}, {2.4f, 1.7f, 2.4f}, kPartHull);
            hull.AddBox({2.2f, 2.10f, -0.9f}, {2.2f, 1.1f, 2.2f}, kPartEmissive);
            hull.AddBox({0.0f, 0.25f, 2.0f}, {6.8f, 0.35f, 1.6f}, kPartTread, {0, 0, 0}, 0.85f);
            break;
        }
        case GreyboxProfile::BuildingBarracks: {
            // 2x2 tile (6x6m) armored infantry barracks
            hull.AddBeveledWedge({0.0f, 0.95f, 0.0f}, {5.2f, 1.9f, 5.0f}, 0.84f, 0.84f, kPartHull);
            hull.AddBox({0.0f, 1.35f, 2.1f}, {2.6f, 1.1f, 0.8f}, kPartEmissive);
            break;
        }
        case GreyboxProfile::BuildingWarFactory: {
            // 3x3 tile (9x9m) gantry hall + vehicle exit ramp
            hull.AddBeveledWedge({0.0f, 1.40f, -0.6f}, {8.0f, 2.8f, 6.4f}, 0.86f, 0.90f, kPartHull);
            hull.AddBox({0.0f, 0.25f, 3.0f}, {5.4f, 0.35f, 2.2f}, kPartTread, {0, 0, 0}, 0.85f);
            hull.AddBox({0.0f, 2.95f, -0.6f}, {6.2f, 0.42f, 1.2f}, kPartEmissive);
            break;
        }
        case GreyboxProfile::BuildingAirfield: {
            // 3x3 tile (9x9m) runway deck + control tower + spinning radar
            hull.AddBox({0.0f, 0.24f, 0.0f}, {8.6f, 0.48f, 8.6f}, kPartHull);
            hull.AddBox({-3.1f, 1.85f, -2.6f}, {2.0f, 2.8f, 2.2f}, kPartHull);
            hull.AddBox({-3.1f, 3.55f, -2.6f}, {2.1f, 0.28f, 0.24f}, kPartSpin,
                        {-3.1f, 3.55f, -2.6f});
            hull.AddBox({1.2f, 0.56f, 0.0f}, {4.4f, 0.10f, 7.6f}, kPartEmissive);
            break;
        }
        case GreyboxProfile::TurretCiws:
        case GreyboxProfile::TurretSam: {
            has_turret = true;
            // Armored octagonal pedestal
            hull.AddBeveledWedge({0.0f, 0.65f, 0.0f}, {2.4f, 1.3f, 2.4f}, 0.72f, 0.72f, kPartHull);
            hull.AddBox({0.0f, 1.32f, 0.0f}, {1.5f, 0.24f, 1.5f}, kPartEmissive);

            // Turret head + barrel/launcher carrying kPartBarrel for exact -15 deg blackout/EMP droop!
            turret.AddBeveledWedge({0.0f, 1.75f, 0.0f}, {1.35f, 0.72f, 1.35f}, 0.82f, 0.82f,
                                   kPartHull);
            if (profile == GreyboxProfile::TurretCiws) {
                turret.AddBox({-0.25f, 1.80f, 1.15f}, {0.16f, 0.16f, 1.65f}, kPartBarrel,
                              {0.0f, 1.80f, 0.35f});
                turret.AddBox({0.25f, 1.80f, 1.15f}, {0.16f, 0.16f, 1.65f}, kPartBarrel,
                              {0.0f, 1.80f, 0.35f});
            } else {
                // SAM missile launcher box + spinning tracking radar
                turret.AddBox({0.0f, 2.02f, 0.45f}, {1.15f, 0.56f, 1.55f}, kPartBarrel,
                              {0.0f, 1.85f, 0.0f});
                turret.AddBox({0.0f, 2.55f, -0.30f}, {1.30f, 0.24f, 0.16f}, kPartSpin,
                              {0.0f, 2.55f, -0.30f});
            }
            break;
        }
    }

    out.hull_mesh = hull.Finalize();
    if (has_turret) {
        out.turret_mesh = turret.Finalize();
    }
    return out;
}

InfantryVatBundle GreyboxAssetFactory::BuildInfantryVatAsset(GreyboxProfile profile) {
    InfantryVatBundle bundle{};
    MeshBuilder mb{};

    // Compact tactical trooper silhouette (~1.75m tall): boots, torso armor, helmet, weapon
    mb.AddBox({-0.14f, 0.36f, 0.0f}, {0.18f, 0.72f, 0.20f}, kPartTread);
    mb.AddBox({0.14f, 0.36f, 0.0f}, {0.18f, 0.72f, 0.20f}, kPartTread);
    mb.AddBox({0.0f, 1.02f, 0.0f}, {0.46f, 0.64f, 0.28f}, kPartHull);
    mb.AddBox({0.0f, 1.50f, 0.02f}, {0.30f, 0.30f, 0.30f}, kPartHull);
    if (profile == GreyboxProfile::InfantryAtgm) {
        // Shoulder-mounted ATGM/MANPADS tube
        mb.AddBox({0.28f, 1.32f, 0.18f}, {0.16f, 0.16f, 1.10f}, kPartBarrel);
    } else if (profile == GreyboxProfile::InfantryEngineer) {
        // High-vis backpack & repair torch
        mb.AddBox({0.0f, 1.08f, -0.22f}, {0.36f, 0.46f, 0.22f}, kPartEmissive);
    } else {
        // Assault carbine
        mb.AddBox({0.22f, 1.06f, 0.34f}, {0.10f, 0.12f, 0.72f}, kPartBarrel);
    }

    // Encode vertex index into UV.x normalized so infantry_vat_pbr.gdshader can texelFetch(vat_pos, ivec2(vid, row))
    const int32_t vcount = static_cast<int32_t>(mb.verts.size());
    for (int32_t i = 0; i < vcount; ++i) {
        mb.uvs.set(i, godot::Vector2(static_cast<float>(i), mb.uvs[i].y));
    }

    bundle.mesh = mb.Finalize();
    bundle.vertex_count = vcount;
    bundle.frames_per_clip = 8;
    bundle.clip_count = 4;  // 0=Idle, 1=Sprint, 2=Fire, 3=KneelProne

    const int32_t total_rows = bundle.clip_count * bundle.frames_per_clip;
    godot::PackedByteArray pos_bytes;
    godot::PackedByteArray nrm_bytes;
    pos_bytes.resize(static_cast<int64_t>(vcount) * total_rows * 8);
    nrm_bytes.resize(static_cast<int64_t>(vcount) * total_rows * 8);

    uint8_t* pos_ptr = pos_bytes.ptrw();
    uint8_t* nrm_ptr = nrm_bytes.ptrw();

    for (int32_t clip = 0; clip < bundle.clip_count; ++clip) {
        for (int32_t f = 0; f < bundle.frames_per_clip; ++f) {
            const float phase =
                static_cast<float>(f) / static_cast<float>(bundle.frames_per_clip) * 6.2831853f;
            const int32_t row = clip * bundle.frames_per_clip + f;
            for (int32_t v = 0; v < vcount; ++v) {
                const godot::Vector3 base_p = mb.verts[v];
                const godot::Vector3 base_n = mb.normals[v];
                godot::Vector3 dp(0.0f, 0.0f, 0.0f);

                if (clip == 0) {
                    // Idle breathing
                    dp.y = std::sin(phase) * 0.03f * (base_p.y > 0.7f ? 1.0f : 0.0f);
                } else if (clip == 1) {
                    // Sprint stride
                    const float side = base_p.x >= 0.0f ? 1.0f : -1.0f;
                    if (base_p.y < 0.72f) {
                        dp.z = std::sin(phase) * 0.24f * side;
                        dp.y = std::max(0.0f, std::cos(phase) * 0.08f * side);
                    } else {
                        dp.z = 0.12f;
                        dp.y = std::abs(std::sin(phase)) * 0.06f;
                    }
                } else if (clip == 2) {
                    // Fire recoil pulse
                    if (base_p.y > 0.85f) {
                        dp.z = -std::max(0.0f, std::sin(phase)) * 0.10f;
                    }
                } else {
                    // KneelProne crouch in cover
                    dp.y = -0.35f * (base_p.y > 0.5f ? 1.0f : 0.3f);
                    dp.z = 0.12f * (base_p.y > 0.8f ? 1.0f : 0.0f);
                }

                const int64_t offset = (static_cast<int64_t>(row) * vcount + v) * 8;
                WriteRgba16fPixel(pos_ptr + offset, dp.x, dp.y, dp.z, 1.0f);
                WriteRgba16fPixel(nrm_ptr + offset, base_n.x, base_n.y, base_n.z, 1.0f);
            }
        }
    }

    godot::Ref<godot::Image> pos_img =
        godot::Image::create_from_data(vcount, total_rows, false, godot::Image::FORMAT_RGBAH,
                                       pos_bytes);
    godot::Ref<godot::Image> nrm_img =
        godot::Image::create_from_data(vcount, total_rows, false, godot::Image::FORMAT_RGBAH,
                                       nrm_bytes);
    bundle.pos_vat_tex = godot::ImageTexture::create_from_image(pos_img);
    bundle.nrm_vat_tex = godot::ImageTexture::create_from_image(nrm_img);
    return bundle;
}

godot::Ref<godot::ArrayMesh> GreyboxAssetFactory::BuildGroundQuadMesh(float half_extent) {
    godot::PackedVector3Array verts;
    godot::PackedVector3Array normals;
    godot::PackedVector2Array uvs;
    godot::PackedInt32Array indices;

    verts.push_back({-half_extent, 0.0f, -half_extent});
    verts.push_back({half_extent, 0.0f, -half_extent});
    verts.push_back({half_extent, 0.0f, half_extent});
    verts.push_back({-half_extent, 0.0f, half_extent});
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

godot::Ref<godot::ArrayMesh> GreyboxAssetFactory::BuildStrategicIconMesh() {
    return BuildGroundQuadMesh(1.8f);
}

}  // namespace iron_horizon::gdext
