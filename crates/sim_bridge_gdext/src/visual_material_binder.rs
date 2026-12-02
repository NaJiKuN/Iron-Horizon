use std::collections::BTreeMap;
use std::path::PathBuf;

use godot::classes::image::Format as ImageFormat;
use godot::classes::{
    Image, ImageTexture, Material, ProjectSettings, ResourceLoader, Shader, ShaderMaterial,
    Texture2D,
};
use godot::prelude::*;

use crate::asset_manifest_loader::{
    AssetManifest, LoadedGodotAtlasTextures, LoadedVfxAtlasTextures,
    load_or_upload_godot_atlas_textures, load_or_upload_vfx_flipbook_textures,
};
use crate::greybox_pixel_atlas_factory::{
    BakedFrameSprite, BakedPixelAtlasBundle, ProceduralVehicleOrStructureSpec,
    bake_infantry_128_frames, bake_neutral_and_projectile_atlas_from_manifest,
    bake_vehicle_or_structure_frames, shelf_pack_frames_into_atlas,
};
use crate::infantry_modular_rig::InfantryPaperDollProfile;
use crate::multimesh_pools::{
    FactionVisualSlot, MatchAtlasLoadPlan, MultiMeshBucketKey, MultiMeshPoolManager,
};
use crate::terrain_chunk_builder::TerrainChunkManager;

pub const FOW_UPLOAD_CADENCE_TICKS: u32 = 4; // 5 Hz sensor-rate upload at 20 Hz tick

pub struct DynamicFowMaterialBinder {
    pub fow_width: u16,
    pub fow_height: u16,
    pub fow_prev_bytes: Vec<u8>,
    pub fow_curr_bytes: Vec<u8>,
    pub fow_prev_tex: Option<Gd<ImageTexture>>,
    pub fow_curr_tex: Option<Gd<ImageTexture>>,
    pub last_upload_tick: u32,
    pub fow_lerp: f32,
    pub wave_time_sec: f32,
    pub external_hot_swap_count: u32,
    pub vfx_atlas_loaded: bool,
    pub vfx_atlas_from_external: bool,
    pub vfx_atlas_size_px: (u16, u16),
    pub sprite_materials: Vec<Gd<ShaderMaterial>>,
    pub vfx_materials: Vec<Gd<ShaderMaterial>>,
    pub terrain_material: Option<Gd<ShaderMaterial>>,
    pub water_material: Option<Gd<ShaderMaterial>>,
    pub overlay_material: Option<Gd<ShaderMaterial>>,
}

impl Default for DynamicFowMaterialBinder {
    fn default() -> Self {
        Self::new()
    }
}

impl DynamicFowMaterialBinder {
    pub fn new() -> Self {
        Self {
            fow_width: 0,
            fow_height: 0,
            fow_prev_bytes: Vec::new(),
            fow_curr_bytes: Vec::new(),
            fow_prev_tex: None,
            fow_curr_tex: None,
            last_upload_tick: 0,
            fow_lerp: 1.0,
            wave_time_sec: 0.0,
            external_hot_swap_count: 0,
            vfx_atlas_loaded: false,
            vfx_atlas_from_external: false,
            vfx_atlas_size_px: (0, 0),
            sprite_materials: Vec::new(),
            vfx_materials: Vec::new(),
            terrain_material: None,
            water_material: None,
            overlay_material: None,
        }
    }

    pub fn teardown(&mut self) {
        self.sprite_materials.clear();
        self.vfx_materials.clear();
        self.vfx_atlas_loaded = false;
        self.vfx_atlas_from_external = false;
        self.vfx_atlas_size_px = (0, 0);
        self.terrain_material = None;
        self.water_material = None;
        self.overlay_material = None;
        self.fow_prev_tex = None;
        self.fow_curr_tex = None;
        self.fow_prev_bytes.clear();
        self.fow_curr_bytes.clear();
    }

