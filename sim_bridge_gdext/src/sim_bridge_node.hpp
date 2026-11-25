#pragma once

#include <array>
#include <cstdint>
#include <string>
#include <vector>

#include <godot_cpp/classes/camera3d.hpp>
#include <godot_cpp/classes/image.hpp>
#include <godot_cpp/classes/image_texture.hpp>
#include <godot_cpp/classes/node.hpp>
#include <godot_cpp/classes/shader_material.hpp>
#include <godot_cpp/variant/dictionary.hpp>
#include <godot_cpp/variant/packed_float32_array.hpp>
#include <godot_cpp/variant/packed_int32_array.hpp>
#include <godot_cpp/variant/packed_vector3_array.hpp>
#include <godot_cpp/classes/ref.hpp>
#include <godot_cpp/variant/rid.hpp>
#include <godot_cpp/variant/string.hpp>
#include <godot_cpp/variant/vector2.hpp>
#include <godot_cpp/variant/vector3.hpp>

#include "asset_manifest_loader.hpp"
#include "iron_horizon/serialization/lockstep_wire.hpp"
#include "iron_horizon/world/sim_world.hpp"
#include "terrain_chunk_builder.hpp"

namespace iron_horizon::gdext {

// Pre-allocated backing storage for RenderFrameBuffer (allocated ONCE at match init, 0 allocs/tick).
struct OwnedRenderFrameStorage {
    std::vector<iron_horizon::sim::RenderEntityPacked> entities{};
    std::vector<uint32_t> radar_blips{};
    std::vector<uint8_t> fow_r8_grid{};
    std::vector<iron_horizon::sim::SimVfxEvent> vfx_events{};
    std::vector<iron_horizon::sim::SimAudioEvent> audio_events{};
    iron_horizon::sim::RenderFrameBuffer view{};

    void PreallocateOnce(uint16_t map_w, uint16_t map_h) {
        entities.resize(1024U);
        radar_blips.resize(600U);
        fow_r8_grid.resize(static_cast<size_t>(map_w) * map_h, 0U);
        vfx_events.resize(512U);
        audio_events.resize(128U);
        BindSpans();
    }

    void BindSpans() noexcept {
        view.entities = entities;
        view.radar_blips = radar_blips;
        view.fow_r8_grid = fow_r8_grid;
        view.vfx_events = vfx_events;
        view.audio_events = audio_events;
    }
};

// Pre-allocated MultiMesh rendering bucket (zero mid-match multimesh_allocate_data calls!).
struct MultiMeshBucket {
    uint16_t bucket_id{0U};
    BucketClass bucket_class{BucketClass::LightMbt};
    int32_t capacity{64};
    bool has_turret{false};
    bool uses_vat{false};
    float scale{1.0f};

    godot::RID hull_mm_rid{};
    godot::RID hull_inst_rid{};
    godot::RID turret_mm_rid{};
    godot::RID turret_inst_rid{};

    godot::PackedFloat32Array hull_buffer{};
    godot::PackedFloat32Array turret_buffer{};
    int32_t active_count{0};
    bool hull_visible{false};
    bool turret_visible{false};
};

// Native C++20 GDExtension bridge exposing deterministic core_sim to Godot 4.4.1 Vulkan Mobile.
// Zero per-unit Node3Ds, zero PhysicsServer3D bodies, zero ImmediateMesh, zero mid-match allocs.
class IronHorizonSimBridge : public godot::Node {
    GDCLASS(IronHorizonSimBridge, godot::Node)

public:
    static constexpr double kSimTickDtSec = 0.05;  // 20 Hz deterministic tick
    static constexpr int32_t kMaxCatchUpTicksPerFrame = 3;
    static constexpr int32_t kFowTexSize = 256;
    static constexpr int32_t kFowUploadIntervalTicks = 4;  // 5 Hz FoW texture upload

    IronHorizonSimBridge();
    ~IronHorizonSimBridge() override;

    // Lifecycle & Match Bootstrap
    bool initialize_vertical_slice_match(const godot::String& data_dir, int32_t local_slot);
    void shutdown_match();

