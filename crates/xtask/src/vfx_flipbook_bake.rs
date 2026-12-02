#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::fs;
use std::path::Path;

use image::{ImageBuffer, Rgba, RgbaImage};

/// Mandatory `2 px` inter-frame shelf padding (`SPEC.md` §3.1).
pub const VFX_SHELF_PADDING_PX: u32 = 2;
/// Maximum `vfx_flipbook_atlas` width & height (`SPEC.md` §3.1).
pub const VFX_MAX_ATLAS_DIM_PX: u32 = 2_048;
/// Maximum `frame_idx` count (`11`-bit `FP16` `v_custom.r` & `2048x2` LUT cap).
pub const VFX_MAX_TOTAL_FRAMES: usize = 2_048;
/// Maximum quantized VFX frame dimension (`u8` `FrameRect LUT` ceiling `<= 255`, capped at `192 px`).
pub const VFX_MAX_FRAME_DIM_PX: u32 = 192;
/// Maximum total `192x192` Superweapon climax frames across all Superweapon clips.
pub const VFX_MAX_SUPERWEAPON_192_FRAMES: usize = 30;
/// Canonical quantized VFX frame sizes (`SPEC.md` §3.1).
pub const VFX_QUANTIZED_SIZES_PX: [u32; 5] = [32, 64, 96, 128, 192];
/// Border fade width on `light` buffer frames (`8 px`).
pub const VFX_LIGHT_EDGE_FADE_PX: u32 = 8;
/// Minimum nearest-opaque RGB dilation radius into `a == 0` pixels (`>= 4 px`).
pub const VFX_RGB_EDGE_DILATION_PX: u32 = 4;
/// Canonical `2048x2` lossless `FORMAT_RGBA8` LUT dimensions.
pub const VFX_LUT_WIDTH: u32 = 2_048;
pub const VFX_LUT_HEIGHT: u32 = 2;

/// Strict 7-category military/physics/sci-fi allowlist (`winkidney/pixelfx-godot` offline curation).
pub const ALLOWED_VFX_CATEGORIES: [&str; 7] = [
    "explosions",
    "impacts",
    "projectiles",
    "lightning",
    "scifi",
    "fire",
    "water",
];

/// All 14 forbidden fantasy/actor/UI categories.
pub const FORBIDDEN_VFX_CATEGORIES: [&str; 14] = [
    "arcane",
    "holy",
    "melee",
    "moves",
    "shadow",
    "ice",
    "nature",
    "spawn",
    "status",
    "weather",
    "ui",
    "pickups",
    "transitions",
    "critters",
];

/// Forbidden comic/medieval items inside otherwise-allowed categories.
pub const FORBIDDEN_COMIC_MEDIEVAL_ITEMS: [&str; 8] = [
    "cartoon-pow",
    "firework",
    "arrow",
    "magic-missile",
    "parry",
    "candle",
    "torch",
    "spirit-flame",
];

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum VfxBufferKind {
    Color,
    Light,
}

impl VfxBufferKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Color => "color",
            Self::Light => "light",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FactionVfxPalette {
    Atc,
    Vid,
    Hfs,
    Neutral,
}

impl FactionVfxPalette {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Atc => "atc",
            Self::Vid => "vid",
            Self::Hfs => "hfs",
            Self::Neutral => "neutral",
        }
    }

    pub fn from_str_id(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "atc" => Self::Atc,
            "vid" => Self::Vid,
            "hfs" => Self::Hfs,
            _ => Self::Neutral,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VfxBakeError {
    ForbiddenFontAsset(String),
    ForbiddenActorMode(String),
    ForbiddenCategory(String),
    ForbiddenComicOrMedievalItem(String),
    ForbiddenCopyleftOrLpcAsset(String),
    UnknownOrDisallowedCategory(String),
    FrameSizeExceedsCap {
        clip_id: String,
        width: u32,
        height: u32,
    },
    SuperweaponFrameBudgetExceeded {
        total_192_frames: usize,
        max_allowed: usize,
    },
    FrameCountExceeds11BitCap {
        total_frames: usize,
        max_allowed: usize,
    },
    ShelfOverflow {
        atlas_width: u32,
        atlas_height: u32,
        failed_frame_idx: usize,
    },
    InvalidSpriteInput(String),
    IoOrCodecError(String),
}

impl fmt::Display for VfxBakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ForbiddenFontAsset(s) => write!(f, "forbidden non-MIT font asset: {s}"),
            Self::ForbiddenActorMode(s) => write!(f, "forbidden actor/acts/runtime-pfx asset: {s}"),
            Self::ForbiddenCategory(s) => write!(f, "forbidden VFX category: {s}"),
            Self::ForbiddenComicOrMedievalItem(s) => {
                write!(f, "forbidden comic/medieval VFX item: {s}")
            }
            Self::ForbiddenCopyleftOrLpcAsset(s) => {
                write!(f, "forbidden Universal-LPC/copyleft/JS asset: {s}")
            }
            Self::UnknownOrDisallowedCategory(s) => {
                write!(f, "unknown or non-allowlisted VFX category: {s}")
            }
            Self::FrameSizeExceedsCap {
                clip_id,
                width,
                height,
            } => write!(
                f,
                "VFX clip '{clip_id}' frame {width}x{height} exceeds max 192x192 px cap"
            ),
            Self::SuperweaponFrameBudgetExceeded {
                total_192_frames,
                max_allowed,
            } => write!(
                f,
                "192x192 superweapon frames ({total_192_frames}) exceed budget ({max_allowed})"
            ),
            Self::FrameCountExceeds11BitCap {
                total_frames,
                max_allowed,
            } => write!(
                f,
                "total VFX frames ({total_frames}) exceed 11-bit FP16 LUT cap ({max_allowed})"
            ),
            Self::ShelfOverflow {
                atlas_width,
                atlas_height,
                failed_frame_idx,
            } => write!(
                f,
                "vfx_flipbook_atlas ({atlas_width}x{atlas_height}) shelf overflow at frame {failed_frame_idx}"
            ),
            Self::InvalidSpriteInput(s) => write!(f, "invalid sprite input: {s}"),
            Self::IoOrCodecError(s) => write!(f, "I/O or PNG codec error: {s}"),
        }
    }
}

impl std::error::Error for VfxBakeError {}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VfxFrameRectLutEntry {
    pub atlas_x_px: u16,
    pub atlas_y_px: u16,
    pub width_px: u8,
    pub height_px: u8,
    pub pivot_offset_x_px: i8,
    pub pivot_offset_y_px: i8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BakedVfxClipMeta {
    pub clip_id: String,
    pub category: String,
    pub buffer_kind: VfxBufferKind,
    pub faction_palette: FactionVfxPalette,
    pub base_frame_idx: u16,
    pub frame_count: u16,
    pub frame_size_px: [u16; 2],
    pub ticks_per_frame: u16,
    pub total_duration_ticks: u16,
}

#[derive(Clone, Debug)]
pub struct VfxAtlasBakeOutput {
    pub atlas_width: u32,
    pub atlas_height: u32,
    pub atlas_rgba: Vec<u8>,
    pub lut_rgba: Vec<u8>,
    pub entries: Vec<VfxFrameRectLutEntry>,
    pub clips: BTreeMap<String, BakedVfxClipMeta>,
    pub total_frames: u16,
    pub superweapon_192_frames: u16,
}

#[derive(Clone, Debug)]
pub struct IngestedVfxClip {
    pub clip_id: String,
    pub category: String,
    pub buffer_kind: VfxBufferKind,
    pub faction_palette: FactionVfxPalette,
    pub source_fps: u32,
    pub ticks_per_frame: u16,
    pub frames: Vec<RgbaImage>,
}

#[derive(Copy, Clone, Debug)]
pub struct OklabRamp {
    pub shadow_rgb: [u8; 3],
    pub mid_rgb: [u8; 3],
    pub highlight_rgb: [u8; 3],
    pub smoke_rgb: [u8; 3],
}

#[derive(Clone, Debug)]
pub struct OklabPaletteSet {
    pub atc: OklabRamp,
    pub vid: OklabRamp,
    pub hfs: OklabRamp,
    pub neutral: OklabRamp,
}

impl Default for OklabPaletteSet {
    fn default() -> Self {
        Self {
            atc: OklabRamp {
                shadow_rgb: [3, 105, 161],
                mid_rgb: [56, 189, 248],
                highlight_rgb: [224, 242, 254],
                smoke_rgb: [100, 116, 139],
            },
            vid: OklabRamp {
                shadow_rgb: [185, 28, 28],
                mid_rgb: [249, 115, 22],
                highlight_rgb: [254, 240, 138],
                smoke_rgb: [68, 64, 60],
            },
            hfs: OklabRamp {
                shadow_rgb: [101, 163, 13],
                mid_rgb: [234, 179, 8],
                highlight_rgb: [254, 249, 195],
                smoke_rgb: [85, 97, 68],
            },
            neutral: OklabRamp {
                shadow_rgb: [71, 85, 105],
                mid_rgb: [203, 213, 225],
                highlight_rgb: [248, 250, 252],
                smoke_rgb: [51, 65, 85],
            },
        }
    }
}

impl OklabPaletteSet {
    pub fn ramp_for(&self, palette: FactionVfxPalette) -> OklabRamp {
        match palette {
            FactionVfxPalette::Atc => self.atc,
            FactionVfxPalette::Vid => self.vid,
            FactionVfxPalette::Hfs => self.hfs,
            FactionVfxPalette::Neutral => self.neutral,
        }
    }

