use godot::classes::mesh::{ArrayType, PrimitiveType};
use godot::classes::multi_mesh::TransformFormat;
use godot::classes::{ArrayMesh, Material, MultiMesh, MultiMeshInstance3D, Node3D};
use godot::prelude::*;

/// Mirror/4v4-safe pre-allocated `MultiMesh` instance capacities (`AGENTS.md` §4 & `SPEC.md` §3.1).
pub const CAP_UNITS_HULL: i32 = 2_048;
pub const CAP_UNITS_TURRET: i32 = 600;
pub const CAP_BUILDINGS: i32 = 256;
pub const CAP_BUILDINGS_TURRET: i32 = 128;
pub const CAP_NAVAL: i32 = 256;
pub const CAP_NAVAL_TURRET: i32 = 128;
pub const CAP_NEUTRAL_PROPS: i32 = 384;
pub const CAP_PROJECTILES: i32 = 384;

/// Tactical ground overlay `MultiMesh` capacities (instanced ground pools, zero mid-match realloc).
pub const CAP_SELECTION_RINGS: i32 = 512;
pub const CAP_WAYPOINT_SEGMENTS: i32 = 256;
pub const CAP_RALLY_SEGMENTS: i32 = 32;
pub const CAP_CONFIRMATION_LINES: i32 = 64;
pub const CAP_FORMATION_MARKERS: i32 = 64;

/// 3-Bucket VFX Flipbook, Instanced Ribbons, Battlefield Scars, Turret Pop-Off & Night Headlights (`M09b`).
pub const CAP_VFX_ADDITIVE: i32 = 512;
pub const CAP_VFX_ALPHA_COSMETIC: i32 = 512;
pub const CAP_VFX_PERSISTENT_ZONES: i32 = 128;
pub const CAP_VFX_RIBBONS: i32 = 512;
pub const CAP_VFX_SCORCH_DECALS: i32 = 128;
pub const CAP_VFX_TANK_TREADS: i32 = 256;
pub const CAP_VFX_WATER_WAKES: i32 = 128;
pub const CAP_VFX_TURRET_POPOFF: i32 = 128;
pub const CAP_VFX_NIGHT_HEADLIGHTS: i32 = 256;

/// `2048x2` lossless `FORMAT_RGBA8` `FrameRect LUT` byte size (`2048 * 2 * 4 = 16,384 B = 16 KiB`).
pub const FRAME_RECT_LUT_BYTES: u64 = 16_384;

/// Exact compressed `vfx_flipbook_atlas` (`1 B/px` `ASTC 4x4 + ETC2` / `S3TC/BPTC`) + `16 KiB` LUT VRAM bytes.
pub const fn vfx_flipbook_vram_bytes(logical_w: u32, logical_h: u32) -> u64 {
    (logical_w as u64) * (logical_h as u64) + FRAME_RECT_LUT_BYTES
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum FactionVisualSlot {
    Atc = 0,
    Vid = 1,
    Hfs = 2,
}

impl FactionVisualSlot {
    pub const ALL: [Self; 3] = [Self::Atc, Self::Vid, Self::Hfs];

    pub const fn code(self) -> &'static str {
        match self {
            Self::Atc => "atc",
            Self::Vid => "vid",
            Self::Hfs => "hfs",
        }
    }

    pub fn from_id_prefix(id: &str) -> Option<Self> {
        if id.starts_with("atc_") || id == "atc" {
            Some(Self::Atc)
        } else if id.starts_with("vid_") || id == "vid" {
            Some(Self::Vid)
        } else if id.starts_with("hfs_") || id == "hfs" {
            Some(Self::Hfs)
        } else {
            None
        }
    }
}

/// Exact `10` logical Shelf-Packed entity atlases (`SPEC.md` §3.1).
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum LogicalAtlasId {
    AtcUnits = 0,
    AtcBuildings = 1,
    AtcNaval = 2,
    VidUnits = 3,
    VidBuildings = 4,
    VidNaval = 5,
    HfsUnits = 6,
    HfsBuildings = 7,
    HfsNaval = 8,
    NeutralProps = 9,
}