    /// Allocates dynamic `(map_w, map_h)` `R8` `fow_prev` / `fow_curr` textures, synthesizes/loads
    /// Match-Scoped & Map-Scoped pixel atlases (`mipmaps=false`), and binds all `4` `GDShader`s.
    pub fn initialize_for_match(
        &mut self,
        map_dims: (u16, u16),
        initial_fow_r8: &[u8],
        plan: &MatchAtlasLoadPlan,
        manifest: &AssetManifest,
        terrain_chunks: &mut TerrainChunkManager,
        pools: &mut MultiMeshPoolManager,
    ) {
        let (map_w, map_h) = map_dims;
        self.sprite_materials.clear();
        self.vfx_materials.clear();
        self.external_hot_swap_count = 0;
        self.vfx_atlas_loaded = false;
        self.vfx_atlas_from_external = false;
        self.vfx_atlas_size_px = (0, 0);
        self.fow_width = map_w;
        self.fow_height = map_h;
        self.last_upload_tick = 0;
        self.fow_lerp = 1.0;
        self.wave_time_sec = 0.0;

        let total_fow = (map_w as usize) * (map_h as usize);
        self.fow_prev_bytes = vec![0_u8; total_fow];
        self.fow_curr_bytes = vec![0_u8; total_fow];
        let copy_len = total_fow.min(initial_fow_r8.len());
        self.fow_prev_bytes[..copy_len].copy_from_slice(&initial_fow_r8[..copy_len]);
        self.fow_curr_bytes[..copy_len].copy_from_slice(&initial_fow_r8[..copy_len]);

        let prev_img = create_r8_image(map_w, map_h, &self.fow_prev_bytes);
        let curr_img = create_r8_image(map_w, map_h, &self.fow_curr_bytes);
        let prev_tex = ImageTexture::create_from_image(&prev_img).expect("fow_prev ImageTexture");
        let curr_tex = ImageTexture::create_from_image(&curr_img).expect("fow_curr ImageTexture");

        let map_world_size_m = Vector2::new((map_w as f32) * 3.0, (map_h as f32) * 3.0);

        let mut loader = ResourceLoader::singleton();
        let sprite_shader = loader
            .load("res://shaders/pixel_sprite_25d_lit.gdshader")
            .and_then(|r| r.try_cast::<Shader>().ok());
        let terrain_shader = loader
            .load("res://shaders/terrain_pixel_fow_splat.gdshader")
            .and_then(|r| r.try_cast::<Shader>().ok());
        let water_shader = loader
            .load("res://shaders/water_pixel_flood_fow.gdshader")
            .and_then(|r| r.try_cast::<Shader>().ok());
        let overlay_shader = loader
            .load("res://shaders/tactical_ground_overlay.gdshader")
            .and_then(|r| r.try_cast::<Shader>().ok());
        let vfx_color_shader = loader
            .load("res://shaders/vfx_flipbook_25d.gdshader")
            .and_then(|r| r.try_cast::<Shader>().ok());
        let vfx_additive_shader = loader
            .load("res://shaders/vfx_flipbook_25d_additive.gdshader")
            .and_then(|r| r.try_cast::<Shader>().ok());
        let vfx_ribbon_shader = loader
            .load("res://shaders/vfx_pixel_ribbon_25d.gdshader")
            .and_then(|r| r.try_cast::<Shader>().ok());
        let vfx_decal_shader = loader
            .load("res://shaders/vfx_battlefield_decal_25d.gdshader")
            .and_then(|r| r.try_cast::<Shader>().ok());

        // 1. Terrain & Flood Water ShaderMaterials
        let biome_detail_tex = create_biome_pixel_detail_texture();
        let terrain_mat_gd: Option<Gd<Material>> = terrain_shader.map(|sh| {
            let mut sm = ShaderMaterial::new_gd();
            sm.set_shader(&sh);
            sm.set_shader_parameter("biome_tile_atlas", &biome_detail_tex.to_variant());
            sm.set_shader_parameter("fow_prev", &prev_tex.to_variant());
            sm.set_shader_parameter("fow_curr", &curr_tex.to_variant());
            sm.set_shader_parameter("fow_lerp", &1.0_f32.to_variant());
            sm.set_shader_parameter("map_world_size_m", &map_world_size_m.to_variant());
            self.terrain_material = Some(sm.clone());
            sm.upcast::<Material>()
        });

        let water_mat_gd: Option<Gd<Material>> = water_shader.map(|sh| {
            let mut sm = ShaderMaterial::new_gd();
            sm.set_shader(&sh);
            sm.set_shader_parameter("fow_prev", &prev_tex.to_variant());
            sm.set_shader_parameter("fow_curr", &curr_tex.to_variant());
            sm.set_shader_parameter("fow_lerp", &1.0_f32.to_variant());
            sm.set_shader_parameter("map_world_size_m", &map_world_size_m.to_variant());
            sm.set_shader_parameter("wave_time_sec", &0.0_f32.to_variant());
            self.water_material = Some(sm.clone());
            sm.upcast::<Material>()
        });

        terrain_chunks.set_materials(terrain_mat_gd, water_mat_gd);

        // 2. Tactical Ground Overlay ShaderMaterial (`Selection`, `Waypoints`, `Rally`, `Confirmation`, `Formation`)
        if let Some(sh) = overlay_shader {
            let mut sm = ShaderMaterial::new_gd();
            sm.set_shader(&sh);
            let mat_up = sm.clone().upcast::<Material>();
            for key in [
                MultiMeshBucketKey::OverlaySelectionRings,
                MultiMeshBucketKey::OverlayWaypointSegments,
                MultiMeshBucketKey::OverlayRallySegments,
                MultiMeshBucketKey::OverlayConfirmationLines,
                MultiMeshBucketKey::OverlayFormationMarkers,
            ] {
                if let Some(b) = pools.bucket_mut(key) {
                    b.set_material_override(&mat_up);
                }
            }
            self.overlay_material = Some(sm);
        }

        // 3. Active Match-Scoped & Map-Scoped Entity Atlases (`GreyboxPixelAtlasFactory` + `AssetManifestLoader`)
        let godot_root_hint = resolve_godot_client_fs_path();
        if let Some(sh) = sprite_shader {
            // Neutral props + projectiles atlas (exercises hot-swap external PNG bundle when present!)
            if let Ok(neutral_fallback) = bake_neutral_and_projectile_atlas_from_manifest(manifest)
            {
                let rec = manifest.atlases.get("map_neutral_props_atlas");
                let loaded = load_or_upload_godot_atlas_textures(
                    rec,
                    &neutral_fallback,
                    godot_root_hint.as_deref(),
                );
                if loaded.loaded_from_external_bundle {
                    self.external_hot_swap_count += 1;
                }
                let neutral_mat = self.make_sprite_shader_material(
                    &sh,
                    &loaded,
                    &prev_tex,
                    &curr_tex,
                    map_world_size_m,
                    0.0,
                );
                let proj_mat = self.make_sprite_shader_material(
                    &sh,
                    &loaded,
                    &prev_tex,
                    &curr_tex,
                    map_world_size_m,
                    0.06,
                );
                if let Some(b) = pools.bucket_mut(MultiMeshBucketKey::NeutralProps) {
                    b.set_material_override(&neutral_mat);
                }
                if let Some(b) = pools.bucket_mut(MultiMeshBucketKey::Projectiles) {
                    b.set_material_override(&proj_mat);
                }
            }

            // Active match factions ONLY (`1v1` skips HFS; dry maps skip `*_naval_atlas`!)
            for faction in FactionVisualSlot::ALL {
                if !plan.is_faction_active(faction) {
                    continue;
                }
                let units_id = format!("{}_units_atlas", faction.code());
                if let Ok(units_bundle) = bake_faction_atlas_from_manifest(
                    manifest, &units_id, faction, false, 2_048, 1_280,
                ) {
                    let loaded = load_or_upload_godot_atlas_textures(
                        manifest.atlases.get(&units_id),
                        &units_bundle,
                        godot_root_hint.as_deref(),
                    );
                    if loaded.loaded_from_external_bundle {
                        self.external_hot_swap_count += 1;
                    }
                    let hull_mat = self.make_sprite_shader_material(
                        &sh,
                        &loaded,
                        &prev_tex,
                        &curr_tex,
                        map_world_size_m,
                        0.0,
                    );
                    let turret_mat = self.make_sprite_shader_material(
                        &sh,
                        &loaded,
                        &prev_tex,
                        &curr_tex,
                        map_world_size_m,
                        0.04,
                    );
                    if let Some(b) = pools.bucket_mut(MultiMeshBucketKey::UnitsHull(faction)) {
                        b.set_material_override(&hull_mat);
                    }
                    if let Some(b) = pools.bucket_mut(MultiMeshBucketKey::UnitsTurret(faction)) {
                        b.set_material_override(&turret_mat);
                    }
                }

                let bldgs_id = format!("{}_buildings_atlas", faction.code());
                if let Ok(bldgs_bundle) = bake_faction_atlas_from_manifest(
                    manifest, &bldgs_id, faction, true, 1_536, 1_024,
                ) {
                    let loaded = load_or_upload_godot_atlas_textures(
                        manifest.atlases.get(&bldgs_id),
                        &bldgs_bundle,
                        godot_root_hint.as_deref(),
                    );
                    if loaded.loaded_from_external_bundle {
                        self.external_hot_swap_count += 1;
                    }
                    let body_mat = self.make_sprite_shader_material(
                        &sh,
                        &loaded,
                        &prev_tex,
                        &curr_tex,
                        map_world_size_m,
                        0.0,
                    );
                    let btur_mat = self.make_sprite_shader_material(
                        &sh,
                        &loaded,
                        &prev_tex,
                        &curr_tex,
                        map_world_size_m,
                        0.04,
                    );
                    if let Some(b) = pools.bucket_mut(MultiMeshBucketKey::BuildingsBody(faction)) {
                        b.set_material_override(&body_mat);
                    }
                    if let Some(b) = pools.bucket_mut(MultiMeshBucketKey::BuildingsTurret(faction))
                    {
                        b.set_material_override(&btur_mat);
                    }
                }

                if plan.has_naval_water {
                    let naval_id = format!("{}_naval_atlas", faction.code());
                    if let Ok(naval_bundle) = bake_faction_atlas_from_manifest(
                        manifest, &naval_id, faction, false, 1_024, 512,
                    ) {
                        let loaded = load_or_upload_godot_atlas_textures(
                            manifest.atlases.get(&naval_id),
                            &naval_bundle,
                            godot_root_hint.as_deref(),
                        );
                        if loaded.loaded_from_external_bundle {
                            self.external_hot_swap_count += 1;
                        }
                        let nh_mat = self.make_sprite_shader_material(
                            &sh,
                            &loaded,
                            &prev_tex,
                            &curr_tex,
                            map_world_size_m,
                            0.0,
                        );
                        let nt_mat = self.make_sprite_shader_material(
                            &sh,
                            &loaded,
                            &prev_tex,
                            &curr_tex,
                            map_world_size_m,
                            0.04,
                        );
                        if let Some(b) = pools.bucket_mut(MultiMeshBucketKey::NavalHull(faction)) {
                            b.set_material_override(&nh_mat);
                        }
                        if let Some(b) = pools.bucket_mut(MultiMeshBucketKey::NavalTurret(faction))
                        {
                            b.set_material_override(&nt_mat);
                        }
                    }
                }
            }
        }

        // 4. Shared `vfx_flipbook_atlas` (`<= 2048x2048` + `2048x2 FORMAT_RGBA8` LUT) & Companion VFX Shaders (`M09b`)
        let vfx_loaded = load_or_upload_vfx_flipbook_textures(
            manifest.vfx_flipbook_atlas.as_ref(),
            godot_root_hint.as_deref(),
        );
        self.vfx_atlas_loaded = true;
        self.vfx_atlas_from_external = vfx_loaded.loaded_from_external_bundle;
        self.vfx_atlas_size_px = (vfx_loaded.atlas_width, vfx_loaded.atlas_height);
        if vfx_loaded.loaded_from_external_bundle {
            self.external_hot_swap_count += 1;
        }

        if let Some(sh) = vfx_additive_shader {
            let mat = self.make_vfx_flipbook_material(
                &sh,
                &vfx_loaded,
                &prev_tex,
                &curr_tex,
                map_world_size_m,
                MultiMeshBucketKey::VfxAdditive.pass_bias_m(),
            );
            if let Some(b) = pools.bucket_mut(MultiMeshBucketKey::VfxAdditive) {
                b.set_material_override(&mat);
            }
        }
        if let Some(sh) = vfx_color_shader {
            for key in [
                MultiMeshBucketKey::VfxAlphaCosmetic,
                MultiMeshBucketKey::VfxPersistentZones,
                MultiMeshBucketKey::VfxTurretPopOff,
            ] {
                let mat = self.make_vfx_flipbook_material(
                    &sh,
                    &vfx_loaded,
                    &prev_tex,
                    &curr_tex,
                    map_world_size_m,
                    key.pass_bias_m(),
                );
                if let Some(b) = pools.bucket_mut(key) {
                    b.set_material_override(&mat);
                }
            }
        }
        if let Some(sh) = vfx_ribbon_shader {
            let mat = self.make_vfx_fow_only_material(&sh, &prev_tex, &curr_tex, map_world_size_m);
            if let Some(b) = pools.bucket_mut(MultiMeshBucketKey::VfxRibbons) {
                b.set_material_override(&mat);
            }
        }
        if let Some(sh) = vfx_decal_shader {
            let mat = self.make_vfx_fow_only_material(&sh, &prev_tex, &curr_tex, map_world_size_m);
            for key in [
                MultiMeshBucketKey::VfxScorchDecals,
                MultiMeshBucketKey::VfxTankTreads,
                MultiMeshBucketKey::VfxWaterWakes,
                MultiMeshBucketKey::VfxNightHeadlights,
            ] {
                if let Some(b) = pools.bucket_mut(key) {
                    b.set_material_override(&mat);
                }
            }
        }

        self.fow_prev_tex = Some(prev_tex);
        self.fow_curr_tex = Some(curr_tex);
    }