    pub fn load_from_workspace(workspace_root: &Path) -> Self {
        let mut set = Self::default();
        let path = workspace_root.join("tools/pixel_bake_pipeline/palettes_oklab.json");
        let Ok(raw) = fs::read_to_string(path) else {
            return set;
        };
        if let Some(hex) = find_json_hex_near(&raw, "\"atc\"", "emissive_hex")
            && let Some(rgb) = parse_hex_rgb(&hex)
        {
            set.atc.mid_rgb = rgb;
        }
        if let Some(hex) = find_json_hex_near(&raw, "\"vid\"", "emissive_hex")
            && let Some(rgb) = parse_hex_rgb(&hex)
        {
            set.vid.mid_rgb = rgb;
        }
        if let Some(hex) = find_json_hex_near(&raw, "\"hfs\"", "emissive_hex")
            && let Some(rgb) = parse_hex_rgb(&hex)
        {
            set.hfs.mid_rgb = rgb;
        }
        set
    }
}

/// Validates a relative path and optional metadata text against all license, actor, category,
/// and comic/medieval exclusions (`SPEC.md` §3.1).
pub fn guard_vfx_path_and_metadata(
    rel_path: &str,
    clip_id: Option<&str>,
    category: Option<&str>,
    actor_flag: Option<bool>,
    raw_text_opt: Option<&str>,
) -> Result<(), VfxBakeError> {
    let path_lower = rel_path.to_ascii_lowercase().replace('\\', "/");

    if path_lower.contains("patchpixel") || path_lower.contains("gallery/fonts") {
        return Err(VfxBakeError::ForbiddenFontAsset(rel_path.to_string()));
    }
    if path_lower.contains("universal-lpc")
        || path_lower.contains("liberatedpixelcup")
        || path_lower.contains("sheet_definitions")
        || path_lower.ends_with(".js")
    {
        return Err(VfxBakeError::ForbiddenCopyleftOrLpcAsset(
            rel_path.to_string(),
        ));
    }
    if path_lower.contains("addons/pixelfx")
        || path_lower.contains("/acts/")
        || path_lower.starts_with("acts/")
        || path_lower.contains("/moves/")
        || path_lower.starts_with("moves/")
        || path_lower.ends_with("/body.png")
        || path_lower == "body.png"
        || path_lower.ends_with("/target.png")
        || path_lower == "target.png"
        || path_lower.contains("pixelfxact2d")
        || path_lower.contains("pixelfxparticlesact2d")
        || path_lower.contains("pixelfx2d")
        || path_lower.contains("pixelfxparticles2d")
    {
        return Err(VfxBakeError::ForbiddenActorMode(rel_path.to_string()));
    }
    if actor_flag == Some(true) {
        return Err(VfxBakeError::ForbiddenActorMode(format!(
            "{rel_path} sets actor=true (must be --no-actor / actor=false)"
        )));
    }

    if let Some(text) = raw_text_opt {
        let lower = text.to_ascii_lowercase();
        if lower.contains("patchpixel") {
            return Err(VfxBakeError::ForbiddenFontAsset(rel_path.to_string()));
        }
        for marker in [
            "universal-lpc",
            "liberatedpixelcup",
            "sheet_definitions",
            "gnu general public license",
            "cc-by-sa",
            "cc by-sa",
            "oga-by",
            "gpl-2",
            "gpl-3",
            "gplv2",
            "gplv3",
        ] {
            if lower.contains(marker) {
                return Err(VfxBakeError::ForbiddenCopyleftOrLpcAsset(format!(
                    "{rel_path} contains '{marker}'"
                )));
            }
        }
        if contains_json_bool_true(&lower, "actor")
            || contains_json_bool_false(&lower, "bare")
            || lower.contains("pixelfxact2d")
            || lower.contains("pixelfx2d")
            || lower.contains("pixelfxparticles2d")
        {
            return Err(VfxBakeError::ForbiddenActorMode(format!(
                "{rel_path} enables actor/runtime PixelFx node"
            )));
        }
    }

    if let Some(cat) = category {
        let cat_lower = cat.to_ascii_lowercase();
        if FORBIDDEN_VFX_CATEGORIES.contains(&cat_lower.as_str()) {
            return Err(VfxBakeError::ForbiddenCategory(cat.to_string()));
        }
        if !ALLOWED_VFX_CATEGORIES.contains(&cat_lower.as_str()) {
            return Err(VfxBakeError::UnknownOrDisallowedCategory(cat.to_string()));
        }
    }

    if let Some(cid) = clip_id {
        let cid_norm = cid.to_ascii_lowercase().replace('_', "-");
        for bad in FORBIDDEN_COMIC_MEDIEVAL_ITEMS {
            if cid_norm == bad
                || cid_norm.starts_with(&format!("{bad}-"))
                || cid_norm.ends_with(&format!("-{bad}"))
                || cid_norm.contains(&format!("-{bad}-"))
            {
                return Err(VfxBakeError::ForbiddenComicOrMedievalItem(cid.to_string()));
            }
        }
    }

    Ok(())
}

/// Quantizes a raw VFX frame size to the canonical `<= 192 px` square tiers (`32, 64, 96, 128, 192`).
pub fn quantize_vfx_frame_dim(width: u32, height: u32, clip_id: &str) -> Result<u32, VfxBakeError> {
    if width == 0 || height == 0 {
        return Err(VfxBakeError::InvalidSpriteInput(format!(
            "clip '{clip_id}' has zero dimension {width}x{height}"
        )));
    }
    if width > VFX_MAX_FRAME_DIM_PX || height > VFX_MAX_FRAME_DIM_PX {
        return Err(VfxBakeError::FrameSizeExceedsCap {
            clip_id: clip_id.to_string(),
            width,
            height,
        });
    }
    let max_side = width.max(height);
    for &tier in &VFX_QUANTIZED_SIZES_PX {
        if max_side <= tier {
            return Ok(tier);
        }
    }
    Err(VfxBakeError::FrameSizeExceedsCap {
        clip_id: clip_id.to_string(),
        width,
        height,
    })
}

/// Scans `dir` recursively to enforce all license, actor, category, and size guards,
/// and ingests any deterministic dual-buffer (`_color.png` + `_light.png` + `.json`)
/// or Aseprite (`<id>.png` + `.json` `meta.pixelfx`) sheets present.
pub fn ingest_vfx_sheets_dir(dir: &Path) -> Result<Vec<IngestedVfxClip>, VfxBakeError> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }

    let mut files = Vec::new();
    collect_files_sorted(dir, &mut files)?;

    let mut json_by_stem: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut color_pngs: BTreeMap<String, (String, std::path::PathBuf)> = BTreeMap::new();
    let mut light_pngs: BTreeMap<String, (String, std::path::PathBuf)> = BTreeMap::new();
    let mut generic_pngs: BTreeMap<String, (String, std::path::PathBuf)> = BTreeMap::new();

    for full_path in files {
        let rel = full_path
            .strip_prefix(dir)
            .unwrap_or(&full_path)
            .to_string_lossy()
            .replace('\\', "/");
        let file_name = full_path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if file_name == ".gitkeep" || file_name == "README.md" {
            continue;
        }

        let ext = full_path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();

        if matches!(ext.as_str(), "json" | "txt" | "md" | "cfg" | "js") {
            let text = fs::read_to_string(&full_path)
                .map_err(|e| VfxBakeError::IoOrCodecError(format!("{rel}: {e}")))?;
            guard_vfx_path_and_metadata(&rel, None, None, None, Some(&text))?;
            if ext == "json" {
                let stem = full_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                json_by_stem.insert(stem, (rel, text));
            }
        } else {
            guard_vfx_path_and_metadata(&rel, None, None, None, None)?;
            if ext == "png" {
                let stem = full_path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                if let Some(base) = stem.strip_suffix("_color") {
                    color_pngs.insert(base.to_string(), (rel, full_path));
                } else if let Some(base) = stem.strip_suffix("_light") {
                    light_pngs.insert(base.to_string(), (rel, full_path));
                } else {
                    generic_pngs.insert(stem.to_string(), (rel, full_path));
                }
            }
        }
    }

    let mut out = Vec::new();
    let mut all_ids = BTreeSet::new();
    for k in color_pngs
        .keys()
        .chain(light_pngs.keys())
        .chain(generic_pngs.keys())
    {
        all_ids.insert(k.clone());
    }

    for clip_id in all_ids {
        let (meta_rel, meta_text) = json_by_stem
            .get(&clip_id)
            .map(|(r, t)| (r.as_str(), Some(t.as_str())))
            .unwrap_or((clip_id.as_str(), None));

        let category = meta_text
            .and_then(|t| extract_json_string(t, "category"))
            .or_else(|| infer_category_from_clip_id(&clip_id))
            .unwrap_or_else(|| "explosions".to_string());
        let faction_str = meta_text
            .and_then(|t| extract_json_string(t, "faction_palette"))
            .or_else(|| meta_text.and_then(|t| extract_json_string(t, "faction")))
            .unwrap_or_else(|| "neutral".to_string());
        let actor_flag = meta_text.and_then(|t| extract_json_bool(t, "actor"));
        let source_fps = meta_text
            .and_then(|t| extract_json_u32(t, "fps"))
            .unwrap_or(30)
            .max(1);
        let ticks_per_frame = meta_text
            .and_then(|t| extract_json_u32(t, "ticks_per_frame"))
            .unwrap_or(2)
            .clamp(1, 10) as u16;

        guard_vfx_path_and_metadata(
            meta_rel,
            Some(&clip_id),
            Some(&category),
            actor_flag,
            meta_text,
        )?;

        if color_pngs.contains_key(&clip_id) || light_pngs.contains_key(&clip_id) {
            if let Some((rel_c, path_c)) = color_pngs.get(&clip_id) {
                let img = load_rgba_png(path_c, rel_c)?;
                let frames = slice_sheet_frames(&clip_id, &img, meta_text)?;
                if !frames.is_empty() {
                    out.push(IngestedVfxClip {
                        clip_id: if light_pngs.contains_key(&clip_id) {
                            format!("{clip_id}_color")
                        } else {
                            clip_id.clone()
                        },
                        category: category.clone(),
                        buffer_kind: VfxBufferKind::Color,
                        faction_palette: FactionVfxPalette::from_str_id(&faction_str),
                        source_fps,
                        ticks_per_frame,
                        frames,
                    });
                }
            }
            if let Some((rel_l, path_l)) = light_pngs.get(&clip_id) {
                let img = load_rgba_png(path_l, rel_l)?;
                let frames = slice_sheet_frames(&clip_id, &img, meta_text)?;
                if !frames.is_empty() {
                    out.push(IngestedVfxClip {
                        clip_id: if color_pngs.contains_key(&clip_id) {
                            format!("{clip_id}_light")
                        } else {
                            clip_id.clone()
                        },
                        category,
                        buffer_kind: VfxBufferKind::Light,
                        faction_palette: FactionVfxPalette::from_str_id(&faction_str),
                        source_fps,
                        ticks_per_frame,
                        frames,
                    });
                }
            }
        } else if let Some((rel_g, path_g)) = generic_pngs.get(&clip_id) {
            let img = load_rgba_png(path_g, rel_g)?;
            let frames = slice_sheet_frames(&clip_id, &img, meta_text)?;
            let (color_frames, light_frames) = split_aseprite_pixelfx_layers(&frames);
            if !color_frames.is_empty() {
                out.push(IngestedVfxClip {
                    clip_id: format!("{clip_id}_color"),
                    category: category.clone(),
                    buffer_kind: VfxBufferKind::Color,
                    faction_palette: FactionVfxPalette::from_str_id(&faction_str),
                    source_fps,
                    ticks_per_frame,
                    frames: color_frames,
                });
            }
            if !light_frames.is_empty() {
                out.push(IngestedVfxClip {
                    clip_id: format!("{clip_id}_light"),
                    category,
                    buffer_kind: VfxBufferKind::Light,
                    faction_palette: FactionVfxPalette::from_str_id(&faction_str),
                    source_fps,
                    ticks_per_frame,
                    frames: light_frames,
                });
            }
        }
    }

    Ok(out)
}

/// Runs the complete offline `vfx_flipbook_atlas` bake: ingests `assets_raw/vfx_sheets/`
/// (or synthesizes deterministic military/physics/sci-fi dual-buffer flipbooks when absent),
/// enforces all guards, Oklab-recolors, step-decimates (`10-15 fps` = `ticks_per_frame`),
/// quantizes to `32..=192 px`, applies `8 px` `light` edge fade + `>= 4 px` RGB edge dilation,
/// and shelf-packs (`2 px` padding) into `<= 2048x2048` + `2048x2 FORMAT_RGBA8 FrameRect LUT`.
pub fn bake_vfx_flipbook_atlas(workspace_root: &Path) -> Result<VfxAtlasBakeOutput, VfxBakeError> {
    let sheets_dir = workspace_root.join("assets_raw/vfx_sheets");
    let mut ingested = ingest_vfx_sheets_dir(&sheets_dir)?;
    if ingested.is_empty() {
        ingested = synthesize_default_military_vfx_clips()?;
    }
    let palettes = OklabPaletteSet::load_from_workspace(workspace_root);
    bake_vfx_clips_into_atlas(&ingested, &palettes)
}