impl LogicalAtlasId {
    pub const ALL: [Self; 10] = [
        Self::AtcUnits,
        Self::AtcBuildings,
        Self::AtcNaval,
        Self::VidUnits,
        Self::VidBuildings,
        Self::VidNaval,
        Self::HfsUnits,
        Self::HfsBuildings,
        Self::HfsNaval,
        Self::NeutralProps,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::AtcUnits => "atc_units_atlas",
            Self::AtcBuildings => "atc_buildings_atlas",
            Self::AtcNaval => "atc_naval_atlas",
            Self::VidUnits => "vid_units_atlas",
            Self::VidBuildings => "vid_buildings_atlas",
            Self::VidNaval => "vid_naval_atlas",
            Self::HfsUnits => "hfs_units_atlas",
            Self::HfsBuildings => "hfs_buildings_atlas",
            Self::HfsNaval => "hfs_naval_atlas",
            Self::NeutralProps => "map_neutral_props_atlas",
        }
    }

    pub const fn dimensions_px(self) -> (u32, u32) {
        match self {
            Self::AtcUnits | Self::VidUnits | Self::HfsUnits => (2_048, 2_048),
            Self::AtcBuildings
            | Self::VidBuildings
            | Self::HfsBuildings
            | Self::AtcNaval
            | Self::VidNaval
            | Self::HfsNaval
            | Self::NeutralProps => (2_048, 1_024),
        }
    }

    /// Exact compressed + lossless Mask + LUT VRAM footprint (`6 B/px + 16 KiB` LUT, `mipmaps=false`).
    pub const fn exact_vram_bytes(self) -> u64 {
        let (w, h) = self.dimensions_px();
        let px = (w as u64) * (h as u64);
        // Diffuse (1 B/px ASTC/ETC2/BPTC) + Normal (1 B/px) + Lossless RGBA8 Mask (4 B/px) = 6 B/px.
        px * 6 + FRAME_RECT_LUT_BYTES
    }

    pub const fn faction(self) -> Option<FactionVisualSlot> {
        match self {
            Self::AtcUnits | Self::AtcBuildings | Self::AtcNaval => Some(FactionVisualSlot::Atc),
            Self::VidUnits | Self::VidBuildings | Self::VidNaval => Some(FactionVisualSlot::Vid),
            Self::HfsUnits | Self::HfsBuildings | Self::HfsNaval => Some(FactionVisualSlot::Hfs),
            Self::NeutralProps => None,
        }
    }

    pub const fn is_naval(self) -> bool {
        matches!(self, Self::AtcNaval | Self::VidNaval | Self::HfsNaval)
    }

    pub const fn units_for_faction(f: FactionVisualSlot) -> Self {
        match f {
            FactionVisualSlot::Atc => Self::AtcUnits,
            FactionVisualSlot::Vid => Self::VidUnits,
            FactionVisualSlot::Hfs => Self::HfsUnits,
        }
    }

    pub const fn buildings_for_faction(f: FactionVisualSlot) -> Self {
        match f {
            FactionVisualSlot::Atc => Self::AtcBuildings,
            FactionVisualSlot::Vid => Self::VidBuildings,
            FactionVisualSlot::Hfs => Self::HfsBuildings,
        }
    }

    pub const fn naval_for_faction(f: FactionVisualSlot) -> Self {
        match f {
            FactionVisualSlot::Atc => Self::AtcNaval,
            FactionVisualSlot::Vid => Self::VidNaval,
            FactionVisualSlot::Hfs => Self::HfsNaval,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MultiMeshBucketKey {
    UnitsHull(FactionVisualSlot),
    UnitsTurret(FactionVisualSlot),
    BuildingsBody(FactionVisualSlot),
    BuildingsTurret(FactionVisualSlot),
    NavalHull(FactionVisualSlot),
    NavalTurret(FactionVisualSlot),
    NeutralProps,
    Projectiles,
    OverlaySelectionRings,
    OverlayWaypointSegments,
    OverlayRallySegments,
    OverlayConfirmationLines,
    OverlayFormationMarkers,
    VfxAdditive,
    VfxAlphaCosmetic,
    VfxPersistentZones,
    VfxRibbons,
    VfxScorchDecals,
    VfxTankTreads,
    VfxWaterWakes,
    VfxTurretPopOff,
    VfxNightHeadlights,
}

impl MultiMeshBucketKey {
    pub fn label(self) -> String {
        match self {
            Self::UnitsHull(f) => format!("{}_units_hull", f.code()),
            Self::UnitsTurret(f) => format!("{}_units_turret", f.code()),
            Self::BuildingsBody(f) => format!("{}_buildings_body", f.code()),
            Self::BuildingsTurret(f) => format!("{}_buildings_turret", f.code()),
            Self::NavalHull(f) => format!("{}_naval_hull", f.code()),
            Self::NavalTurret(f) => format!("{}_naval_turret", f.code()),
            Self::NeutralProps => "map_neutral_props".to_string(),
            Self::Projectiles => "projectiles_384".to_string(),
            Self::OverlaySelectionRings => "overlay_selection_rings".to_string(),
            Self::OverlayWaypointSegments => "overlay_waypoint_segments".to_string(),
            Self::OverlayRallySegments => "overlay_rally_segments".to_string(),
            Self::OverlayConfirmationLines => "overlay_confirmation_lines".to_string(),
            Self::OverlayFormationMarkers => "overlay_formation_markers".to_string(),
            Self::VfxAdditive => "vfx_additive_512".to_string(),
            Self::VfxAlphaCosmetic => "vfx_alpha_cosmetic_512".to_string(),
            Self::VfxPersistentZones => "vfx_persistent_zones_128".to_string(),
            Self::VfxRibbons => "vfx_ribbons_512".to_string(),
            Self::VfxScorchDecals => "vfx_scorch_decals_128".to_string(),
            Self::VfxTankTreads => "vfx_tank_treads_256".to_string(),
            Self::VfxWaterWakes => "vfx_water_wakes_128".to_string(),
            Self::VfxTurretPopOff => "vfx_turret_popoff_128".to_string(),
            Self::VfxNightHeadlights => "vfx_night_headlights_256".to_string(),
        }
    }

    pub const fn capacity(self) -> i32 {
        match self {
            Self::UnitsHull(_) => CAP_UNITS_HULL,
            Self::UnitsTurret(_) => CAP_UNITS_TURRET,
            Self::BuildingsBody(_) => CAP_BUILDINGS,
            Self::BuildingsTurret(_) => CAP_BUILDINGS_TURRET,
            Self::NavalHull(_) => CAP_NAVAL,
            Self::NavalTurret(_) => CAP_NAVAL_TURRET,
            Self::NeutralProps => CAP_NEUTRAL_PROPS,
            Self::Projectiles => CAP_PROJECTILES,
            Self::OverlaySelectionRings => CAP_SELECTION_RINGS,
            Self::OverlayWaypointSegments => CAP_WAYPOINT_SEGMENTS,
            Self::OverlayRallySegments => CAP_RALLY_SEGMENTS,
            Self::OverlayConfirmationLines => CAP_CONFIRMATION_LINES,
            Self::OverlayFormationMarkers => CAP_FORMATION_MARKERS,
            Self::VfxAdditive => CAP_VFX_ADDITIVE,
            Self::VfxAlphaCosmetic => CAP_VFX_ALPHA_COSMETIC,
            Self::VfxPersistentZones => CAP_VFX_PERSISTENT_ZONES,
            Self::VfxRibbons => CAP_VFX_RIBBONS,
            Self::VfxScorchDecals => CAP_VFX_SCORCH_DECALS,
            Self::VfxTankTreads => CAP_VFX_TANK_TREADS,
            Self::VfxWaterWakes => CAP_VFX_WATER_WAKES,
            Self::VfxTurretPopOff => CAP_VFX_TURRET_POPOFF,
            Self::VfxNightHeadlights => CAP_VFX_NIGHT_HEADLIGHTS,
        }
    }

    pub const fn pass_bias_m(self) -> f32 {
        match self {
            Self::UnitsHull(_)
            | Self::BuildingsBody(_)
            | Self::NavalHull(_)
            | Self::NeutralProps => 0.0,
            Self::UnitsTurret(_) | Self::BuildingsTurret(_) | Self::NavalTurret(_) => 0.04,
            Self::VfxPersistentZones => 0.05,
            Self::Projectiles | Self::VfxAlphaCosmetic => 0.06,
            Self::VfxTurretPopOff => 0.07,
            Self::OverlaySelectionRings
            | Self::OverlayWaypointSegments
            | Self::OverlayRallySegments
            | Self::OverlayConfirmationLines
            | Self::OverlayFormationMarkers
            | Self::VfxAdditive => 0.08,
            Self::VfxRibbons
            | Self::VfxScorchDecals
            | Self::VfxTankTreads
            | Self::VfxWaterWakes
            | Self::VfxNightHeadlights => 0.0,
        }
    }
}

/// Pure-Rust Match-Scoped + Map-Scoped atlas and `MultiMesh` allocation plan (`SPEC.md` §3.1).
/// Proves in `cargo test` that:
/// - `1v1` skips the unused 3rd faction (`84.08 MiB` dry, `108.11 MiB` naval),
/// - dry maps skip `*_naval_atlas`,
/// - worst-case all `10` entity atlases = `156.16 MiB` (`163,741,696` bytes).
#[derive(Clone, Debug)]
pub struct MatchAtlasLoadPlan {
    pub active_factions_mask: u8,
    pub has_naval_water: bool,
    pub atlas_loaded: [bool; 10],
}

impl MatchAtlasLoadPlan {
    pub fn new(active_factions: &[FactionVisualSlot], has_naval_water: bool) -> Self {
        let mut mask: u8 = 0;
        for &f in active_factions {
            mask |= 1 << (f as u8);
        }
        if mask == 0 {
            mask = (1 << (FactionVisualSlot::Atc as u8)) | (1 << (FactionVisualSlot::Vid as u8));
        }

        let mut atlas_loaded = [false; 10];
        for atlas in LogicalAtlasId::ALL {
            let load = match atlas.faction() {
                None => true, // NeutralProps always loaded
                Some(f) => {
                    let faction_active = (mask & (1 << (f as u8))) != 0;
                    faction_active && (!atlas.is_naval() || has_naval_water)
                }
            };
            atlas_loaded[atlas as usize] = load;
        }

        Self {
            active_factions_mask: mask,
            has_naval_water,
            atlas_loaded,
        }
    }

    pub const fn is_atlas_loaded(&self, atlas: LogicalAtlasId) -> bool {
        self.atlas_loaded[atlas as usize]
    }

    pub const fn is_faction_active(&self, faction: FactionVisualSlot) -> bool {
        (self.active_factions_mask & (1 << (faction as u8))) != 0
    }

    pub fn loaded_atlas_count(&self) -> u32 {
        self.atlas_loaded.iter().filter(|&&b| b).count() as u32
    }

    pub fn total_entity_atlas_vram_bytes(&self) -> u64 {
        let mut sum: u64 = 0;
        for atlas in LogicalAtlasId::ALL {
            if self.atlas_loaded[atlas as usize] {
                sum += atlas.exact_vram_bytes();
            }
        }
        sum
    }

    pub fn total_entity_atlas_vram_mib(&self) -> f64 {
        (self.total_entity_atlas_vram_bytes() as f64) / (1_048_576.0_f64)
    }

    pub fn should_allocate_bucket(&self, key: MultiMeshBucketKey) -> bool {
        match key {
            MultiMeshBucketKey::UnitsHull(f)
            | MultiMeshBucketKey::UnitsTurret(f)
            | MultiMeshBucketKey::BuildingsBody(f)
            | MultiMeshBucketKey::BuildingsTurret(f) => self.is_faction_active(f),
            MultiMeshBucketKey::NavalHull(f) | MultiMeshBucketKey::NavalTurret(f) => {
                self.is_faction_active(f) && self.has_naval_water
            }
            MultiMeshBucketKey::NeutralProps
            | MultiMeshBucketKey::Projectiles
            | MultiMeshBucketKey::OverlaySelectionRings
            | MultiMeshBucketKey::OverlayWaypointSegments
            | MultiMeshBucketKey::OverlayRallySegments
            | MultiMeshBucketKey::OverlayConfirmationLines
            | MultiMeshBucketKey::OverlayFormationMarkers
            | MultiMeshBucketKey::VfxAdditive
            | MultiMeshBucketKey::VfxAlphaCosmetic
            | MultiMeshBucketKey::VfxPersistentZones
            | MultiMeshBucketKey::VfxRibbons
            | MultiMeshBucketKey::VfxScorchDecals
            | MultiMeshBucketKey::VfxTankTreads
            | MultiMeshBucketKey::VfxWaterWakes
            | MultiMeshBucketKey::VfxTurretPopOff
            | MultiMeshBucketKey::VfxNightHeadlights => true,
        }
    }
}

/// Builds the normative horizontally split `2`-row (`6`-vertex, `4`-triangle) sprite `ArrayMesh` (`SPEC.md` §3.1):
/// - Row 0 (`UV.y = 0.0`): Top edge of sprite (`y_local_m > 0.0`, rises vertically at `tan(30 deg)` in `Δz_view`)
/// - Row 1 (`UV.y = 0.5`): Ground-contact pivot seam (`y_local_m == 0.0`, anchored at entity center `[0, 0, 0]`)
/// - Row 2 (`UV.y = 1.0`): Bottom apron edge (`y_local_m < 0.0`, hugs flat ground at `cot(30 deg)` in `Δz_view`)
pub fn build_bent_2row_sprite_mesh() -> Gd<ArrayMesh> {
    let mut mesh = ArrayMesh::new_gd();

    let positions = PackedVector3Array::from(&[
        Vector3::new(-0.5, 1.0, 0.0),  // 0: top-left
        Vector3::new(0.5, 1.0, 0.0),   // 1: top-right
        Vector3::new(-0.5, 0.0, 0.0),  // 2: middle seam-left (y_local_m == 0 pivot!)
        Vector3::new(0.5, 0.0, 0.0),   // 3: middle seam-right (y_local_m == 0 pivot!)
        Vector3::new(-0.5, -1.0, 0.0), // 4: bottom-left
        Vector3::new(0.5, -1.0, 0.0),  // 5: bottom-right
    ]);
    let normals = PackedVector3Array::from(&[Vector3::new(0.0, 0.0, 1.0); 6]);
    let uvs = PackedVector2Array::from(&[
        Vector2::new(0.0, 0.0),
        Vector2::new(1.0, 0.0),
        Vector2::new(0.0, 0.5),
        Vector2::new(1.0, 0.5),
        Vector2::new(0.0, 1.0),
        Vector2::new(1.0, 1.0),
    ]);
    // Counter-clockwise front-facing winding in Godot right-handed coordinates (+Z normal):
    let indices = PackedInt32Array::from(&[0, 2, 1, 1, 2, 3, 2, 4, 3, 3, 4, 5]);

    let mut arrays = VarArray::new();
    arrays.resize(
        ArrayType::MAX.ord() as usize,
        &godot::builtin::Variant::nil(),
    );
    arrays.set(ArrayType::VERTEX.ord() as usize, &positions.to_variant());
    arrays.set(ArrayType::NORMAL.ord() as usize, &normals.to_variant());
    arrays.set(ArrayType::TEX_UV.ord() as usize, &uvs.to_variant());
    arrays.set(ArrayType::INDEX.ord() as usize, &indices.to_variant());

    mesh.add_surface_from_arrays(PrimitiveType::TRIANGLES, &arrays);
    mesh
}

/// Builds a horizontal `XZ` ground quad (`[-0.5..+0.5]` in `X` and `Z`, `+Y` normal) for selection rings,
/// waypoint/rally segments, formation slot markers, and `1.0s` fading command confirmation lines.
pub fn build_ground_overlay_quad_mesh() -> Gd<ArrayMesh> {
    let mut mesh = ArrayMesh::new_gd();
    let positions = PackedVector3Array::from(&[
        Vector3::new(-0.5, 0.03, -0.5),
        Vector3::new(0.5, 0.03, -0.5),
        Vector3::new(-0.5, 0.03, 0.5),
        Vector3::new(0.5, 0.03, 0.5),
    ]);
    let normals = PackedVector3Array::from(&[Vector3::new(0.0, 1.0, 0.0); 4]);
    let uvs = PackedVector2Array::from(&[
        Vector2::new(0.0, 0.0),
        Vector2::new(1.0, 0.0),
        Vector2::new(0.0, 1.0),
        Vector2::new(1.0, 1.0),
    ]);
    let indices = PackedInt32Array::from(&[0, 2, 1, 1, 2, 3]);

    let mut arrays = VarArray::new();
    arrays.resize(
        ArrayType::MAX.ord() as usize,
        &godot::builtin::Variant::nil(),
    );
    arrays.set(ArrayType::VERTEX.ord() as usize, &positions.to_variant());
    arrays.set(ArrayType::NORMAL.ord() as usize, &normals.to_variant());
    arrays.set(ArrayType::TEX_UV.ord() as usize, &uvs.to_variant());
    arrays.set(ArrayType::INDEX.ord() as usize, &indices.to_variant());

    mesh.add_surface_from_arrays(PrimitiveType::TRIANGLES, &arrays);
    mesh
}

/// Builds a unit `XZ` quad centered at `[0, 0, 0]` (`[-0.5..+0.5]` in `X` and `Z`, `Y = 0`)
/// for instanced pixel ribbons, scorch/crater decals, tank treads, water wakes, and night headlight cones.
pub fn build_unit_quad_xz_mesh() -> Gd<ArrayMesh> {
    let mut mesh = ArrayMesh::new_gd();
    let positions = PackedVector3Array::from(&[
        Vector3::new(-0.5, 0.0, -0.5),
        Vector3::new(0.5, 0.0, -0.5),
        Vector3::new(-0.5, 0.0, 0.5),
        Vector3::new(0.5, 0.0, 0.5),
    ]);
    let normals = PackedVector3Array::from(&[Vector3::new(0.0, 1.0, 0.0); 4]);
    let uvs = PackedVector2Array::from(&[
        Vector2::new(0.0, 0.0),
        Vector2::new(1.0, 0.0),
        Vector2::new(0.0, 1.0),
        Vector2::new(1.0, 1.0),
    ]);
    let indices = PackedInt32Array::from(&[0, 2, 1, 1, 2, 3]);

    let mut arrays = VarArray::new();
    arrays.resize(
        ArrayType::MAX.ord() as usize,
        &godot::builtin::Variant::nil(),
    );
    arrays.set(ArrayType::VERTEX.ord() as usize, &positions.to_variant());
    arrays.set(ArrayType::NORMAL.ord() as usize, &normals.to_variant());
    arrays.set(ArrayType::TEX_UV.ord() as usize, &uvs.to_variant());
    arrays.set(ArrayType::INDEX.ord() as usize, &indices.to_variant());

    mesh.add_surface_from_arrays(PrimitiveType::TRIANGLES, &arrays);
    mesh
}

pub struct AllocatedPoolBucket {
    pub key: MultiMeshBucketKey,
    pub allocated_capacity: i32,
    pub visible_count: i32,
    pub loaded_in_vram: bool,
    pub multimesh: Option<Gd<MultiMesh>>,
    pub instance_node: Option<Gd<MultiMeshInstance3D>>,
}

impl AllocatedPoolBucket {
    pub fn begin_frame(&mut self) {
        self.visible_count = 0;
    }

    pub fn push_instance(
        &mut self,
        xform: Transform3D,
        color: Color,
        custom_fp16_safe: Color,
    ) -> bool {
        if !self.loaded_in_vram || self.visible_count >= self.allocated_capacity {
            return false;
        }
        let idx = self.visible_count;
        if let Some(mm) = self.multimesh.as_mut() {
            mm.set_instance_transform(idx, xform);
            mm.set_instance_color(idx, color);
            mm.set_instance_custom_data(idx, custom_fp16_safe);
        }
        self.visible_count += 1;
        true
    }

    pub fn finalize_frame(&mut self) {
        if !self.loaded_in_vram {
            return;
        }
        let count = self.visible_count;
        if let Some(mm) = self.multimesh.as_mut() {
            mm.set_visible_instance_count(count);
        }
        if let Some(node) = self.instance_node.as_mut() {
            node.set_visible(count > 0);
        }
    }

    pub fn set_material_override(&mut self, mat: &Gd<Material>) {
        if let Some(node) = self.instance_node.as_mut() {
            node.set_material_override(mat);
        }
    }
}

pub struct MultiMeshPoolManager {
    pub plan: MatchAtlasLoadPlan,
    pub buckets: Vec<AllocatedPoolBucket>,
}

impl MultiMeshPoolManager {
    pub fn all_canonical_keys() -> Vec<MultiMeshBucketKey> {
        let mut keys = Vec::with_capacity(32);
        for f in FactionVisualSlot::ALL {
            keys.push(MultiMeshBucketKey::UnitsHull(f));
            keys.push(MultiMeshBucketKey::UnitsTurret(f));
            keys.push(MultiMeshBucketKey::BuildingsBody(f));
            keys.push(MultiMeshBucketKey::BuildingsTurret(f));
            keys.push(MultiMeshBucketKey::NavalHull(f));
            keys.push(MultiMeshBucketKey::NavalTurret(f));
        }
        keys.push(MultiMeshBucketKey::NeutralProps);
        keys.push(MultiMeshBucketKey::Projectiles);
        keys.push(MultiMeshBucketKey::OverlaySelectionRings);
        keys.push(MultiMeshBucketKey::OverlayWaypointSegments);
        keys.push(MultiMeshBucketKey::OverlayRallySegments);
        keys.push(MultiMeshBucketKey::OverlayConfirmationLines);
        keys.push(MultiMeshBucketKey::OverlayFormationMarkers);
        keys.push(MultiMeshBucketKey::VfxAdditive);
        keys.push(MultiMeshBucketKey::VfxAlphaCosmetic);
        keys.push(MultiMeshBucketKey::VfxPersistentZones);
        keys.push(MultiMeshBucketKey::VfxRibbons);
        keys.push(MultiMeshBucketKey::VfxScorchDecals);
        keys.push(MultiMeshBucketKey::VfxTankTreads);
        keys.push(MultiMeshBucketKey::VfxWaterWakes);
        keys.push(MultiMeshBucketKey::VfxTurretPopOff);
        keys.push(MultiMeshBucketKey::VfxNightHeadlights);
        keys
    }

    /// Pre-allocates all active Match-Scoped & Map-Scoped `MultiMesh` pools ONCE at match load.
    /// Zero `set_instance_count` or `multimesh_allocate_data` calls ever occur mid-match!
    pub fn allocate_for_match(plan: MatchAtlasLoadPlan, mut parent_3d: Gd<Node3D>) -> Self {
        let sprite_mesh = build_bent_2row_sprite_mesh();
        let overlay_mesh = build_ground_overlay_quad_mesh();
        let unit_quad_xz_mesh = build_unit_quad_xz_mesh();

        let keys = Self::all_canonical_keys();
        let mut buckets = Vec::with_capacity(keys.len());

        for key in keys {
            let cap = key.capacity();
            let should_load = plan.should_allocate_bucket(key);
            if !should_load {
                buckets.push(AllocatedPoolBucket {
                    key,
                    allocated_capacity: 0,
                    visible_count: 0,
                    loaded_in_vram: false,
                    multimesh: None,
                    instance_node: None,
                });
                continue;
            }

            let mut mm = MultiMesh::new_gd();
            mm.set_transform_format(TransformFormat::TRANSFORM_3D);
            mm.set_use_colors(true);
            mm.set_use_custom_data(true);

            let is_overlay = matches!(
                key,
                MultiMeshBucketKey::OverlaySelectionRings
                    | MultiMeshBucketKey::OverlayWaypointSegments
                    | MultiMeshBucketKey::OverlayRallySegments
                    | MultiMeshBucketKey::OverlayConfirmationLines
                    | MultiMeshBucketKey::OverlayFormationMarkers
            );
            let is_vfx_quad = matches!(
                key,
                MultiMeshBucketKey::VfxRibbons
                    | MultiMeshBucketKey::VfxScorchDecals
                    | MultiMeshBucketKey::VfxTankTreads
                    | MultiMeshBucketKey::VfxWaterWakes
                    | MultiMeshBucketKey::VfxNightHeadlights
            );
            if is_overlay {
                mm.set_mesh(&overlay_mesh);
            } else if is_vfx_quad {
                mm.set_mesh(&unit_quad_xz_mesh);
            } else {
                mm.set_mesh(&sprite_mesh);
            }
            mm.set_instance_count(cap);
            mm.set_visible_instance_count(0);

            let mut mmi = MultiMeshInstance3D::new_alloc();
            mmi.set_name(&key.label());
            mmi.set_multimesh(&mm);
            mmi.set_cast_shadows_setting(
                godot::classes::geometry_instance_3d::ShadowCastingSetting::OFF,
            );
            mmi.set_visible(false);
            parent_3d.add_child(&mmi);

            buckets.push(AllocatedPoolBucket {
                key,
                allocated_capacity: cap,
                visible_count: 0,
                loaded_in_vram: true,
                multimesh: Some(mm),
                instance_node: Some(mmi),
            });
        }

        Self { plan, buckets }
    }

    pub fn new_headless_plan_only(plan: MatchAtlasLoadPlan) -> Self {
        let keys = Self::all_canonical_keys();
        let buckets = keys
            .into_iter()
            .map(|key| {
                let loaded = plan.should_allocate_bucket(key);
                AllocatedPoolBucket {
                    key,
                    allocated_capacity: if loaded { key.capacity() } else { 0 },
                    visible_count: 0,
                    loaded_in_vram: loaded,
                    multimesh: None,
                    instance_node: None,
                }
            })
            .collect();
        Self { plan, buckets }
    }

    pub fn begin_all_frames(&mut self) {
        for b in &mut self.buckets {
            b.begin_frame();
        }
    }

    pub fn finalize_all_frames(&mut self) {
        for b in &mut self.buckets {
            b.finalize_frame();
        }
    }

    pub fn bucket_mut(&mut self, key: MultiMeshBucketKey) -> Option<&mut AllocatedPoolBucket> {
        self.buckets.iter_mut().find(|b| b.key == key)
    }

    pub fn bucket(&self, key: MultiMeshBucketKey) -> Option<&AllocatedPoolBucket> {
        self.buckets.iter().find(|b| b.key == key)
    }

    pub fn teardown(&mut self) {
        for b in &mut self.buckets {
            if let Some(node) = b.instance_node.take() {
                if let Some(mut parent) = node.get_parent() {
                    parent.remove_child(&node);
                }
                node.free();
            }
            b.multimesh = None;
            b.loaded_in_vram = false;
            b.visible_count = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_and_map_scoped_vram_matches_spec_exact_mib_budgets() {
        // 1. 1v1 Dry Map (ATC vs VID, no naval): 5 atlases = 84.078125 MiB (~84.08 MiB); HFS & Naval unloaded!
        let plan_1v1_dry =
            MatchAtlasLoadPlan::new(&[FactionVisualSlot::Atc, FactionVisualSlot::Vid], false);
        assert_eq!(plan_1v1_dry.loaded_atlas_count(), 5);
        assert!(!plan_1v1_dry.is_atlas_loaded(LogicalAtlasId::HfsUnits));
        assert!(!plan_1v1_dry.is_atlas_loaded(LogicalAtlasId::AtcNaval));
        assert!(!plan_1v1_dry.is_atlas_loaded(LogicalAtlasId::VidNaval));
        let mib_1v1_dry = plan_1v1_dry.total_entity_atlas_vram_mib();
        assert!(
            (mib_1v1_dry - 84.078_125).abs() < 1e-6,
            "expected 84.08 MiB, got {mib_1v1_dry}"
        );

        // 2. 1v1 Naval Map (ATC vs VID + Naval): 7 atlases = 108.109375 MiB (~108.11 MiB)
        let plan_1v1_naval =
            MatchAtlasLoadPlan::new(&[FactionVisualSlot::Atc, FactionVisualSlot::Vid], true);
        assert_eq!(plan_1v1_naval.loaded_atlas_count(), 7);
        assert!(plan_1v1_naval.is_atlas_loaded(LogicalAtlasId::AtcNaval));
        assert!(!plan_1v1_naval.is_atlas_loaded(LogicalAtlasId::HfsNaval));
        let mib_1v1_naval = plan_1v1_naval.total_entity_atlas_vram_mib();
        assert!(
            (mib_1v1_naval - 108.109_375).abs() < 1e-6,
            "expected 108.11 MiB, got {mib_1v1_naval}"
        );

        // 3. Worst-case 3-Faction Naval FFA/2v2/4v4: all 10 atlases = 156.15625 MiB (~156.16 MiB)
        let plan_all_10 = MatchAtlasLoadPlan::new(
            &[
                FactionVisualSlot::Atc,
                FactionVisualSlot::Vid,
                FactionVisualSlot::Hfs,
            ],
            true,
        );
        assert_eq!(plan_all_10.loaded_atlas_count(), 10);
        let mib_all = plan_all_10.total_entity_atlas_vram_mib();
        assert!(
            (mib_all - 156.156_25).abs() < 1e-6,
            "expected 156.16 MiB, got {mib_all}"
        );

        let vfx_bytes = vfx_flipbook_vram_bytes(2_048, 2_048);
        let combined_mib =
            ((plan_all_10.total_entity_atlas_vram_bytes() + vfx_bytes) as f64) / (1_048_576.0_f64);
        assert!(
            combined_mib <= 160.20,
            "expected combined entity + vfx <= 160.2 MiB, got {combined_mib}"
        );
    }
}