    // Per-frame 20 Hz accumulator + 60 FPS interpolation + MultiMesh & FoW push.
    void step_frame(double delta_sec, godot::Camera3D* camera);
    void step_fixed_ticks(int32_t tick_count, godot::Camera3D* camera);

    // Lockstep Command Submission (LocalLoopback in M03; wire-compatible with M05)
    void issue_move(const godot::PackedInt32Array& unit_ids, float x_m, float z_m,
                    bool append_waypoint);
    void issue_attack_move(const godot::PackedInt32Array& unit_ids, float x_m, float z_m,
                           bool append_waypoint);
    void issue_attack_entity(const godot::PackedInt32Array& unit_ids, int64_t target_entity_id);
    void issue_attack_ground(const godot::PackedInt32Array& unit_ids, float x_m, float z_m);
    void issue_draw_formation(const godot::PackedInt32Array& unit_ids, float start_x_m,
                              float start_z_m, float end_x_m, float end_z_m);
    void issue_stop(const godot::PackedInt32Array& unit_ids);
    void issue_set_stance(const godot::PackedInt32Array& unit_ids, int32_t stance_id);
    void issue_retreat_to_repair(const godot::PackedInt32Array& unit_ids);
    void issue_deploy_or_pack_mcr(int64_t entity_id);
    void issue_place_scaffold(const godot::String& def_id, int32_t tile_x, int32_t tile_y,
                              int32_t facing);
    void issue_enqueue_unit(const godot::String& def_id, int32_t delta_count);
    void issue_set_rally_point(int64_t building_or_cat_id, bool per_building_override, float x_m,
                               float z_m);

    // Selection, Spatial Picking & Tactical Overlays (zero GDScript per-unit loops!)
    int64_t pick_entity_at_ray(godot::Vector3 ray_origin, godot::Vector3 ray_dir) const;
    godot::Vector3 pick_ground_point(godot::Vector3 ray_origin, godot::Vector3 ray_dir) const;
    godot::PackedInt32Array box_select_friendly(godot::Vector2 screen_min,
                                                godot::Vector2 screen_max,
                                                godot::Camera3D* camera) const;
    godot::PackedInt32Array select_same_type_on_screen(int64_t reference_entity_id,
                                                       godot::Camera3D* camera) const;

    void set_selected_units(const godot::PackedInt32Array& unit_ids);
    void set_formation_preview(float start_x_m, float start_z_m, float end_x_m, float end_z_m,
                               int32_t slot_count);
    void clear_formation_preview();
    void set_build_ghost_preview(const godot::String& def_id, int32_t tile_x, int32_t tile_y,
                                 bool active);
    void set_strategic_zoom_active(bool active);
    void set_visual_quality_tier(int32_t tier);

    // Telemetry, FoW & Adversarial Verification Getters
    int64_t get_current_tick() const;
    godot::Dictionary get_hud_telemetry() const;
    godot::String get_world_hash_hex() const;
    int32_t get_visible_entity_count() const;
    int32_t get_visible_draw_calls() const;
    int32_t get_multimesh_alloc_count() const;
    int32_t get_mid_match_multimesh_allocs() const;
    int32_t get_fow_upload_count() const;
    float get_fow_lerp() const;
    int32_t get_glb_hot_swapped_count() const;
    int32_t get_greybox_mesh_count() const;
    int32_t get_shader_error_count() const;
    bool is_initialized() const;
    godot::Vector2 get_map_size_tiles() const;
    godot::Ref<godot::ImageTexture> get_fow_texture() const;
    godot::PackedInt32Array get_radar_blips() const;
    godot::PackedInt32Array get_player_entity_ids(int32_t owner_slot, bool only_units) const;
    godot::String get_entity_def_id(int64_t entity_id) const;
    godot::Vector3 get_entity_world_pos(int64_t entity_id) const;

protected:
    static void _bind_methods();

private:
    void QueueLocalCommand(const iron_horizon::sim::CommandHeader& hdr,
                           const godot::PackedInt32Array& unit_ids);
    void ExecuteSingleSimTick();
    void AllocateStaticRenderResources();
    void FreeRenderResources();
    void LoadAndBindShaders();
    void UploadFowTexturesFromCurrentFrame();
    void PushInterpolatedRenderFrame(float alpha, godot::Camera3D* camera);
    void PushOverlayMultiMeshes(float alpha);