/// Core pure-memory VFX clip baking & shelf-packing stage (also directly unit-testable).
pub fn bake_vfx_clips_into_atlas(
    clips: &[IngestedVfxClip],
    palettes: &OklabPaletteSet,
) -> Result<VfxAtlasBakeOutput, VfxBakeError> {
    struct PreparedClipFrames {
        meta: BakedVfxClipMeta,
        frames: Vec<RgbaImage>,
    }

    let mut prepared: Vec<PreparedClipFrames> = Vec::new();
    let mut next_frame_idx: usize = 0;
    let mut superweapon_192_frames: usize = 0;

    for clip in clips {
        guard_vfx_path_and_metadata(
            &clip.clip_id,
            Some(&clip.clip_id),
            Some(&clip.category),
            Some(false),
            None,
        )?;

        let decimated = step_decimate_frames(&clip.frames, clip.source_fps);
        let mut non_empty_frames = Vec::new();
        let mut target_dim: Option<u32> = None;

        for raw_frame in decimated {
            let (fw, fh) = raw_frame.dimensions();
            let q = quantize_vfx_frame_dim(fw, fh, &clip.clip_id)?;
            target_dim = Some(target_dim.map_or(q, |prev| prev.max(q)));
            if is_frame_all_zero(&raw_frame) {
                continue;
            }
            let centered = center_or_quantize_frame(&raw_frame, q);
            let mut recolored = recolor_frame_oklab(
                &centered,
                palettes.ramp_for(clip.faction_palette),
                clip.buffer_kind,
            );
            if clip.buffer_kind == VfxBufferKind::Light {
                apply_border_edge_fade(&mut recolored, VFX_LIGHT_EDGE_FADE_PX);
            }
            apply_rgb_edge_dilation(&mut recolored, VFX_RGB_EDGE_DILATION_PX);
            non_empty_frames.push(recolored);
        }

        if non_empty_frames.is_empty() {
            continue;
        }
        let dim = target_dim.unwrap_or(32);
        if dim == 192 {
            superweapon_192_frames += non_empty_frames.len();
            if superweapon_192_frames > VFX_MAX_SUPERWEAPON_192_FRAMES {
                return Err(VfxBakeError::SuperweaponFrameBudgetExceeded {
                    total_192_frames: superweapon_192_frames,
                    max_allowed: VFX_MAX_SUPERWEAPON_192_FRAMES,
                });
            }
        }

        let frame_count = non_empty_frames.len();
        if next_frame_idx + frame_count > VFX_MAX_TOTAL_FRAMES {
            return Err(VfxBakeError::FrameCountExceeds11BitCap {
                total_frames: next_frame_idx + frame_count,
                max_allowed: VFX_MAX_TOTAL_FRAMES,
            });
        }

        let ticks_per_frame = clip.ticks_per_frame.max(1);
        let meta = BakedVfxClipMeta {
            clip_id: clip.clip_id.clone(),
            category: clip.category.clone(),
            buffer_kind: clip.buffer_kind,
            faction_palette: clip.faction_palette,
            base_frame_idx: next_frame_idx as u16,
            frame_count: frame_count as u16,
            frame_size_px: [dim as u16, dim as u16],
            ticks_per_frame,
            total_duration_ticks: (frame_count as u16) * ticks_per_frame,
        };
        next_frame_idx += frame_count;
        prepared.push(PreparedClipFrames {
            meta,
            frames: non_empty_frames,
        });
    }

    let mut all_frames: Vec<RgbaImage> = Vec::with_capacity(next_frame_idx);
    let mut clips_map = BTreeMap::new();
    for item in prepared {
        clips_map.insert(item.meta.clip_id.clone(), item.meta);
        all_frames.extend(item.frames);
    }

    let (atlas_width, atlas_height, atlas_rgba, entries) = shelf_pack_vfx_frames(&all_frames)?;
    let lut_rgba = encode_vfx_lut_rgba8(&entries);

    Ok(VfxAtlasBakeOutput {
        atlas_width,
        atlas_height,
        atlas_rgba,
        lut_rgba,
        entries,
        clips: clips_map,
        total_frames: all_frames.len() as u16,
        superweapon_192_frames: superweapon_192_frames as u16,
    })
}

/// Writes `vfx_flipbook_atlas.png`, `vfx_flipbook_lut.png`, and deterministic `.png.import` sidecars.
pub fn write_vfx_flipbook_outputs(
    out_dir: &Path,
    baked: &VfxAtlasBakeOutput,
) -> Result<(), VfxBakeError> {
    fs::create_dir_all(out_dir).map_err(|e| {
        VfxBakeError::IoOrCodecError(format!("create_dir {}: {e}", out_dir.display()))
    })?;

    let atlas_path = out_dir.join("vfx_flipbook_atlas.png");
    let atlas_img: RgbaImage = ImageBuffer::from_raw(
        baked.atlas_width,
        baked.atlas_height,
        baked.atlas_rgba.clone(),
    )
    .ok_or_else(|| {
        VfxBakeError::IoOrCodecError("invalid vfx_flipbook_atlas RGBA buffer".to_string())
    })?;
    atlas_img
        .save(&atlas_path)
        .map_err(|e| VfxBakeError::IoOrCodecError(format!("save {}: {e}", atlas_path.display())))?;

    let lut_path = out_dir.join("vfx_flipbook_lut.png");
    let lut_img: RgbaImage =
        ImageBuffer::from_raw(VFX_LUT_WIDTH, VFX_LUT_HEIGHT, baked.lut_rgba.clone()).ok_or_else(
            || VfxBakeError::IoOrCodecError("invalid vfx_flipbook_lut RGBA buffer".to_string()),
        )?;
    lut_img
        .save(&lut_path)
        .map_err(|e| VfxBakeError::IoOrCodecError(format!("save {}: {e}", lut_path.display())))?;

    fs::write(
        out_dir.join("vfx_flipbook_atlas.png.import"),
        format_godot_texture_import(
            "res://assets_baked/pixel_packs/vfx_flipbook_atlas.png",
            true,
            false,
        ),
    )
    .map_err(|e| VfxBakeError::IoOrCodecError(format!("write vfx atlas .import: {e}")))?;

    fs::write(
        out_dir.join("vfx_flipbook_lut.png.import"),
        format_godot_texture_import(
            "res://assets_baked/pixel_packs/vfx_flipbook_lut.png",
            false,
            false,
        ),
    )
    .map_err(|e| VfxBakeError::IoOrCodecError(format!("write vfx lut .import: {e}")))?;

    Ok(())
}

/// Generates deterministic `.png.import` sidecar text (`mipmaps/generate=false` everywhere).
pub fn format_godot_texture_import(
    res_source_path: &str,
    vram_compressed: bool,
    fix_alpha_border: bool,
) -> String {
    let compress_mode = if vram_compressed { 2 } else { 0 };
    format!(
        "[remap]\n\n\
         importer=\"texture\"\n\
         type=\"CompressedTexture2D\"\n\n\
         [deps]\n\n\
         source_file=\"{res_source_path}\"\n\n\
         [params]\n\n\
         compress/mode={compress_mode}\n\
         compress/high_quality=false\n\
         compress/lossy_quality=0.7\n\
         compress/hdr_compression=1\n\
         compress/normal_map=0\n\
         compress/channel_pack=0\n\
         mipmaps/generate=false\n\
         mipmaps/limit=-1\n\
         roughness/mode=0\n\
         roughness/src_normal=\"\"\n\
         process/fix_alpha_border={fix_alpha_border}\n\
         process/premult_alpha=false\n\
         process/normal_map_invert_y=false\n\
         process/hdr_as_srgb=false\n\
         process/hdr_clamp_exposure=false\n\
         process/size_limit=0\n\
         detect_3d/compress_to=1\n"
    )
}