    /// Called when a simulation tick advances: uploads `(fow_width, fow_height)` `R8` textures at `4-5 Hz`.
    pub fn on_sim_tick_advanced(&mut self, current_tick: u32, latest_fow_r8: &[u8]) {
        if self.fow_width == 0 || self.fow_height == 0 {
            return;
        }
        if !current_tick.is_multiple_of(FOW_UPLOAD_CADENCE_TICKS)
            && current_tick != self.last_upload_tick
        {
            return;
        }

        core::mem::swap(&mut self.fow_prev_bytes, &mut self.fow_curr_bytes);
        let copy_len = self.fow_curr_bytes.len().min(latest_fow_r8.len());
        self.fow_curr_bytes[..copy_len].copy_from_slice(&latest_fow_r8[..copy_len]);
        self.last_upload_tick = current_tick;
        self.fow_lerp = 0.0;

        let prev_img = create_r8_image(self.fow_width, self.fow_height, &self.fow_prev_bytes);
        let curr_img = create_r8_image(self.fow_width, self.fow_height, &self.fow_curr_bytes);
        if let Some(pt) = self.fow_prev_tex.as_mut() {
            pt.update(&prev_img);
        }
        if let Some(ct) = self.fow_curr_tex.as_mut() {
            ct.update(&curr_img);
        }
    }