    static float TerrainHeightAt(const iron_horizon::sim::TerrainGrid& terrain, float x_m,
                                 float z_m) noexcept;
    static void WriteInstance20(float* dst, const godot::Transform3D& xform,
                                const godot::Color& color, const godot::Color& custom) noexcept;

    iron_horizon::sim::SimWorld world_{};
    AssetManifestLoader manifest_{};
    TerrainChunkBuilder terrain_builder_{};

    OwnedRenderFrameStorage frame_storage_[2]{};
    int32_t curr_idx_{0};
    int32_t prev_idx_{1};

    std::vector<iron_horizon::sim::OwnedLockstepCommand> pending_cmds_{};
    std::vector<iron_horizon::sim::LockstepCommandView> pending_views_{};
    std::vector<uint32_t> selected_entity_ids_{};

    std::vector<MultiMeshBucket> buckets_{};
    std::array<int32_t, 512> bucket_lookup_{};  // bucket_id -> index in buckets_ (-1 if absent)

    // Pre-allocated tactical overlay MultiMeshes (zero ImmediateMesh!)
    godot::RID overlay_sel_mm_{};
    godot::RID overlay_sel_inst_{};
    godot::PackedFloat32Array overlay_sel_buf_{};

    godot::RID overlay_hp_mm_{};
    godot::RID overlay_hp_inst_{};
    godot::PackedFloat32Array overlay_hp_buf_{};

    godot::RID overlay_form_mm_{};
    godot::RID overlay_form_inst_{};
    godot::PackedFloat32Array overlay_form_buf_{};

    godot::RID overlay_build_inst_{};
    godot::Ref<godot::ArrayMesh> overlay_quad_mesh_{};

    godot::RID strategic_icon_mm_{};
    godot::RID strategic_icon_inst_{};
    godot::PackedFloat32Array strategic_icon_buf_{};
    godot::Ref<godot::ArrayMesh> strategic_icon_mesh_{};

    // Double-buffered 256x256 R8 Fog-of-War textures (uploaded at 5 Hz, lerped at 60 FPS)
    godot::Ref<godot::Image> fow_img_prev_{};
    godot::Ref<godot::Image> fow_img_curr_{};
    godot::Ref<godot::ImageTexture> fow_tex_prev_{};
    godot::Ref<godot::ImageTexture> fow_tex_curr_{};

    // Compiled Vulkan Mobile ShaderMaterials
    godot::Ref<godot::ShaderMaterial> unit_mat_{};
    godot::Ref<godot::ShaderMaterial> infantry_vat_mat_{};
    godot::Ref<godot::ShaderMaterial> terrain_mat_{};
    godot::Ref<godot::ShaderMaterial> water_mat_{};
    godot::Ref<godot::ShaderMaterial> overlay_mat_{};

    godot::RID scenario_rid_{};

    // Formation & Build Ghost state
    bool formation_preview_active_{false};
    godot::Vector3 formation_start_{};
    godot::Vector3 formation_end_{};
    int32_t formation_slot_count_{0};

    bool build_ghost_active_{false};
    godot::Vector3 build_ghost_pos_{};
    float build_ghost_size_m_{9.0f};
    bool build_ghost_valid_{true};

    // Match & frame telemetry
    bool initialized_{false};
    uint8_t local_player_slot_{0U};
    double sim_accum_sec_{0.0};
    double elapsed_render_sec_{0.0};
    double fow_lerp_accum_sec_{0.0};
    float fow_lerp_{1.0f};
    bool strategic_zoom_active_{false};
    int32_t visual_quality_tier_{0};

    int32_t visible_draw_calls_{0};
    int32_t multimesh_alloc_count_{0};
    int32_t mid_match_multimesh_allocs_{0};
    int32_t fow_upload_count_{0};
    int32_t shader_error_count_{0};
};

}  // namespace iron_horizon::gdext