/// Formats pure-integer JSON fragments (`"vfx_flipbook_atlas"` & `"vfx_clips"`) for `data/asset_manifest.json`.
pub fn format_vfx_manifest_json_sections(baked: &VfxAtlasBakeOutput) -> (String, String) {
    let atlas_json = format!(
        "  \"vfx_flipbook_atlas\": {{\n\
         \x20   \"atlas_id\": \"vfx_flipbook_atlas\",\n\
         \x20   \"logical_size_px\": [{}, {}],\n\
         \x20   \"mipmaps\": false,\n\
         \x20   \"shelf_padding_px\": {},\n\
         \x20   \"lut_dimensions_px\": [{}, {}],\n\
         \x20   \"total_frames\": {},\n\
         \x20   \"superweapon_192_frames\": {},\n\
         \x20   \"rgb_edge_dilation_px\": {},\n\
         \x20   \"light_edge_fade_px\": {},\n\
         \x20   \"atlas_path\": \"res://assets_baked/pixel_packs/vfx_flipbook_atlas.png\",\n\
         \x20   \"frame_rect_lut_path\": \"res://assets_baked/pixel_packs/vfx_flipbook_lut.png\"\n\
         \x20 }}",
        baked.atlas_width,
        baked.atlas_height,
        VFX_SHELF_PADDING_PX,
        VFX_LUT_WIDTH,
        VFX_LUT_HEIGHT,
        baked.total_frames,
        baked.superweapon_192_frames,
        VFX_RGB_EDGE_DILATION_PX,
        VFX_LIGHT_EDGE_FADE_PX,
    );

    let mut clips_out = String::from("  \"vfx_clips\": {\n");
    let total = baked.clips.len();
    for (idx, clip) in baked.clips.values().enumerate() {
        let comma = if idx + 1 < total { "," } else { "" };
        clips_out.push_str(&format!(
            "    \"{}\": {{\n\
             \x20     \"category\": \"{}\",\n\
             \x20     \"buffer_kind\": \"{}\",\n\
             \x20     \"faction_palette\": \"{}\",\n\
             \x20     \"base_frame_idx\": {},\n\
             \x20     \"frame_count\": {},\n\
             \x20     \"frame_size_px\": [{}, {}],\n\
             \x20     \"ticks_per_frame\": {},\n\
             \x20     \"total_duration_ticks\": {}\n\
             \x20   }}{comma}\n",
            clip.clip_id,
            clip.category,
            clip.buffer_kind.as_str(),
            clip.faction_palette.as_str(),
            clip.base_frame_idx,
            clip.frame_count,
            clip.frame_size_px[0],
            clip.frame_size_px[1],
            clip.ticks_per_frame,
            clip.total_duration_ticks,
        ));
    }
    clips_out.push_str("  }");
    (atlas_json, clips_out)
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SpriteBackgroundMode {
    ChromakeyGreen,
    WhiteHfs,
}

#[derive(Clone, Debug)]
pub struct Processed2DSprite {
    pub width: u32,
    pub height: u32,
    pub diffuse_rgba: Vec<u8>,
    pub mask_rgba: Vec<u8>,
}

/// Auxiliary `pixelforge-mcp` 2D sprite processor (`SPEC.md` §3.1):
/// - Nearest-neighbor resize (`size=0` targets like `80x80`, `112x112`, `160x144`, `208x192`)
/// - Chromakey `#00FF00` removal + green despill OR HFS `#FFFFFF` background stripping
/// - Binary alpha hard-threshold (`>= alpha_threshold` -> `255`, else `0`)
/// - `#FF00FF` pure magenta -> `Mask.R = 255` + neutral grayscale Diffuse luminance
///   WITHOUT ever touching `#38BDF8` ATC cyan emissives
/// - Post-pass `1px #12161E` outer silhouette outline (`Mask = [0, 0, 0, 255]`)
pub fn process_pixelforge_2d_sprite(
    src: &RgbaImage,
    target_size: Option<(u32, u32)>,
    bg_mode: SpriteBackgroundMode,
    alpha_threshold: u8,
) -> Result<Processed2DSprite, VfxBakeError> {
    let (sw, sh) = src.dimensions();
    if sw == 0 || sh == 0 {
        return Err(VfxBakeError::InvalidSpriteInput(
            "source 2D sprite has zero dimensions".to_string(),
        ));
    }
    let (tw, th) = target_size.unwrap_or((sw, sh));
    if tw == 0 || th == 0 {
        return Err(VfxBakeError::InvalidSpriteInput(
            "target 2D sprite has zero dimensions".to_string(),
        ));
    }

    let resized = if (sw, sh) == (tw, th) {
        src.clone()
    } else {
        nearest_resize_rgba(src, tw, th)
    };

    let px_count = (tw as usize) * (th as usize);
    let mut diffuse = vec![0_u8; px_count * 4];
    let mut mask = vec![0_u8; px_count * 4];

    for y in 0..th {
        for x in 0..tw {
            let p = resized.get_pixel(x, y).0;
            let idx = ((y * tw + x) as usize) * 4;
            let (r, mut g, b, mut a) = (p[0], p[1], p[2], p[3]);

            match bg_mode {
                SpriteBackgroundMode::ChromakeyGreen => {
                    let is_pure_key =
                        g >= 170 && g > r.saturating_add(50) && g > b.saturating_add(50);
                    if is_pure_key {
                        a = 0;
                    } else if g > r.max(b).saturating_add(16) && a < 250 {
                        // Green despill on softened chromakey fringe
                        g = ((r as u16 + b as u16) / 2) as u8;
                    }
                }
                SpriteBackgroundMode::WhiteHfs => {
                    // Strip pure/near-white background while keeping #C2B280 sand, #2F3526/#556144 olive, and #12161E outlines
                    if r >= 246 && g >= 246 && b >= 246 {
                        a = 0;
                    }
                }
            }

            if a < alpha_threshold {
                diffuse[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
                mask[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
                continue;
            }

            // Green despill residual check for ChromakeyGreen
            if bg_mode == SpriteBackgroundMode::ChromakeyGreen
                && g > r.max(b).saturating_add(24)
                && r < 96
                && b < 96
            {
                g = ((r as u16 + b as u16) / 2) as u8;
            }

            // Detect pure/near-magenta `#FF00FF` TeamColor key without colliding with `#38BDF8` cyan!
            let is_magenta_team_key = r >= 190
                && b >= 190
                && g <= 72
                && (r.saturating_sub(g)) >= 120
                && (b.saturating_sub(g)) >= 120;

            if is_magenta_team_key {
                let gray = (((r as u32) * 77 + (g as u32) * 150 + (b as u32) * 29) >> 8)
                    .clamp(128, 224) as u8;
                diffuse[idx..idx + 4].copy_from_slice(&[gray, gray, gray, 255]);
                mask[idx..idx + 4].copy_from_slice(&[255, 0, 0, 255]);
            } else {
                // Preserve #38BDF8 ATC cyan intact in Diffuse; mark bright ATC cyan emissive in Mask.G if exact
                let is_atc_cyan = r <= 80 && g >= 170 && b >= 220;
                let emit = if is_atc_cyan { 220 } else { 0 };
                diffuse[idx..idx + 4].copy_from_slice(&[r, g, b, 255]);
                mask[idx..idx + 4].copy_from_slice(&[0, emit, 0, 255]);
            }
        }
    }

    // Post-pass 1px `#12161E` outer silhouette outline on transparent pixels adjacent to opaque interior
    let solid: Vec<bool> = (0..px_count).map(|i| diffuse[i * 4 + 3] == 255).collect();
    for y in 0..th {
        for x in 0..tw {
            let pi = (y * tw + x) as usize;
            if solid[pi] {
                continue;
            }
            let touches_solid = (x > 0 && solid[(y * tw + (x - 1)) as usize])
                || (x + 1 < tw && solid[(y * tw + (x + 1)) as usize])
                || (y > 0 && solid[((y - 1) * tw + x) as usize])
                || (y + 1 < th && solid[((y + 1) * tw + x) as usize]);
            if touches_solid {
                let idx = pi * 4;
                diffuse[idx..idx + 4].copy_from_slice(&[0x12, 0x16, 0x1E, 0xFF]);
                mask[idx..idx + 4].copy_from_slice(&[0, 0, 0, 255]);
            }
        }
    }

    Ok(Processed2DSprite {
        width: tw,
        height: th,
        diffuse_rgba: diffuse,
        mask_rgba: mask,
    })
}

fn nearest_resize_rgba(src: &RgbaImage, tw: u32, th: u32) -> RgbaImage {
    let (sw, sh) = src.dimensions();
    let mut dst = RgbaImage::new(tw, th);
    for y in 0..th {
        let sy = ((y as u64) * (sh as u64) / (th as u64)) as u32;
        for x in 0..tw {
            let sx = ((x as u64) * (sw as u64) / (tw as u64)) as u32;
            dst.put_pixel(x, y, *src.get_pixel(sx.min(sw - 1), sy.min(sh - 1)));
        }
    }
    dst
}

fn step_decimate_frames(frames: &[RgbaImage], source_fps: u32) -> Vec<RgbaImage> {
    if frames.is_empty() {
        return Vec::new();
    }
    let stride = if source_fps >= 45 {
        4
    } else if source_fps >= 25 {
        3
    } else if source_fps >= 18 {
        2
    } else {
        1
    };
    let mut out = Vec::new();
    for (idx, frame) in frames.iter().enumerate() {
        if idx % stride == 0 {
            out.push(frame.clone());
        }
    }
    if out.is_empty() {
        out.push(frames[0].clone());
    }
    out
}

fn is_frame_all_zero(img: &RgbaImage) -> bool {
    img.pixels().all(|p| p.0[3] == 0)
}

fn center_or_quantize_frame(src: &RgbaImage, target_dim: u32) -> RgbaImage {
    let (sw, sh) = src.dimensions();
    if sw == target_dim && sh == target_dim {
        return src.clone();
    }
    let mut out = RgbaImage::new(target_dim, target_dim);
    let ox = (target_dim.saturating_sub(sw)) / 2;
    let oy = (target_dim.saturating_sub(sh)) / 2;
    for y in 0..sh.min(target_dim) {
        for x in 0..sw.min(target_dim) {
            out.put_pixel(ox + x, oy + y, *src.get_pixel(x, y));
        }
    }
    out
}

fn srgb_u8_to_linear(c: u8) -> f32 {
    let v = (c as f32) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb_u8(v: f32) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

fn linear_rgb_to_oklab(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_99 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_84 * g + 0.629_978_7 * b).cbrt();
    (
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_05 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_04 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    )
}

fn oklab_to_linear_rgb(l_ok: f32, a_ok: f32, b_ok: f32) -> (f32, f32, f32) {
    let l_ = l_ok + 0.396_337_78 * a_ok + 0.215_803_76 * b_ok;
    let m_ = l_ok - 0.105_561_35 * a_ok - 0.063_854_17 * b_ok;
    let s_ = l_ok - 0.089_484_18 * a_ok - 1.291_485_5 * b_ok;
    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;
    (
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_93 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s,
        -0.004_196_09 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    )
}

fn rgb_to_oklab(rgb: [u8; 3]) -> (f32, f32, f32) {
    linear_rgb_to_oklab(
        srgb_u8_to_linear(rgb[0]),
        srgb_u8_to_linear(rgb[1]),
        srgb_u8_to_linear(rgb[2]),
    )
}

fn oklab_to_rgb(l: f32, a: f32, b: f32) -> [u8; 3] {
    let (lr, lg, lb) = oklab_to_linear_rgb(l, a, b);
    [
        linear_to_srgb_u8(lr),
        linear_to_srgb_u8(lg),
        linear_to_srgb_u8(lb),
    ]
}

fn recolor_frame_oklab(img: &RgbaImage, ramp: OklabRamp, kind: VfxBufferKind) -> RgbaImage {
    let shadow_ok = rgb_to_oklab(ramp.shadow_rgb);
    let mid_ok = rgb_to_oklab(ramp.mid_rgb);
    let hi_ok = rgb_to_oklab(ramp.highlight_rgb);
    let smoke_ok = rgb_to_oklab(ramp.smoke_rgb);

    let mut out = img.clone();
    for p in out.pixels_mut() {
        let [r, g, b, a] = p.0;
        if a == 0 {
            continue;
        }
        let (l_src, a_src, b_src) = rgb_to_oklab([r, g, b]);
        let chroma = (a_src * a_src + b_src * b_src).sqrt();
        let (target_a, target_b, target_l) = match kind {
            VfxBufferKind::Light => {
                if l_src < 0.55 {
                    let t = (l_src / 0.55).clamp(0.0, 1.0);
                    (
                        shadow_ok.1 + (mid_ok.1 - shadow_ok.1) * t,
                        shadow_ok.2 + (mid_ok.2 - shadow_ok.2) * t,
                        (l_src * 0.65 + (shadow_ok.0 + (mid_ok.0 - shadow_ok.0) * t) * 0.35)
                            .clamp(0.08, 0.99),
                    )
                } else {
                    let t = ((l_src - 0.55) / 0.45).clamp(0.0, 1.0);
                    (
                        mid_ok.1 + (hi_ok.1 - mid_ok.1) * t,
                        mid_ok.2 + (hi_ok.2 - mid_ok.2) * t,
                        (l_src * 0.65 + (mid_ok.0 + (hi_ok.0 - mid_ok.0) * t) * 0.35)
                            .clamp(0.08, 0.99),
                    )
                }
            }
            VfxBufferKind::Color => {
                if chroma < 0.035 {
                    // Low-chroma smoke/soot tints slightly toward faction smoke ramp
                    (
                        smoke_ok.1 * 0.65,
                        smoke_ok.2 * 0.65,
                        l_src.clamp(0.10, 0.96),
                    )
                } else {
                    let t = l_src.clamp(0.0, 1.0);
                    (
                        shadow_ok.1 + (mid_ok.1 - shadow_ok.1) * t,
                        shadow_ok.2 + (mid_ok.2 - shadow_ok.2) * t,
                        (l_src * 0.72 + mid_ok.0 * 0.28).clamp(0.10, 0.98),
                    )
                }
            }
        };
        let [nr, ng, nb] = oklab_to_rgb(target_l, target_a, target_b);
        p.0 = [nr, ng, nb, a];
    }
    out
}

/// Applies an `edge_fade_px` (`8 px`) smooth border fade on `light` buffers so additive glows
/// never clip visibly against sprite quad boundaries.
pub fn apply_border_edge_fade(img: &mut RgbaImage, edge_fade_px: u32) {
    if edge_fade_px == 0 {
        return;
    }
    let (w, h) = img.dimensions();
    for y in 0..h {
        for x in 0..w {
            let d_edge = x.min(y).min(w - 1 - x).min(h - 1 - y);
            if d_edge >= edge_fade_px {
                continue;
            }
            let p = img.get_pixel_mut(x, y);
            if d_edge == 0 {
                p.0 = [0, 0, 0, 0];
            } else {
                let scale_num = d_edge;
                let scale_den = edge_fade_px;
                p.0[0] = ((p.0[0] as u32 * scale_num) / scale_den) as u8;
                p.0[1] = ((p.0[1] as u32 * scale_num) / scale_den) as u8;
                p.0[2] = ((p.0[2] as u32 * scale_num) / scale_den) as u8;
                p.0[3] = ((p.0[3] as u32 * scale_num) / scale_den) as u8;
            }
        }
    }
}

/// Multi-source BFS nearest-opaque RGB edge dilation (`>= dilation_px` into `a == 0` pixels)
/// preserving `a == 0` transparency so `ASTC 4x4`/`ETC2`/`S3TC` block compression never bleeds black halos.
pub fn apply_rgb_edge_dilation(img: &mut RgbaImage, dilation_px: u32) {
    if dilation_px == 0 {
        return;
    }
    let (w, h) = img.dimensions();
    let total = (w as usize) * (h as usize);
    let mut dist = vec![u32::MAX; total];
    let mut src_rgb = vec![[0_u8; 3]; total];
    let mut queue = VecDeque::new();

    for y in 0..h {
        for x in 0..w {
            let p = img.get_pixel(x, y).0;
            let idx = (y * w + x) as usize;
            if p[3] > 0 {
                dist[idx] = 0;
                src_rgb[idx] = [p[0], p[1], p[2]];
                queue.push_back((x, y));
            }
        }
    }

    while let Some((cx, cy)) = queue.pop_front() {
        let cidx = (cy * w + cx) as usize;
        let cd = dist[cidx];
        if cd >= dilation_px {
            continue;
        }
        let rgb = src_rgb[cidx];
        for dy in -1_i32..=1 {
            for dx in -1_i32..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = (cx as i32) + dx;
                let ny = (cy as i32) + dy;
                if nx < 0 || ny < 0 || nx >= (w as i32) || ny >= (h as i32) {
                    continue;
                }
                let ux = nx as u32;
                let uy = ny as u32;
                let nidx = (uy * w + ux) as usize;
                if dist[nidx] > cd + 1 {
                    dist[nidx] = cd + 1;
                    src_rgb[nidx] = rgb;
                    queue.push_back((ux, uy));
                }
            }
        }
    }

    for y in 0..h {
        for x in 0..w {
            let p = img.get_pixel_mut(x, y);
            if p.0[3] == 0 {
                let idx = (y * w + x) as usize;
                if dist[idx] <= dilation_px {
                    p.0 = [src_rgb[idx][0], src_rgb[idx][1], src_rgb[idx][2], 0];
                }
            }
        }
    }
}

fn shelf_pack_vfx_frames(
    frames: &[RgbaImage],
) -> Result<(u32, u32, Vec<u8>, Vec<VfxFrameRectLutEntry>), VfxBakeError> {
    if frames.is_empty() {
        return Ok((64, 64, vec![0_u8; 64 * 64 * 4], Vec::new()));
    }
    if frames.len() > VFX_MAX_TOTAL_FRAMES {
        return Err(VfxBakeError::FrameCountExceeds11BitCap {
            total_frames: frames.len(),
            max_allowed: VFX_MAX_TOTAL_FRAMES,
        });
    }

    // Sort packing order tallest-first while preserving original `frame_idx` for LUT entries.
    let mut order: Vec<(usize, u32, u32)> = frames
        .iter()
        .enumerate()
        .map(|(i, f)| (i, f.width(), f.height()))
        .collect();
    order.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.0.cmp(&b.0))
    });

    let atlas_width = VFX_MAX_ATLAS_DIM_PX;
    let mut placements = vec![(0_u32, 0_u32); frames.len()];
    let mut cur_x = VFX_SHELF_PADDING_PX;
    let mut cur_y = VFX_SHELF_PADDING_PX;
    let mut row_h = 0_u32;

    for (orig_idx, fw, fh) in order {
        if cur_x + fw + VFX_SHELF_PADDING_PX > atlas_width {
            cur_x = VFX_SHELF_PADDING_PX;
            cur_y += row_h + VFX_SHELF_PADDING_PX;
            row_h = 0;
        }
        if cur_y + fh + VFX_SHELF_PADDING_PX > VFX_MAX_ATLAS_DIM_PX {
            return Err(VfxBakeError::ShelfOverflow {
                atlas_width,
                atlas_height: VFX_MAX_ATLAS_DIM_PX,
                failed_frame_idx: orig_idx,
            });
        }
        placements[orig_idx] = (cur_x, cur_y);
        cur_x += fw + VFX_SHELF_PADDING_PX;
        row_h = row_h.max(fh);
    }

    let raw_used_h = (cur_y + row_h + VFX_SHELF_PADDING_PX).max(64);
    let atlas_height = raw_used_h.div_ceil(64) * 64;
    if atlas_height > VFX_MAX_ATLAS_DIM_PX {
        return Err(VfxBakeError::ShelfOverflow {
            atlas_width,
            atlas_height,
            failed_frame_idx: frames.len().saturating_sub(1),
        });
    }

    let mut atlas_rgba = vec![0_u8; (atlas_width as usize) * (atlas_height as usize) * 4];
    let mut entries = Vec::with_capacity(frames.len());

    for (idx, frame) in frames.iter().enumerate() {
        let (ax, ay) = placements[idx];
        let (fw, fh) = frame.dimensions();
        for y in 0..fh {
            for x in 0..fw {
                let src_px = frame.get_pixel(x, y).0;
                let dst_off = (((ay + y) * atlas_width + (ax + x)) as usize) * 4;
                atlas_rgba[dst_off..dst_off + 4].copy_from_slice(&src_px);
            }
        }
        entries.push(VfxFrameRectLutEntry {
            atlas_x_px: ax as u16,
            atlas_y_px: ay as u16,
            width_px: fw as u8,
            height_px: fh as u8,
            pivot_offset_x_px: 0,
            pivot_offset_y_px: 0,
        });
    }

    Ok((atlas_width, atlas_height, atlas_rgba, entries))
}

