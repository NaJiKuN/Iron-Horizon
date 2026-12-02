use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use core_sim::data::pure_int_json::{PureIntJsonValue, parse_pure_int_json};
use godot::classes::image::Format as ImageFormat;
use godot::classes::{Image, ImageTexture, ResourceLoader, Texture2D};
use godot::prelude::*;

use crate::greybox_pixel_atlas_factory::{
    BakedPixelAtlasBundle, LUT_HEIGHT, LUT_WIDTH, decode_frame_rect_lut_entry,
};

#[derive(Clone, Debug)]
pub struct AtlasManifestRecord {
    pub atlas_id: String,
    pub logical_size_px: (u16, u16),
    pub mipmaps: bool,
    pub map_scoped_naval: bool,
    pub diffuse_path: String,
    pub normal_path: String,
    pub mask_path: String,
    pub frame_rect_lut_path: String,
}

#[derive(Clone, Debug)]
pub struct EntityVisualManifestRecord {
    pub entity_id: String,
    pub atlas_id: String,
    pub extends_visual_hull: Option<String>,
    pub hull_directions: u8,
    pub roll_bank_states: u8,
    pub turret_directions: u8,
    pub frame_size_px: (u16, u16),
    pub turret_frame_size_px: u16,
    pub explicit_base_frame_idx: Option<u16>,
    pub resolved_base_frame_idx: u16,
    pub turret_base_frame_idx: u16,
    pub barrel_droop_frame_idx: u16,
    pub turret_pivot_cm: [i32; 3],
    pub hull_half_vox: [i16; 3],
    pub turret_half_vox: [i16; 3],
    pub barrel_len_vox: i16,
    pub infantry_paper_doll: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum VfxBufferKind {
    Color,
    Light,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VfxFlipbookAtlasRecord {
    pub atlas_id: String,
    pub logical_size_px: (u16, u16),
    pub mipmaps: bool,
    pub shelf_padding_px: u16,
    pub lut_dimensions_px: (u16, u16),
    pub total_frames: u16,
    pub superweapon_192_frames: u16,
    pub atlas_path: String,
    pub frame_rect_lut_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VfxClipManifestRecord {
    pub clip_id: String,
    pub category: String,
    pub buffer_kind: VfxBufferKind,
    pub faction_palette: String,
    pub base_frame_idx: u16,
    pub frame_count: u16,
    pub frame_size_px: (u16, u16),
    pub ticks_per_frame: u16,
    pub total_duration_ticks: u16,
}

#[derive(Clone, Debug)]
pub struct AssetManifest {
    pub schema_version: u32,
    pub tile_diamond_px: (u16, u16),
    pub elevation_step_px: u16,
    pub camera_pitch_cdeg: i32,
    pub camera_azimuth_cdeg: i32,
    pub barrel_droop_pitch_cdeg: i32,
    pub atlases: BTreeMap<String, AtlasManifestRecord>,
    pub vfx_flipbook_atlas: Option<VfxFlipbookAtlasRecord>,
    pub vfx_clips: BTreeMap<String, VfxClipManifestRecord>,
    pub entities: BTreeMap<String, EntityVisualManifestRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestError {
    ParseError(String),
    InvalidSchemaVersion(i64),
    InvalidCameraContract,
    MipmapsForbidden(String),
    UnknownVisualHullParent {
        entity_id: String,
        parent_id: String,
    },
    PngCodecError(String),
}

pub struct LoadedGodotAtlasTextures {
    pub diffuse_tex: Gd<Texture2D>,
    pub normal_tex: Gd<Texture2D>,
    pub mask_tex: Gd<Texture2D>,
    pub frame_rect_lut_tex: Gd<Texture2D>,
    pub loaded_from_external_bundle: bool,
}

pub struct LoadedVfxAtlasTextures {
    pub atlas_tex: Gd<Texture2D>,
    pub frame_rect_lut_tex: Gd<Texture2D>,
    pub atlas_width: u16,
    pub atlas_height: u16,
    pub loaded_from_external_bundle: bool,
}

impl AssetManifest {
    /// Parses `data/asset_manifest.json` strictly via `PureIntJson` (zero floats permitted)
    /// and resolves `extends_visual_hull` per `SPEC.md` §3.1:
    /// - If an entry defines its **own** `base_frame_idx` (e.g. `atc_pathfinder_squad`, `vid_pyro_assault_guards`),
    ///   it binds its **own** `base_frame_idx` directly!
    /// - If an entry omits `base_frame_idx` (e.g. vehicle hull-sharing variants in `M07a`/`M09a`),
    ///   it inherits its `extends_visual_hull` parent's `base_frame_idx`.
    pub fn from_json_str(raw: &str) -> Result<Self, ManifestError> {
        let doc = parse_pure_int_json(raw).map_err(|e| {
            ManifestError::ParseError(format!("byte {}: {:?}", e.byte_offset, e.kind))
        })?;

        let schema_version = doc
            .get_field("schema_version")
            .and_then(PureIntJsonValue::as_i64)
            .unwrap_or(0);
        if schema_version != 4 {
            return Err(ManifestError::InvalidSchemaVersion(schema_version));
        }

        let pitch = doc
            .get_field("camera_pitch_cdeg")
            .and_then(PureIntJsonValue::as_i64)
            .unwrap_or(0) as i32;
        let azimuth = doc
            .get_field("camera_azimuth_cdeg")
            .and_then(PureIntJsonValue::as_i64)
            .unwrap_or(0) as i32;
        let tile_px = parse_pair_u16(doc.get_field("tile_diamond_px")).unwrap_or((0, 0));
        let elev_px = doc
            .get_field("elevation_step_px")
            .and_then(PureIntJsonValue::as_i64)
            .unwrap_or(0) as u16;
        let droop = doc
            .get_field("barrel_droop_pitch_cdeg")
            .and_then(PureIntJsonValue::as_i64)
            .unwrap_or(0) as i32;

        if pitch != 3_000 || azimuth != 4_500 || tile_px != (48, 24) || elev_px != 24 {
            return Err(ManifestError::InvalidCameraContract);
        }

        let mut atlases = BTreeMap::new();
        if let Some(atlas_obj) = doc
            .get_field("atlases")
            .and_then(PureIntJsonValue::as_object)
        {
            for (aid, aval) in atlas_obj {
                let mipmaps = aval
                    .get_field("mipmaps")
                    .and_then(PureIntJsonValue::as_bool)
                    .unwrap_or(false);
                if mipmaps {
                    return Err(ManifestError::MipmapsForbidden(aid.clone()));
                }
                let logical_size_px =
                    parse_pair_u16(aval.get_field("logical_size_px")).unwrap_or((2048, 1024));
                let map_scoped_naval = aval
                    .get_field("map_scoped_naval")
                    .and_then(PureIntJsonValue::as_bool)
                    .unwrap_or(false);
                atlases.insert(
                    aid.clone(),
                    AtlasManifestRecord {
                        atlas_id: aid.clone(),
                        logical_size_px,
                        mipmaps: false,
                        map_scoped_naval,
                        diffuse_path: get_str_or_empty(aval, "diffuse_path"),
                        normal_path: get_str_or_empty(aval, "normal_path"),
                        mask_path: get_str_or_empty(aval, "mask_path"),
                        frame_rect_lut_path: get_str_or_empty(aval, "frame_rect_lut_path"),
                    },
                );
            }
        }

        let mut entities = BTreeMap::new();
        if let Some(ent_obj) = doc
            .get_field("entities")
            .and_then(PureIntJsonValue::as_object)
        {
            for (eid, eval) in ent_obj {
                let explicit_base = eval
                    .get_field("base_frame_idx")
                    .and_then(PureIntJsonValue::as_i64)
                    .map(|v| v.clamp(0, 2_047) as u16);
                let frame_size_px =
                    parse_pair_u16(eval.get_field("frame_size_px")).unwrap_or((48, 48));
                let turret_frame_size_px = eval
                    .get_field("turret_frame_size_px")
                    .and_then(PureIntJsonValue::as_i64)
                    .unwrap_or(48) as u16;
                let turret_pivot_cm =
                    parse_triple_i32(eval.get_field("turret_pivot_cm")).unwrap_or([0, 0, 60]);

                let profile = eval.get_field("greybox_pixel_profile");
                let hull_half_vox = profile
                    .and_then(|p| parse_triple_i16(p.get_field("hull_half_vox")))
                    .unwrap_or([10, 12, 7]);
                let turret_half_vox = profile
                    .and_then(|p| parse_triple_i16(p.get_field("turret_half_vox")))
                    .unwrap_or([5, 6, 4]);
                let barrel_len_vox = profile
                    .and_then(|p| p.get_field("barrel_len_vox"))
                    .and_then(PureIntJsonValue::as_i64)
                    .unwrap_or(8) as i16;
                let infantry_paper_doll = profile
                    .and_then(|p| p.get_field("infantry_paper_doll"))
                    .and_then(PureIntJsonValue::as_bool)
                    .unwrap_or(false);

                entities.insert(
                    eid.clone(),
                    EntityVisualManifestRecord {
                        entity_id: eid.clone(),
                        atlas_id: get_str_or_empty(eval, "atlas_id"),
                        extends_visual_hull: eval
                            .get_field("extends_visual_hull")
                            .and_then(PureIntJsonValue::as_str)
                            .map(String::from),
                        hull_directions: eval
                            .get_field("hull_directions")
                            .and_then(PureIntJsonValue::as_i64)
                            .unwrap_or(16) as u8,
                        roll_bank_states: eval
                            .get_field("roll_bank_states")
                            .and_then(PureIntJsonValue::as_i64)
                            .unwrap_or(1) as u8,
                        turret_directions: eval
                            .get_field("turret_directions")
                            .and_then(PureIntJsonValue::as_i64)
                            .unwrap_or(0) as u8,
                        frame_size_px,
                        turret_frame_size_px,
                        explicit_base_frame_idx: explicit_base,
                        resolved_base_frame_idx: explicit_base.unwrap_or(0),
                        turret_base_frame_idx: eval
                            .get_field("turret_base_frame_idx")
                            .and_then(PureIntJsonValue::as_i64)
                            .unwrap_or(0) as u16,
                        barrel_droop_frame_idx: eval
                            .get_field("barrel_droop_frame_idx")
                            .and_then(PureIntJsonValue::as_i64)
                            .unwrap_or(0) as u16,
                        turret_pivot_cm,
                        hull_half_vox,
                        turret_half_vox,
                        barrel_len_vox,
                        infantry_paper_doll,
                    },
                );
            }
        }

        // Second pass: Resolve `extends_visual_hull` strictly when `explicit_base_frame_idx` is `None`.
        let parent_lookup: BTreeMap<String, u16> = entities
            .iter()
            .map(|(k, v)| (k.clone(), v.resolved_base_frame_idx))
            .collect();

        for rec in entities.values_mut() {
            if let Some(parent_id) = &rec.extends_visual_hull {
                let Some(&parent_base) = parent_lookup.get(parent_id) else {
                    return Err(ManifestError::UnknownVisualHullParent {
                        entity_id: rec.entity_id.clone(),
                        parent_id: parent_id.clone(),
                    });
                };
                if rec.explicit_base_frame_idx.is_none() {
                    rec.resolved_base_frame_idx = parent_base;
                }
            }
        }

        let vfx_flipbook_atlas = if let Some(vfx_obj) = doc.get_field("vfx_flipbook_atlas") {
            let mipmaps = vfx_obj
                .get_field("mipmaps")
                .and_then(PureIntJsonValue::as_bool)
                .unwrap_or(false);
            if mipmaps {
                return Err(ManifestError::MipmapsForbidden(String::from(
                    "vfx_flipbook_atlas",
                )));
            }
            let logical_size_px =
                parse_pair_u16(vfx_obj.get_field("logical_size_px")).unwrap_or((2048, 2048));
            let lut_dimensions_px =
                parse_pair_u16(vfx_obj.get_field("lut_dimensions_px")).unwrap_or((2048, 2));
            let shelf_padding_px = vfx_obj
                .get_field("shelf_padding_px")
                .and_then(PureIntJsonValue::as_i64)
                .unwrap_or(2) as u16;
            let total_frames = vfx_obj
                .get_field("total_frames")
                .and_then(PureIntJsonValue::as_i64)
                .unwrap_or(0)
                .clamp(0, 2_048) as u16;
            let superweapon_192_frames = vfx_obj
                .get_field("superweapon_192_frames")
                .and_then(PureIntJsonValue::as_i64)
                .unwrap_or(0)
                .clamp(0, 2_048) as u16;
            let atlas_id = get_str_or_empty(vfx_obj, "atlas_id");
            let atlas_path = get_str_or_empty(vfx_obj, "atlas_path");
            let frame_rect_lut_path = get_str_or_empty(vfx_obj, "frame_rect_lut_path");
            Some(VfxFlipbookAtlasRecord {
                atlas_id: if atlas_id.is_empty() {
                    String::from("vfx_flipbook_atlas")
                } else {
                    atlas_id
                },
                logical_size_px,
                mipmaps: false,
                shelf_padding_px,
                lut_dimensions_px,
                total_frames,
                superweapon_192_frames,
                atlas_path: if atlas_path.is_empty() {
                    String::from("res://assets_baked/pixel_packs/vfx_flipbook_atlas.png")
                } else {
                    atlas_path
                },
                frame_rect_lut_path: if frame_rect_lut_path.is_empty() {
                    String::from("res://assets_baked/pixel_packs/vfx_flipbook_lut.png")
                } else {
                    frame_rect_lut_path
                },
            })
        } else {
            None
        };

        let mut vfx_clips = BTreeMap::new();
        if let Some(clips_obj) = doc
            .get_field("vfx_clips")
            .and_then(PureIntJsonValue::as_object)
        {
            for (cid, cval) in clips_obj {
                let kind_str = get_str_or_empty(cval, "buffer_kind");
                let buffer_kind = if kind_str.eq_ignore_ascii_case("light") {
                    VfxBufferKind::Light
                } else {
                    VfxBufferKind::Color
                };
                let base_frame_idx = cval
                    .get_field("base_frame_idx")
                    .and_then(PureIntJsonValue::as_i64)
                    .unwrap_or(0)
                    .clamp(0, 2_047) as u16;
                let frame_count = cval
                    .get_field("frame_count")
                    .and_then(PureIntJsonValue::as_i64)
                    .unwrap_or(1)
                    .clamp(1, 2_048) as u16;
                let frame_size_px =
                    parse_pair_u16(cval.get_field("frame_size_px")).unwrap_or((32, 32));
                let ticks_per_frame = cval
                    .get_field("ticks_per_frame")
                    .and_then(PureIntJsonValue::as_i64)
                    .unwrap_or(2)
                    .clamp(1, 100) as u16;
                let total_duration_ticks = cval
                    .get_field("total_duration_ticks")
                    .and_then(PureIntJsonValue::as_i64)
                    .unwrap_or((frame_count as i64) * (ticks_per_frame as i64))
                    .clamp(1, 60_000) as u16;
                vfx_clips.insert(
                    cid.clone(),
                    VfxClipManifestRecord {
                        clip_id: cid.clone(),
                        category: get_str_or_empty(cval, "category"),
                        buffer_kind,
                        faction_palette: get_str_or_empty(cval, "faction_palette"),
                        base_frame_idx,
                        frame_count,
                        frame_size_px,
                        ticks_per_frame,
                        total_duration_ticks,
                    },
                );
            }
        }

        Ok(Self {
            schema_version: schema_version as u32,
            tile_diamond_px: tile_px,
            elevation_step_px: elev_px,
            camera_pitch_cdeg: pitch,
            camera_azimuth_cdeg: azimuth,
            barrel_droop_pitch_cdeg: droop,
            atlases,
            vfx_flipbook_atlas,
            vfx_clips,
            entities,
        })
    }
}

/// Loads a pre-rendered 4-texture pixel atlas bundle from `res://` (`ResourceLoader` or raw `.png` hot-swap)
/// when present on disk/pack, OR uploads `fallback_bundle` from `GreyboxPixelAtlasFactory` with `mipmaps = false`.
pub fn load_or_upload_godot_atlas_textures(
    record: Option<&AtlasManifestRecord>,
    fallback_bundle: &BakedPixelAtlasBundle,
    godot_client_root_hint: Option<&Path>,
) -> LoadedGodotAtlasTextures {
    if let Some(rec) = record {
        // 1. Try Godot `ResourceLoader` (`res://` imported `.ctex` / `.pck` assets)
        let mut loader = ResourceLoader::singleton();
        if loader.exists(&rec.diffuse_path)
            && loader.exists(&rec.normal_path)
            && loader.exists(&rec.mask_path)
            && loader.exists(&rec.frame_rect_lut_path)
            && let (Some(d), Some(n), Some(m), Some(l)) = (
                loader
                    .load(&rec.diffuse_path)
                    .and_then(|r| r.try_cast::<Texture2D>().ok()),
                loader
                    .load(&rec.normal_path)
                    .and_then(|r| r.try_cast::<Texture2D>().ok()),
                loader
                    .load(&rec.mask_path)
                    .and_then(|r| r.try_cast::<Texture2D>().ok()),
                loader
                    .load(&rec.frame_rect_lut_path)
                    .and_then(|r| r.try_cast::<Texture2D>().ok()),
            )
        {
            return LoadedGodotAtlasTextures {
                diffuse_tex: d,
                normal_tex: n,
                mask_tex: m,
                frame_rect_lut_tex: l,
                loaded_from_external_bundle: true,
            };
        }

        // 2. Try raw lossless PNG hot-swap bundle on disk before Godot `.import` cache exists
        if let Some(root) = godot_client_root_hint
            && let Ok(disk_bundle) = try_load_raw_png_atlas_bundle_from_disk(root, rec)
        {
            return upload_baked_bundle_to_godot(&disk_bundle, true);
        }
    }

    upload_baked_bundle_to_godot(fallback_bundle, false)
}

/// Loads `vfx_flipbook_atlas.png` (or `vfx_flipbook_diffuse.png`) + `vfx_flipbook_lut.png` (`2048x2 FORMAT_RGBA8`)
/// via `ResourceLoader` (`pixel_pack.pck`) or raw PNG on disk (`mipmaps = false`), with a minimal procedural fallback.
pub fn load_or_upload_vfx_flipbook_textures(
    record: Option<&VfxFlipbookAtlasRecord>,
    godot_client_root_hint: Option<&Path>,
) -> LoadedVfxAtlasTextures {
    let default_atlas = "res://assets_baked/pixel_packs/vfx_flipbook_atlas.png";
    let alt_atlas = "res://assets_baked/pixel_packs/vfx_flipbook_diffuse.png";
    let default_lut = "res://assets_baked/pixel_packs/vfx_flipbook_lut.png";

    let atlas_candidates: [&str; 2] = match record {
        Some(r) if !r.atlas_path.is_empty() => [r.atlas_path.as_str(), alt_atlas],
        _ => [default_atlas, alt_atlas],
    };
    let lut_path = record
        .map(|r| r.frame_rect_lut_path.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(default_lut);

    // 1. Try Godot `ResourceLoader` (`res://` imported `.ctex` / mounted `pixel_pack.pck`)
    let mut loader = ResourceLoader::singleton();
    if loader.exists(lut_path)
        && let Some(lut_tex) = loader
            .load(lut_path)
            .and_then(|r| r.try_cast::<Texture2D>().ok())
    {
        for cand in atlas_candidates {
            if loader.exists(cand)
                && let Some(atlas_tex) = loader
                    .load(cand)
                    .and_then(|r| r.try_cast::<Texture2D>().ok())
            {
                let aw = atlas_tex.get_width().max(1) as u16;
                let ah = atlas_tex.get_height().max(1) as u16;
                return LoadedVfxAtlasTextures {
                    atlas_tex,
                    frame_rect_lut_tex: lut_tex,
                    atlas_width: aw,
                    atlas_height: ah,
                    loaded_from_external_bundle: true,
                };
            }
        }
    }

    // 2. Try raw PNG on disk (`Image::load_from_file` handles compressed PNGs cleanly with `mipmaps = false`)
    if let Some(root) = godot_client_root_hint {
        let lut_fs = root.join(lut_path.strip_prefix("res://").unwrap_or(lut_path));
        if lut_fs.is_file()
            && let Some(mut lut_img) = Image::load_from_file(&lut_fs.to_string_lossy().to_string())
        {
            if lut_img.has_mipmaps() {
                lut_img.clear_mipmaps();
            }
            for cand in atlas_candidates {
                let atlas_fs = root.join(cand.strip_prefix("res://").unwrap_or(cand));
                if atlas_fs.is_file()
                    && let Some(mut atlas_img) =
                        Image::load_from_file(&atlas_fs.to_string_lossy().to_string())
                {
                    if atlas_img.has_mipmaps() {
                        atlas_img.clear_mipmaps();
                    }
                    let aw = atlas_img.get_width().max(1) as u16;
                    let ah = atlas_img.get_height().max(1) as u16;
                    if let (Some(atex), Some(ltex)) = (
                        ImageTexture::create_from_image(&atlas_img),
                        ImageTexture::create_from_image(&lut_img),
                    ) {
                        return LoadedVfxAtlasTextures {
                            atlas_tex: atex.upcast::<Texture2D>(),
                            frame_rect_lut_tex: ltex.upcast::<Texture2D>(),
                            atlas_width: aw,
                            atlas_height: ah,
                            loaded_from_external_bundle: true,
                        };
                    }
                }
            }
        }
    }

    // 3. Deterministic fallback procedural 64x64 RGBA8 spark/puff + 2048x2 FORMAT_RGBA8 LUT (`mipmaps = false`)
    let mut fallback_rgba = vec![0_u8; 64 * 64 * 4];
    for y in 0..64_u32 {
        for x in 0..64_u32 {
            let dx = (x as i32) - 32;
            let dy = (y as i32) - 32;
            let r2 = dx * dx + dy * dy;
            if r2 <= 24 * 24 {
                let p = ((y * 64 + x) * 4) as usize;
                let core = r2 <= 10 * 10;
                fallback_rgba[p] = 255;
                fallback_rgba[p + 1] = if core { 240 } else { 148 };
                fallback_rgba[p + 2] = if core { 180 } else { 42 };
                fallback_rgba[p + 3] = if r2 <= 18 * 18 { 255 } else { 140 };
            }
        }
    }
    let mut lut_rgba = vec![0_u8; (LUT_WIDTH * LUT_HEIGHT * 4) as usize];
    for idx in 0..(LUT_WIDTH as usize) {
        let r1 = ((LUT_WIDTH as usize) + idx) * 4;
        lut_rgba[r1] = 64;
        lut_rgba[r1 + 1] = 64;
        lut_rgba[r1 + 2] = 128;
        lut_rgba[r1 + 3] = 128;
    }
    let atlas_tex = create_rgba8_texture_no_mipmaps(64, 64, &fallback_rgba);
    let frame_rect_lut_tex =
        create_rgba8_texture_no_mipmaps(LUT_WIDTH as i32, LUT_HEIGHT as i32, &lut_rgba);
    LoadedVfxAtlasTextures {
        atlas_tex,
        frame_rect_lut_tex,
        atlas_width: 64,
        atlas_height: 64,
        loaded_from_external_bundle: false,
    }
}

pub fn upload_baked_bundle_to_godot(
    bundle: &BakedPixelAtlasBundle,
    from_external: bool,
) -> LoadedGodotAtlasTextures {
    let diffuse_tex = create_rgba8_texture_no_mipmaps(
        bundle.atlas_width as i32,
        bundle.atlas_height as i32,
        &bundle.diffuse_rgba,
    );
    let normal_tex = create_rg8_normal_texture_no_mipmaps(
        bundle.atlas_width as i32,
        bundle.atlas_height as i32,
        &bundle.normal_rgba,
    );
    let mask_tex = create_rgba8_texture_no_mipmaps(
        bundle.atlas_width as i32,
        bundle.atlas_height as i32,
        &bundle.mask_rgba,
    );
    let frame_rect_lut_tex = create_rgba8_texture_no_mipmaps(
        LUT_WIDTH as i32,
        LUT_HEIGHT as i32,
        &bundle.frame_rect_lut_rgba,
    );

    LoadedGodotAtlasTextures {
        diffuse_tex,
        normal_tex,
        mask_tex,
        frame_rect_lut_tex,
        loaded_from_external_bundle: from_external,
    }
}

fn create_rg8_normal_texture_no_mipmaps(w: i32, h: i32, normal_rgba: &[u8]) -> Gd<Texture2D> {
    let px_count = (w.max(0) as usize) * (h.max(0) as usize);
    let mut rg_bytes = Vec::with_capacity(px_count * 2);
    for px in normal_rgba.as_chunks::<4>().0.iter().take(px_count) {
        rg_bytes.push(px[0]);
        rg_bytes.push(px[1]);
    }
    let packed = PackedByteArray::from(rg_bytes.as_slice());
    let img = Image::create_from_data(w, h, false, ImageFormat::RG8, &packed)
        .expect("valid RG8 normal atlas buffer");
    let tex = ImageTexture::create_from_image(&img).expect("ImageTexture from RG8 normal Image");
    tex.upcast::<Texture2D>()
}

fn create_rgba8_texture_no_mipmaps(w: i32, h: i32, rgba: &[u8]) -> Gd<Texture2D> {
    let packed = PackedByteArray::from(rgba);
    let img = Image::create_from_data(w, h, false, ImageFormat::RGBA8, &packed)
        .expect("valid RGBA8 atlas buffer");
    let tex = ImageTexture::create_from_image(&img).expect("ImageTexture from RGBA8 Image");
    tex.upcast::<Texture2D>()
}

/// Pure-Rust filesystem loader for pre-rendered hot-swap PNG bundles (`Diffuse + Normal + Mask + 2048x2 LUT`).
pub fn try_load_raw_png_atlas_bundle_from_disk(
    godot_client_dir: &Path,
    rec: &AtlasManifestRecord,
) -> Result<BakedPixelAtlasBundle, ManifestError> {
    let resolve = |res_path: &str| {
        let rel = res_path.strip_prefix("res://").unwrap_or(res_path);
        godot_client_dir.join(rel)
    };

    let (dw, dh, diffuse_rgba) = decode_uncompressed_rgba8_png(
        &fs::read(resolve(&rec.diffuse_path))
            .map_err(|e| ManifestError::PngCodecError(e.to_string()))?,
    )?;
    let (nw, nh, normal_rgba) = decode_uncompressed_rgba8_png(
        &fs::read(resolve(&rec.normal_path))
            .map_err(|e| ManifestError::PngCodecError(e.to_string()))?,
    )?;
    let (mw, mh, mask_rgba) = decode_uncompressed_rgba8_png(
        &fs::read(resolve(&rec.mask_path))
            .map_err(|e| ManifestError::PngCodecError(e.to_string()))?,
    )?;
    let (lw, lh, frame_rect_lut_rgba) = decode_uncompressed_rgba8_png(
        &fs::read(resolve(&rec.frame_rect_lut_path))
            .map_err(|e| ManifestError::PngCodecError(e.to_string()))?,
    )?;

    if (dw, dh) != (nw, nh) || (dw, dh) != (mw, mh) {
        return Err(ManifestError::PngCodecError(
            "mismatched diffuse/normal/mask dimensions".to_string(),
        ));
    }
    if (lw, lh) != (LUT_WIDTH, LUT_HEIGHT) {
        return Err(ManifestError::PngCodecError(format!(
            "invalid FrameRect LUT size {lw}x{lh}, expected 2048x2"
        )));
    }

    let mut entries = Vec::new();
    for idx in 0..(LUT_WIDTH as u16) {
        if let Some(e) = decode_frame_rect_lut_entry(&frame_rect_lut_rgba, idx) {
            if e.width_px == 0 && e.height_px == 0 {
                break;
            }
            entries.push(e);
        }
    }

    Ok(BakedPixelAtlasBundle {
        atlas_width: dw,
        atlas_height: dh,
        frame_count: entries.len() as u16,
        diffuse_rgba,
        normal_rgba,
        mask_rgba,
        frame_rect_lut_rgba,
        entries,
    })
}

/// Writes a `BakedPixelAtlasBundle` to `dir/<prefix>_{diffuse,normal,mask,lut}.png` using zero-C pure-Rust PNG encoding.
pub fn write_png_atlas_bundle_to_disk(
    dir: &Path,
    prefix: &str,
    bundle: &BakedPixelAtlasBundle,
) -> Result<(), ManifestError> {
    fs::create_dir_all(dir).map_err(|e| ManifestError::PngCodecError(e.to_string()))?;
    fs::write(
        dir.join(format!("{prefix}_diffuse.png")),
        encode_uncompressed_rgba8_png(
            bundle.atlas_width,
            bundle.atlas_height,
            &bundle.diffuse_rgba,
        ),
    )
    .map_err(|e| ManifestError::PngCodecError(e.to_string()))?;
    fs::write(
        dir.join(format!("{prefix}_normal.png")),
        encode_uncompressed_rgba8_png(bundle.atlas_width, bundle.atlas_height, &bundle.normal_rgba),
    )
    .map_err(|e| ManifestError::PngCodecError(e.to_string()))?;
    fs::write(
        dir.join(format!("{prefix}_mask.png")),
        encode_uncompressed_rgba8_png(bundle.atlas_width, bundle.atlas_height, &bundle.mask_rgba),
    )
    .map_err(|e| ManifestError::PngCodecError(e.to_string()))?;
    fs::write(
        dir.join(format!("{prefix}_lut.png")),
        encode_uncompressed_rgba8_png(LUT_WIDTH, LUT_HEIGHT, &bundle.frame_rect_lut_rgba),
    )
    .map_err(|e| ManifestError::PngCodecError(e.to_string()))?;
    Ok(())
}

/// Minimal deterministic pure-Rust RFC-2083 RGBA8 PNG encoder (stored DEFLATE blocks + Adler32 + CRC32, zero C deps).
pub fn encode_uncompressed_rgba8_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let row_bytes = (width as usize) * 4;
    assert_eq!(rgba.len(), row_bytes * (height as usize));

    let mut raw_scanlines = Vec::with_capacity((row_bytes + 1) * (height as usize));
    for y in 0..(height as usize) {
        raw_scanlines.push(0_u8); // Filter type 0 (None)
        let start = y * row_bytes;
        raw_scanlines.extend_from_slice(&rgba[start..start + row_bytes]);
    }

    // Zlib stream: CMF=0x78, FLG=0x01 + stored DEFLATE blocks (`<= 65535` B each) + Adler32 BE
    let mut zlib = Vec::with_capacity(raw_scanlines.len() + 64);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let chunks: Vec<&[u8]> = raw_scanlines.chunks(65_535).collect();
    for (i, chunk) in chunks.iter().enumerate() {
        let is_last = u8::from(i + 1 == chunks.len());
        let len = chunk.len() as u16;
        let nlen = !len;
        zlib.push(is_last);
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&nlen.to_le_bytes());
        zlib.extend_from_slice(chunk);
    }
    zlib.extend_from_slice(&adler32(&raw_scanlines).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = [0_u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth 8
    ihdr[9] = 6; // color type 6 (RGBA)
    write_png_chunk(&mut png, b"IHDR", &ihdr);
    write_png_chunk(&mut png, b"IDAT", &zlib);
    write_png_chunk(&mut png, b"IEND", &[]);
    png
}

/// Minimal deterministic pure-Rust reader for stored-DEFLATE RGBA8 PNG bundles.
pub fn decode_uncompressed_rgba8_png(png: &[u8]) -> Result<(u32, u32, Vec<u8>), ManifestError> {
    if png.len() < 33 || png[0..8] != [137, 80, 78, 71, 13, 10, 26, 10] {
        return Err(ManifestError::PngCodecError(
            "invalid PNG header".to_string(),
        ));
    }
    let mut pos = 8_usize;
    let mut width = 0_u32;
    let mut height = 0_u32;
    let mut idat = Vec::new();

    while pos + 12 <= png.len() {
        let len = u32::from_be_bytes([png[pos], png[pos + 1], png[pos + 2], png[pos + 3]]) as usize;
        let tag = &png[pos + 4..pos + 8];
        if pos + 12 + len > png.len() {
            return Err(ManifestError::PngCodecError(
                "truncated PNG chunk".to_string(),
            ));
        }
        let data = &png[pos + 8..pos + 8 + len];
        let expected_crc = u32::from_be_bytes([
            png[pos + 8 + len],
            png[pos + 9 + len],
            png[pos + 10 + len],
            png[pos + 11 + len],
        ]);
        if crc32(&png[pos + 4..pos + 8 + len]) != expected_crc {
            return Err(ManifestError::PngCodecError("PNG CRC mismatch".to_string()));
        }
        match tag {
            b"IHDR" => {
                if data.len() != 13 || data[8] != 8 || data[9] != 6 {
                    return Err(ManifestError::PngCodecError(
                        "expected RGBA8 IHDR".to_string(),
                    ));
                }
                width = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
                height = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
            }
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => break,
            _ => {}
        }
        pos += 12 + len;
    }

    if idat.len() < 6 {
        return Err(ManifestError::PngCodecError("empty IDAT".to_string()));
    }
    let mut zpos = 2_usize;
    let mut raw = Vec::new();
    loop {
        if zpos + 5 > idat.len() - 4 {
            return Err(ManifestError::PngCodecError(
                "truncated stored DEFLATE".to_string(),
            ));
        }
        let hdr = idat[zpos];
        if (hdr & 0b110) != 0 {
            return Err(ManifestError::PngCodecError(
                "expected stored DEFLATE block".to_string(),
            ));
        }
        let blen = u16::from_le_bytes([idat[zpos + 1], idat[zpos + 2]]) as usize;
        zpos += 5;
        if zpos + blen > idat.len() - 4 {
            return Err(ManifestError::PngCodecError(
                "truncated DEFLATE payload".to_string(),
            ));
        }
        raw.extend_from_slice(&idat[zpos..zpos + blen]);
        zpos += blen;
        if (hdr & 1) != 0 {
            break;
        }
    }

    let expected_adler = u32::from_be_bytes([
        idat[idat.len() - 4],
        idat[idat.len() - 3],
        idat[idat.len() - 2],
        idat[idat.len() - 1],
    ]);
    if adler32(&raw) != expected_adler {
        return Err(ManifestError::PngCodecError("Adler32 mismatch".to_string()));
    }

    let row_bytes = (width as usize) * 4;
    if raw.len() != (row_bytes + 1) * (height as usize) {
        return Err(ManifestError::PngCodecError(
            "scanline size mismatch".to_string(),
        ));
    }
    let mut rgba = Vec::with_capacity(row_bytes * (height as usize));
    for y in 0..(height as usize) {
        let base = y * (row_bytes + 1);
        if raw[base] != 0 {
            return Err(ManifestError::PngCodecError(
                "unsupported scanline filter".to_string(),
            ));
        }
        rgba.extend_from_slice(&raw[base + 1..base + 1 + row_bytes]);
    }

    Ok((width, height, rgba))
}

fn write_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let crc = crc32(&out[crc_start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + byte as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn get_str_or_empty(val: &PureIntJsonValue, key: &str) -> String {
    val.get_field(key)
        .and_then(PureIntJsonValue::as_str)
        .unwrap_or("")
        .to_string()
}

fn parse_pair_u16(val: Option<&PureIntJsonValue>) -> Option<(u16, u16)> {
    let arr = val?.as_array()?;
    if arr.len() != 2 {
        return None;
    }
    Some((arr[0].as_i64()? as u16, arr[1].as_i64()? as u16))
}

fn parse_triple_i32(val: Option<&PureIntJsonValue>) -> Option<[i32; 3]> {
    let arr = val?.as_array()?;
    if arr.len() != 3 {
        return None;
    }
    Some([
        arr[0].as_i64()? as i32,
        arr[1].as_i64()? as i32,
        arr[2].as_i64()? as i32,
    ])
}

fn parse_triple_i16(val: Option<&PureIntJsonValue>) -> Option<[i16; 3]> {
    let arr = val?.as_array()?;
    if arr.len() != 3 {
        return None;
    }
    Some([
        arr[0].as_i64()? as i16,
        arr[1].as_i64()? as i16,
        arr[2].as_i64()? as i16,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::greybox_pixel_atlas_factory::bake_neutral_and_projectile_atlas_from_manifest;

    #[test]
    fn asset_manifest_parses_pure_int_and_resolves_extends_visual_hull_rules() {
        let raw = include_str!("../../../data/asset_manifest.json");
        let manifest = AssetManifest::from_json_str(raw).expect("valid asset_manifest.json");
        assert_eq!(manifest.schema_version, 4);
        assert_eq!(manifest.tile_diamond_px, (48, 24));
        assert_eq!(manifest.elevation_step_px, 24);
        assert_eq!(manifest.atlases.len(), 10);
        assert_eq!(manifest.entities.len(), 149);

        for rec in manifest.entities.values() {
            assert!(
                manifest.atlases.contains_key(&rec.atlas_id),
                "entity '{}' references unknown atlas '{}'",
                rec.entity_id,
                rec.atlas_id
            );
            assert!(rec.resolved_base_frame_idx <= 2_047);
            assert!(rec.turret_base_frame_idx <= 2_047);
            assert!(rec.barrel_droop_frame_idx <= 2_047);
        }

        // Composite infantry variants with their OWN explicit `base_frame_idx` MUST keep their own slices!
        for (child_id, parent_id) in [
            ("atc_pathfinder_squad", "atc_sentinel_squad"),
            ("vid_pyro_assault_guards", "vid_shock_guards"),
            ("hfs_sapper_raider_cell", "hfs_raider_cell"),
        ] {
            let child = &manifest.entities[child_id];
            let parent = &manifest.entities[parent_id];
            assert_eq!(child.extends_visual_hull.as_deref(), Some(parent_id));
            assert_ne!(
                child.resolved_base_frame_idx,
                parent.resolved_base_frame_idx
            );
        }
        assert_eq!(
            manifest.entities["atc_pathfinder_squad"].resolved_base_frame_idx,
            193
        );

        // Vehicle variant omitting `base_frame_idx` MUST inherit parent's `base_frame_idx`!
        let synthetic = r#"{
            "schema_version": 4,
            "tile_diamond_px": [48, 24],
            "elevation_step_px": 24,
            "camera_pitch_cdeg": 3000,
            "camera_azimuth_cdeg": 4500,
            "barrel_droop_pitch_cdeg": -1500,
            "atlases": {},
            "entities": {
                "atc_vanguard_mbt": {
                    "atlas_id": "atc_units_atlas",
                    "hull_directions": 16,
                    "turret_directions": 16,
                    "frame_size_px": [64, 64],
                    "base_frame_idx": 497
                },
                "atc_vanguard_prism_mbt": {
                    "atlas_id": "atc_units_atlas",
                    "extends_visual_hull": "atc_vanguard_mbt",
                    "hull_directions": 16,
                    "turret_directions": 16,
                    "frame_size_px": [64, 64],
                    "turret_base_frame_idx": 600
                }
            }
        }"#;
        let syn_manifest = AssetManifest::from_json_str(synthetic).expect("synthetic manifest");
        assert_eq!(
            syn_manifest.entities["atc_vanguard_prism_mbt"].resolved_base_frame_idx,
            497
        );
        assert!(syn_manifest.vfx_flipbook_atlas.is_none());
    }

    #[test]
    fn asset_manifest_parses_vfx_flipbook_atlas_and_21_pure_int_clips() {
        let raw = include_str!("../../../data/asset_manifest.json");
        let manifest = AssetManifest::from_json_str(raw).expect("valid asset_manifest.json");
        let vfx_atlas = manifest
            .vfx_flipbook_atlas
            .as_ref()
            .expect("vfx_flipbook_atlas present");
        assert_eq!(vfx_atlas.atlas_id, "vfx_flipbook_atlas");
        assert!(!vfx_atlas.mipmaps);
        assert_eq!(vfx_atlas.lut_dimensions_px, (2_048, 2));
        assert!(vfx_atlas.logical_size_px.0 <= 2_048 && vfx_atlas.logical_size_px.1 <= 2_048);
        assert!(vfx_atlas.total_frames > 0 && vfx_atlas.total_frames <= 2_048);
        assert!(vfx_atlas.superweapon_192_frames <= 30);

        assert_eq!(manifest.vfx_clips.len(), 21);
        for clip in manifest.vfx_clips.values() {
            assert!(
                (clip.base_frame_idx as u32) + (clip.frame_count as u32) <= 2_048,
                "clip '{}' exceeds 11-bit FP16 frame cap",
                clip.clip_id
            );
            assert!(clip.frame_size_px.0 <= 192 && clip.frame_size_px.1 <= 192);
            assert!(clip.ticks_per_frame > 0);
        }
        assert_eq!(
            manifest.vfx_clips["solaris_orbital_lance"].buffer_kind,
            VfxBufferKind::Light
        );
        assert_eq!(
            manifest.vfx_clips["hazmat_zone_cloud"].buffer_kind,
            VfxBufferKind::Color
        );

        let bad_mipmap_json = r#"{
            "schema_version": 4,
            "tile_diamond_px": [48, 24],
            "elevation_step_px": 24,
            "camera_pitch_cdeg": 3000,
            "camera_azimuth_cdeg": 4500,
            "barrel_droop_pitch_cdeg": -1500,
            "atlases": {},
            "vfx_flipbook_atlas": { "mipmaps": true },
            "entities": {}
        }"#;
        assert_eq!(
            AssetManifest::from_json_str(bad_mipmap_json).unwrap_err(),
            ManifestError::MipmapsForbidden(String::from("vfx_flipbook_atlas"))
        );
    }

    #[test]
    fn hot_swap_external_png_atlas_bundle_writes_and_loads_round_trip() {
        let raw = include_str!("../../../data/asset_manifest.json");
        let manifest = AssetManifest::from_json_str(raw).expect("manifest");
        let rec = &manifest.atlases["map_neutral_props_atlas"];

        let baked = bake_neutral_and_projectile_atlas_from_manifest(&manifest)
            .expect("bake neutral atlas from manifest");
        let workspace_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("workspace root");
        let godot_dir = workspace_dir.join("godot_client");
        let out_dir = godot_dir.join("assets_baked/hot_swap_test");

        struct RestoreFilesGuard(Vec<(std::path::PathBuf, Option<Vec<u8>>)>);
        impl Drop for RestoreFilesGuard {
            fn drop(&mut self) {
                for (path, orig) in self.0.drain(..) {
                    match orig {
                        Some(bytes) => {
                            let _ = fs::write(path, bytes);
                        }
                        None => {
                            let _ = fs::remove_file(path);
                        }
                    }
                }
            }
        }
        let filenames = [
            "map_neutral_props_diffuse.png",
            "map_neutral_props_normal.png",
            "map_neutral_props_mask.png",
            "map_neutral_props_lut.png",
        ];
        let _restore_guard = RestoreFilesGuard(
            filenames
                .iter()
                .map(|name| {
                    let p = out_dir.join(name);
                    let orig = fs::read(&p).ok();
                    (p, orig)
                })
                .collect(),
        );

        write_png_atlas_bundle_to_disk(&out_dir, "map_neutral_props", &baked)
            .expect("write hot-swap PNG bundle");

        let reloaded = try_load_raw_png_atlas_bundle_from_disk(&godot_dir, rec)
            .expect("reload hot-swap PNG bundle");
        assert_eq!(reloaded.atlas_width, baked.atlas_width);
        assert_eq!(reloaded.atlas_height, baked.atlas_height);
        assert_eq!(reloaded.frame_count, baked.frame_count);
        assert_eq!(reloaded.diffuse_rgba, baked.diffuse_rgba);
        assert_eq!(reloaded.normal_rgba, baked.normal_rgba);
        assert_eq!(reloaded.mask_rgba, baked.mask_rgba);
        assert_eq!(reloaded.frame_rect_lut_rgba, baked.frame_rect_lut_rgba);
    }
}