    /// Smoothly advances `60 FPS` `fow_lerp` (`mix(fow_prev, fow_curr, fow_lerp)`) and water ripple time.
    pub fn update_frame_uniforms(&mut self, dt_sec: f32) {
        let cadence_sec = (FOW_UPLOAD_CADENCE_TICKS as f32) * 0.05;
        self.fow_lerp = (self.fow_lerp + dt_sec / cadence_sec).clamp(0.0, 1.0);
        self.wave_time_sec += dt_sec;

        let lerp_var = self.fow_lerp.to_variant();
        for sm in &mut self.sprite_materials {
            sm.set_shader_parameter("fow_lerp", &lerp_var);
        }
        for vm in &mut self.vfx_materials {
            vm.set_shader_parameter("fow_lerp", &lerp_var);
        }
        if let Some(tm) = self.terrain_material.as_mut() {
            tm.set_shader_parameter("fow_lerp", &lerp_var);
        }
        if let Some(wm) = self.water_material.as_mut() {
            wm.set_shader_parameter("fow_lerp", &lerp_var);
            wm.set_shader_parameter("wave_time_sec", &self.wave_time_sec.to_variant());
        }
    }

    pub fn fow_texture_dimensions(&self) -> (u16, u16) {
        if let Some(tex) = self.fow_curr_tex.as_ref() {
            (
                tex.get_width().max(0) as u16,
                tex.get_height().max(0) as u16,
            )
        } else {
            (self.fow_width, self.fow_height)
        }
    }

