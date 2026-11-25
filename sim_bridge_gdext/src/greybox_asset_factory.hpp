#pragma once

#include <cstdint>
#include <string_view>

#include <godot_cpp/classes/array_mesh.hpp>
#include <godot_cpp/classes/image_texture.hpp>
#include <godot_cpp/classes/ref.hpp>

namespace iron_horizon::gdext {

enum class GreyboxProfile : uint8_t {
    InfantryRifle = 0,
    InfantryAtgm = 1,
    InfantryEngineer = 2,
    InfantryStealth = 3,
    LightRover = 4,
    MbtTracked = 5,
    Harvester = 6,
    ArtilleryMlrs = 7,
    StrikeJet = 8,
    Gunship = 9,
    McrVehicle = 10,
    BuildingHq = 11,
    BuildingPower = 12,
    BuildingRefinery = 13,
    BuildingBarracks = 14,
    BuildingWarFactory = 15,
    BuildingAirfield = 16,
    TurretCiws = 17,
    TurretSam = 18,
    FpvSwarm = 19,
};

struct GeneratedMeshPair {
    godot::Ref<godot::ArrayMesh> hull_mesh{};
    godot::Ref<godot::ArrayMesh> turret_mesh{};  // Valid only for turreted profiles
    bool uses_vat{false};
};

struct InfantryVatBundle {
    godot::Ref<godot::ArrayMesh> mesh{};
    godot::Ref<godot::ImageTexture> pos_vat_tex{};
    godot::Ref<godot::ImageTexture> nrm_vat_tex{};
    int32_t vertex_count{0};
    int32_t frames_per_clip{8};
    int32_t clip_count{4};  // 0=Idle, 1=Sprint, 2=Fire, 3=KneelProne
};

// Generates silhouette-distinct Day-1 military 3D meshes with baked Vertex PartMask (COLOR)
// and RGBA16F mini-VAT textures for infantry squads.
class GreyboxAssetFactory {
public:
    static GreyboxProfile ParseProfile(std::string_view name) noexcept;

    static GeneratedMeshPair BuildArchetypeMesh(GreyboxProfile profile);
    static InfantryVatBundle BuildInfantryVatAsset(GreyboxProfile profile);

    // Tactical overlay & strategic icon primitives (instanced via MultiMesh, zero ImmediateMesh).
    static godot::Ref<godot::ArrayMesh> BuildGroundQuadMesh(float half_extent);
    static godot::Ref<godot::ArrayMesh> BuildStrategicIconMesh();
};

}  // namespace iron_horizon::gdext