/// Encodes `entries` into a `2048x2` lossless `FORMAT_RGBA8` byte buffer (`16,384 B`).
pub fn encode_vfx_lut_rgba8(entries: &[VfxFrameRectLutEntry]) -> Vec<u8> {
    let mut buf = vec![0_u8; (VFX_LUT_WIDTH * VFX_LUT_HEIGHT * 4) as usize];
    let limit = entries.len().min(VFX_LUT_WIDTH as usize);
    for (idx, e) in entries[..limit].iter().enumerate() {
        let r0 = idx * 4;
        buf[r0] = (e.atlas_x_px & 0xFF) as u8;
        buf[r0 + 1] = (e.atlas_x_px >> 8) as u8;
        buf[r0 + 2] = (e.atlas_y_px & 0xFF) as u8;
        buf[r0 + 3] = (e.atlas_y_px >> 8) as u8;

        let r1 = ((VFX_LUT_WIDTH as usize) + idx) * 4;
        buf[r1] = e.width_px;
        buf[r1 + 1] = e.height_px;
        buf[r1 + 2] = ((e.pivot_offset_x_px as i16) + 128).clamp(0, 255) as u8;
        buf[r1 + 3] = ((e.pivot_offset_y_px as i16) + 128).clamp(0, 255) as u8;
    }
    buf
}

// -----------------------------------------------------------------------------
// Deterministic Safe-Rust Synthesis of Curated Military/Physics/Sci-Fi Clips
// -----------------------------------------------------------------------------

#[derive(Copy, Clone)]
enum SynthArchetype {
    MuzzleFlash,
    PlasmaBurst,
    BeamFlare,
    LightningArc,
    EmpPulse,
    ExplosionLight,
    ExplosionSmoke,
    Sparks,
    DustImpact,
    FireJet,
    WaterSplash,
    WakeFoam,
    HazmatCloud,
    SolarisOrbital,
    TremorSalvo,
    EclipseSwarm,
}

struct ClipSynthSpec {
    clip_id: &'static str,
    category: &'static str,
    buffer_kind: VfxBufferKind,
    palette: FactionVfxPalette,
    size_px: u32,
    frame_count: usize,
    ticks_per_frame: u16,
    seed: u64,
    archetype: SynthArchetype,
}

const DEFAULT_MILITARY_VFX_CLIPS: &[ClipSynthSpec] = &[
    ClipSynthSpec {
        clip_id: "muzzle_flash_kinetic",
        category: "explosions",
        buffer_kind: VfxBufferKind::Light,
        palette: FactionVfxPalette::Vid,
        size_px: 32,
        frame_count: 6,
        ticks_per_frame: 2,
        seed: 0x1101,
        archetype: SynthArchetype::MuzzleFlash,
    },
    ClipSynthSpec {
        clip_id: "muzzle_flash_autocannon",
        category: "explosions",
        buffer_kind: VfxBufferKind::Light,
        palette: FactionVfxPalette::Neutral,
        size_px: 32,
        frame_count: 6,
        ticks_per_frame: 2,
        seed: 0x1102,
        archetype: SynthArchetype::MuzzleFlash,
    },
    ClipSynthSpec {
        clip_id: "helion_plasma_burst",
        category: "scifi",
        buffer_kind: VfxBufferKind::Light,
        palette: FactionVfxPalette::Atc,
        size_px: 64,
        frame_count: 10,
        ticks_per_frame: 2,
        seed: 0x2201,
        archetype: SynthArchetype::PlasmaBurst,
    },
    ClipSynthSpec {
        clip_id: "helion_beam_flare",
        category: "projectiles",
        buffer_kind: VfxBufferKind::Light,
        palette: FactionVfxPalette::Atc,
        size_px: 96,
        frame_count: 8,
        ticks_per_frame: 2,
        seed: 0x2202,
        archetype: SynthArchetype::BeamFlare,
    },
    ClipSynthSpec {
        clip_id: "arc_rail_lightning",
        category: "lightning",
        buffer_kind: VfxBufferKind::Light,
        palette: FactionVfxPalette::Atc,
        size_px: 64,
        frame_count: 8,
        ticks_per_frame: 2,
        seed: 0x3301,
        archetype: SynthArchetype::LightningArc,
    },
    ClipSynthSpec {
        clip_id: "emp_pulse_arc",
        category: "lightning",
        buffer_kind: VfxBufferKind::Light,
        palette: FactionVfxPalette::Atc,
        size_px: 128,
        frame_count: 10,
        ticks_per_frame: 2,
        seed: 0x3302,
        archetype: SynthArchetype::EmpPulse,
    },
    ClipSynthSpec {
        clip_id: "shell_explosion_small_light",
        category: "explosions",
        buffer_kind: VfxBufferKind::Light,
        palette: FactionVfxPalette::Vid,
        size_px: 64,
        frame_count: 8,
        ticks_per_frame: 2,
        seed: 0x4401,
        archetype: SynthArchetype::ExplosionLight,
    },
    ClipSynthSpec {
        clip_id: "shell_explosion_small_color",
        category: "explosions",
        buffer_kind: VfxBufferKind::Color,
        palette: FactionVfxPalette::Vid,
        size_px: 64,
        frame_count: 10,
        ticks_per_frame: 2,
        seed: 0x4402,
        archetype: SynthArchetype::ExplosionSmoke,
    },
    ClipSynthSpec {
        clip_id: "artillery_explosion_large_light",
        category: "explosions",
        buffer_kind: VfxBufferKind::Light,
        palette: FactionVfxPalette::Vid,
        size_px: 128,
        frame_count: 10,
        ticks_per_frame: 2,
        seed: 0x4403,
        archetype: SynthArchetype::ExplosionLight,
    },
    ClipSynthSpec {
        clip_id: "artillery_explosion_large_color",
        category: "explosions",
        buffer_kind: VfxBufferKind::Color,
        palette: FactionVfxPalette::Vid,
        size_px: 128,
        frame_count: 12,
        ticks_per_frame: 2,
        seed: 0x4404,
        archetype: SynthArchetype::ExplosionSmoke,
    },
    ClipSynthSpec {
        clip_id: "smoke_plume_tactical",
        category: "fire",
        buffer_kind: VfxBufferKind::Color,
        palette: FactionVfxPalette::Neutral,
        size_px: 64,
        frame_count: 10,
        ticks_per_frame: 2,
        seed: 0x5501,
        archetype: SynthArchetype::ExplosionSmoke,
    },
    ClipSynthSpec {
        clip_id: "shrapnel_impact_sparks",
        category: "impacts",
        buffer_kind: VfxBufferKind::Light,
        palette: FactionVfxPalette::Vid,
        size_px: 32,
        frame_count: 8,
        ticks_per_frame: 2,
        seed: 0x5502,
        archetype: SynthArchetype::Sparks,
    },
    ClipSynthSpec {
        clip_id: "shrapnel_impact_dust",
        category: "impacts",
        buffer_kind: VfxBufferKind::Color,
        palette: FactionVfxPalette::Hfs,
        size_px: 32,
        frame_count: 8,
        ticks_per_frame: 2,
        seed: 0x5503,
        archetype: SynthArchetype::DustImpact,
    },
    ClipSynthSpec {
        clip_id: "turret_cookoff_fire",
        category: "fire",
        buffer_kind: VfxBufferKind::Light,
        palette: FactionVfxPalette::Vid,
        size_px: 64,
        frame_count: 10,
        ticks_per_frame: 2,
        seed: 0x6601,
        archetype: SynthArchetype::FireJet,
    },
    ClipSynthSpec {
        clip_id: "crater_burn_embers",
        category: "fire",
        buffer_kind: VfxBufferKind::Color,
        palette: FactionVfxPalette::Vid,
        size_px: 64,
        frame_count: 8,
        ticks_per_frame: 2,
        seed: 0x6602,
        archetype: SynthArchetype::ExplosionSmoke,
    },
    ClipSynthSpec {
        clip_id: "water_splash_shell",
        category: "water",
        buffer_kind: VfxBufferKind::Color,
        palette: FactionVfxPalette::Atc,
        size_px: 64,
        frame_count: 10,
        ticks_per_frame: 2,
        seed: 0x7701,
        archetype: SynthArchetype::WaterSplash,
    },
    ClipSynthSpec {
        clip_id: "naval_wake_foam",
        category: "water",
        buffer_kind: VfxBufferKind::Color,
        palette: FactionVfxPalette::Neutral,
        size_px: 32,
        frame_count: 8,
        ticks_per_frame: 2,
        seed: 0x7702,
        archetype: SynthArchetype::WakeFoam,
    },
    ClipSynthSpec {
        clip_id: "hazmat_zone_cloud",
        category: "scifi",
        buffer_kind: VfxBufferKind::Color,
        palette: FactionVfxPalette::Hfs,
        size_px: 96,
        frame_count: 10,
        ticks_per_frame: 2,
        seed: 0x8801,
        archetype: SynthArchetype::HazmatCloud,
    },
    ClipSynthSpec {
        clip_id: "solaris_orbital_lance",
        category: "scifi",
        buffer_kind: VfxBufferKind::Light,
        palette: FactionVfxPalette::Atc,
        size_px: 192,
        frame_count: 8,
        ticks_per_frame: 2,
        seed: 0x9901,
        archetype: SynthArchetype::SolarisOrbital,
    },
    ClipSynthSpec {
        clip_id: "tremor_siege_salvo",
        category: "explosions",
        buffer_kind: VfxBufferKind::Light,
        palette: FactionVfxPalette::Vid,
        size_px: 192,
        frame_count: 8,
        ticks_per_frame: 2,
        seed: 0x9902,
        archetype: SynthArchetype::TremorSalvo,
    },
    ClipSynthSpec {
        clip_id: "eclipse_tectonic_swarm",
        category: "lightning",
        buffer_kind: VfxBufferKind::Light,
        palette: FactionVfxPalette::Hfs,
        size_px: 192,
        frame_count: 8,
        ticks_per_frame: 2,
        seed: 0x9903,
        archetype: SynthArchetype::EclipseSwarm,
    },
];