    pub fn update_build_and_range_preview(
        &mut self,
        preview_rect_m: Vector4,
        preview_valid_state: i32,
        radius_ring_m: Vector4,
    ) {
        if let Some(tm) = self.terrain_material.as_mut() {
            tm.set_shader_parameter("build_preview_rect_m", &preview_rect_m.to_variant());
            tm.set_shader_parameter("build_preview_valid", &preview_valid_state.to_variant());
            tm.set_shader_parameter("radius_ring_m", &radius_ring_m.to_variant());
        }
    }

    fn make_sprite_shader_material(
        &mut self,
        shader: &Gd<Shader>,
        loaded: &LoadedGodotAtlasTextures,
        fow_prev: &Gd<ImageTexture>,
        fow_curr: &Gd<ImageTexture>,
        map_world_size_m: Vector2,
        pass_bias: f32,
    ) -> Gd<Material> {
        let mut sm = ShaderMaterial::new_gd();
        sm.set_shader(shader);
        sm.set_shader_parameter("diffuse_atlas", &loaded.diffuse_tex.to_variant());
        sm.set_shader_parameter("normal_atlas", &loaded.normal_tex.to_variant());
        sm.set_shader_parameter("mask_atlas", &loaded.mask_tex.to_variant());
        sm.set_shader_parameter("frame_rect_lut", &loaded.frame_rect_lut_tex.to_variant());
        sm.set_shader_parameter("fow_prev", &fow_prev.to_variant());
        sm.set_shader_parameter("fow_curr", &fow_curr.to_variant());
        sm.set_shader_parameter("fow_lerp", &1.0_f32.to_variant());
        sm.set_shader_parameter("map_world_size_m", &map_world_size_m.to_variant());
        sm.set_shader_parameter("pass_bias", &pass_bias.to_variant());
        self.sprite_materials.push(sm.clone());
        sm.upcast::<Material>()
    }

