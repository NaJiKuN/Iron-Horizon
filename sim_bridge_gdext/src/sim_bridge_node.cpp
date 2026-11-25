#include "sim_bridge_node.hpp"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <fstream>
#include <sstream>

#include <godot_cpp/classes/project_settings.hpp>
#include <godot_cpp/classes/rendering_server.hpp>
#include <godot_cpp/classes/resource_loader.hpp>
#include <godot_cpp/classes/shader.hpp>
#include <godot_cpp/classes/viewport.hpp>
#include <godot_cpp/classes/world3d.hpp>
#include <godot_cpp/core/class_db.hpp>
#include <godot_cpp/variant/basis.hpp>
#include <godot_cpp/variant/color.hpp>
#include <godot_cpp/variant/plane.hpp>
#include <godot_cpp/variant/transform3d.hpp>
#include <godot_cpp/variant/utility_functions.hpp>

#include "iron_horizon/serialization/render_state_view.hpp"
#include "iron_horizon/traits/trait_registry.hpp"

namespace iron_horizon::gdext {

namespace {

constexpr float kPi = 3.14159265358979323846f;
constexpr float kCdegToRad = kPi / 18000.0f;
constexpr float kCmToMeters = 0.01f;
constexpr float kTileMeters = static_cast<float>(iron_horizon::sim::kTileSizeMeters);

bool ReadFileToString(const std::string& path, std::string& out) {
    std::ifstream ifs(path);
    if (!ifs.is_open()) {
        return false;
    }
    std::ostringstream oss;
    oss << ifs.rdbuf();
    out = oss.str();
    return true;
}

float LerpAngleRad(float a, float b, float t) noexcept {
    float diff = b - a;
    while (diff > kPi) diff -= 2.0f * kPi;
    while (diff < -kPi) diff += 2.0f * kPi;
    return a + diff * t;
}

std::string JoinPath(const std::string& base, const std::string& rel) {
    if (base.empty()) {
        return rel;
    }
    if (base.back() == '/') {
        return base + rel;
    }
    return base + "/" + rel;
}

void BuildVerticalSliceTerrain(iron_horizon::sim::TerrainGrid& terrain) {
    using namespace iron_horizon::sim;
    const int32_t w = terrain.Width();
    const int32_t h = terrain.Height();

    // Start with passable buildable steppe at elevation 0.
    for (int32_t y = 0; y < h; ++y) {
        for (int32_t x = 0; x < w; ++x) {
            TilePacked4B t{};
            t.SetElevation(0U);
            t.SetPassabilityMask(kPassGround | kPassAmphibious | kPassBuildable);
            t.SetBiomeSplat(0U);
            t.SetSlope(TileSlope::Flat);
            t.SetVariation(static_cast<uint8_t>((x * 7 + y * 13) & 0x07));

            // NW & SE elevated command plateaus (Elevation Tier 1 = 3.0m) with wide ramps
            const bool nw_plateau = (x >= 4 && x <= 28 && y >= 4 && y <= 28);
            const bool se_plateau = (x >= w - 29 && x <= w - 5 && y >= h - 29 && y <= h - 5);
            if (nw_plateau || se_plateau) {
                t.SetElevation(1U);
                t.SetBiomeSplat(3U);  // Concrete/Urban base pad
                const bool on_nw_ramp = nw_plateau && ((x == 28 && y >= 12 && y <= 20) ||
                                                       (y == 28 && x >= 12 && x <= 20));
                const bool on_se_ramp = se_plateau && ((x == w - 29 && y >= h - 21 && y <= h - 13) ||
                                                       (y == h - 29 && x >= w - 21 && x <= w - 13));
                if (on_nw_ramp || on_se_ramp) {
                    t.SetSlope(TileSlope::Ramp);
                }
            }

            // Sandy desert ridge corridor along the flanks (Biome 1)
            if ((x >= 36 && x <= 52 && y >= 72 && y <= 116) ||
                (x >= 76 && x <= 92 && y >= 12 && y <= 56)) {
                t.SetBiomeSplat(1U);
            }

            // Central river channel (x in [61..66]) running North-South with Amphibious/Naval water
            if (x >= 61 && x <= 66 && y >= 10 && y <= h - 11) {
                t.SetElevation(0U);
                t.SetPassabilityMask(kPassNaval | kPassAmphibious);
                t.SetBiomeSplat(2U);
                t.SetFloodBasin(true);
            }

            // Northern tactical flood basin depression
            if (x >= 56 && x <= 71 && y >= 10 && y <= 38) {
                t.SetFloodBasin(true);
            }

            terrain.SetTile(x, y, t);
        }
    }

    // Dual-layer concrete highway bridge across central river (y in [61..66], struct_id = 1)
    for (int32_t y = 61; y <= 66; ++y) {
        for (int32_t x = 61; x <= 66; ++x) {
            terrain.ConfigureBridgeTile(x, y, 1U, true, 0U, true);
        }
    }

    // Bake deterministic BFS flood wave steps from northern dam breach origin.
    const std::array<TileCoord, 2> breach_origins = {TileCoord{63, 10}, TileCoord{64, 10}};
    terrain.BakeFloodBasinWaveSteps(breach_origins);
    terrain.RecomputeAllClearance();
}

// Deterministic Bounded Loose Wedge (<= 1.1 tiles = 3.3m) offsets for 1..5 infantry troopers.
godot::Vector2 InfantrySquadOffsetMeters(uint8_t member_idx, uint8_t squad_alive) noexcept {
    if (squad_alive <= 1U) {
        return {0.0f, 0.0f};
    }
    static constexpr float kOffsets[5][2] = {
        {0.0f, 0.85f},
        {-1.10f, 0.0f},
        {1.10f, 0.0f},
        {-1.55f, -0.95f},
        {1.55f, -0.95f},
    };
    const uint8_t idx = member_idx < 5U ? member_idx : 4U;
    return {kOffsets[idx][0], kOffsets[idx][1]};
}

}  // namespace

IronHorizonSimBridge::IronHorizonSimBridge() {
    bucket_lookup_.fill(-1);
    pending_cmds_.reserve(64U);
    pending_views_.reserve(64U);
    selected_entity_ids_.reserve(256U);
}

IronHorizonSimBridge::~IronHorizonSimBridge() {
    shutdown_match();
}

void IronHorizonSimBridge::_bind_methods() {
    using namespace godot;
    ClassDB::bind_method(D_METHOD("initialize_vertical_slice_match", "data_dir", "local_slot"),
                         &IronHorizonSimBridge::initialize_vertical_slice_match);
    ClassDB::bind_method(D_METHOD("shutdown_match"), &IronHorizonSimBridge::shutdown_match);
    ClassDB::bind_method(D_METHOD("step_frame", "delta_sec", "camera"),
                         &IronHorizonSimBridge::step_frame);
    ClassDB::bind_method(D_METHOD("step_fixed_ticks", "tick_count", "camera"),
                         &IronHorizonSimBridge::step_fixed_ticks);

    ClassDB::bind_method(D_METHOD("issue_move", "unit_ids", "x_m", "z_m", "append_waypoint"),
                         &IronHorizonSimBridge::issue_move);
    ClassDB::bind_method(D_METHOD("issue_attack_move", "unit_ids", "x_m", "z_m", "append_waypoint"),
                         &IronHorizonSimBridge::issue_attack_move);
    ClassDB::bind_method(D_METHOD("issue_attack_entity", "unit_ids", "target_entity_id"),
                         &IronHorizonSimBridge::issue_attack_entity);
    ClassDB::bind_method(D_METHOD("issue_attack_ground", "unit_ids", "x_m", "z_m"),
                         &IronHorizonSimBridge::issue_attack_ground);
    ClassDB::bind_method(
        D_METHOD("issue_draw_formation", "unit_ids", "start_x_m", "start_z_m", "end_x_m", "end_z_m"),
        &IronHorizonSimBridge::issue_draw_formation);
    ClassDB::bind_method(D_METHOD("issue_stop", "unit_ids"), &IronHorizonSimBridge::issue_stop);
    ClassDB::bind_method(D_METHOD("issue_set_stance", "unit_ids", "stance_id"),
                         &IronHorizonSimBridge::issue_set_stance);
    ClassDB::bind_method(D_METHOD("issue_retreat_to_repair", "unit_ids"),
                         &IronHorizonSimBridge::issue_retreat_to_repair);
    ClassDB::bind_method(D_METHOD("issue_deploy_or_pack_mcr", "entity_id"),
                         &IronHorizonSimBridge::issue_deploy_or_pack_mcr);
    ClassDB::bind_method(D_METHOD("issue_place_scaffold", "def_id", "tile_x", "tile_y", "facing"),
                         &IronHorizonSimBridge::issue_place_scaffold);
    ClassDB::bind_method(D_METHOD("issue_enqueue_unit", "def_id", "delta_count"),
                         &IronHorizonSimBridge::issue_enqueue_unit);
    ClassDB::bind_method(
        D_METHOD("issue_set_rally_point", "building_or_cat_id", "per_building_override", "x_m", "z_m"),
        &IronHorizonSimBridge::issue_set_rally_point);

    ClassDB::bind_method(D_METHOD("pick_entity_at_ray", "ray_origin", "ray_dir"),
                         &IronHorizonSimBridge::pick_entity_at_ray);
    ClassDB::bind_method(D_METHOD("pick_ground_point", "ray_origin", "ray_dir"),
                         &IronHorizonSimBridge::pick_ground_point);
    ClassDB::bind_method(D_METHOD("box_select_friendly", "screen_min", "screen_max", "camera"),
                         &IronHorizonSimBridge::box_select_friendly);
    ClassDB::bind_method(D_METHOD("select_same_type_on_screen", "reference_entity_id", "camera"),
                         &IronHorizonSimBridge::select_same_type_on_screen);

    ClassDB::bind_method(D_METHOD("set_selected_units", "unit_ids"),
                         &IronHorizonSimBridge::set_selected_units);
    ClassDB::bind_method(
        D_METHOD("set_formation_preview", "start_x_m", "start_z_m", "end_x_m", "end_z_m", "slot_count"),
        &IronHorizonSimBridge::set_formation_preview);
    ClassDB::bind_method(D_METHOD("clear_formation_preview"),
                         &IronHorizonSimBridge::clear_formation_preview);
    ClassDB::bind_method(D_METHOD("set_build_ghost_preview", "def_id", "tile_x", "tile_y", "active"),
                         &IronHorizonSimBridge::set_build_ghost_preview);
    ClassDB::bind_method(D_METHOD("set_strategic_zoom_active", "active"),
                         &IronHorizonSimBridge::set_strategic_zoom_active);
    ClassDB::bind_method(D_METHOD("set_visual_quality_tier", "tier"),
                         &IronHorizonSimBridge::set_visual_quality_tier);

    ClassDB::bind_method(D_METHOD("get_current_tick"), &IronHorizonSimBridge::get_current_tick);
    ClassDB::bind_method(D_METHOD("get_hud_telemetry"), &IronHorizonSimBridge::get_hud_telemetry);
    ClassDB::bind_method(D_METHOD("get_world_hash_hex"), &IronHorizonSimBridge::get_world_hash_hex);
    ClassDB::bind_method(D_METHOD("get_visible_entity_count"),
                         &IronHorizonSimBridge::get_visible_entity_count);
    ClassDB::bind_method(D_METHOD("get_visible_draw_calls"),
                         &IronHorizonSimBridge::get_visible_draw_calls);
    ClassDB::bind_method(D_METHOD("get_multimesh_alloc_count"),
                         &IronHorizonSimBridge::get_multimesh_alloc_count);
    ClassDB::bind_method(D_METHOD("get_mid_match_multimesh_allocs"),
                         &IronHorizonSimBridge::get_mid_match_multimesh_allocs);
    ClassDB::bind_method(D_METHOD("get_fow_upload_count"),
                         &IronHorizonSimBridge::get_fow_upload_count);
    ClassDB::bind_method(D_METHOD("get_fow_lerp"), &IronHorizonSimBridge::get_fow_lerp);
    ClassDB::bind_method(D_METHOD("get_glb_hot_swapped_count"),
                         &IronHorizonSimBridge::get_glb_hot_swapped_count);
    ClassDB::bind_method(D_METHOD("get_greybox_mesh_count"),
                         &IronHorizonSimBridge::get_greybox_mesh_count);
    ClassDB::bind_method(D_METHOD("get_shader_error_count"),
                         &IronHorizonSimBridge::get_shader_error_count);
    ClassDB::bind_method(D_METHOD("is_initialized"), &IronHorizonSimBridge::is_initialized);
    ClassDB::bind_method(D_METHOD("get_map_size_tiles"), &IronHorizonSimBridge::get_map_size_tiles);
    ClassDB::bind_method(D_METHOD("get_fow_texture"), &IronHorizonSimBridge::get_fow_texture);
    ClassDB::bind_method(D_METHOD("get_radar_blips"), &IronHorizonSimBridge::get_radar_blips);
    ClassDB::bind_method(D_METHOD("get_player_entity_ids", "owner_slot", "only_units"),
                         &IronHorizonSimBridge::get_player_entity_ids);
    ClassDB::bind_method(D_METHOD("get_entity_def_id", "entity_id"),
                         &IronHorizonSimBridge::get_entity_def_id);
    ClassDB::bind_method(D_METHOD("get_entity_world_pos", "entity_id"),
                         &IronHorizonSimBridge::get_entity_world_pos);
}

bool IronHorizonSimBridge::initialize_vertical_slice_match(const godot::String& data_dir,
                                                           int32_t local_slot) {
    shutdown_match();

    local_player_slot_ = static_cast<uint8_t>(std::clamp(local_slot, 0, 3));
    std::string data_root = data_dir.utf8().get_data();
    std::string godot_root;
    if (godot::ProjectSettings::get_singleton() != nullptr) {
        godot_root =
            godot::ProjectSettings::get_singleton()->globalize_path("res://").utf8().get_data();
    }
    if (data_root.empty()) {
        data_root = JoinPath(godot_root, "../data");
    }

    // 1. Initialize deterministic 128x128 SimWorld and build canonical TilePacked4B map.
    if (!world_.Initialize(128U, 128U, 0xA11CE5EED0000003ULL)) {
        godot::UtilityFunctions::push_error("IronHorizonSimBridge: SimWorld::Initialize failed");
        return false;
    }
    BuildVerticalSliceTerrain(world_.Terrain());

    // 2. Load pure-integer ruleset JSONs (BalanceMatrix + vertical_slice_mini + MCR addon).
    std::string json_text;
    std::string err;
    if (!ReadFileToString(JoinPath(data_root, "balance_matrix.json"), json_text) ||
        !world_.LoadBalanceMatrixJson(json_text, err)) {
        godot::UtilityFunctions::push_error(
            godot::String("IronHorizonSimBridge: balance_matrix load failed: ") + err.c_str());
        return false;
    }
    if (!ReadFileToString(JoinPath(data_root, "factions/vertical_slice_mini.json"), json_text) ||
        !world_.LoadFactionPackJson(json_text, err)) {
        godot::UtilityFunctions::push_error(
            godot::String("IronHorizonSimBridge: vertical_slice_mini load failed: ") + err.c_str());
        return false;
    }
    if (ReadFileToString(JoinPath(data_root, "factions/vertical_slice_mcr_addon.json"), json_text)) {
        if (!world_.LoadFactionPackJson(json_text, err)) {
            godot::UtilityFunctions::push_error(
                godot::String("IronHorizonSimBridge: vertical_slice_mcr_addon load failed: ") +
                err.c_str());
            return false;
        }
    }

    // 3. Configure ATC (slot 0) vs VID (slot 1) vertical slice starting bases & forces.
    using namespace iron_horizon::sim;
    world_.ConfigurePlayer(0U, HashId32("atc"), HashId32("atc_sterling_helion_def"), 5000);
    world_.ConfigurePlayer(1U, HashId32("vid"), HashId32("vid_kozlov_heavy_air"), 5000);

    world_.AddSupplyNode({18, 22}, 36000);
    world_.AddSupplyNode({110, 106}, 36000);
    world_.AddSupplyNode({42, 64}, 30000);
    world_.AddSupplyNode({86, 64}, 30000);

    // ATC NW Base & Strike Force
    world_.SpawnEntity(0U, HashId32("atc_command_hq"), TerrainGrid::TileCenterWorld(12, 12), false,
                       {11, 11});
    world_.SpawnEntity(0U, HashId32("atc_power_plant"), TerrainGrid::TileCenterWorld(16, 10), false,
                       {15, 9});
    world_.SpawnEntity(0U, HashId32("atc_supply_refinery"), TerrainGrid::TileCenterWorld(16, 17),
                       false, {15, 16});
    world_.SpawnEntity(0U, HashId32("atc_infantry_barracks"), TerrainGrid::TileCenterWorld(10, 18),
                       false, {9, 17});
    world_.SpawnEntity(0U, HashId32("atc_war_factory"), TerrainGrid::TileCenterWorld(21, 14), false,
                       {20, 13});
    world_.SpawnEntity(0U, HashId32("atc_point_defense_ciws"), TerrainGrid::TileCenterWorld(25, 22),
                       false, {25, 22});
    world_.SpawnEntity(0U, HashId32("atc_command_mcr"), TerrainGrid::TileCenterWorld(22, 24));
    world_.SpawnEntity(0U, HashId32("atc_vanguard_mbt"), TerrainGrid::TileCenterWorld(32, 34));
    world_.SpawnEntity(0U, HashId32("atc_vanguard_mbt"), TerrainGrid::TileCenterWorld(35, 34));
    world_.SpawnEntity(0U, HashId32("atc_sentinel_squad"), TerrainGrid::TileCenterWorld(32, 38));
    world_.SpawnEntity(0U, HashId32("atc_sentinel_squad"), TerrainGrid::TileCenterWorld(36, 38));
    world_.SpawnEntity(0U, HashId32("atc_hound_ew_rover"), TerrainGrid::TileCenterWorld(38, 36));
    world_.SpawnEntity(0U, HashId32("atc_mule_harvester"), TerrainGrid::TileCenterWorld(18, 20));

    // VID SE Base & Force
    world_.SpawnEntity(1U, HashId32("vid_command_hq"), TerrainGrid::TileCenterWorld(114, 114), false,
                       {113, 113});
    world_.SpawnEntity(1U, HashId32("vid_power_plant"), TerrainGrid::TileCenterWorld(110, 116),
                       false, {109, 115});
    world_.SpawnEntity(1U, HashId32("vid_supply_refinery"), TerrainGrid::TileCenterWorld(109, 109),
                       false, {108, 108});
    world_.SpawnEntity(1U, HashId32("vid_infantry_barracks"), TerrainGrid::TileCenterWorld(116, 108),
                       false, {115, 107});
    world_.SpawnEntity(1U, HashId32("vid_war_factory"), TerrainGrid::TileCenterWorld(104, 112),
                       false, {103, 111});
    world_.SpawnEntity(1U, HashId32("vid_point_defense_ciws"), TerrainGrid::TileCenterWorld(101, 103),
                       false, {101, 103});
    world_.SpawnEntity(1U, HashId32("vid_ursus_mbt"), TerrainGrid::TileCenterWorld(92, 92));
    world_.SpawnEntity(1U, HashId32("vid_ursus_mbt"), TerrainGrid::TileCenterWorld(89, 92));
    world_.SpawnEntity(1U, HashId32("vid_shock_guards"), TerrainGrid::TileCenterWorld(92, 88));
    world_.SpawnEntity(1U, HashId32("vid_shock_guards"), TerrainGrid::TileCenterWorld(88, 88));
    world_.SpawnEntity(1U, HashId32("vid_inferno_thermo_mlrs"), TerrainGrid::TileCenterWorld(96, 94));
    world_.SpawnEntity(1U, HashId32("vid_titan_ore_crawler"), TerrainGrid::TileCenterWorld(109, 106));

    world_.RebuildNavigationGraph();
    world_.RefreshSensorsNow();

    // 4. Pre-allocate double-buffered RenderFrameBuffer backing storage ONCE (0 heap allocs/tick!).
    frame_storage_[0].PreallocateOnce(world_.Terrain().Width(), world_.Terrain().Height());
    frame_storage_[1].PreallocateOnce(world_.Terrain().Width(), world_.Terrain().Height());
    curr_idx_ = 0;
    prev_idx_ = 1;

    // 5. Load AssetManifest (hot-swaps real .glb assets + procedural GreyboxAssetFactory fallback).
    if (!manifest_.LoadManifest(JoinPath(data_root, "asset_manifest.json"), godot_root, err)) {
        godot::UtilityFunctions::push_error(
            godot::String("IronHorizonSimBridge: asset_manifest load failed: ") + err.c_str());
        return false;
    }

    // 6. Load & compile all 5 Vulkan Mobile shaders and allocate fixed-capacity MultiMesh pools ONCE.
    LoadAndBindShaders();
    AllocateStaticRenderResources();

    // 7. Extract initial frame into both prev & curr buffers and upload initial FoW textures.
    world_.ExtractRenderState(local_player_slot_, frame_storage_[curr_idx_].view);
    world_.ExtractRenderState(local_player_slot_, frame_storage_[prev_idx_].view);
    UploadFowTexturesFromCurrentFrame();
    UploadFowTexturesFromCurrentFrame();  // Sync both fow_prev and fow_curr to initial sight.
    fow_lerp_ = 1.0f;
    fow_lerp_accum_sec_ = 0.20;
    sim_accum_sec_ = 0.0;
    elapsed_render_sec_ = 0.0;
    initialized_ = true;

    PushInterpolatedRenderFrame(1.0f, nullptr);
    return true;
}

void IronHorizonSimBridge::shutdown_match() {
    FreeRenderResources();
    pending_cmds_.clear();
    pending_views_.clear();
    selected_entity_ids_.clear();
    initialized_ = false;
    visible_draw_calls_ = 0;
    multimesh_alloc_count_ = 0;
    mid_match_multimesh_allocs_ = 0;
    fow_upload_count_ = 0;
}

void IronHorizonSimBridge::LoadAndBindShaders() {
    shader_error_count_ = 0;
    auto* loader = godot::ResourceLoader::get_singleton();

    auto make_shader_mat = [&](const char* res_path) -> godot::Ref<godot::ShaderMaterial> {
        godot::Ref<godot::ShaderMaterial> mat;
        mat.instantiate();
        if (loader == nullptr) {
            ++shader_error_count_;
            return mat;
        }
        godot::Ref<godot::Resource> res = loader->load(godot::String(res_path));
        godot::Ref<godot::Shader> sh = res;
        if (!sh.is_valid() || sh->get_code().is_empty()) {
            ++shader_error_count_;
            godot::UtilityFunctions::push_error(
                godot::String("IronHorizonSimBridge: Failed to load shader: ") + res_path);
            return mat;
        }
        mat->set_shader(sh);
        return mat;
    };

    unit_mat_ = make_shader_mat("res://shaders/unit_pbr_partmask.gdshader");
    infantry_vat_mat_ = make_shader_mat("res://shaders/infantry_vat_pbr.gdshader");
    terrain_mat_ = make_shader_mat("res://shaders/terrain_fow_splat.gdshader");
    water_mat_ = make_shader_mat("res://shaders/water_flood_fow.gdshader");
    overlay_mat_ = make_shader_mat("res://shaders/tactical_ground_overlay.gdshader");

    const float map_w_m = static_cast<float>(world_.Terrain().Width()) * kTileMeters;
    const float map_h_m = static_cast<float>(world_.Terrain().Height()) * kTileMeters;
    const godot::Vector2 map_size_m(map_w_m, map_h_m);

    if (unit_mat_.is_valid()) {
        unit_mat_->set_shader_parameter("map_world_size", map_size_m);
        unit_mat_->set_shader_parameter("fow_lerp", 1.0f);
    }
    if (infantry_vat_mat_.is_valid()) {
        infantry_vat_mat_->set_shader_parameter("map_world_size", map_size_m);
        infantry_vat_mat_->set_shader_parameter("fow_lerp", 1.0f);
        const auto& vat = manifest_.SharedInfantryVat();
        if (vat.pos_vat_tex.is_valid()) {
            infantry_vat_mat_->set_shader_parameter("vat_pos_tex", vat.pos_vat_tex);
        }
        if (vat.nrm_vat_tex.is_valid()) {
            infantry_vat_mat_->set_shader_parameter("vat_nrm_tex", vat.nrm_vat_tex);
        }
        infantry_vat_mat_->set_shader_parameter("frames_per_clip", vat.frames_per_clip);
        infantry_vat_mat_->set_shader_parameter("lod_level", 0);
    }
    if (terrain_mat_.is_valid()) {
        terrain_mat_->set_shader_parameter("map_world_size", map_size_m);
        terrain_mat_->set_shader_parameter("fow_lerp", 1.0f);
    }
    if (water_mat_.is_valid()) {
        water_mat_->set_shader_parameter("map_world_size", map_size_m);
        water_mat_->set_shader_parameter("fow_lerp", 1.0f);
        water_mat_->set_shader_parameter("flood_wave_progress", 0.0f);
    }
}

void IronHorizonSimBridge::AllocateStaticRenderResources() {
    FreeRenderResources();

    auto* rs = godot::RenderingServer::get_singleton();
    if (rs == nullptr) {
        return;
    }

    if (godot::Viewport* vp = get_viewport(); vp != nullptr) {
        godot::Ref<godot::World3D> w3d = vp->find_world_3d();
        if (w3d.is_valid()) {
            scenario_rid_ = w3d->get_scenario();
        }
    }

    // Double-buffered 256x256 R8 Fog-of-War textures (allocated ONCE!)
    fow_img_prev_ =
        godot::Image::create_empty(kFowTexSize, kFowTexSize, false, godot::Image::FORMAT_L8);
    fow_img_curr_ =
        godot::Image::create_empty(kFowTexSize, kFowTexSize, false, godot::Image::FORMAT_L8);
    fow_img_prev_->fill(godot::Color(0.0f, 0.0f, 0.0f, 1.0f));
    fow_img_curr_->fill(godot::Color(0.0f, 0.0f, 0.0f, 1.0f));
    fow_tex_prev_ = godot::ImageTexture::create_from_image(fow_img_prev_);
    fow_tex_curr_ = godot::ImageTexture::create_from_image(fow_img_curr_);

    auto bind_fow_textures = [&](godot::Ref<godot::ShaderMaterial>& mat) {
        if (mat.is_valid()) {
            mat->set_shader_parameter("fow_prev", fow_tex_prev_);
            mat->set_shader_parameter("fow_curr", fow_tex_curr_);
        }
    };
    bind_fow_textures(unit_mat_);
    bind_fow_textures(infantry_vat_mat_);
    bind_fow_textures(terrain_mat_);
    bind_fow_textures(water_mat_);

    // Build deterministic 16x16 terrain chunks + water + bridges
    if (scenario_rid_.is_valid()) {
        terrain_builder_.Initialize(world_.Terrain(), scenario_rid_, terrain_mat_, water_mat_,
                                    terrain_mat_);
    }

    // Pre-allocate fixed-capacity per-bucket MultiMesh pools ONCE at match load!
    bucket_lookup_.fill(-1);
    const auto& entries = manifest_.Entries();
    buckets_.reserve(entries.size());

    for (const auto& entry : entries) {
        if (!entry.hull_mesh.is_valid() || entry.bucket_id >= bucket_lookup_.size()) {
            continue;
        }
        MultiMeshBucket b{};
        b.bucket_id = entry.bucket_id;
        b.bucket_class = entry.bucket_class;
        b.capacity = manifest_.CapacityFor(entry.bucket_class);
        b.has_turret = entry.has_turret && entry.turret_mesh.is_valid();
        b.uses_vat = entry.uses_vat;
        b.scale = entry.scale;

        godot::Ref<godot::ShaderMaterial> hull_mat = b.uses_vat ? infantry_vat_mat_ : unit_mat_;
        if (hull_mat.is_valid() && entry.hull_mesh->get_surface_count() > 0) {
            entry.hull_mesh->surface_set_material(0, hull_mat);
        }

        b.hull_mm_rid = rs->multimesh_create();
        rs->multimesh_allocate_data(b.hull_mm_rid, b.capacity,
                                    godot::RenderingServer::MULTIMESH_TRANSFORM_3D, true, true);
        ++multimesh_alloc_count_;
        rs->multimesh_set_mesh(b.hull_mm_rid, entry.hull_mesh->get_rid());
        rs->multimesh_set_visible_instances(b.hull_mm_rid, 0);
        b.hull_buffer.resize(static_cast<int64_t>(b.capacity) * 20);

        if (scenario_rid_.is_valid()) {
            b.hull_inst_rid = rs->instance_create();
            rs->instance_set_scenario(b.hull_inst_rid, scenario_rid_);
            rs->instance_set_base(b.hull_inst_rid, b.hull_mm_rid);
            rs->instance_set_visible(b.hull_inst_rid, false);
        }

        if (b.has_turret) {
            if (unit_mat_.is_valid() && entry.turret_mesh->get_surface_count() > 0) {
                entry.turret_mesh->surface_set_material(0, unit_mat_);
            }
            b.turret_mm_rid = rs->multimesh_create();
            rs->multimesh_allocate_data(b.turret_mm_rid, b.capacity,
                                        godot::RenderingServer::MULTIMESH_TRANSFORM_3D, true, true);
            ++multimesh_alloc_count_;
            rs->multimesh_set_mesh(b.turret_mm_rid, entry.turret_mesh->get_rid());
            rs->multimesh_set_visible_instances(b.turret_mm_rid, 0);
            b.turret_buffer.resize(static_cast<int64_t>(b.capacity) * 20);

            if (scenario_rid_.is_valid()) {
                b.turret_inst_rid = rs->instance_create();
                rs->instance_set_scenario(b.turret_inst_rid, scenario_rid_);
                rs->instance_set_base(b.turret_inst_rid, b.turret_mm_rid);
                rs->instance_set_visible(b.turret_inst_rid, false);
            }
        }

        bucket_lookup_[b.bucket_id] = static_cast<int32_t>(buckets_.size());
        buckets_.push_back(std::move(b));
    }

    // Pre-allocate Tactical Ground Overlay MultiMeshes (zero ImmediateMesh!)
    overlay_quad_mesh_ = GreyboxAssetFactory::BuildGroundQuadMesh(0.5f);
    if (overlay_mat_.is_valid() && overlay_quad_mesh_->get_surface_count() > 0) {
        overlay_quad_mesh_->surface_set_material(0, overlay_mat_);
    }

    auto alloc_overlay_mm = [&](int32_t cap, godot::RID& mm, godot::RID& inst,
                                godot::PackedFloat32Array& buf,
                                const godot::Ref<godot::ArrayMesh>& mesh) {
        mm = rs->multimesh_create();
        rs->multimesh_allocate_data(mm, cap, godot::RenderingServer::MULTIMESH_TRANSFORM_3D, true,
                                    true);
        ++multimesh_alloc_count_;
        rs->multimesh_set_mesh(mm, mesh->get_rid());
        rs->multimesh_set_visible_instances(mm, 0);
        buf.resize(static_cast<int64_t>(cap) * 20);
        if (scenario_rid_.is_valid()) {
            inst = rs->instance_create();
            rs->instance_set_scenario(inst, scenario_rid_);
            rs->instance_set_base(inst, mm);
            rs->instance_set_visible(inst, false);
        }
    };

    alloc_overlay_mm(256, overlay_sel_mm_, overlay_sel_inst_, overlay_sel_buf_, overlay_quad_mesh_);
    alloc_overlay_mm(256, overlay_hp_mm_, overlay_hp_inst_, overlay_hp_buf_, overlay_quad_mesh_);
    alloc_overlay_mm(200, overlay_form_mm_, overlay_form_inst_, overlay_form_buf_,
                     overlay_quad_mesh_);

    strategic_icon_mesh_ = GreyboxAssetFactory::BuildStrategicIconMesh();
    if (overlay_mat_.is_valid() && strategic_icon_mesh_->get_surface_count() > 0) {
        strategic_icon_mesh_->surface_set_material(0, overlay_mat_);
    }
    alloc_overlay_mm(600, strategic_icon_mm_, strategic_icon_inst_, strategic_icon_buf_,
                     strategic_icon_mesh_);

    if (scenario_rid_.is_valid()) {
        overlay_build_inst_ = rs->instance_create();
        rs->instance_set_scenario(overlay_build_inst_, scenario_rid_);
        rs->instance_set_base(overlay_build_inst_, overlay_quad_mesh_->get_rid());
        rs->instance_set_visible(overlay_build_inst_, false);
    }
}

void IronHorizonSimBridge::FreeRenderResources() {
    terrain_builder_.Clear();
    auto* rs = godot::RenderingServer::get_singleton();
    if (rs != nullptr) {
        auto free_rid_safe = [&](godot::RID& r) {
            if (r.is_valid()) {
                rs->free_rid(r);
                r = godot::RID();
            }
        };
        for (auto& b : buckets_) {
            free_rid_safe(b.hull_inst_rid);
            free_rid_safe(b.hull_mm_rid);
            free_rid_safe(b.turret_inst_rid);
            free_rid_safe(b.turret_mm_rid);
        }
        free_rid_safe(overlay_sel_inst_);
        free_rid_safe(overlay_sel_mm_);
        free_rid_safe(overlay_hp_inst_);
        free_rid_safe(overlay_hp_mm_);
        free_rid_safe(overlay_form_inst_);
        free_rid_safe(overlay_form_mm_);
        free_rid_safe(overlay_build_inst_);
        free_rid_safe(strategic_icon_inst_);
        free_rid_safe(strategic_icon_mm_);
    }
    buckets_.clear();
    bucket_lookup_.fill(-1);
    scenario_rid_ = godot::RID();
}

void IronHorizonSimBridge::QueueLocalCommand(const iron_horizon::sim::CommandHeader& hdr,
                                             const godot::PackedInt32Array& unit_ids) {
    iron_horizon::sim::OwnedLockstepCommand cmd{};
    cmd.hdr = hdr;
    cmd.hdr.turn_id = world_.CurrentTick();
    cmd.hdr.player_slot = local_player_slot_;
    const int64_t n =
        std::min<int64_t>(unit_ids.size(), iron_horizon::sim::kMaxCommandSelection);
    cmd.unit_ids.reserve(static_cast<size_t>(n));
    for (int64_t i = 0; i < n; ++i) {
        if (unit_ids[i] > 0) {
            cmd.unit_ids.push_back(static_cast<uint32_t>(unit_ids[i]));
        }
    }
    cmd.hdr.sel_count = static_cast<uint16_t>(cmd.unit_ids.size());
    pending_cmds_.push_back(std::move(cmd));
}

void IronHorizonSimBridge::ExecuteSingleSimTick() {
    pending_views_.clear();
    for (const auto& c : pending_cmds_) {
        pending_views_.push_back(c.View());
    }
    world_.StepTick(pending_views_);
    pending_cmds_.clear();
    pending_views_.clear();

    // Swap prev/curr pre-allocated RenderFrameBuffers and extract with ZERO heap allocations!
    std::swap(prev_idx_, curr_idx_);
    world_.ExtractRenderState(local_player_slot_, frame_storage_[curr_idx_].view);

    terrain_builder_.SyncDirtyChunks(world_.Terrain());

    if ((world_.CurrentTick() % static_cast<uint32_t>(kFowUploadIntervalTicks)) == 0U) {
        UploadFowTexturesFromCurrentFrame();
        fow_lerp_accum_sec_ = 0.0;
    }
}

void IronHorizonSimBridge::UploadFowTexturesFromCurrentFrame() {
    if (!fow_img_prev_.is_valid() || !fow_img_curr_.is_valid()) {
        return;
    }
    // Shift previous <- current
    fow_img_prev_->copy_from(fow_img_curr_);
    if (fow_tex_prev_.is_valid()) {
        fow_tex_prev_->update(fow_img_prev_);
    }

    // Pack current RenderFrameBuffer fow_r8_grid (128x128) into 256x256 R8 texture (2x2 box blit)
    const uint16_t map_w = world_.Terrain().Width();
    const uint16_t map_h = world_.Terrain().Height();
    const auto& grid = frame_storage_[curr_idx_].fow_r8_grid;

    godot::PackedByteArray bytes;
    bytes.resize(static_cast<int64_t>(kFowTexSize) * kFowTexSize);
    uint8_t* dst = bytes.ptrw();

    for (int32_t py = 0; py < kFowTexSize; ++py) {
        const int32_t ty = (py * static_cast<int32_t>(map_h)) / kFowTexSize;
        const size_t row_src = static_cast<size_t>(ty) * map_w;
        uint8_t* row_dst = dst + static_cast<int64_t>(py) * kFowTexSize;
        for (int32_t px = 0; px < kFowTexSize; ++px) {
            const int32_t tx = (px * static_cast<int32_t>(map_w)) / kFowTexSize;
            row_dst[px] = grid[row_src + static_cast<size_t>(tx)];
        }
    }

    fow_img_curr_->set_data(kFowTexSize, kFowTexSize, false, godot::Image::FORMAT_L8, bytes);
    if (fow_tex_curr_.is_valid()) {
        fow_tex_curr_->update(fow_img_curr_);
    }
    ++fow_upload_count_;
}

void IronHorizonSimBridge::step_frame(double delta_sec, godot::Camera3D* camera) {
    if (!initialized_) {
        return;
    }
    const double clamped_dt = std::clamp(delta_sec, 0.0, 0.25);
    elapsed_render_sec_ += clamped_dt;
    sim_accum_sec_ += clamped_dt;
    fow_lerp_accum_sec_ += clamped_dt;

    int32_t stepped = 0;
    while (sim_accum_sec_ >= kSimTickDtSec && stepped < kMaxCatchUpTicksPerFrame) {
        ExecuteSingleSimTick();
        sim_accum_sec_ -= kSimTickDtSec;
        ++stepped;
    }
    if (stepped == kMaxCatchUpTicksPerFrame && sim_accum_sec_ > kSimTickDtSec) {
        sim_accum_sec_ = kSimTickDtSec;
    }

    // Smooth 60 FPS temporal FoW interpolation between 5 Hz R8 uploads (0.20s window)
    fow_lerp_ = static_cast<float>(std::clamp(fow_lerp_accum_sec_ / 0.20, 0.0, 1.0));
    if (terrain_mat_.is_valid()) terrain_mat_->set_shader_parameter("fow_lerp", fow_lerp_);
    if (water_mat_.is_valid()) water_mat_->set_shader_parameter("fow_lerp", fow_lerp_);
    if (unit_mat_.is_valid()) unit_mat_->set_shader_parameter("fow_lerp", fow_lerp_);
    if (infantry_vat_mat_.is_valid()) infantry_vat_mat_->set_shader_parameter("fow_lerp", fow_lerp_);

    const float alpha = static_cast<float>(std::clamp(sim_accum_sec_ / kSimTickDtSec, 0.0, 1.0));
    PushInterpolatedRenderFrame(alpha, camera);
}

void IronHorizonSimBridge::step_fixed_ticks(int32_t tick_count, godot::Camera3D* camera) {
    if (!initialized_) {
        return;
    }
    const int32_t count = std::max(0, tick_count);
    for (int32_t i = 0; i < count; ++i) {
        ExecuteSingleSimTick();
        elapsed_render_sec_ += kSimTickDtSec;
        fow_lerp_accum_sec_ += kSimTickDtSec;
    }
    fow_lerp_ = static_cast<float>(std::clamp(fow_lerp_accum_sec_ / 0.20, 0.0, 1.0));
    if (terrain_mat_.is_valid()) terrain_mat_->set_shader_parameter("fow_lerp", fow_lerp_);
    if (water_mat_.is_valid()) water_mat_->set_shader_parameter("fow_lerp", fow_lerp_);
    if (unit_mat_.is_valid()) unit_mat_->set_shader_parameter("fow_lerp", fow_lerp_);
    if (infantry_vat_mat_.is_valid()) infantry_vat_mat_->set_shader_parameter("fow_lerp", fow_lerp_);
    PushInterpolatedRenderFrame(1.0f, camera);
}

float IronHorizonSimBridge::TerrainHeightAt(const iron_horizon::sim::TerrainGrid& terrain,
                                            float x_m, float z_m) noexcept {
    const int32_t tx =
        std::clamp(static_cast<int32_t>(x_m / kTileMeters), 0, static_cast<int32_t>(terrain.Width()) - 1);
    const int32_t ty =
        std::clamp(static_cast<int32_t>(z_m / kTileMeters), 0, static_cast<int32_t>(terrain.Height()) - 1);
    const auto& t = terrain.At(tx, ty);
    if (t.HasBridge() && t.IsBridgeIntact()) {
        return static_cast<float>(t.Elevation()) * 3.0f + 0.35f;
    }
    return static_cast<float>(t.Elevation()) * 3.0f;
}

void IronHorizonSimBridge::WriteInstance20(float* dst, const godot::Transform3D& xform,
                                           const godot::Color& color,
                                           const godot::Color& custom) noexcept {
    // Godot RenderingServer MultiMesh 3D buffer layout:
    // 12 floats row-major 3x4 affine transform + 4 floats COLOR + 4 floats CUSTOM_DATA = 20 floats
    dst[0] = xform.basis.rows[0].x;
    dst[1] = xform.basis.rows[0].y;
    dst[2] = xform.basis.rows[0].z;
    dst[3] = xform.origin.x;
    dst[4] = xform.basis.rows[1].x;
    dst[5] = xform.basis.rows[1].y;
    dst[6] = xform.basis.rows[1].z;
    dst[7] = xform.origin.y;
    dst[8] = xform.basis.rows[2].x;
    dst[9] = xform.basis.rows[2].y;
    dst[10] = xform.basis.rows[2].z;
    dst[11] = xform.origin.z;
    dst[12] = color.r;
    dst[13] = color.g;
    dst[14] = color.b;
    dst[15] = color.a;
    dst[16] = custom.r;
    dst[17] = custom.g;
    dst[18] = custom.b;
    dst[19] = custom.a;
}

void IronHorizonSimBridge::PushInterpolatedRenderFrame(float alpha, godot::Camera3D* camera) {
    auto* rs = godot::RenderingServer::get_singleton();
    if (rs == nullptr) {
        return;
    }

    godot::TypedArray<godot::Plane> frustum;
    const bool has_camera = (camera != nullptr && camera->is_inside_tree());
    if (has_camera) {
        frustum = camera->get_frustum();
    }

    uint32_t draw_calls = terrain_builder_.UpdateFrustumVisibility(frustum, has_camera);

    for (auto& b : buckets_) {
        b.active_count = 0;
    }

    const auto& curr = frame_storage_[curr_idx_].view;
    const auto& prev = frame_storage_[prev_idx_].view;
    const uint32_t curr_n = curr.visible_entity_count;
    const uint32_t prev_n = prev.visible_entity_count;
    const float spin_phase = std::fmod(static_cast<float>(elapsed_render_sec_) * 1.5f, 1.0f);

    int32_t strategic_count = 0;
    float* strat_ptr = strategic_icon_buf_.ptrw();

    // Two-pointer merge on EntityId ASC (ExtractRenderState emits sorted EntityId order -> O(N), 0 allocs!)
    uint32_t pi = 0U;
    for (uint32_t ci = 0U; ci < curr_n; ++ci) {
        const auto& ce = curr.entities[ci];
        while (pi < prev_n && prev.entities[pi].entity_id < ce.entity_id) {
            ++pi;
        }
        const auto& pe = (pi < prev_n && prev.entities[pi].entity_id == ce.entity_id)
                             ? prev.entities[pi]
                             : ce;

        const float cx = static_cast<float>(ce.pos_x_cm) * kCmToMeters;
        const float cz = static_cast<float>(ce.pos_y_cm) * kCmToMeters;
        const float px = static_cast<float>(pe.pos_x_cm) * kCmToMeters;
        const float pz = static_cast<float>(pe.pos_y_cm) * kCmToMeters;

        const float ix = px + (cx - px) * alpha;
        const float iz = pz + (cz - pz) * alpha;
        const float base_y = TerrainHeightAt(world_.Terrain(), ix, iz);
        const float alt_y =
            (static_cast<float>(pe.pos_z_cm) +
             (static_cast<float>(ce.pos_z_cm) - static_cast<float>(pe.pos_z_cm)) * alpha) *
            kCmToMeters;
        const float iy = base_y + alt_y;

        const float hull_yaw =
            LerpAngleRad(static_cast<float>(pe.hull_yaw_cdeg) * kCdegToRad,
                         static_cast<float>(ce.hull_yaw_cdeg) * kCdegToRad, alpha);
        const float turret_yaw =
            LerpAngleRad(static_cast<float>(pe.turret_yaw_cdeg) * kCdegToRad,
                         static_cast<float>(ce.turret_yaw_cdeg) * kCdegToRad, alpha);

        const bool is_frozen_ghost =
            (ce.flags & iron_horizon::sim::kRenderFlagFrozenGhost) != 0U;
        const bool is_cloaked =
            (ce.flags & iron_horizon::sim::kRenderFlagCloakedFriendly) != 0U;
        const bool is_emp_or_blackout =
            (ce.flags & iron_horizon::sim::kRenderFlagEmpDisabled) != 0U;
        const bool is_low_power_dim =
            (ce.flags & iron_horizon::sim::kRenderFlagLowPowerDim) != 0U;

        godot::Color team_col = manifest_.TeamColor(ce.owner_slot);
        // Pack HP damage/hit-flash ratio in INSTANCE_COLOR.a
        team_col.a = std::clamp(static_cast<float>(ce.hp_ratio_bps) / 10000.0f, 0.05f, 1.0f);

        if (strategic_zoom_active_ && strategic_count < 600) {
            godot::Transform3D icon_xf(godot::Basis(), godot::Vector3(ix, iy + 3.2f, iz));
            const godot::Color icon_custom(4.0f, team_col.a, is_frozen_ghost ? 0.5f : 1.0f, 0.0f);
            WriteInstance20(strat_ptr + static_cast<int64_t>(strategic_count) * 20, icon_xf,
                            team_col, icon_custom);
            ++strategic_count;
            continue;
        }

        if (ce.archetype_bucket_id >= bucket_lookup_.size()) {
            continue;
        }
        const int32_t bidx = bucket_lookup_[ce.archetype_bucket_id];
        if (bidx < 0) {
            continue;
        }
        MultiMeshBucket& bucket = buckets_[static_cast<size_t>(bidx)];

        // Compute INSTANCE_CUSTOM per SPEC.md Section 3.1:
        // Zero-FoW-Leak: FrozenGhost freezes all shader spin/animation (spin = 0.0)
        // -15 deg Barrel Droop triggers strictly on Total Blackout / EMP (custom.b < 0.0)
        // LowPowerDim dims emissive 50% (custom.g = 0.5) without drooping!
        const float emissive_mult =
            is_emp_or_blackout ? 0.05f : (is_low_power_dim ? 0.50f : 1.0f);
        const float stealth_alpha = is_frozen_ghost ? 0.45f : (is_cloaked ? 0.35f : 1.0f);
        const float emp_flag = is_emp_or_blackout ? 1.0f : 0.0f;

        if (bucket.uses_vat) {
            // Expand 1..5 infantry squad members in Bounded Loose Wedge (<= 1.1 tiles)
            const uint8_t members = std::clamp<uint8_t>(ce.squad_alive, 1U, 5U);
            const float sin_y = std::sin(hull_yaw);
            const float cos_y = std::cos(hull_yaw);
            const float clip_phase =
                static_cast<float>(ce.anim_clip & 0x03U) +
                (is_frozen_ghost ? 0.0f : std::fmod(static_cast<float>(elapsed_render_sec_) * 1.4f, 0.99f));

            float* hptr = bucket.hull_buffer.ptrw();
            for (uint8_t m = 0U; m < members && bucket.active_count < bucket.capacity; ++m) {
                const godot::Vector2 off = InfantrySquadOffsetMeters(m, members);
                const float wx = ix + off.x * cos_y + off.y * sin_y;
                const float wz = iz - off.x * sin_y + off.y * cos_y;
                const float wy = TerrainHeightAt(world_.Terrain(), wx, wz);
                godot::Basis basis = godot::Basis(godot::Vector3(0.0f, 1.0f, 0.0f), hull_yaw)
                                         .scaled(godot::Vector3(bucket.scale, bucket.scale, bucket.scale));
                godot::Transform3D xf(basis, godot::Vector3(wx, wy, wz));
                const godot::Color custom(clip_phase, emissive_mult, stealth_alpha, emp_flag);
                WriteInstance20(hptr + static_cast<int64_t>(bucket.active_count) * 20, xf, team_col,
                                custom);
                ++bucket.active_count;
            }
        } else {
            if (bucket.active_count >= bucket.capacity) {
                continue;
            }
            const float build_y_clip =
                std::clamp(static_cast<float>(ce.build_progress_bps) / 10000.0f, 0.15f, 1.0f);
            const float active_spin = (is_frozen_ghost || is_emp_or_blackout) ? 0.0f : spin_phase;

            godot::Basis h_basis =
                godot::Basis(godot::Vector3(0.0f, 1.0f, 0.0f), hull_yaw)
                    .scaled(godot::Vector3(bucket.scale, bucket.scale, bucket.scale));
            godot::Transform3D h_xf(h_basis, godot::Vector3(ix, iy, iz));

            // Hull INSTANCE_CUSTOM: R = Y-Clip (for buildings) or spin/tread; G = Emissive; B = Stealth/Ghost; A = EMP/Blackout
            const float hull_r =
                (bucket.bucket_class == BucketClass::Building) ? build_y_clip : active_spin;
            const godot::Color hull_custom(hull_r, emissive_mult, stealth_alpha, emp_flag);

            float* hptr = bucket.hull_buffer.ptrw();
            WriteInstance20(hptr + static_cast<int64_t>(bucket.active_count) * 20, h_xf, team_col,
                            hull_custom);

            if (bucket.has_turret) {
                godot::Basis t_basis =
                    godot::Basis(godot::Vector3(0.0f, 1.0f, 0.0f), turret_yaw)
                        .scaled(godot::Vector3(bucket.scale, bucket.scale, bucket.scale));
                godot::Transform3D t_xf(t_basis, godot::Vector3(ix, iy, iz));
                // Turret INSTANCE_CUSTOM: R = RadarSpin, G = Emissive/Recoil, B = -15 deg droop flag (-1.0 strictly on TotalBlackout/EMP), A = EMP
                const float droop_channel = is_emp_or_blackout ? -1.0f : 0.0f;
                const godot::Color turret_custom(active_spin, emissive_mult, droop_channel, emp_flag);
                float* tptr = bucket.turret_buffer.ptrw();
                WriteInstance20(tptr + static_cast<int64_t>(bucket.active_count) * 20, t_xf,
                                team_col, turret_custom);
            }
            ++bucket.active_count;
        }
    }

    // Push per-bucket MultiMesh buffers with ZERO mid-match multimesh_allocate_data calls!
    for (auto& b : buckets_) {
        const bool show = (!strategic_zoom_active_) && (b.active_count > 0);
        if (show) {
            rs->multimesh_set_buffer(b.hull_mm_rid, b.hull_buffer);
            rs->multimesh_set_visible_instances(b.hull_mm_rid, b.active_count);
            ++draw_calls;
            if (b.has_turret) {
                rs->multimesh_set_buffer(b.turret_mm_rid, b.turret_buffer);
                rs->multimesh_set_visible_instances(b.turret_mm_rid, b.active_count);
                ++draw_calls;
            }
        } else {
            rs->multimesh_set_visible_instances(b.hull_mm_rid, 0);
            if (b.has_turret) {
                rs->multimesh_set_visible_instances(b.turret_mm_rid, 0);
            }
        }
        if (b.hull_inst_rid.is_valid() && b.hull_visible != show) {
            rs->instance_set_visible(b.hull_inst_rid, show);
            b.hull_visible = show;
        }
        if (b.has_turret && b.turret_inst_rid.is_valid() && b.turret_visible != show) {
            rs->instance_set_visible(b.turret_inst_rid, show);
            b.turret_visible = show;
        }
    }

    // Strategic Zoom NATO icons MultiMesh
    if (strategic_icon_mm_.is_valid()) {
        const bool show_strat = strategic_zoom_active_ && strategic_count > 0;
        if (show_strat) {
            rs->multimesh_set_buffer(strategic_icon_mm_, strategic_icon_buf_);
            rs->multimesh_set_visible_instances(strategic_icon_mm_, strategic_count);
            ++draw_calls;
        } else {
            rs->multimesh_set_visible_instances(strategic_icon_mm_, 0);
        }
        if (strategic_icon_inst_.is_valid()) {
            rs->instance_set_visible(strategic_icon_inst_, show_strat);
        }
    }

    PushOverlayMultiMeshes(alpha);
    if (!selected_entity_ids_.empty()) {
        draw_calls += 2U;  // selection rings + HP/vet bars MultiMeshes
    }
    if (formation_preview_active_ && formation_slot_count_ > 0) {
        draw_calls += 1U;
    }
    if (build_ghost_active_) {
        draw_calls += 1U;
    }

    visible_draw_calls_ = static_cast<int32_t>(draw_calls);
}

void IronHorizonSimBridge::PushOverlayMultiMeshes(float /*alpha*/) {
    auto* rs = godot::RenderingServer::get_singleton();
    if (rs == nullptr) {
        return;
    }

    const auto& curr = frame_storage_[curr_idx_].view;
    int32_t sel_count = 0;
    int32_t hp_count = 0;
    float* sel_ptr = overlay_sel_buf_.ptrw();
    float* hp_ptr = overlay_hp_buf_.ptrw();

    for (uint32_t i = 0U; i < curr.visible_entity_count; ++i) {
        const auto& e = curr.entities[i];
        const bool is_sel =
            std::binary_search(selected_entity_ids_.begin(), selected_entity_ids_.end(), e.entity_id);
        const bool is_damaged = e.hp_ratio_bps < 9950U;
        if (!is_sel && !is_damaged) {
            continue;
        }
        const float x = static_cast<float>(e.pos_x_cm) * kCmToMeters;
        const float z = static_cast<float>(e.pos_y_cm) * kCmToMeters;
        const float y = TerrainHeightAt(world_.Terrain(), x, z) +
                        static_cast<float>(e.pos_z_cm) * kCmToMeters;

        if (is_sel && sel_count < 256) {
            godot::Transform3D ring_xf(
                godot::Basis().scaled(godot::Vector3(3.4f, 1.0f, 3.4f)),
                godot::Vector3(x, y + 0.12f, z));
            // Mode 0.0 = Selection Ring
            WriteInstance20(sel_ptr + static_cast<int64_t>(sel_count) * 20, ring_xf,
                            godot::Color(0.20f, 0.95f, 0.45f, 0.95f),
                            godot::Color(0.0f, 1.0f, 0.0f, 0.0f));
            ++sel_count;
        }
        if ((is_sel || is_damaged) && hp_count < 256) {
            godot::Transform3D hp_xf(
                godot::Basis().scaled(godot::Vector3(2.8f, 1.0f, 0.45f)),
                godot::Vector3(x, y + 2.8f, z));
            const float hp_frac = static_cast<float>(e.hp_ratio_bps) / 10000.0f;
            const godot::Color bar_col =
                hp_frac > 0.5f ? godot::Color(0.15f, 0.92f, 0.35f, 0.95f)
                               : (hp_frac > 0.25f ? godot::Color(0.95f, 0.78f, 0.12f, 0.95f)
                                                  : godot::Color(0.95f, 0.20f, 0.15f, 0.95f));
            // Mode 1.0 = Health/Veterancy Bar
            WriteInstance20(hp_ptr + static_cast<int64_t>(hp_count) * 20, hp_xf, bar_col,
                            godot::Color(1.0f, hp_frac, static_cast<float>(e.veterancy_rank), 0.0f));
            ++hp_count;
        }
    }

    if (overlay_sel_mm_.is_valid()) {
        if (sel_count > 0) {
            rs->multimesh_set_buffer(overlay_sel_mm_, overlay_sel_buf_);
        }
        rs->multimesh_set_visible_instances(overlay_sel_mm_, sel_count);
        if (overlay_sel_inst_.is_valid()) {
            rs->instance_set_visible(overlay_sel_inst_, sel_count > 0);
        }
    }
    if (overlay_hp_mm_.is_valid()) {
        if (hp_count > 0) {
            rs->multimesh_set_buffer(overlay_hp_mm_, overlay_hp_buf_);
        }
        rs->multimesh_set_visible_instances(overlay_hp_mm_, hp_count);
        if (overlay_hp_inst_.is_valid()) {
            rs->instance_set_visible(overlay_hp_inst_, hp_count > 0);
        }
    }

    // DrawFormation slot preview markers (Mode 2.0)
    int32_t form_count = 0;
    if (formation_preview_active_ && formation_slot_count_ > 0 && overlay_form_mm_.is_valid()) {
        const int32_t n = std::min(formation_slot_count_, 200);
        float* fptr = overlay_form_buf_.ptrw();
        for (int32_t i = 0; i < n; ++i) {
            const float t = (n > 1) ? (static_cast<float>(i) / static_cast<float>(n - 1)) : 0.5f;
            const godot::Vector3 p = formation_start_.lerp(formation_end_, t);
            const float py = TerrainHeightAt(world_.Terrain(), p.x, p.z) + 0.18f;
            godot::Transform3D xf(godot::Basis().scaled(godot::Vector3(1.8f, 1.0f, 1.8f)),
                                  godot::Vector3(p.x, py, p.z));
            WriteInstance20(fptr + static_cast<int64_t>(i) * 20, xf,
                            godot::Color(0.25f, 0.85f, 1.0f, 0.90f),
                            godot::Color(2.0f, 1.0f, 0.0f, 0.0f));
        }
        form_count = n;
        rs->multimesh_set_buffer(overlay_form_mm_, overlay_form_buf_);
    }
    if (overlay_form_mm_.is_valid()) {
        rs->multimesh_set_visible_instances(overlay_form_mm_, form_count);
        if (overlay_form_inst_.is_valid()) {
            rs->instance_set_visible(overlay_form_inst_, form_count > 0);
        }
    }

    // Build footprint ghost quad (projected green/red over elevation)
    if (overlay_build_inst_.is_valid()) {
        rs->instance_set_visible(overlay_build_inst_, build_ghost_active_);
        if (build_ghost_active_) {
            godot::Transform3D bxf(
                godot::Basis().scaled(godot::Vector3(build_ghost_size_m_, 1.0f, build_ghost_size_m_)),
                build_ghost_pos_ + godot::Vector3(0.0f, 0.22f, 0.0f));
            rs->instance_set_transform(overlay_build_inst_, bxf);
        }
    }
}

void IronHorizonSimBridge::issue_move(const godot::PackedInt32Array& unit_ids, float x_m, float z_m,
                                      bool append_waypoint) {
    iron_horizon::sim::CommandHeader h{};
    h.opcode = iron_horizon::sim::CommandOpcode::Move;
    h.flags = append_waypoint ? 1U : 0U;
    h.target_x_cm = static_cast<int32_t>(std::lround(x_m * 100.0f));
    h.target_y_cm = static_cast<int32_t>(std::lround(z_m * 100.0f));
    QueueLocalCommand(h, unit_ids);
}

void IronHorizonSimBridge::issue_attack_move(const godot::PackedInt32Array& unit_ids, float x_m,
                                             float z_m, bool append_waypoint) {
    iron_horizon::sim::CommandHeader h{};
    h.opcode = iron_horizon::sim::CommandOpcode::AttackMove;
    h.flags = append_waypoint ? 1U : 0U;
    h.target_x_cm = static_cast<int32_t>(std::lround(x_m * 100.0f));
    h.target_y_cm = static_cast<int32_t>(std::lround(z_m * 100.0f));
    QueueLocalCommand(h, unit_ids);
}

void IronHorizonSimBridge::issue_attack_entity(const godot::PackedInt32Array& unit_ids,
                                               int64_t target_entity_id) {
    iron_horizon::sim::CommandHeader h{};
    h.opcode = iron_horizon::sim::CommandOpcode::AttackEntity;
    h.target_entity_id = static_cast<uint32_t>(std::max<int64_t>(0, target_entity_id));
    QueueLocalCommand(h, unit_ids);
}

void IronHorizonSimBridge::issue_attack_ground(const godot::PackedInt32Array& unit_ids, float x_m,
                                               float z_m) {
    iron_horizon::sim::CommandHeader h{};
    h.opcode = iron_horizon::sim::CommandOpcode::AttackGround;
    h.target_x_cm = static_cast<int32_t>(std::lround(x_m * 100.0f));
    h.target_y_cm = static_cast<int32_t>(std::lround(z_m * 100.0f));
    QueueLocalCommand(h, unit_ids);
}

void IronHorizonSimBridge::issue_draw_formation(const godot::PackedInt32Array& unit_ids,
                                                float start_x_m, float start_z_m, float end_x_m,
                                                float end_z_m) {
    iron_horizon::sim::CommandHeader h{};
    h.opcode = iron_horizon::sim::CommandOpcode::DrawFormation;
    h.target_x_cm = static_cast<int32_t>(std::lround(start_x_m * 100.0f));
    h.target_y_cm = static_cast<int32_t>(std::lround(start_z_m * 100.0f));
    h.aux_x_cm = static_cast<int32_t>(std::lround(end_x_m * 100.0f));
    h.aux_y_cm = static_cast<int32_t>(std::lround(end_z_m * 100.0f));
    QueueLocalCommand(h, unit_ids);
}

void IronHorizonSimBridge::issue_stop(const godot::PackedInt32Array& unit_ids) {
    iron_horizon::sim::CommandHeader h{};
    h.opcode = iron_horizon::sim::CommandOpcode::Stop;
    QueueLocalCommand(h, unit_ids);
}

void IronHorizonSimBridge::issue_set_stance(const godot::PackedInt32Array& unit_ids,
                                            int32_t stance_id) {
    iron_horizon::sim::CommandHeader h{};
    h.opcode = iron_horizon::sim::CommandOpcode::SetStance;
    h.aux_y_cm = std::clamp(stance_id, 0, 3);
    QueueLocalCommand(h, unit_ids);
}

void IronHorizonSimBridge::issue_retreat_to_repair(const godot::PackedInt32Array& unit_ids) {
    iron_horizon::sim::CommandHeader h{};
    h.opcode = iron_horizon::sim::CommandOpcode::RetreatToRepair;
    QueueLocalCommand(h, unit_ids);
}

void IronHorizonSimBridge::issue_deploy_or_pack_mcr(int64_t entity_id) {
    iron_horizon::sim::CommandHeader h{};
    h.opcode = iron_horizon::sim::CommandOpcode::DeployOrPackMcr;
    h.primary_id = static_cast<uint32_t>(std::max<int64_t>(0, entity_id));
    QueueLocalCommand(h, godot::PackedInt32Array());
}

void IronHorizonSimBridge::issue_place_scaffold(const godot::String& def_id, int32_t tile_x,
                                                int32_t tile_y, int32_t facing) {
    iron_horizon::sim::CommandHeader h{};
    h.opcode = iron_horizon::sim::CommandOpcode::PlaceScaffold;
    h.primary_id = iron_horizon::sim::HashId32(def_id.utf8().get_data());
    h.target_x_cm = tile_x * iron_horizon::sim::kTileSizeCm + iron_horizon::sim::kTileSizeCm / 2;
    h.target_y_cm = tile_y * iron_horizon::sim::kTileSizeCm + iron_horizon::sim::kTileSizeCm / 2;
    h.aux_x_cm = facing & 3;
    QueueLocalCommand(h, godot::PackedInt32Array());
}

void IronHorizonSimBridge::issue_enqueue_unit(const godot::String& def_id, int32_t delta_count) {
    iron_horizon::sim::CommandHeader h{};
    h.opcode = iron_horizon::sim::CommandOpcode::EnqueueOrCancelUnit;
    h.primary_id = iron_horizon::sim::HashId32(def_id.utf8().get_data());
    h.aux_x_cm = delta_count;
    QueueLocalCommand(h, godot::PackedInt32Array());
}

void IronHorizonSimBridge::issue_set_rally_point(int64_t building_or_cat_id,
                                                 bool per_building_override, float x_m, float z_m) {
    iron_horizon::sim::CommandHeader h{};
    h.opcode = iron_horizon::sim::CommandOpcode::SetRallyPoint;
    h.flags = per_building_override ? 2U : 0U;
    h.primary_id = static_cast<uint32_t>(std::max<int64_t>(0, building_or_cat_id));
    h.target_x_cm = static_cast<int32_t>(std::lround(x_m * 100.0f));
    h.target_y_cm = static_cast<int32_t>(std::lround(z_m * 100.0f));
    QueueLocalCommand(h, godot::PackedInt32Array());
}

int64_t IronHorizonSimBridge::pick_entity_at_ray(godot::Vector3 ray_origin,
                                                 godot::Vector3 ray_dir) const {
    if (!initialized_) {
        return 0;
    }
    const godot::Vector3 dir = ray_dir.normalized();
    if (dir.length_squared() < 1e-6f) {
        return 0;
    }

    const auto& curr = frame_storage_[curr_idx_].view;
    int64_t best_id = 0;
    float best_t = 1e9f;

    auto test_sphere = [&](godot::Vector3 center, float radius, uint32_t eid) {
        const godot::Vector3 oc = ray_origin - center;
        const float b = oc.dot(dir);
        const float c = oc.dot(oc) - radius * radius;
        const float disc = b * b - c;
        if (disc >= 0.0f) {
            const float t = -b - std::sqrt(disc);
            if (t > 0.0f && t < best_t) {
                best_t = t;
                best_id = static_cast<int64_t>(eid);
            }
        }
    };

    for (uint32_t i = 0U; i < curr.visible_entity_count; ++i) {
        const auto& e = curr.entities[i];
        const float x = static_cast<float>(e.pos_x_cm) * kCmToMeters;
        const float z = static_cast<float>(e.pos_y_cm) * kCmToMeters;
        const float ground_y = TerrainHeightAt(world_.Terrain(), x, z);
        const float alt = static_cast<float>(e.pos_z_cm) * kCmToMeters;
        const float pick_radius = (e.archetype_bucket_id >= 100U) ? 4.2f : 2.1f;

        // 1. Primary 3D bounding sphere pick
        test_sphere(godot::Vector3(x, ground_y + alt + 1.0f, z), pick_radius, e.entity_id);
        // 2. Dual ground-reticle pick for airborne Low-Alt / High-Alt aircraft!
        if (alt > 0.5f) {
            test_sphere(godot::Vector3(x, ground_y + 0.25f, z), 2.4f, e.entity_id);
        }
    }
    return best_id;
}

godot::Vector3 IronHorizonSimBridge::pick_ground_point(godot::Vector3 ray_origin,
                                                       godot::Vector3 ray_dir) const {
    const godot::Vector3 dir = ray_dir.normalized();
    if (std::abs(dir.y) < 1e-4f) {
        return godot::Vector3(0.0f, 0.0f, 0.0f);
    }
    // Iterative heightfield ray intersection against TilePacked4B elevations
    float t = -ray_origin.y / dir.y;
    if (t < 0.0f) {
        t = 0.0f;
    }
    godot::Vector3 p = ray_origin + dir * t;
    if (initialized_) {
        for (int iter = 0; iter < 4; ++iter) {
            const float h = TerrainHeightAt(world_.Terrain(), p.x, p.z);
            t = (h - ray_origin.y) / dir.y;
            if (t < 0.0f) break;
            p = ray_origin + dir * t;
            p.y = h;
        }
    }
    return p;
}

godot::PackedInt32Array IronHorizonSimBridge::box_select_friendly(godot::Vector2 screen_min,
                                                                  godot::Vector2 screen_max,
                                                                  godot::Camera3D* camera) const {
    godot::PackedInt32Array out;
    if (!initialized_ || camera == nullptr) {
        return out;
    }
    const float x0 = std::min(screen_min.x, screen_max.x);
    const float x1 = std::max(screen_min.x, screen_max.x);
    const float y0 = std::min(screen_min.y, screen_max.y);
    const float y1 = std::max(screen_min.y, screen_max.y);

    const auto& curr = frame_storage_[curr_idx_].view;
    for (uint32_t i = 0U; i < curr.visible_entity_count; ++i) {
        const auto& e = curr.entities[i];
        if (e.owner_slot != local_player_slot_ || e.archetype_bucket_id >= 100U) {
            continue;
        }
        const float x = static_cast<float>(e.pos_x_cm) * kCmToMeters;
        const float z = static_cast<float>(e.pos_y_cm) * kCmToMeters;
        const float y = TerrainHeightAt(world_.Terrain(), x, z) +
                        static_cast<float>(e.pos_z_cm) * kCmToMeters;
        const godot::Vector3 wp(x, y + 0.8f, z);
        if (camera->is_position_behind(wp)) {
            continue;
        }
        const godot::Vector2 sp = camera->unproject_position(wp);
        if (sp.x >= x0 && sp.x <= x1 && sp.y >= y0 && sp.y <= y1) {
            out.push_back(static_cast<int32_t>(e.entity_id));
            if (out.size() >= iron_horizon::sim::kMaxCommandSelection) {
                break;
            }
        }
    }
    return out;
}

godot::PackedInt32Array IronHorizonSimBridge::select_same_type_on_screen(
    int64_t reference_entity_id, godot::Camera3D* camera) const {
    godot::PackedInt32Array out;
    if (!initialized_ || reference_entity_id <= 0) {
        return out;
    }
    const auto* ref = world_.Entities().Find(static_cast<uint32_t>(reference_entity_id));
    if (ref == nullptr || ref->owner_slot != local_player_slot_) {
        return out;
    }
    const uint16_t target_bucket = ref->archetype_bucket_id;
    const auto& curr = frame_storage_[curr_idx_].view;
    for (uint32_t i = 0U; i < curr.visible_entity_count; ++i) {
        const auto& e = curr.entities[i];
        if (e.owner_slot != local_player_slot_ || e.archetype_bucket_id != target_bucket) {
            continue;
        }
        if (camera != nullptr) {
            const float x = static_cast<float>(e.pos_x_cm) * kCmToMeters;
            const float z = static_cast<float>(e.pos_y_cm) * kCmToMeters;
            const godot::Vector3 wp(x, TerrainHeightAt(world_.Terrain(), x, z), z);
            if (camera->is_position_behind(wp)) {
                continue;
            }
        }
        out.push_back(static_cast<int32_t>(e.entity_id));
        if (out.size() >= iron_horizon::sim::kMaxCommandSelection) {
            break;
        }
    }
    return out;
}

void IronHorizonSimBridge::set_selected_units(const godot::PackedInt32Array& unit_ids) {
    selected_entity_ids_.clear();
    const int64_t n = unit_ids.size();
    for (int64_t i = 0; i < n; ++i) {
        if (unit_ids[i] > 0) {
            selected_entity_ids_.push_back(static_cast<uint32_t>(unit_ids[i]));
        }
    }
    std::sort(selected_entity_ids_.begin(), selected_entity_ids_.end());
}

void IronHorizonSimBridge::set_formation_preview(float start_x_m, float start_z_m, float end_x_m,
                                                 float end_z_m, int32_t slot_count) {
    formation_preview_active_ = (slot_count > 0);
    formation_start_ = godot::Vector3(start_x_m, 0.0f, start_z_m);
    formation_end_ = godot::Vector3(end_x_m, 0.0f, end_z_m);
    formation_slot_count_ = std::clamp(slot_count, 0, 200);
}

void IronHorizonSimBridge::clear_formation_preview() {
    formation_preview_active_ = false;
    formation_slot_count_ = 0;
}

void IronHorizonSimBridge::set_build_ghost_preview(const godot::String& def_id, int32_t tile_x,
                                                   int32_t tile_y, bool active) {
    build_ghost_active_ = active;
    if (!active || !initialized_) {
        return;
    }
    const auto* def = world_.Registry().FindEntityByName(def_id.utf8().get_data());
    const float w_tiles = def != nullptr ? static_cast<float>(def->footprint_w) : 2.0f;
    const float x = (static_cast<float>(tile_x) + w_tiles * 0.5f) * kTileMeters;
    const float z = (static_cast<float>(tile_y) + w_tiles * 0.5f) * kTileMeters;
    build_ghost_pos_ = godot::Vector3(x, TerrainHeightAt(world_.Terrain(), x, z), z);
    build_ghost_size_m_ = w_tiles * kTileMeters;
    build_ghost_valid_ = world_.Terrain().InBounds(tile_x, tile_y) &&
                         world_.Terrain().At(tile_x, tile_y).HasPassability(
                             iron_horizon::sim::kPassBuildable);
}

void IronHorizonSimBridge::set_strategic_zoom_active(bool active) {
    strategic_zoom_active_ = active;
    if (infantry_vat_mat_.is_valid()) {
        infantry_vat_mat_->set_shader_parameter("lod_level", active ? 1 : 0);
    }
}

void IronHorizonSimBridge::set_visual_quality_tier(int32_t tier) {
    visual_quality_tier_ = std::clamp(tier, 0, 2);
    if (infantry_vat_mat_.is_valid()) {
        infantry_vat_mat_->set_shader_parameter("lod_level", visual_quality_tier_ > 0 ? 1 : 0);
    }
}

int64_t IronHorizonSimBridge::get_current_tick() const {
    return static_cast<int64_t>(world_.CurrentTick());
}

godot::Dictionary IronHorizonSimBridge::get_hud_telemetry() const {
    godot::Dictionary d;
    const auto& hud = frame_storage_[curr_idx_].view.hud;
    d["tick"] = static_cast<int64_t>(frame_storage_[curr_idx_].view.tick);
    d["cash"] = hud.cash;
    d["power_produced"] = hud.power_produced;
    d["power_consumed"] = hud.power_consumed;
    d["power_state"] = static_cast<int32_t>(hud.power_state);
    d["entity_count"] = static_cast<int32_t>(hud.entity_count);
    d["entity_cap"] = static_cast<int32_t>(hud.entity_cap);
    d["commander_xp_points"] = static_cast<int32_t>(hud.commander_xp_points);
    d["superweapon_remaining_ticks"] = static_cast<int64_t>(hud.superweapon_remaining_ticks);
    return d;
}

godot::String IronHorizonSimBridge::get_world_hash_hex() const {
    char buf[32];
    const auto hashes = world_.ComputeHashes();
    std::snprintf(buf, sizeof(buf), "0x%016llx", static_cast<unsigned long long>(hashes.world));
    return godot::String(buf);
}

int32_t IronHorizonSimBridge::get_visible_entity_count() const {
    return static_cast<int32_t>(frame_storage_[curr_idx_].view.visible_entity_count);
}

int32_t IronHorizonSimBridge::get_visible_draw_calls() const {
    return visible_draw_calls_;
}

int32_t IronHorizonSimBridge::get_multimesh_alloc_count() const {
    return multimesh_alloc_count_;
}

int32_t IronHorizonSimBridge::get_mid_match_multimesh_allocs() const {
    return mid_match_multimesh_allocs_;
}

int32_t IronHorizonSimBridge::get_fow_upload_count() const {
    return fow_upload_count_;
}

float IronHorizonSimBridge::get_fow_lerp() const {
    return fow_lerp_;
}

int32_t IronHorizonSimBridge::get_glb_hot_swapped_count() const {
    return static_cast<int32_t>(manifest_.GlbHotSwappedCount());
}

int32_t IronHorizonSimBridge::get_greybox_mesh_count() const {
    return static_cast<int32_t>(manifest_.GreyboxFallbackCount());
}

int32_t IronHorizonSimBridge::get_shader_error_count() const {
    return shader_error_count_;
}

bool IronHorizonSimBridge::is_initialized() const {
    return initialized_;
}

godot::Vector2 IronHorizonSimBridge::get_map_size_tiles() const {
    return godot::Vector2(static_cast<float>(world_.Terrain().Width()),
                          static_cast<float>(world_.Terrain().Height()));
}

godot::Ref<godot::ImageTexture> IronHorizonSimBridge::get_fow_texture() const {
    return fow_tex_curr_;
}

godot::PackedInt32Array IronHorizonSimBridge::get_radar_blips() const {
    godot::PackedInt32Array out;
    const auto& v = frame_storage_[curr_idx_].view;
    out.resize(static_cast<int64_t>(v.radar_blip_count));
    for (uint32_t i = 0U; i < v.radar_blip_count; ++i) {
        out.set(static_cast<int64_t>(i), static_cast<int32_t>(v.radar_blips[i]));
    }
    return out;
}

godot::PackedInt32Array IronHorizonSimBridge::get_player_entity_ids(int32_t owner_slot,
                                                                    bool only_units) const {
    godot::PackedInt32Array out;
    for (const auto& e : world_.Entities().Dense()) {
        if (!e.alive || static_cast<int32_t>(e.owner_slot) != owner_slot) {
            continue;
        }
        if (only_units && e.is_structure) {
            continue;
        }
        out.push_back(static_cast<int32_t>(e.entity_id));
    }
    return out;
}

godot::String IronHorizonSimBridge::get_entity_def_id(int64_t entity_id) const {
    const auto* e = world_.Entities().Find(static_cast<uint32_t>(entity_id));
    if (e == nullptr) {
        return godot::String();
    }
    const auto* def = world_.Registry().FindEntity(e->def_hash);
    return def != nullptr ? godot::String(def->id.c_str()) : godot::String();
}

godot::Vector3 IronHorizonSimBridge::get_entity_world_pos(int64_t entity_id) const {
    const auto* e = world_.Entities().Find(static_cast<uint32_t>(entity_id));
    if (e == nullptr) {
        return godot::Vector3();
    }
    const float x = static_cast<float>(e->pos.x.ToCm()) * kCmToMeters;
    const float z = static_cast<float>(e->pos.y.ToCm()) * kCmToMeters;
    const float y = TerrainHeightAt(world_.Terrain(), x, z) +
                    static_cast<float>(e->pos_z_cm) * kCmToMeters;
    return godot::Vector3(x, y, z);
}

}  // namespace iron_horizon::gdext