pub fn synthesize_default_military_vfx_clips() -> Result<Vec<IngestedVfxClip>, VfxBakeError> {
    let mut clips = Vec::with_capacity(DEFAULT_MILITARY_VFX_CLIPS.len());
    for spec in DEFAULT_MILITARY_VFX_CLIPS {
        let mut frames = Vec::with_capacity(spec.frame_count);
        for f_idx in 0..spec.frame_count {
            frames.push(synthesize_vfx_frame(
                spec.size_px,
                f_idx,
                spec.frame_count,
                spec.seed,
                spec.archetype,
            ));
        }
        clips.push(IngestedVfxClip {
            clip_id: spec.clip_id.to_string(),
            category: spec.category.to_string(),
            buffer_kind: spec.buffer_kind,
            faction_palette: spec.palette,
            source_fps: 10,
            ticks_per_frame: spec.ticks_per_frame,
            frames,
        });
    }
    Ok(clips)
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn paint_disc(img: &mut RgbaImage, cx: f32, cy: f32, radius: f32, lum: u8, alpha: u8) {
    let (w, h) = img.dimensions();
    let r2 = (radius * radius).max(1.0);
    let min_x = (cx - radius).floor().max(1.0) as u32;
    let max_x = (cx + radius).ceil().min((w - 2) as f32) as u32;
    let min_y = (cy - radius).floor().max(1.0) as u32;
    let max_y = (cy + radius).ceil().min((h - 2) as f32) as u32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let d2 = dx * dx + dy * dy;
            if d2 <= r2 {
                let falloff = 1.0 - (d2 / r2).sqrt();
                let a_new = ((alpha as f32) * falloff).round().clamp(1.0, 255.0) as u8;
                let l_new = ((lum as f32) * (0.45 + 0.55 * falloff))
                    .round()
                    .clamp(16.0, 255.0) as u8;
                let cur = img.get_pixel(x, y).0;
                if a_new > cur[3] {
                    img.put_pixel(x, y, Rgba([l_new, l_new, l_new, a_new]));
                }
            }
        }
    }
}

fn paint_ring(
    img: &mut RgbaImage,
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
    lum: u8,
    alpha: u8,
) {
    let (w, h) = img.dimensions();
    let outer = radius + thickness;
    let inner = (radius - thickness).max(0.0);
    let min_x = (cx - outer).floor().max(1.0) as u32;
    let max_x = (cx + outer).ceil().min((w - 2) as f32) as u32;
    let min_y = (cy - outer).floor().max(1.0) as u32;
    let max_y = (cy + outer).ceil().min((h - 2) as f32) as u32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let d = (dx * dx + dy * dy).sqrt();
            if d >= inner && d <= outer {
                let t = 1.0 - ((d - radius).abs() / thickness.max(0.5)).clamp(0.0, 1.0);
                let a_new = ((alpha as f32) * t).round().clamp(1.0, 255.0) as u8;
                let l_new = ((lum as f32) * (0.6 + 0.4 * t)).round().clamp(24.0, 255.0) as u8;
                let cur = img.get_pixel(x, y).0;
                if a_new > cur[3] {
                    img.put_pixel(x, y, Rgba([l_new, l_new, l_new, a_new]));
                }
            }
        }
    }
}

fn paint_segment(img: &mut RgbaImage, p0: [f32; 2], p1: [f32; 2], radius: f32, lum: u8, alpha: u8) {
    let [x0, y0] = p0;
    let [x1, y1] = p1;
    let steps = ((x1 - x0).hypot(y1 - y0).ceil() as u32).max(1) * 2;
    for s in 0..=steps {
        let t = (s as f32) / (steps as f32);
        let px = x0 + (x1 - x0) * t;
        let py = y0 + (y1 - y0) * t;
        paint_disc(img, px, py, radius, lum, alpha);
    }
}

fn synthesize_vfx_frame(
    size_px: u32,
    frame_idx: usize,
    frame_count: usize,
    seed: u64,
    archetype: SynthArchetype,
) -> RgbaImage {
    let mut img = RgbaImage::new(size_px, size_px);
    let mut rng = seed ^ ((frame_idx as u64 + 1).wrapping_mul(0x517C_C1B7_2722_0A95));
    let t = (frame_idx as f32) / (frame_count.max(2) as f32 - 1.0);
    let fade = (1.0 - t * 0.72).clamp(0.25, 1.0);
    let c = (size_px as f32) * 0.5;
    let r_max = (size_px as f32) * 0.36;

    match archetype {
        SynthArchetype::MuzzleFlash => {
            let len = r_max * (1.05 - 0.55 * t);
            paint_disc(
                &mut img,
                c,
                c,
                (len * 0.45).max(2.0),
                255,
                (240.0 * fade) as u8,
            );
            for k in 0..4 {
                let ang = (k as f32) * std::f32::consts::FRAC_PI_2 + 0.35;
                paint_segment(
                    &mut img,
                    [c, c],
                    [c + ang.cos() * len, c + ang.sin() * len],
                    1.6,
                    245,
                    (220.0 * fade) as u8,
                );
            }
        }
        SynthArchetype::PlasmaBurst | SynthArchetype::EmpPulse => {
            let rad = (r_max * (0.25 + 0.75 * t)).max(3.0);
            paint_ring(
                &mut img,
                c,
                c,
                rad,
                (size_px as f32) * 0.08,
                250,
                (235.0 * fade) as u8,
            );
            paint_disc(
                &mut img,
                c,
                c,
                (rad * 0.35).max(2.0),
                255,
                (210.0 * (1.0 - t * 0.85)) as u8,
            );
            for _ in 0..6 {
                let ang = ((splitmix64(&mut rng) % 360) as f32).to_radians();
                paint_segment(
                    &mut img,
                    [c + ang.cos() * (rad * 0.3), c + ang.sin() * (rad * 0.3)],
                    [c + ang.cos() * rad, c + ang.sin() * rad],
                    1.8,
                    245,
                    (200.0 * fade) as u8,
                );
            }
        }
        SynthArchetype::BeamFlare => {
            let half_h = r_max * (0.95 - 0.3 * t);
            paint_segment(
                &mut img,
                [c, c - half_h],
                [c, c + half_h],
                4.5,
                255,
                (235.0 * fade) as u8,
            );
            paint_ring(
                &mut img,
                c,
                c,
                r_max * (0.3 + 0.5 * t),
                3.0,
                240,
                (210.0 * fade) as u8,
            );
        }
        SynthArchetype::LightningArc => {
            let mut px = c - r_max * 0.85;
            let mut py = c;
            let segs = 6;
            for i in 1..=segs {
                let nx = (c - r_max * 0.85) + (r_max * 1.7) * (i as f32 / segs as f32);
                let jitter = ((splitmix64(&mut rng) % 100) as f32 / 100.0 - 0.5) * r_max * 0.8;
                let ny = if i == segs { c } else { c + jitter };
                paint_segment(&mut img, [px, py], [nx, ny], 2.2, 255, (235.0 * fade) as u8);
                px = nx;
                py = ny;
            }
        }
        SynthArchetype::ExplosionLight => {
            let rad = (r_max * (0.35 + 0.65 * t)).max(3.0);
            paint_disc(&mut img, c, c, rad, 255, (245.0 * fade) as u8);
            paint_ring(&mut img, c, c, rad * 1.05, 3.0, 230, (190.0 * fade) as u8);
        }
        SynthArchetype::ExplosionSmoke | SynthArchetype::HazmatCloud => {
            let puffs = if matches!(archetype, SynthArchetype::HazmatCloud) {
                10
            } else {
                8
            };
            for i in 0..puffs {
                let ang = (i as f32) * std::f32::consts::TAU / (puffs as f32) + t * 0.7;
                let dist = r_max * (0.18 + 0.45 * t);
                let px = c + ang.cos() * dist;
                let py = c + ang.sin() * dist * 0.7 - t * r_max * 0.2;
                let pr = (r_max * (0.28 + 0.16 * (1.0 - t))).max(3.0);
                let lum = if i % 2 == 0 { 165 } else { 115 };
                paint_disc(&mut img, px, py, pr, lum, (215.0 * fade) as u8);
            }
        }
        SynthArchetype::Sparks | SynthArchetype::DustImpact => {
            let lum = if matches!(archetype, SynthArchetype::Sparks) {
                250
            } else {
                150
            };
            for _ in 0..8 {
                let ang = ((splitmix64(&mut rng) % 360) as f32).to_radians();
                let dist = r_max * (0.2 + 0.7 * t);
                paint_disc(
                    &mut img,
                    c + ang.cos() * dist,
                    c + ang.sin() * dist * 0.75,
                    2.0,
                    lum,
                    (220.0 * fade) as u8,
                );
            }
        }
        SynthArchetype::FireJet => {
            for i in 0..5 {
                let lift = (i as f32 / 4.0) * r_max * 0.95;
                let sway = ((t * 6.0 + i as f32).sin()) * r_max * 0.18;
                let pr = (r_max * 0.28 * (1.0 - i as f32 * 0.14)).max(2.5);
                paint_disc(
                    &mut img,
                    c + sway,
                    c + r_max * 0.35 - lift,
                    pr,
                    245,
                    (220.0 * fade) as u8,
                );
            }
        }
        SynthArchetype::WaterSplash | SynthArchetype::WakeFoam => {
            paint_ring(
                &mut img,
                c,
                c + r_max * 0.25,
                r_max * (0.25 + 0.65 * t),
                2.5,
                220,
                (200.0 * fade) as u8,
            );
            for i in 0..6 {
                let dx = (i as f32 - 2.5) * (r_max * 0.22);
                let dy = -r_max * (0.75 - (t - 0.4).abs() * 1.1);
                paint_disc(
                    &mut img,
                    c + dx,
                    c + dy * 0.7,
                    2.6,
                    235,
                    (215.0 * fade) as u8,
                );
            }
        }
        SynthArchetype::SolarisOrbital => {
            let beam_r = (r_max * (0.24 - 0.10 * t)).max(8.0);
            paint_segment(
                &mut img,
                [c, 12.0],
                [c, c + r_max * 0.4],
                beam_r,
                255,
                (245.0 * fade) as u8,
            );
            paint_ring(
                &mut img,
                c,
                c + r_max * 0.3,
                r_max * (0.25 + 0.68 * t),
                7.0,
                245,
                (235.0 * fade) as u8,
            );
        }
        SynthArchetype::TremorSalvo => {
            let rad = r_max * (0.25 + 0.68 * t);
            paint_disc(&mut img, c, c, rad * 0.58, 255, (245.0 * fade) as u8);
            paint_ring(&mut img, c, c, rad, 8.0, 240, (225.0 * fade) as u8);
            for i in 0..4 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_2 + 0.5;
                paint_disc(
                    &mut img,
                    c + ang.cos() * rad * 0.6,
                    c + ang.sin() * rad * 0.5,
                    rad * 0.22,
                    245,
                    (220.0 * fade) as u8,
                );
            }
        }
        SynthArchetype::EclipseSwarm => {
            let rad = r_max * (0.28 + 0.62 * t);
            paint_ring(&mut img, c, c, rad, 6.0, 245, (225.0 * fade) as u8);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4 + t * 0.6;
                paint_segment(
                    &mut img,
                    [c, c],
                    [c + ang.cos() * rad, c + ang.sin() * rad * 0.85],
                    3.2,
                    255,
                    (230.0 * fade) as u8,
                );
            }
        }
    }

    img
}