    fn make_vfx_flipbook_material(
        &mut self,
        shader: &Gd<Shader>,
        loaded: &LoadedVfxAtlasTextures,
        fow_prev: &Gd<ImageTexture>,
        fow_curr: &Gd<ImageTexture>,
        map_world_size_m: Vector2,
        pass_bias: f32,
    ) -> Gd<Material> {
        let mut sm = ShaderMaterial::new_gd();
        sm.set_shader(shader);
        sm.set_shader_parameter("vfx_atlas", &loaded.atlas_tex.to_variant());
        sm.set_shader_parameter("frame_rect_lut", &loaded.frame_rect_lut_tex.to_variant());
        sm.set_shader_parameter("fow_prev", &fow_prev.to_variant());
        sm.set_shader_parameter("fow_curr", &fow_curr.to_variant());
        sm.set_shader_parameter("fow_lerp", &1.0_f32.to_variant());
        sm.set_shader_parameter("map_world_size_m", &map_world_size_m.to_variant());
        sm.set_shader_parameter("pass_bias", &pass_bias.to_variant());
        self.vfx_materials.push(sm.clone());
        sm.upcast::<Material>()
    }

    fn make_vfx_fow_only_material(
        &mut self,
        shader: &Gd<Shader>,
        fow_prev: &Gd<ImageTexture>,
        fow_curr: &Gd<ImageTexture>,
        map_world_size_m: Vector2,
    ) -> Gd<Material> {
        let mut sm = ShaderMaterial::new_gd();
        sm.set_shader(shader);
        sm.set_shader_parameter("fow_prev", &fow_prev.to_variant());
        sm.set_shader_parameter("fow_curr", &fow_curr.to_variant());
        sm.set_shader_parameter("fow_lerp", &1.0_f32.to_variant());
        sm.set_shader_parameter("map_world_size_m", &map_world_size_m.to_variant());
        self.vfx_materials.push(sm.clone());
        sm.upcast::<Material>()
    }
}