// -----------------------------------------------------------------------------
// Sheet Slicing & Helpers
// -----------------------------------------------------------------------------

fn collect_files_sorted(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<(), VfxBakeError> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| VfxBakeError::IoOrCodecError(format!("read_dir {}: {e}", dir.display())))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            collect_files_sorted(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn load_rgba_png(path: &Path, rel: &str) -> Result<RgbaImage, VfxBakeError> {
    image::open(path)
        .map(|img| img.to_rgba8())
        .map_err(|e| VfxBakeError::IoOrCodecError(format!("failed to decode PNG '{rel}': {e}")))
}

fn slice_sheet_frames(
    clip_id: &str,
    sheet: &RgbaImage,
    meta_text: Option<&str>,
) -> Result<Vec<RgbaImage>, VfxBakeError> {
    let (sw, sh) = sheet.dimensions();
    let fw = meta_text
        .and_then(|t| extract_json_u32(t, "frame_width"))
        .unwrap_or_else(|| {
            if sw > sh && sw.is_multiple_of(sh) {
                sh
            } else {
                sw.min(VFX_MAX_FRAME_DIM_PX + 1)
            }
        });
    let fh = meta_text
        .and_then(|t| extract_json_u32(t, "frame_height"))
        .unwrap_or(sh.min(fw));

    if fw > VFX_MAX_FRAME_DIM_PX || fh > VFX_MAX_FRAME_DIM_PX {
        return Err(VfxBakeError::FrameSizeExceedsCap {
            clip_id: clip_id.to_string(),
            width: fw,
            height: fh,
        });
    }
    if fw == 0 || fh == 0 {
        return Ok(Vec::new());
    }

    let cols = (sw / fw).max(1);
    let rows = (sh / fh).max(1);
    let mut frames = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let x0 = c * fw;
            let y0 = r * fh;
            if x0 + fw > sw || y0 + fh > sh {
                continue;
            }
            let sub = image::imageops::crop_imm(sheet, x0, y0, fw, fh).to_image();
            if !is_frame_all_zero(&sub) {
                frames.push(sub);
            }
        }
    }
    Ok(frames)
}

fn split_aseprite_pixelfx_layers(frames: &[RgbaImage]) -> (Vec<RgbaImage>, Vec<RgbaImage>) {
    let mut color_out = Vec::with_capacity(frames.len());
    let mut light_out = Vec::with_capacity(frames.len());
    for frame in frames {
        let (w, h) = frame.dimensions();
        let mut c_img = RgbaImage::new(w, h);
        let mut l_img = RgbaImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let p = frame.get_pixel(x, y).0;
                if p[3] == 0 {
                    continue;
                }
                let max_c = p[0].max(p[1]).max(p[2]);
                if max_c >= 180 {
                    l_img.put_pixel(x, y, Rgba(p));
                } else {
                    c_img.put_pixel(x, y, Rgba(p));
                }
            }
        }
        if !is_frame_all_zero(&c_img) {
            color_out.push(c_img);
        }
        if !is_frame_all_zero(&l_img) {
            light_out.push(l_img);
        }
    }
    (color_out, light_out)
}

fn infer_category_from_clip_id(id: &str) -> Option<String> {
    let lower = id.to_ascii_lowercase();
    for cat in ALLOWED_VFX_CATEGORIES {
        if lower.contains(cat) {
            return Some(cat.to_string());
        }
    }
    if lower.contains("muzzle") || lower.contains("explosion") || lower.contains("tremor") {
        Some("explosions".to_string())
    } else if lower.contains("spark") || lower.contains("impact") {
        Some("impacts".to_string())
    } else if lower.contains("arc") || lower.contains("emp") || lower.contains("lightning") {
        Some("lightning".to_string())
    } else if lower.contains("water") || lower.contains("wake") {
        Some("water".to_string())
    } else if lower.contains("fire") || lower.contains("smoke") || lower.contains("ember") {
        Some("fire".to_string())
    } else if lower.contains("helion") || lower.contains("solaris") || lower.contains("hazmat") {
        Some("scifi".to_string())
    } else {
        None
    }
}

fn contains_json_bool_true(lower_json: &str, key: &str) -> bool {
    lower_json.contains(&format!("\"{key}\":true"))
        || lower_json.contains(&format!("\"{key}\": true"))
}

fn contains_json_bool_false(lower_json: &str, key: &str) -> bool {
    lower_json.contains(&format!("\"{key}\":false"))
        || lower_json.contains(&format!("\"{key}\": false"))
}