/// Synthesizes all frames belonging to `target_atlas_id` at their exact `AssetManifest` `base_frame_idx` slots!
pub fn bake_faction_atlas_from_manifest(
    manifest: &AssetManifest,
    target_atlas_id: &str,
    faction: FactionVisualSlot,
    is_structure_atlas: bool,
    atlas_w: u32,
    atlas_h: u32,
) -> Result<BakedPixelAtlasBundle, crate::greybox_pixel_atlas_factory::AtlasFactoryError> {
    let mut slot_frames: BTreeMap<u16, BakedFrameSprite> = BTreeMap::new();
    let mut max_frame_idx: u16 = 0;

    for rec in manifest.entities.values() {
        if rec.atlas_id != target_atlas_id {
            continue;
        }
        // If `extends_visual_hull` omitted `explicit_base_frame_idx`, hull frames are already owned by parent.
        let owns_hull_frames =
            rec.explicit_base_frame_idx.is_some() || rec.extends_visual_hull.is_none();

        if rec.infantry_paper_doll {
            if owns_hull_frames {
                let profile = InfantryPaperDollProfile::from_prototype_id(&rec.entity_id, faction);
                let frames = bake_infantry_128_frames(&profile)?;
                for (i, f) in frames.into_iter().enumerate() {
                    let idx = rec.resolved_base_frame_idx + (i as u16);
                    max_frame_idx = max_frame_idx.max(idx + 1);
                    slot_frames.insert(idx, f);
                }
            }
        } else {
            let spec = ProceduralVehicleOrStructureSpec {
                prototype_id: rec.entity_id.clone(),
                faction: Some(faction),
                is_structure: is_structure_atlas || rec.hull_directions == 1,
                is_strike_jet: rec.roll_bank_states >= 3,
                frame_width_px: rec.frame_size_px.0.min(255) as u8,
                frame_height_px: rec.frame_size_px.1.min(255) as u8,
                hull_half_vox: rec.hull_half_vox,
                has_turret: rec.turret_directions > 0,
                turret_directions: rec.turret_directions,
                turret_frame_size_px: rec.turret_frame_size_px.min(255) as u8,
                turret_half_vox: rec.turret_half_vox,
                barrel_len_vox: rec.barrel_len_vox,
                turret_pivot_vox: [
                    (rec.turret_pivot_cm[0] / 10) as i16,
                    (rec.turret_pivot_cm[1] / 10) as i16,
                    (rec.turret_pivot_cm[2] / 10) as i16,
                ],
            };
            let (hulls, turrets) = bake_vehicle_or_structure_frames(&spec);
            if owns_hull_frames {
                for (i, f) in hulls.into_iter().enumerate() {
                    let idx = rec.resolved_base_frame_idx + (i as u16);
                    max_frame_idx = max_frame_idx.max(idx + 1);
                    slot_frames.insert(idx, f);
                }
            }
            if rec.turret_directions > 0 {
                for (i, tf) in turrets.into_iter().enumerate() {
                    let idx = rec.turret_base_frame_idx + (i as u16);
                    max_frame_idx = max_frame_idx.max(idx + 1);
                    slot_frames.insert(idx, tf);
                }
            }
        }
    }

    let placeholder = BakedFrameSprite {
        width_px: 8,
        height_px: 8,
        pivot_offset_x_px: 0,
        pivot_offset_y_px: 0,
        diffuse_rgba: vec![0_u8; 8 * 8 * 4],
        normal_rgba: vec![128_u8; 8 * 8 * 4],
        mask_rgba: vec![0_u8; 8 * 8 * 4],
    };

    let count = (max_frame_idx as usize).max(1);
    let mut dense = Vec::with_capacity(count);
    for idx in 0..(count as u16) {
        dense.push(
            slot_frames
                .remove(&idx)
                .unwrap_or_else(|| placeholder.clone()),
        );
    }

    shelf_pack_frames_into_atlas(&dense, atlas_w, atlas_h)
}

fn create_r8_image(w: u16, h: u16, bytes: &[u8]) -> Gd<Image> {
    let packed = PackedByteArray::from(bytes);
    Image::create_from_data(w as i32, h as i32, false, ImageFormat::R8, &packed)
        .expect("valid R8 FoW Image")
}

fn create_biome_pixel_detail_texture() -> Gd<Texture2D> {
    let mut rgba = vec![0_u8; 64 * 64 * 4];
    for y in 0..64_u32 {
        for x in 0..64_u32 {
            // Deterministic crisp pixel grain (`0` mixels, `mipmaps = false`)
            let h = ((x.wrapping_mul(1103515245) ^ y.wrapping_mul(12345)) >> 16) & 15;
            let v = (218_u32 + h).min(248) as u8;
            let p = ((y * 64 + x) * 4) as usize;
            rgba[p] = v;
            rgba[p + 1] = v;
            rgba[p + 2] = v;
            rgba[p + 3] = 255;
        }
    }
    let packed = PackedByteArray::from(rgba.as_slice());
    let img = Image::create_from_data(64, 64, false, ImageFormat::RGBA8, &packed)
        .expect("biome pixel detail image");
    ImageTexture::create_from_image(&img)
        .expect("biome ImageTexture")
        .upcast::<Texture2D>()
}

fn resolve_godot_client_fs_path() -> Option<PathBuf> {
    let ps = ProjectSettings::singleton();
    let global_res = ps.globalize_path("res://").to_string();
    if global_res.is_empty() {
        None
    } else {
        Some(PathBuf::from(global_res))
    }
}