fn extract_json_string(raw: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let idx = raw.find(&needle)?;
    let after = &raw[idx + needle.len()..];
    let colon = after.find(':')?;
    let val_slice = after[colon + 1..].trim_start();
    if !val_slice.starts_with('"') {
        return None;
    }
    let rest = &val_slice[1..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn extract_json_bool(raw: &str, key: &str) -> Option<bool> {
    let needle = format!("\"{key}\"");
    let idx = raw.find(&needle)?;
    let after = &raw[idx + needle.len()..];
    let colon = after.find(':')?;
    let val_slice = after[colon + 1..].trim_start();
    if val_slice.starts_with("true") {
        Some(true)
    } else if val_slice.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn extract_json_u32(raw: &str, key: &str) -> Option<u32> {
    let needle = format!("\"{key}\"");
    let idx = raw.find(&needle)?;
    let after = &raw[idx + needle.len()..];
    let colon = after.find(':')?;
    let val_slice = after[colon + 1..].trim_start();
    let digits: String = val_slice
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u32>().ok()
}

fn find_json_hex_near(raw: &str, section_needle: &str, key: &str) -> Option<String> {
    let idx = raw.find(section_needle)?;
    extract_json_string(&raw[idx..], key)
}

fn parse_hex_rgb(hex: &str) -> Option<[u8; 3]> {
    let clean = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
    if clean.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
    let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
    let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
    Some([r, g, b])
}

/// Executes in-memory positive and negative self-tests for the VFX baker.
pub fn run_self_tests() -> Result<String, String> {
    let clips = synthesize_default_military_vfx_clips().map_err(|e| e.to_string())?;
    let baked = bake_vfx_clips_into_atlas(&clips, &OklabPaletteSet::default())
        .map_err(|e| e.to_string())?;
    if baked.total_frames == 0 || (baked.total_frames as usize) > VFX_MAX_TOTAL_FRAMES {
        return Err("invalid total_frames".to_string());
    }
    if (baked.superweapon_192_frames as usize) > VFX_MAX_SUPERWEAPON_192_FRAMES {
        return Err("superweapon 192x192 frame budget exceeded".to_string());
    }
    // Verify negative probes fail deterministically
    for bad_cat in ["arcane", "holy", "melee", "moves", "critters"] {
        if guard_vfx_path_and_metadata("x.png", Some("test"), Some(bad_cat), Some(false), None)
            .is_ok()
        {
            return Err(format!("failed to reject forbidden category '{bad_cat}'"));
        }
    }
    if !matches!(
        guard_vfx_path_and_metadata(
            "gallery/fonts/PatchPixel-Regular.woff2",
            None,
            None,
            None,
            None
        ),
        Err(VfxBakeError::ForbiddenFontAsset(_))
    ) {
        return Err("failed to reject PatchPixel-Regular.woff2".to_string());
    }
    if !matches!(
        guard_vfx_path_and_metadata("acts/body.png", None, None, Some(true), None),
        Err(VfxBakeError::ForbiddenActorMode(_))
    ) {
        return Err("failed to reject body.png / actor=true".to_string());
    }
    if !matches!(
        quantize_vfx_frame_dim(256, 256, "too_big"),
        Err(VfxBakeError::FrameSizeExceedsCap { .. })
    ) {
        return Err("failed to reject >192px frame".to_string());
    }
    Ok(format!(
        "baked {} clips ({} frames, {}x{} atlas, {} 192px SW frames) and verified all negative guards",
        baked.clips.len(),
        baked.total_frames,
        baked.atlas_width,
        baked.atlas_height,
        baked.superweapon_192_frames
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_sim::data::pure_int_json::parse_pure_int_json;

    #[test]
    fn vfx_bake_quantization_frame_caps_dilation_and_pure_int_json() {
        let clips = synthesize_default_military_vfx_clips().expect("synthesize clips");
        let baked =
            bake_vfx_clips_into_atlas(&clips, &OklabPaletteSet::default()).expect("bake vfx atlas");

        assert!(baked.atlas_width <= VFX_MAX_ATLAS_DIM_PX);
        assert!(baked.atlas_height <= VFX_MAX_ATLAS_DIM_PX);
        assert!(baked.total_frames > 0 && (baked.total_frames as usize) <= VFX_MAX_TOTAL_FRAMES);
        assert!((baked.superweapon_192_frames as usize) <= VFX_MAX_SUPERWEAPON_192_FRAMES);
        assert_eq!(
            baked.lut_rgba.len(),
            (VFX_LUT_WIDTH * VFX_LUT_HEIGHT * 4) as usize
        );

        // Superweapon 192x192 clips present & <= 255 px u8 LUT cap
        for sw in [
            "solaris_orbital_lance",
            "tremor_siege_salvo",
            "eclipse_tectonic_swarm",
        ] {
            let meta = &baked.clips[sw];
            assert_eq!(meta.frame_size_px, [192, 192]);
            assert!((meta.base_frame_idx as usize) + (meta.frame_count as usize) <= 2048);
        }

        for entry in &baked.entries {
            assert!(VFX_QUANTIZED_SIZES_PX.contains(&(entry.width_px as u32)));
            assert_eq!(entry.width_px, entry.height_px);
            assert!(entry.width_px <= 192);
        }

        // Verify >= 4 px RGB edge dilation on `a == 0` pixels:
        // Build an isolated 32x32 test frame with a bright opaque center pixel and verify
        // its transparent (a == 0) neighbors within Chebyshev distance 1..=4 carry non-black RGB!
        let mut probe_img = RgbaImage::new(32, 32);
        probe_img.put_pixel(16, 16, Rgba([240, 120, 40, 255]));
        apply_rgb_edge_dilation(&mut probe_img, VFX_RGB_EDGE_DILATION_PX);
        for dy in -4_i32..=4 {
            for dx in -4_i32..=4 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let px = probe_img.get_pixel((16 + dx) as u32, (16 + dy) as u32).0;
                assert_eq!(px[3], 0, "dilated neighbor must stay alpha=0");
                assert_eq!(
                    &px[0..3],
                    &[240, 120, 40],
                    "transparent neighbor at ({dx},{dy}) within 4px must carry dilated RGB"
                );
            }
        }
        // Outside 4px radius must remain [0, 0, 0, 0]
        assert_eq!(probe_img.get_pixel(16 + 5, 16).0, [0, 0, 0, 0]);

        // Verify pure-integer JSON output parses under core_sim::PureIntJson (zero floats!)
        let (atlas_json, clips_json) = format_vfx_manifest_json_sections(&baked);
        let combined = format!("{{\n{atlas_json},\n{clips_json}\n}}");
        let parsed = parse_pure_int_json(&combined).expect("vfx manifest JSON must be pure-int");
        assert!(parsed.get_field("vfx_flipbook_atlas").is_some());
        assert!(parsed.get_field("vfx_clips").is_some());
    }

    #[test]
    fn vfx_negative_falsification_guards_reject_forbidden_categories_fonts_actors_lpc_and_oversize()
    {
        // 1. All 14 forbidden categories rejected deterministically
        for cat in FORBIDDEN_VFX_CATEGORIES {
            let err = guard_vfx_path_and_metadata(
                "sheet.png",
                Some("effect_01"),
                Some(cat),
                Some(false),
                None,
            )
            .expect_err("forbidden category must fail");
            assert!(matches!(err, VfxBakeError::ForbiddenCategory(_)));
        }

        // 2. PatchPixel-Regular.woff2 rejected
        let err_font = guard_vfx_path_and_metadata(
            "gallery/fonts/PatchPixel-Regular.woff2",
            None,
            None,
            None,
            None,
        )
        .expect_err("PatchPixel font must fail");
        assert!(matches!(err_font, VfxBakeError::ForbiddenFontAsset(_)));

        // 3. body.png, target.png, moves/*, actor=true rejected
        for bad_actor_path in [
            "acts/body.png",
            "moves/slash.png",
            "target.png",
            "addons/pixelfx/pfx.gd",
        ] {
            let err = guard_vfx_path_and_metadata(bad_actor_path, None, None, Some(false), None)
                .expect_err("actor/addon path must fail");
            assert!(matches!(err, VfxBakeError::ForbiddenActorMode(_)));
        }
        let err_actor_flag = guard_vfx_path_and_metadata(
            "explosion_01.json",
            Some("explosion_01"),
            Some("explosions"),
            Some(true),
            Some(r#"{"meta":{"pixelfx":{"actor":true}}}"#),
        )
        .expect_err("actor=true must fail");
        assert!(matches!(
            err_actor_flag,
            VfxBakeError::ForbiddenActorMode(_)
        ));

        // 4. Universal-LPC / GPL / CC-BY-SA / OGA-BY rejected
        for bad_lpc in [
            ("Universal-LPC/sprites/walk.png", None),
            ("license.txt", Some("Licensed under GPL-3.0-or-later")),
            ("credits.txt", Some("CC-BY-SA 4.0")),
            ("gen.js", None),
        ] {
            let err = guard_vfx_path_and_metadata(bad_lpc.0, None, None, None, bad_lpc.1)
                .expect_err("Universal-LPC / copyleft must fail");
            assert!(matches!(err, VfxBakeError::ForbiddenCopyleftOrLpcAsset(_)));
        }

        // 5. Comic/medieval items rejected
        for item in [
            "cartoon-pow",
            "firework-burst",
            "arrow",
            "magic-missile",
            "parry",
            "candle",
            "torch",
            "spirit-flame",
        ] {
            let err = guard_vfx_path_and_metadata(
                "ok.png",
                Some(item),
                Some("explosions"),
                Some(false),
                None,
            )
            .expect_err("comic/medieval item must fail");
            assert!(matches!(err, VfxBakeError::ForbiddenComicOrMedievalItem(_)));
        }

        // 6. > 192 px (256x256) frame rejected
        let err_big = quantize_vfx_frame_dim(256, 256, "oversized_blast")
            .expect_err("256x256 VFX frame must fail");
        assert!(matches!(
            err_big,
            VfxBakeError::FrameSizeExceedsCap {
                width: 256,
                height: 256,
                ..
            }
        ));
    }

    #[test]
    fn aux_pixelforge_2d_sprite_processor_despills_preserves_hfs_cyan_and_outlines() {
        // Test 1: Chromakey + #FF00FF -> Mask.R + grayscale Diffuse, #38BDF8 cyan untouched, 1px #12161E outline
        let mut src = RgbaImage::new(16, 16);
        for p in src.pixels_mut() {
            *p = Rgba([0, 255, 0, 255]); // Pure chromakey background
        }
        // Body with magenta team trim, ATC cyan core, and olive-green despill edge
        src.put_pixel(8, 8, Rgba([255, 0, 255, 255]));
        src.put_pixel(9, 8, Rgba([0x38, 0xBD, 0xF8, 255]));
        src.put_pixel(8, 9, Rgba([80, 140, 80, 200]));

        let out =
            process_pixelforge_2d_sprite(&src, None, SpriteBackgroundMode::ChromakeyGreen, 192)
                .expect("process chromakey sprite");

        // Chromakey background stripped, adjacent pixel gets #12161E outline
        let p_bg = (2 * 16 + 2) * 4;
        assert_eq!(out.diffuse_rgba[p_bg + 3], 0);

        let p_outline = (8 * 16 + 7) * 4;
        assert_eq!(
            &out.diffuse_rgba[p_outline..p_outline + 4],
            &[0x12, 0x16, 0x1E, 0xFF]
        );
        assert_eq!(&out.mask_rgba[p_outline..p_outline + 4], &[0, 0, 0, 255]);

        // #FF00FF -> Mask.R = 255 & neutral grayscale Diffuse (R == G == B)
        let p_mag = (8 * 16 + 8) * 4;
        assert_eq!(out.mask_rgba[p_mag], 255);
        assert_eq!(out.diffuse_rgba[p_mag], out.diffuse_rgba[p_mag + 1]);
        assert_eq!(out.diffuse_rgba[p_mag + 1], out.diffuse_rgba[p_mag + 2]);

        // #38BDF8 ATC cyan untouched in Diffuse & Mask.R == 0 (Mask.G emissive!)
        let p_cyan = (8 * 16 + 9) * 4;
        assert_eq!(&out.diffuse_rgba[p_cyan..p_cyan + 3], &[0x38, 0xBD, 0xF8]);
        assert_eq!(out.mask_rgba[p_cyan], 0);
        assert!(out.mask_rgba[p_cyan + 1] > 0);

        // (8, 9) green fringe [80, 140, 80, 200] despilled (G clamped to 80) & alpha hardened to 255
        let p_despill = (9 * 16 + 8) * 4;
        assert_eq!(
            &out.diffuse_rgba[p_despill..p_despill + 4],
            &[80, 80, 80, 255]
        );

        // Test 2: HFS #FFFFFF background preserves #556144 olive and #C2B280 sand
        let mut hfs_src = RgbaImage::new(8, 8);
        for p in hfs_src.pixels_mut() {
            *p = Rgba([255, 255, 255, 255]);
        }
        hfs_src.put_pixel(4, 4, Rgba([0x55, 0x61, 0x44, 255]));
        hfs_src.put_pixel(4, 5, Rgba([0xC2, 0xB2, 0x80, 255]));

        let hfs_out = process_pixelforge_2d_sprite(
            &hfs_src,
            Some((16, 16)),
            SpriteBackgroundMode::WhiteHfs,
            192,
        )
        .expect("process HFS white bg sprite");
        assert_eq!((hfs_out.width, hfs_out.height), (16, 16));
        let p_olive = (8 * 16 + 8) * 4;
        assert_eq!(
            &hfs_out.diffuse_rgba[p_olive..p_olive + 4],
            &[0x55, 0x61, 0x44, 255]
        );
        let p_sand = (10 * 16 + 8) * 4;
        assert_eq!(
            &hfs_out.diffuse_rgba[p_sand..p_sand + 4],
            &[0xC2, 0xB2, 0x80, 255]
        );
    }

    #[test]
    fn vfx_ingest_dual_buffer_and_aseprite_pixelfx_and_rejects_sw_budget_overflow() {
        let tmp = std::env::temp_dir().join("ih_vfx_ingest_test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).expect("mkdir");

        // 1. Dual-buffer sheet: 6 frames of 64x64 at 30fps (step-decimates to 2 frames) + 1 empty frame skipped
        let mut color_sheet = RgbaImage::new(64 * 6, 64);
        let mut light_sheet = RgbaImage::new(64 * 6, 64);
        for f in 0..6_u32 {
            if f == 3 {
                continue; // all-zero frame skipped
            }
            for y in 20..44 {
                for x in (f * 64 + 20)..(f * 64 + 44) {
                    color_sheet.put_pixel(x, y, Rgba([180, 90, 40, 220]));
                    light_sheet.put_pixel(x, y, Rgba([255, 220, 140, 255]));
                }
            }
            // Paint border pixel on light_sheet to verify 8px edge_fade zeroes boundary
            light_sheet.put_pixel(f * 64, 0, Rgba([255, 255, 255, 255]));
        }
        color_sheet
            .save(tmp.join("test_blast_color.png"))
            .expect("save color");
        light_sheet
            .save(tmp.join("test_blast_light.png"))
            .expect("save light");
        fs::write(
            tmp.join("test_blast.json"),
            r#"{"category":"explosions","faction_palette":"vid","fps":30,"frame_width":64,"frame_height":64,"actor":false}"#,
        )
        .expect("write meta");

        // 2. Stock `./pfx sheets` Aseprite JSON meta.pixelfx
        let mut pfx_sheet = RgbaImage::new(32 * 4, 32);
        for f in 0..4_u32 {
            pfx_sheet.put_pixel(f * 32 + 16, 16, Rgba([240, 240, 255, 255]));
            pfx_sheet.put_pixel(f * 32 + 15, 16, Rgba([100, 120, 140, 200]));
        }
        pfx_sheet
            .save(tmp.join("spark_burst.png"))
            .expect("save pfx");
        fs::write(
            tmp.join("spark_burst.json"),
            r#"{"frames":{},"meta":{"pixelfx":{"category":"impacts","actor":false,"bare":true},"frame_width":32,"frame_height":32,"fps":30}}"#,
        )
        .expect("write aseprite meta");

        let ingested = ingest_vfx_sheets_dir(&tmp).expect("ingest valid dual-buffer & pfx sheets");
        assert!(ingested.len() >= 3);
        let baked = bake_vfx_clips_into_atlas(&ingested, &OklabPaletteSet::default())
            .expect("bake ingested clips");
        assert!(baked.clips.contains_key("test_blast_light"));
        assert!(baked.clips.contains_key("test_blast_color"));
        // Corner pixel (0,0) of test_blast_light frame must be faded to alpha==0 by 8px edge_fade
        let light_entry = baked.entries[baked.clips["test_blast_light"].base_frame_idx as usize];
        let ax = light_entry.atlas_x_px as usize;
        let ay = light_entry.atlas_y_px as usize;
        let corner_off = (ay * (baked.atlas_width as usize) + ax) * 4;
        assert_eq!(baked.atlas_rgba[corner_off + 3], 0);

        // 3. Negative probe: > 30 192x192 Superweapon frames fails SuperweaponFrameBudgetExceeded
        let big_frames = vec![RgbaImage::from_pixel(192, 192, Rgba([200, 200, 200, 255])); 31];
        let overflow_clip = vec![IngestedVfxClip {
            clip_id: "solaris_orbital_lance".to_string(),
            category: "scifi".to_string(),
            buffer_kind: VfxBufferKind::Light,
            faction_palette: FactionVfxPalette::Atc,
            source_fps: 10,
            ticks_per_frame: 2,
            frames: big_frames,
        }];
        assert!(matches!(
            bake_vfx_clips_into_atlas(&overflow_clip, &OklabPaletteSet::default()),
            Err(VfxBakeError::SuperweaponFrameBudgetExceeded { .. })
        ));

        let _ = fs::remove_dir_all(&tmp);
    }
}
