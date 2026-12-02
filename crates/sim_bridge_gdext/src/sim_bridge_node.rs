use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use core_sim::data::pure_int_json::{PureIntJsonValue, parse_pure_int_json};
use core_sim::{
    ALLOWED_HUD_CONTROL_IDS, AiDifficulty, AiPersonality, AiPlayerConfig, AiWeatherModifiers,
    AltitudeBand, BalanceMatrix, CardinalDir, CommandHeader, CommandOpcode, DecodedPlayerTurnBatch,
    FOW_R8_VISIBLE, FactionRegistry, INVALID_ENTITY_ID, LockstepCommandView, NavDomain,
    OfficialMapBuilder, OfficialMapData, OfficialMapId, ProductionCategory, RenderEntityPacked,
    RenderFrameArena, ScenarioActionKind, ScenarioDefinition, SimAudioEvent, SimWorld,
    SimulationWorld, SocketTables, SplitSubHashes, TILE_SIZE_CM, TilePacked4B,
    apply_official_map_to_world, hud_control_hash_from_str, prototype_hash_id_from_str,
};
#[cfg(not(test))]
use godot::classes::file_access::ModeFlags;
#[cfg(not(test))]
use godot::classes::{FileAccess, ProjectSettings};
use godot::classes::{INode, Node, Node3D};
use godot::prelude::*;

use crate::asset_manifest_loader::AssetManifest;
use crate::coords_and_picking::{
    ArchetypePickProfile, METERS_PER_PIXEL, compute_infantry_128_frame_idx,
    health_bar_billboard_layout, health_bar_billboard_transform, interpolate_entity_pose,
    interpolate_projectile_pose, okabe_ito_team_color, pack_entity_instance_custom_fp16_safe,
    pack_health_bar_custom_fp16_safe, pack_selection_ring_custom_fp16_safe, pick_entity_ortho,
    quantize_direction_index, quantize_strike_jet_bank_state, rotate_local_offset_to_godot_xz,
    selection_ring_transform, sim_cm_to_godot_yup, squad_member_local_offset_m,
};
use crate::multimesh_pools::{
    CAP_VFX_ADDITIVE, CAP_VFX_ALPHA_COSMETIC, CAP_VFX_NIGHT_HEADLIGHTS, CAP_VFX_PERSISTENT_ZONES,
    CAP_VFX_RIBBONS, CAP_VFX_SCORCH_DECALS, CAP_VFX_TANK_TREADS, CAP_VFX_TURRET_POPOFF,
    CAP_VFX_WATER_WAKES, FactionVisualSlot, MatchAtlasLoadPlan, MultiMeshBucketKey,
    MultiMeshPoolManager, vfx_flipbook_vram_bytes,
};
use crate::net::{LocalLoopbackTransport, MatchTransport};
use crate::terrain_chunk_builder::{ELEVATION_TIER_GODOT_Y_M, TerrainChunkManager};
use crate::vfx_renderer::{POOL_OMNI_LIGHTS, VfxEngine};
use crate::visual_material_binder::DynamicFowMaterialBinder;

const BALANCE_JSON: &str = include_str!("../../../data/balance_matrix.json");
const SOCKETS_JSON: &str = include_str!("../../../data/sockets_m02_tables.json");
const MINI_FACTIONS_JSON: &str = include_str!("../../../data/factions/vertical_slice_mini.json");
const ATC_FACTION_JSON: &str = include_str!("../../../data/factions/atc.json");
const VID_FACTION_JSON: &str = include_str!("../../../data/factions/vid.json");
const HFS_FACTION_JSON: &str = include_str!("../../../data/factions/hfs.json");
const NEUTRAL_SUB_JSON: &str = include_str!("../../../data/neutral_and_sub_entities.json");
const GENERAL_POWERS_JSON: &str = include_str!("../../../data/general_powers.json");
const ASSET_MANIFEST_JSON: &str = include_str!("../../../data/asset_manifest.json");
const I18N_EN_JSON: &str = include_str!("../../../data/i18n/en.json");
const I18N_AR_JSON: &str = include_str!("../../../data/i18n/ar.json");

const BUILTIN_SCENARIO_JSONS: &[(&str, &str)] = &[
    (
        "tutorial_00",
        include_str!("../../../data/scenarios/tutorial_00.json"),
    ),
    (
        "camp_atc_01",
        include_str!("../../../data/scenarios/camp_atc_01.json"),
    ),
    (
        "camp_vid_01",
        include_str!("../../../data/scenarios/camp_vid_01.json"),
    ),
    (
        "camp_hfs_01",
        include_str!("../../../data/scenarios/camp_hfs_01.json"),
    ),
    (
        "chal_air_bastion",
        include_str!("../../../data/scenarios/chal_air_bastion.json"),
    ),
    (
        "chal_iron_juggernaut",
        include_str!("../../../data/scenarios/chal_iron_juggernaut.json"),
    ),
    (
        "chal_swarm_frontier",
        include_str!("../../../data/scenarios/chal_swarm_frontier.json"),
    ),
];

#[derive(Clone, Debug)]
pub struct ActiveScenarioObjectiveMeta {
    pub objective_hash_id: u32,
    pub objective_id: String,
    pub title_key: String,
}

#[derive(Clone, Debug)]
pub struct ActiveScenarioMetadata {
    pub scenario_id: String,
    pub category: String,
    pub title_key: String,
    pub briefing_key: String,
    pub map_id: String,
    pub player_faction: String,
    pub objectives_by_hash: BTreeMap<u32, ActiveScenarioObjectiveMeta>,
    pub tac_com_cues_by_hash: BTreeMap<u32, String>,
    pub control_ids_by_hash: BTreeMap<u32, String>,
}

impl ActiveScenarioMetadata {
    fn from_definition(def: &ScenarioDefinition) -> Self {
        let mut objectives_by_hash = BTreeMap::new();
        for obj in &def.objectives {
            let h = prototype_hash_id_from_str(&obj.id);
            objectives_by_hash.insert(
                h,
                ActiveScenarioObjectiveMeta {
                    objective_hash_id: h,
                    objective_id: obj.id.clone(),
                    title_key: obj.title_key.clone(),
                },
            );
        }
        let mut tac_com_cues_by_hash = BTreeMap::new();
        for trig in &def.triggers {
            for act in &trig.actions {
                if act.kind == ScenarioActionKind::PlayTacComCue
                    && let Some(ref cue_key) = act.cue_key
                {
                    tac_com_cues_by_hash
                        .insert(prototype_hash_id_from_str(cue_key), cue_key.clone());
                }
            }
        }
        let mut control_ids_by_hash = BTreeMap::new();
        for &cid in ALLOWED_HUD_CONTROL_IDS {
            let h = hud_control_hash_from_str(cid);
            if h != 0 {
                control_ids_by_hash.insert(h, String::from(cid));
            }
        }
        Self {
            scenario_id: def.scenario_id.clone(),
            category: String::from(def.category.as_str()),
            title_key: def.title_key.clone(),
            briefing_key: def.briefing_key.clone(),
            map_id: def.map_id.clone(),
            player_faction: def.faction_id.clone(),
            objectives_by_hash,
            tac_com_cues_by_hash,
            control_ids_by_hash,
        }
    }
}

pub const SIM_TICK_DT_SEC: f64 = 0.05; // 20 Hz deterministic tick
pub const MAX_CATCH_UP_TICKS_PER_FRAME: u32 = 3;

#[derive(Clone, Debug)]
pub struct ArchetypeVisualEntry {
    pub archetype_id: u16,
    pub prototype_id: String,
    pub prototype_hash_id: u32,
    pub faction: Option<FactionVisualSlot>,
    pub is_structure: bool,
    pub is_naval_only: bool,
    pub is_infantry_or_hero: bool,
    pub is_aircraft: bool,
    pub is_strike_jet: bool,
    pub is_optical_stealth: bool,
    pub has_turret: bool,
    pub hull_directions: u8,
    pub turret_directions: u8,
    pub base_frame_idx: u16,
    pub turret_base_frame_idx: u16,
    pub barrel_droop_frame_idx: u16,
    pub frame_size_px: (u16, u16),
    pub turret_pivot_offset_m: Vector3,
    pub pick_profile: ArchetypePickProfile,
}

#[derive(Copy, Clone, Debug)]
pub struct FadingConfirmationLine {
    pub x0_cm: i32,
    pub y0_cm: i32,
    pub x1_cm: i32,
    pub y1_cm: i32,
    pub order_kind: u8,
    pub remaining_sec: f32,
}

/// Formats `SplitSubHashes` as lossless `16`-char lowercase hex strings (`"0x{:016x}"`),
/// preventing `JSON.parse_string` `f64` `53`-bit truncation (`SPEC.md` §0, §8.2, §8.4).
pub fn format_split_sub_hashes_hex_map(hashes: &SplitSubHashes) -> BTreeMap<&'static str, String> {
    let mut map = BTreeMap::new();
    map.insert("world", format!("0x{:016x}", hashes.world));
    map.insert("entities", format!("0x{:016x}", hashes.entities));
    map.insert("economy", format!("0x{:016x}", hashes.economy));
    map.insert("projectiles", format!("0x{:016x}", hashes.projectiles));
    map.insert("sensors", format!("0x{:016x}", hashes.sensors));
    map.insert("prng", format!("0x{:016x}", hashes.prng));
    map.insert("terrain", format!("0x{:016x}", hashes.terrain));
    map
}

#[derive(GodotClass)]
#[class(base = Node)]
pub struct IronHorizonSimBridge {
    base: Base<Node>,
    pub(crate) sim_world: Option<Box<SimWorld>>,
    pub(crate) faction_registry: FactionRegistry,
    pub(crate) transport: LocalLoopbackTransport,
    pub(crate) prev_frame: RenderFrameArena,
    pub(crate) curr_frame: RenderFrameArena,
    pub(crate) prev_entity_index_by_id: Vec<u16>,
    pub(crate) prev_proj_index_by_id: BTreeMap<u32, u16>,
    pub(crate) archetypes: BTreeMap<u16, ArchetypeVisualEntry>,
    pub(crate) proto_hash_by_name: BTreeMap<String, u32>,
    pub(crate) asset_manifest: Option<AssetManifest>,
    pub(crate) terrain_chunks: TerrainChunkManager,
    pub(crate) multimesh_pools: Option<MultiMeshPoolManager>,
    pub(crate) material_binder: DynamicFowMaterialBinder,
    pub(crate) vfx_engine: VfxEngine,
    pub(crate) recent_audio_events: Vec<SimAudioEvent>,
    pub(crate) world_visual_root: Option<Gd<Node3D>>,
    pub(crate) turn_batches_scratch: [DecodedPlayerTurnBatch; 8],
    pub(crate) local_viewer_slot: u8,
    pub(crate) inspected_entity_id: u32,
    pub(crate) selected_unit_ids: Vec<u32>,
    pub(crate) confirmation_lines: Vec<FadingConfirmationLine>,
    pub(crate) formation_preview_slots_cm: Vec<(i32, i32)>,
    pub(crate) snap_quarter_turn: u8,
    pub(crate) cam_azimuth_cdeg: i16,
    pub(crate) high_contrast_team_colors: bool,
    pub(crate) auto_step_enabled: bool,
    pub(crate) tick_accum_sec: f64,
    pub(crate) render_interp_alpha: f32,
    pub(crate) minimap_terrain_rgba: Vec<u8>,
    pub(crate) loaded_map_id: String,
    pub(crate) loaded_map_hash_sha256: String,
    pub(crate) loaded_preset_id: String,
    pub(crate) loaded_player_count: u8,
    pub(crate) loaded_has_navigable_water: bool,
    pub(crate) loaded_first_spawn_cm: (i32, i32),
    pub(crate) active_scenario_meta: Option<ActiveScenarioMetadata>,
}

#[godot_api]
impl INode for IronHorizonSimBridge {
    fn init(base: Base<Node>) -> Self {
        Self {
            base,
            sim_world: None,
            faction_registry: FactionRegistry::new(),
            transport: LocalLoopbackTransport::new(2, 0),
            prev_frame: RenderFrameArena::new(128, 128),
            curr_frame: RenderFrameArena::new(128, 128),
            prev_entity_index_by_id: vec![u16::MAX; 4_096],
            prev_proj_index_by_id: BTreeMap::new(),
            archetypes: BTreeMap::new(),
            proto_hash_by_name: BTreeMap::new(),
            asset_manifest: None,
            terrain_chunks: TerrainChunkManager::new(),
            multimesh_pools: None,
            material_binder: DynamicFowMaterialBinder::new(),
            vfx_engine: VfxEngine::new(),
            recent_audio_events: Vec::with_capacity(128),
            world_visual_root: None,
            turn_batches_scratch: std::array::from_fn(|_| DecodedPlayerTurnBatch::new()),
            local_viewer_slot: 0,
            inspected_entity_id: INVALID_ENTITY_ID,
            selected_unit_ids: Vec::with_capacity(64),
            confirmation_lines: Vec::with_capacity(64),
            formation_preview_slots_cm: Vec::with_capacity(32),
            snap_quarter_turn: 0,
            cam_azimuth_cdeg: 4_500,
            high_contrast_team_colors: false,
            auto_step_enabled: true,
            tick_accum_sec: 0.0,
            render_interp_alpha: 1.0,
            minimap_terrain_rgba: Vec::new(),
            loaded_map_id: String::new(),
            loaded_map_hash_sha256: String::new(),
            loaded_preset_id: String::new(),
            loaded_player_count: 2,
            loaded_has_navigable_water: false,
            loaded_first_spawn_cm: (4_200, 4_800),
            active_scenario_meta: None,
        }
    }

    fn process(&mut self, delta: f64) {
        let dt_f32 = (delta as f32).clamp(0.0, 0.25);
        self.decay_confirmation_lines(dt_f32);
        if self.sim_world.is_none() {
            return;
        }
        if self.auto_step_enabled {
            self.tick_accum_sec += delta.clamp(0.0, 0.25);
            let mut stepped: u32 = 0;
            while self.tick_accum_sec >= SIM_TICK_DT_SEC && stepped < MAX_CATCH_UP_TICKS_PER_FRAME {
                if stepped == 0 {
                    self.recent_audio_events.clear();
                }
                self.tick_accum_sec -= SIM_TICK_DT_SEC;
                self.advance_single_sim_tick();
                stepped += 1;
            }
            if self.tick_accum_sec >= SIM_TICK_DT_SEC {
                self.tick_accum_sec = 0.0;
            }
            self.render_interp_alpha =
                ((self.tick_accum_sec / SIM_TICK_DT_SEC) as f32).clamp(0.0, 1.0);
        } else {
            self.render_interp_alpha = 1.0;
        }
        self.material_binder.update_frame_uniforms(dt_f32);
        self.sync_visual_frame_with_dt(self.render_interp_alpha, dt_f32);
    }
}

#[godot_api]
impl IronHorizonSimBridge {
    /// Boots the `ATC vs VID` Desktop Vertical Slice (`M03`) at deterministic `seed` on a `(map_w x map_h)` grid.
    #[func]
    pub fn boot_vertical_slice(&mut self, map_w: i32, map_h: i32, seed: i64) -> bool {
        let width = (map_w.clamp(32, 256)) as u16;
        let height = (map_h.clamp(32, 256)) as u16;

        let Ok(balance) = BalanceMatrix::from_json_str(BALANCE_JSON) else {
            return false;
        };
        let Ok(sockets) = SocketTables::from_json_str(SOCKETS_JSON) else {
            return false;
        };
        let mut registry = FactionRegistry::new();
        if registry.load_json_str(MINI_FACTIONS_JSON, true).is_err() {
            return false;
        }

        let mut world = Box::new(SimWorld::new(
            width,
            height,
            seed as u64,
            true,
            balance,
            sockets,
        ));
        if world.register_faction_registry(&registry).is_err() {
            return false;
        }

        // Sculpt deterministic elevation plateau + ramps in center so M03 exercises 24px/tier cliffs & ramps.
        Self::sculpt_vertical_slice_terrain(&mut world, width, height);

        world.set_player_default_airdrop_infantry(
            0,
            prototype_hash_id_from_str("atc_sentinel_squad"),
        );
        world
            .set_player_default_airdrop_infantry(1, prototype_hash_id_from_str("vid_shock_guards"));

        world.economy.configure_player(
            0,
            0,
            5_000,
            prototype_hash_id_from_str("atc_command_hq"),
            prototype_hash_id_from_str("atc_command_mcr"),
        );
        world.economy.configure_player(
            1,
            1,
            5_000,
            prototype_hash_id_from_str("vid_command_hq"),
            prototype_hash_id_from_str("vid_command_mcr"),
        );

        let Ok(manifest) = AssetManifest::from_json_str(ASSET_MANIFEST_JSON) else {
            return false;
        };

        Self::populate_vertical_slice_forces(&mut world, width, height);
        world.refresh_sensors_now();

        self.loaded_first_spawn_cm = (4_200, 4_800);
        self.finalize_world_boot(
            world,
            registry,
            manifest,
            2,
            false,
            String::from("vertical_slice"),
            String::new(),
            String::from("1v1"),
        );
        true
    }

    /// Boots one of the 4 official maps (`data/maps/*.json` or `res://...` or map slug) with
    /// deterministic `seed`, `preset_name` (`"1v1"`, `"2v2"`, `"4v4"`), and optional Adaptive AI opponents.
    /// Supports: (a) Godot `FileAccess::open` for `res://`/`user://` Android APK assets,
    /// (b) host `std::fs::read_to_string`, and (c) direct built-in `OfficialMapBuilder::build` fallback.
    #[func]
    pub fn boot_official_map(
        &mut self,
        map_json_path: GString,
        preset_name: GString,
        seed: i64,
        ai_enabled: bool,
    ) -> bool {
        let raw_path = map_json_path.to_string();
        let Some(map) = Self::resolve_official_map_data(&raw_path) else {
            return false;
        };
        self.boot_official_map_data(map, &preset_name.to_string(), seed as u64, ai_enabled)
    }

    /// Loads an official map directly from raw pure-integer JSON text.
    #[func]
    pub fn load_official_map_from_json(
        &mut self,
        json_text: GString,
        preset_name: GString,
        seed: i64,
        ai_enabled: bool,
    ) -> bool {
        let Ok(map) = OfficialMapData::from_json_str(&json_text.to_string()) else {
            return false;
        };
        self.boot_official_map_data(map, &preset_name.to_string(), seed as u64, ai_enabled)
    }

    /// Returns metadata for all `7` canonical M08 scenarios (100% Android APK compatible via `include_str!`).
    #[func]
    pub fn list_scenarios_metadata(&self) -> VarArray {
        let mut out = VarArray::new();
        for (slug, raw_json) in BUILTIN_SCENARIO_JSONS {
            let Ok(def) = ScenarioDefinition::from_json_str(raw_json) else {
                continue;
            };
            let mut d = VarDictionary::new();
            let sid = GString::from(def.scenario_id.as_str());
            let cat = GString::from(def.category.as_str());
            let title = GString::from(def.title_key.as_str());
            let briefing = GString::from(def.briefing_key.as_str());
            let map_id = GString::from(def.map_id.as_str());
            let faction = GString::from(def.faction_id.as_str());
            let sub_cmdr = GString::from(def.sub_commander_id.as_deref().unwrap_or(""));
            let slug_gs = GString::from(*slug);
            d.set("scenario_id", &sid);
            d.set("slug", &slug_gs);
            d.set("category", &cat);
            d.set("sort_order", def.sort_order as i32);
            d.set("title_key", &title);
            d.set("briefing_key", &briefing);
            d.set("map_id", &map_id);
            d.set("player_faction", &faction);
            d.set("sub_commander_id", &sub_cmdr);
            d.set("objective_count", def.objectives.len() as i32);
            out.push(&d.to_variant());
        }
        out
    }

    /// Boots any of the `7` M08 scenarios (or a `res://` / host scenario JSON path) deterministically.
    /// Supports Godot `FileAccess::open` (`res://`/`user://`), host `std::fs`, and built-in `include_str!` fallback.
    #[func]
    pub fn boot_scenario(&mut self, scenario_id_or_path: GString) -> bool {
        let raw = scenario_id_or_path.to_string();
        let Some(def) = Self::resolve_scenario_definition(&raw) else {
            return false;
        };
        let Ok(built) = Self::build_scenario_world_and_meta(&def) else {
            return false;
        };
        let meta = ActiveScenarioMetadata::from_definition(&def);
        self.loaded_first_spawn_cm = built.first_spawn_cm;
        self.finalize_world_boot_with_plan(
            built.world,
            built.registry,
            built.manifest,
            built.player_count,
            built.has_navigable_water,
            built.map_id,
            built.map_hash_sha256,
            built.preset_id,
            built.atlas_plan,
        );
        self.active_scenario_meta = Some(meta);
        true
    }

    #[func]
    pub fn is_scenario_active(&self) -> bool {
        self.curr_frame.scenario_hud.active_scenario_hash != 0
            && self.active_scenario_meta.is_some()
    }

    #[func]
    pub fn active_scenario_id(&self) -> GString {
        let s = self
            .active_scenario_meta
            .as_ref()
            .map(|m| m.scenario_id.as_str())
            .unwrap_or("");
        GString::from(s)
    }

    #[func]
    pub fn active_player_faction(&self) -> GString {
        let f = self
            .active_scenario_meta
            .as_ref()
            .map(|m| m.player_faction.as_str())
            .unwrap_or("atc");
        GString::from(f)
    }

    /// Reads `curr_frame.scenario_hud`, `curr_frame.hud.match_outcome`, and resolved objective/TacCom
    /// string keys with zero per-unit GDScript loops.
    #[func]
    pub fn get_scenario_hud_dictionary(&self) -> VarDictionary {
        let mut d = VarDictionary::new();
        let sh = &self.curr_frame.scenario_hud;
        let active = sh.active_scenario_hash != 0;
        d.set("active", active);
        d.set("active_scenario_hash", sh.active_scenario_hash as i64);
        d.set("highlight_control_hash", sh.highlight_control_hash as i64);
        d.set("objective_count", sh.objective_count as i32);
        d.set("match_outcome", self.curr_frame.hud.match_outcome as i32);
        d.set(
            "match_end_reason",
            self.curr_frame.hud.match_end_reason as i32,
        );

        let highlight_ctrl_id = if sh.highlight_control_hash == 0 {
            "none"
        } else {
            self.active_scenario_meta
                .as_ref()
                .and_then(|m| m.control_ids_by_hash.get(&sh.highlight_control_hash))
                .map(String::as_str)
                .unwrap_or_else(|| {
                    ALLOWED_HUD_CONTROL_IDS
                        .iter()
                        .copied()
                        .find(|&cid| hud_control_hash_from_str(cid) == sh.highlight_control_hash)
                        .unwrap_or("none")
                })
        };
        let highlight_gs = GString::from(highlight_ctrl_id);
        d.set("highlight_control_id", &highlight_gs);

        if let Some(meta) = self.active_scenario_meta.as_ref() {
            let sid = GString::from(meta.scenario_id.as_str());
            let cat = GString::from(meta.category.as_str());
            let title = GString::from(meta.title_key.as_str());
            let brief = GString::from(meta.briefing_key.as_str());
            let map_id = GString::from(meta.map_id.as_str());
            let pf = GString::from(meta.player_faction.as_str());
            d.set("scenario_id", &sid);
            d.set("category", &cat);
            d.set("title_key", &title);
            d.set("briefing_key", &brief);
            d.set("map_id", &map_id);
            d.set("player_faction", &pf);
        } else {
            d.set("scenario_id", "");
            d.set("category", "");
            d.set("title_key", "");
            d.set("briefing_key", "");
            d.set("map_id", "");
            d.set("player_faction", "atc");
        }

        let mut obj_arr = VarArray::new();
        let obj_len = (sh.objective_count as usize).min(sh.objectives.len());
        for obj in &sh.objectives[..obj_len] {
            let mut od = VarDictionary::new();
            od.set("objective_hash_id", obj.objective_hash_id as i64);
            od.set("state", obj.state as i32);
            od.set("is_bonus", obj.is_bonus != 0);
            od.set("progress_current", obj.progress_current as i32);
            od.set("progress_target", obj.progress_target as i32);
            if let Some(om) = self
                .active_scenario_meta
                .as_ref()
                .and_then(|m| m.objectives_by_hash.get(&obj.objective_hash_id))
            {
                let oid_gs = GString::from(om.objective_id.as_str());
                let tkey_gs = GString::from(om.title_key.as_str());
                od.set("objective_id", &oid_gs);
                od.set("title_key", &tkey_gs);
            } else {
                od.set("objective_id", "");
                od.set("title_key", "");
            }
            obj_arr.push(&od.to_variant());
        }
        d.set("objectives", &obj_arr);

        let (cue_id, cue_hash, cue_tick) = self
            .sim_world
            .as_deref()
            .map(|w| {
                (
                    w.scenario.last_tac_com_cue_id,
                    w.scenario.last_tac_com_cue_hash,
                    w.scenario.last_tac_com_cue_tick,
                )
            })
            .unwrap_or((0, 0, 0));
        let cue_key = if cue_hash != 0 {
            self.active_scenario_meta
                .as_ref()
                .and_then(|m| m.tac_com_cues_by_hash.get(&cue_hash))
                .map(String::as_str)
                .unwrap_or("")
        } else {
            ""
        };
        let cue_key_gs = GString::from(cue_key);
        d.set("last_tac_com_cue_id", cue_id as i32);
        d.set("last_tac_com_cue_hash", cue_hash as i64);
        d.set("last_tac_com_cue_key", &cue_key_gs);
        d.set("last_tac_com_cue_tick", cue_tick as i64);

        d
    }

    /// Enables/configures the faction-agnostic `4`-Layer Adaptive AI on `player_slot` (`0..7`).
    #[func]
    pub fn configure_ai_player(
        &mut self,
        player_slot: i32,
        difficulty: i32,
        personality: i32,
    ) -> bool {
        self.configure_ai_player_with_sub_commander(
            player_slot,
            difficulty,
            personality,
            GString::new(),
        )
    }

    /// Enables/configures the faction-agnostic `4`-Layer Adaptive AI on `player_slot` (`0..7`)
    /// with an optional canonical Sub-Commander ID (e.g., `"atc_sterling_helion_def"`).
    #[func]
    pub fn configure_ai_player_with_sub_commander(
        &mut self,
        player_slot: i32,
        difficulty: i32,
        personality: i32,
        sub_commander_id: GString,
    ) -> bool {
        if !(0..8).contains(&player_slot) {
            return false;
        }
        let Some(world) = self.sim_world.as_mut() else {
            return false;
        };
        let mut cfg = Self::ai_config_from_ints(difficulty, personality);
        let sc_str = sub_commander_id.to_string();
        let trimmed = sc_str.trim();
        if !trimmed.is_empty() {
            cfg.sub_commander_hash = prototype_hash_id_from_str(trimmed);
        }
        world.configure_ai_player_from_registry(
            player_slot as u8,
            &self.faction_registry,
            None,
            cfg,
        )
    }

    /// Boots a 3-faction (`ATC` + `VID` + `HFS`) + Naval + Neutral/Sub-Entity full `149`-entity roster
    /// showcase loading all `10` logical pixel atlases simultaneously (`MatchAtlasLoadPlan` full 3-faction naval).
    #[func]
    pub fn boot_full_roster_showcase(
        &mut self,
        map_w: i32,
        map_h: i32,
        seed: i64,
        sub_cmdr_slot0: GString,
        sub_cmdr_slot1: GString,
        sub_cmdr_slot2: GString,
    ) -> bool {
        let width = map_w.clamp(64, 256) as u16;
        let height = map_h.clamp(64, 256) as u16;
        let Ok(built) = Self::build_full_roster_showcase_world(
            width,
            height,
            seed as u64,
            &sub_cmdr_slot0.to_string(),
            &sub_cmdr_slot1.to_string(),
            &sub_cmdr_slot2.to_string(),
        ) else {
            return false;
        };
        self.loaded_first_spawn_cm = built.first_spawn_cm;
        let full_plan = MatchAtlasLoadPlan::new(
            &[
                FactionVisualSlot::Atc,
                FactionVisualSlot::Vid,
                FactionVisualSlot::Hfs,
            ],
            true,
        );
        self.finalize_world_boot_with_plan(
            built.world,
            built.registry,
            built.manifest,
            built.player_count,
            built.has_navigable_water,
            built.map_id,
            built.map_hash_sha256,
            built.preset_id,
            full_plan,
        );
        true
    }

    /// Resolves canonical ruleset / i18n JSON strings from disk (`res://../<rel_path>` or host path)
    /// first, falling back to compile-time `include_str!` for Desktop & Android APK parity.
    #[func]
    pub fn get_embedded_data_json(&self, rel_path: GString) -> GString {
        let raw = rel_path.to_string();
        if let Some(txt) = Self::resolve_embedded_data_json_string(&raw) {
            GString::from(txt.as_str())
        } else {
            GString::new()
        }
    }

    /// Boots a deterministic `96x96` 3-faction (`ATC` + `VID` + `HFS`) + Deep Naval + Neutral props
    /// combat stress battlefield loading all `10/10` entity atlases + `vfx_flipbook_atlas` and spawning
    /// `>= 600` simultaneous live & viewer-visible combat entities with active `AttackMove` orders.
    #[func]
    pub fn boot_600_combat_stress_showcase(&mut self, map_w: i32, map_h: i32, seed: i64) -> bool {
        let width = map_w.clamp(64, 256) as u16;
        let height = map_h.clamp(64, 256) as u16;
        let Ok(built) = Self::build_600_combat_stress_world(width, height, seed as u64) else {
            return false;
        };
        self.loaded_first_spawn_cm = built.first_spawn_cm;
        let full_plan = MatchAtlasLoadPlan::new(
            &[
                FactionVisualSlot::Atc,
                FactionVisualSlot::Vid,
                FactionVisualSlot::Hfs,
            ],
            true,
        );
        self.finalize_world_boot_with_plan(
            built.world,
            built.registry,
            built.manifest,
            built.player_count,
            built.has_navigable_water,
            built.map_id,
            built.map_hash_sha256,
            built.preset_id,
            full_plan,
        );
        true
    }

    #[func]
    pub fn live_entity_count(&self) -> i32 {
        self.sim_world
            .as_ref()
            .map(|w| w.entities.len() as i32)
            .unwrap_or(0)
    }

    #[func]
    pub fn visible_entity_count(&self) -> i32 {
        self.curr_frame.visible_entity_count as i32
    }

    #[func]
    pub fn loaded_atlas_count(&self) -> i32 {
        self.multimesh_pools
            .as_ref()
            .map(|p| p.plan.loaded_atlas_count() as i32)
            .unwrap_or(0)
    }

    /// Returns a comprehensive M07a roster & `AssetManifest` audit dictionary across all
    /// `3` full factions (`ATC`, `VID`, `HFS`), `9` Sub-Commanders, and `149/149` canonical entities.
    #[func]
    pub fn get_full_roster_manifest_report(&self) -> VarDictionary {
        let mut out = VarDictionary::new();
        let Ok(registry) = Self::load_full_canonical_faction_registry() else {
            out.set("ok", false);
            out.set("error", "load_full_canonical_faction_registry_failed");
            return out;
        };
        let Ok(manifest) = AssetManifest::from_json_str(ASSET_MANIFEST_JSON) else {
            out.set("ok", false);
            out.set("error", "asset_manifest_parse_failed");
            return out;
        };

        let mut structure_count: i32 = 0;
        let mut unit_count: i32 = 0;
        let mut doctrine_count: i32 = 0;
        let mut sub_cmdr_ids = VarArray::new();
        let mut missing_manifest = VarArray::new();
        let mut lut_overflow = VarArray::new();

        for fb in registry.factions.values() {
            structure_count += fb.structures.len() as i32;
            unit_count += fb.units.len() as i32;
            doctrine_count += fb.doctrines.len() as i32;
            for sc in &fb.sub_commanders {
                let gs = GString::from(sc.id.as_str());
                sub_cmdr_ids.push(&gs.to_variant());
            }
            for s in fb.structures.values() {
                Self::check_manifest_entry_bounds(
                    &manifest,
                    &s.id,
                    &mut missing_manifest,
                    &mut lut_overflow,
                );
            }
            for u in fb.units.values() {
                Self::check_manifest_entry_bounds(
                    &manifest,
                    &u.id,
                    &mut missing_manifest,
                    &mut lut_overflow,
                );
            }
        }
        for nid in registry.neutral_entities.keys() {
            Self::check_manifest_entry_bounds(
                &manifest,
                nid,
                &mut missing_manifest,
                &mut lut_overflow,
            );
        }

        let neutral_sub_count = registry.neutral_entities.len() as i32;
        let total_canonical = structure_count + unit_count + neutral_sub_count;
        let all_10_plan = MatchAtlasLoadPlan::new(
            &[
                FactionVisualSlot::Atc,
                FactionVisualSlot::Vid,
                FactionVisualSlot::Hfs,
            ],
            true,
        );

        let mut active_missing = 0_i32;
        if let Some(world) = self.sim_world.as_deref() {
            let _ = world;
            for id in self.archetypes.values() {
                if !manifest.entities.contains_key(&id.prototype_id) {
                    active_missing += 1;
                }
            }
        }

        let all_ok = registry.factions.len() == 3
            && structure_count == 48
            && unit_count == 87
            && neutral_sub_count == 14
            && total_canonical == 149
            && sub_cmdr_ids.len() == 9
            && doctrine_count == 9
            && registry.global_general_powers.len() == 8
            && manifest.atlases.len() == 10
            && manifest.entities.len() == 149
            && missing_manifest.is_empty()
            && lut_overflow.is_empty()
            && active_missing == 0;

        out.set("ok", all_ok);
        out.set("faction_count", registry.factions.len() as i32);
        out.set("structure_count", structure_count);
        out.set("unit_count", unit_count);
        out.set("neutral_sub_count", neutral_sub_count);
        out.set("total_canonical_entities", total_canonical);
        out.set("sub_commander_count", sub_cmdr_ids.len() as i32);
        out.set("sub_commander_ids", &sub_cmdr_ids);
        out.set("doctrine_count", doctrine_count);
        out.set(
            "general_power_count",
            registry.global_general_powers.len() as i32,
        );
        out.set("manifest_atlas_count", manifest.atlases.len() as i32);
        out.set("manifest_entity_count", manifest.entities.len() as i32);
        out.set("loaded_atlas_count", self.loaded_atlas_count());
        out.set(
            "all_10_atlases_spec_vram_bytes",
            all_10_plan.total_entity_atlas_vram_bytes() as i64,
        );
        out.set("missing_manifest_entities", &missing_manifest);
        out.set("lut_overflow_entities", &lut_overflow);
        out
    }

    /// Headlessly verifies in a scratch `SimWorld` that all `48` structures, `87` units,
    /// `14` neutral/sub-entities (`149/149`), and all `9` Sub-Commanders register, spawn,
    /// resolve valid `AssetManifest` entries (`<= 2047`), and step deterministically.
    #[func]
    pub fn verify_all_9_sub_commanders_and_149_spawns(&self) -> VarDictionary {
        let mut out = VarDictionary::new();
        let Ok(report) = Self::run_149_entity_and_9_sub_commander_audit() else {
            out.set("ok", false);
            return out;
        };
        out.set("ok", report.ok);
        out.set("verified_structures", report.verified_structures);
        out.set("verified_units", report.verified_units);
        out.set("verified_neutral_sub", report.verified_neutral_sub);
        out.set("verified_sub_commanders", report.verified_sub_commanders);
        out.set("verified_atlases", report.verified_atlases);
        out.set("max_lut_frame_idx", report.max_lut_frame_idx);
        out
    }

    #[func]
    pub fn map_width(&self) -> i32 {
        self.sim_world
            .as_ref()
            .map(|w| w.map_width() as i32)
            .unwrap_or(0)
    }

    #[func]
    pub fn map_height(&self) -> i32 {
        self.sim_world
            .as_ref()
            .map(|w| w.map_height() as i32)
            .unwrap_or(0)
    }

    #[func]
    pub fn bridge_span_count(&self) -> i32 {
        self.sim_world
            .as_ref()
            .map(|w| {
                w.bridge_spans()
                    .iter()
                    .filter(|b| b.is_configured())
                    .count() as i32
            })
            .unwrap_or(0)
    }

    #[func]
    pub fn configured_dam_count(&self) -> i32 {
        self.sim_world
            .as_ref()
            .map(|w| {
                w.dam_breach_states()
                    .iter()
                    .filter(|d| d.dam_entity_id != 0)
                    .count() as i32
            })
            .unwrap_or(0)
    }

    #[func]
    pub fn dam_breach_count(&self) -> i32 {
        self.sim_world
            .as_ref()
            .map(|w| {
                w.dam_breach_states()
                    .iter()
                    .filter(|d| d.is_breached != 0)
                    .count() as i32
            })
            .unwrap_or(0)
    }

    #[func]
    pub fn has_navigable_water(&self) -> bool {
        self.loaded_has_navigable_water
            || self
                .sim_world
                .as_ref()
                .is_some_and(|w| w.terrain_tiles().iter().any(|t| t.is_deep_naval_only()))
    }

    #[func]
    pub fn flood_basin_tile_count(&self) -> i32 {
        self.sim_world
            .as_ref()
            .map(|w| {
                w.terrain_tiles()
                    .iter()
                    .filter(|t| t.is_flood_basin())
                    .count() as i32
            })
            .unwrap_or(0)
    }

    #[func]
    pub fn flooded_tile_count(&self) -> i32 {
        self.sim_world
            .as_ref()
            .map(|w| w.terrain_tiles().iter().filter(|t| t.is_flooded()).count() as i32)
            .unwrap_or(0)
    }

    #[func]
    pub fn breach_hydro_dam(&mut self, dam_id: i32) -> bool {
        if !(0..4).contains(&dam_id) {
            return false;
        }
        let Some(world) = self.sim_world.as_mut() else {
            return false;
        };
        let cur_tick = world.current_tick();
        if !world.terrain.breach_hydro_dam(dam_id as u8, cur_tick) {
            return false;
        }
        let viewer = self.local_viewer_slot;
        let inspected = self.inspected_entity_id;
        self.curr_frame.with_buffer(|buf| {
            world.extract_render_state(viewer, buf, inspected);
        });
        if self.terrain_chunks.sync_dirty_chunks(&**world) > 0 {
            self.minimap_terrain_rgba = Self::bake_terrain_minimap_rgba(world);
        }
        self.sync_visual_frame(1.0);
        true
    }

    #[func]
    pub fn fow_texture_dimensions(&self) -> Vector2i {
        let (w, h) = self.material_binder.fow_texture_dimensions();
        Vector2i::new(w as i32, h as i32)
    }

    #[func]
    pub fn terrain_chunk_counts(&self) -> VarDictionary {
        let (cx, cy, total, water_with_mesh, vis_t, vis_w) = self.terrain_chunks.chunk_summary();
        let (bridge_tiles, elevated_tiles) = self
            .sim_world
            .as_ref()
            .map(|w| {
                let mut b_cnt: i32 = 0;
                let mut e_cnt: i32 = 0;
                for t in w.terrain_tiles() {
                    if t.has_bridge() {
                        b_cnt += 1;
                    }
                    if t.base_elevation() > 0 {
                        e_cnt += 1;
                    }
                }
                (b_cnt, e_cnt)
            })
            .unwrap_or((0, 0));

        let mut d = VarDictionary::new();
        d.set("chunks_x", cx as i32);
        d.set("chunks_y", cy as i32);
        d.set("total_chunks", total as i32);
        d.set("water_chunks_with_mesh", water_with_mesh as i32);
        d.set("visible_terrain_chunks", vis_t as i32);
        d.set("visible_water_chunks", vis_w as i32);
        d.set("bridge_tile_count", bridge_tiles);
        d.set("elevated_tile_count", elevated_tiles);
        d
    }

    #[func]
    pub fn get_official_map_metadata(&self) -> VarDictionary {
        let mut d = VarDictionary::new();
        let map_id_gs = GString::from(self.loaded_map_id.as_str());
        let hash_gs = GString::from(self.loaded_map_hash_sha256.as_str());
        let preset_gs = GString::from(self.loaded_preset_id.as_str());
        d.set("map_id", &map_id_gs);
        d.set("canonical_hash_sha256", &hash_gs);
        d.set("preset_id", &preset_gs);
        d.set("player_count", self.loaded_player_count as i32);
        d.set("map_width", self.map_width());
        d.set("map_height", self.map_height());
        d.set("has_navigable_water", self.has_navigable_water());
        d.set("bridge_span_count", self.bridge_span_count());
        d.set("configured_dam_count", self.configured_dam_count());
        d.set("dam_breach_count", self.dam_breach_count());
        d.set("flood_basin_tile_count", self.flood_basin_tile_count());
        d.set("flooded_tile_count", self.flooded_tile_count());
        d.set("first_spawn_x_cm", self.loaded_first_spawn_cm.0);
        d.set("first_spawn_y_cm", self.loaded_first_spawn_cm.1);
        d
    }

    #[func]
    pub fn set_auto_step_enabled(&mut self, enabled: bool) {
        self.auto_step_enabled = enabled;
    }

    #[func]
    pub fn current_tick(&self) -> u32 {
        self.sim_world
            .as_deref()
            .map(SimulationWorld::current_tick)
            .unwrap_or(0)
    }

    /// Returns lossless `16`-char lowercase hex strings (`"0x{:016x}"`) in ALL builds (`default = []` included!).
    #[func]
    pub fn get_split_sub_hashes_hex(&self) -> VarDictionary {
        let mut dict = VarDictionary::new();
        let hashes = self
            .sim_world
            .as_deref()
            .map(SimulationWorld::compute_hashes)
            .unwrap_or_default();
        for (k, v) in format_split_sub_hashes_hex_map(&hashes) {
            let gs = GString::from(v.as_str());
            dict.set(k, &gs);
        }
        dict
    }

    #[func]
    pub fn lookup_prototype_hash(&self, proto_id: GString) -> i64 {
        let key = proto_id.to_string();
        let hash = self
            .proto_hash_by_name
            .get(&key)
            .copied()
            .unwrap_or_else(|| prototype_hash_id_from_str(&key));
        hash as i64
    }

    /// Enqueues a player command through `LocalLoopbackTransport` (`36B` LE wire round-trip).
    #[func]
    #[allow(clippy::too_many_arguments)]
    pub fn submit_command(
        &mut self,
        player_slot: i32,
        opcode_u8: i32,
        flags: i32,
        primary_id: i64,
        target_entity_id: i64,
        target_x_cm: i32,
        target_y_cm: i32,
        aux_x_cm: i32,
        aux_y_cm: i32,
        unit_ids: PackedInt32Array,
    ) -> i64 {
        let Some(opcode) = CommandOpcode::from_u8(opcode_u8 as u8) else {
            return -1;
        };
        let cur_tick = self.current_tick();
        let mut ids = Vec::with_capacity(unit_ids.len());
        for raw_id in unit_ids.as_slice() {
            if *raw_id > 0 {
                ids.push(*raw_id as u32);
            }
        }
        let hdr = CommandHeader {
            turn_id: cur_tick,
            player_slot: player_slot.clamp(0, 7) as u8,
            opcode,
            flags: (flags & 0xFFFF) as u16,
            primary_id: (primary_id.max(0)) as u32,
            target_entity_id: (target_entity_id.max(0)) as u32,
            target_x_cm,
            target_y_cm,
            aux_x_cm,
            aux_y_cm,
            sel_count: ids.len() as u16,
            reserved: 0,
        };
        match self.transport.enqueue_local_command(cur_tick, hdr, &ids) {
            Ok(turn) => turn as i64,
            Err(_) => -1,
        }
    }

    /// Deterministically advances `ticks` simulation steps and refreshes `MultiMesh` instances (`alpha = 1.0`).
    #[func]
    pub fn step_simulation_ticks(&mut self, ticks: i32) -> u32 {
        let count = ticks.max(0) as u32;
        if count > 0 {
            self.recent_audio_events.clear();
        }
        for _ in 0..count {
            self.advance_single_sim_tick();
        }
        self.render_interp_alpha = 1.0;
        let step_dt = ((count as f32) * 0.05).min(0.20);
        self.sync_visual_frame_with_dt(1.0, step_dt);
        self.current_tick()
    }

    #[func]
    pub fn set_camera_view_state(
        &mut self,
        snap_quarter_turn: i32,
        cam_azimuth_cdeg: i32,
        min_x_m: f32,
        min_z_m: f32,
        max_x_m: f32,
        max_z_m: f32,
    ) {
        self.snap_quarter_turn = (snap_quarter_turn.rem_euclid(4)) as u8;
        self.cam_azimuth_cdeg = cam_azimuth_cdeg.clamp(-18_000, 18_000) as i16;
        self.terrain_chunks
            .apply_chunk_frustum_culling(min_x_m, min_z_m, max_x_m, max_z_m);
    }

    #[func]
    pub fn set_selected_entities(&mut self, unit_ids: PackedInt32Array, inspected_id: i64) {
        self.selected_unit_ids.clear();
        for &raw in unit_ids.as_slice() {
            if raw > 0 {
                self.selected_unit_ids.push(raw as u32);
            }
        }
        self.inspected_entity_id = if inspected_id > 0 {
            inspected_id as u32
        } else if let Some(&first) = self.selected_unit_ids.first() {
            first
        } else {
            INVALID_ENTITY_ID
        };
        if let Some(world) = self.sim_world.as_deref() {
            let viewer = self.local_viewer_slot;
            let inspected = self.inspected_entity_id;
            self.curr_frame.with_buffer(|buf| {
                world.extract_render_state(viewer, buf, inspected);
            });
            self.sync_visual_frame(self.render_interp_alpha);
        }
    }

    /// Intersects an orthographic screen ray against the elevated `TerrainGrid` surface (`Tier 0..3`)
    /// so ground orders, lasso boxes, and build footprints on elevated plateaus align 1:1 with the cursor.
    #[func]
    pub fn raycast_terrain_cm(&self, ray_origin: Vector3, ray_dir: Vector3) -> Vector2i {
        if ray_dir.y.abs() < 1e-4 {
            return Vector2i::new(
                (ray_origin.x * 100.0).round() as i32,
                (ray_origin.z * 100.0).round() as i32,
            );
        }
        let Some(world) = self.sim_world.as_deref() else {
            let t = -ray_origin.y / ray_dir.y;
            let hit = ray_origin + ray_dir * t;
            return Vector2i::new(
                (hit.x * 100.0).round() as i32,
                (hit.z * 100.0).round() as i32,
            );
        };

        let max_y = 3.0 * ELEVATION_TIER_GODOT_Y_M + 0.05;
        let t_top = (max_y - ray_origin.y) / ray_dir.y;
        let t_bot = (0.0 - ray_origin.y) / ray_dir.y;
        let t_min = t_top.min(t_bot);
        let t_max = t_top.max(t_bot);

        const STEPS: i32 = 24;
        let mut prev_t = t_min;
        let mut hit_bracket: Option<(f32, f32)> = None;
        for step in 0..=STEPS {
            let frac = (step as f32) / (STEPS as f32);
            let t = t_min + (t_max - t_min) * frac;
            let p = ray_origin + ray_dir * t;
            let x_cm = (p.x * 100.0).round() as i32;
            let y_cm = (p.z * 100.0).round() as i32;
            let surf_y = if x_cm >= 0
                && y_cm >= 0
                && x_cm < (world.map_width() as i32) * TILE_SIZE_CM
                && y_cm < (world.map_height() as i32) * TILE_SIZE_CM
            {
                let z_cm = world
                    .terrain
                    .sample_surface_z_cm(x_cm, y_cm, NavDomain::Ground);
                sim_cm_to_godot_yup(x_cm, y_cm, z_cm).y
            } else {
                0.0
            };
            if p.y <= surf_y {
                hit_bracket = Some((prev_t, t));
                break;
            }
            prev_t = t;
        }

        let final_t = if let Some((mut lo, mut hi)) = hit_bracket {
            for _ in 0..6 {
                let mid = (lo + hi) * 0.5;
                let p = ray_origin + ray_dir * mid;
                let x_cm = (p.x * 100.0).round() as i32;
                let y_cm = (p.z * 100.0).round() as i32;
                let surf_y = if x_cm >= 0
                    && y_cm >= 0
                    && x_cm < (world.map_width() as i32) * TILE_SIZE_CM
                    && y_cm < (world.map_height() as i32) * TILE_SIZE_CM
                {
                    let z_cm = world
                        .terrain
                        .sample_surface_z_cm(x_cm, y_cm, NavDomain::Ground);
                    sim_cm_to_godot_yup(x_cm, y_cm, z_cm).y
                } else {
                    0.0
                };
                if p.y <= surf_y {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            (lo + hi) * 0.5
        } else {
            t_bot
        };
        let hit = ray_origin + ray_dir * final_t;
        Vector2i::new(
            (hit.x * 100.0).round() as i32,
            (hit.z * 100.0).round() as i32,
        )
    }

    #[func]
    pub fn add_command_confirmation_line(
        &mut self,
        x0_cm: i32,
        y0_cm: i32,
        x1_cm: i32,
        y1_cm: i32,
        order_kind: i32,
    ) {
        if self.confirmation_lines.len() >= 64 {
            self.confirmation_lines.remove(0);
        }
        self.confirmation_lines.push(FadingConfirmationLine {
            x0_cm,
            y0_cm,
            x1_cm,
            y1_cm,
            order_kind: (order_kind.clamp(0, 4)) as u8,
            remaining_sec: 1.0,
        });
    }

    /// Strict orthographic picking over viewer-filtered `curr_frame.entities[0..visible_entity_count]`:
    /// `1. Direct Unit / Elevated Airframe Hit-Box > 2. Aircraft Ground-Projected Disc > 3. Structure Footprint / Apron`.
    #[func]
    pub fn pick_entity_at_ray(&self, ray_origin: Vector3, ray_dir: Vector3) -> i64 {
        let vis_len =
            (self.curr_frame.visible_entity_count as usize).min(self.curr_frame.entities.len());
        let slice = &self.curr_frame.entities[..vis_len];
        let picked = pick_entity_ortho(slice, ray_origin, ray_dir, |arch_id| {
            self.archetypes
                .get(&arch_id)
                .map(|a| a.pick_profile)
                .unwrap_or_default()
        });
        picked.map(|r| r.entity_id as i64).unwrap_or(0)
    }

    /// Detailed strict orthographic picker returning `tier` (`1 = DirectUnitOrAirframe`,
    /// `2 = AircraftGroundDisc`, `3 = StructureFootprint`) and entity metadata for `touch_input_fsm.gd` & smoke tests.
    #[func]
    pub fn pick_entity_detailed_at_ray(
        &self,
        ray_origin: Vector3,
        ray_dir: Vector3,
    ) -> VarDictionary {
        let mut out = VarDictionary::new();
        out.set("entity_id", 0_i64);
        out.set("tier", 0_i32);
        let vis_len =
            (self.curr_frame.visible_entity_count as usize).min(self.curr_frame.entities.len());
        let slice = &self.curr_frame.entities[..vis_len];
        let Some(res) = pick_entity_ortho(slice, ray_origin, ray_dir, |arch_id| {
            self.archetypes
                .get(&arch_id)
                .map(|a| a.pick_profile)
                .unwrap_or_default()
        }) else {
            return out;
        };
        out.set("entity_id", res.entity_id as i64);
        out.set("tier", res.tier as i32);
        if let Some(ent) = slice.iter().find(|e| e.entity_id == res.entity_id) {
            out.set("owner_slot", ent.owner_slot as i32);
            out.set("pos_x_cm", ent.pos_x_cm);
            out.set("pos_y_cm", ent.pos_y_cm);
            out.set("pos_z_cm", ent.pos_z_cm);
            out.set("archetype_id", ent.archetype_bucket_id as i32);
            out.set(
                "is_frozen_ghost",
                (ent.flags & core_sim::RenderEntityFlags::FROZEN_GHOST) != 0,
            );
            if let Some(arch) = self.archetypes.get(&ent.archetype_bucket_id) {
                out.set("is_structure", arch.is_structure);
                out.set("is_aircraft", arch.is_aircraft);
                let gs = GString::from(arch.prototype_id.as_str());
                out.set("prototype_id", &gs);
            } else {
                out.set("is_structure", false);
                out.set("is_aircraft", false);
                out.set("prototype_id", "neutral_supply_node");
            }
        }
        out
    }

    #[func]
    pub fn get_entity_summary(&self, entity_id: i64) -> VarDictionary {
        let mut out = VarDictionary::new();
        out.set("exists", false);
        if entity_id <= 0 {
            return out;
        }
        let target = entity_id as u32;
        let vis_len =
            (self.curr_frame.visible_entity_count as usize).min(self.curr_frame.entities.len());
        if let Some(ent) = self.curr_frame.entities[..vis_len]
            .iter()
            .find(|e| e.entity_id == target)
        {
            out.set("exists", true);
            out.set("entity_id", ent.entity_id as i64);
            out.set("owner_slot", ent.owner_slot as i32);
            out.set("archetype_id", ent.archetype_bucket_id as i32);
            out.set("pos_x_cm", ent.pos_x_cm);
            out.set("pos_y_cm", ent.pos_y_cm);
            out.set("pos_z_cm", ent.pos_z_cm);
            out.set("hp_ratio_bps", ent.hp_ratio_bps as i32);
            out.set("veterancy_rank", ent.veterancy_rank as i32);
            out.set(
                "is_frozen_ghost",
                (ent.flags & core_sim::RenderEntityFlags::FROZEN_GHOST) != 0,
            );
            if let Some(arch) = self.archetypes.get(&ent.archetype_bucket_id) {
                out.set("is_structure", arch.is_structure);
                out.set("is_aircraft", arch.is_aircraft);
                let gs = GString::from(arch.prototype_id.as_str());
                out.set("prototype_id", &gs);
            } else {
                out.set("is_structure", false);
                out.set("is_aircraft", false);
                out.set("prototype_id", "neutral_supply_node");
            }
        }
        out
    }

    /// Double-tap same-type selection within viewport ground bounds (`0` per-unit GDScript loops!).
    #[func]
    pub fn query_same_type_entities_in_view(
        &self,
        reference_entity_id: i64,
        owner_slot_filter: i32,
        min_x_cm: i32,
        min_y_cm: i32,
        max_x_cm: i32,
        max_y_cm: i32,
    ) -> PackedInt32Array {
        if reference_entity_id <= 0 {
            return PackedInt32Array::new();
        }
        let target = reference_entity_id as u32;
        let vis_len =
            (self.curr_frame.visible_entity_count as usize).min(self.curr_frame.entities.len());
        let slice = &self.curr_frame.entities[..vis_len];
        let Some(ref_ent) = slice.iter().find(|e| e.entity_id == target) else {
            return PackedInt32Array::new();
        };
        let ref_arch = ref_ent.archetype_bucket_id;
        let mut ids = Vec::new();
        for ent in slice {
            if ent.entity_id == 0 || ent.archetype_bucket_id != ref_arch {
                continue;
            }
            if owner_slot_filter >= 0 && (ent.owner_slot as i32) != owner_slot_filter {
                continue;
            }
            if ent.pos_x_cm < min_x_cm
                || ent.pos_x_cm > max_x_cm
                || ent.pos_y_cm < min_y_cm
                || ent.pos_y_cm > max_y_cm
            {
                continue;
            }
            ids.push(ent.entity_id as i32);
        }
        PackedInt32Array::from(ids.as_slice())
    }

    #[func]
    pub fn get_selection_centroid_cm(&self, unit_ids: PackedInt32Array) -> Vector2i {
        let vis_len =
            (self.curr_frame.visible_entity_count as usize).min(self.curr_frame.entities.len());
        let slice = &self.curr_frame.entities[..vis_len];
        let mut sum_x: i64 = 0;
        let mut sum_y: i64 = 0;
        let mut count: i64 = 0;
        for &raw in unit_ids.as_slice() {
            if raw <= 0 {
                continue;
            }
            let uid = raw as u32;
            if let Some(ent) = slice.iter().find(|e| e.entity_id == uid) {
                sum_x += ent.pos_x_cm as i64;
                sum_y += ent.pos_y_cm as i64;
                count += 1;
            }
        }
        if count == 0 {
            Vector2i::ZERO
        } else {
            Vector2i::new((sum_x / count) as i32, (sum_y / count) as i32)
        }
    }

    #[func]
    pub fn get_owned_entity_id_by_prototype(&self, owner_slot: i32, proto_id: GString) -> i64 {
        let wanted_name = proto_id.to_string();
        let vis_len =
            (self.curr_frame.visible_entity_count as usize).min(self.curr_frame.entities.len());
        for ent in &self.curr_frame.entities[..vis_len] {
            if (ent.owner_slot as i32) != owner_slot {
                continue;
            }
            if let Some(arch) = self.archetypes.get(&ent.archetype_bucket_id)
                && arch.prototype_id == wanted_name
            {
                return ent.entity_id as i64;
            }
        }
        0
    }

    #[func]
    pub fn get_map_size_tiles(&self) -> Vector2i {
        Vector2i::new(
            self.curr_frame.fow_width as i32,
            self.curr_frame.fow_height as i32,
        )
    }

    #[func]
    pub fn set_high_contrast_team_colors(&mut self, enabled: bool) {
        self.high_contrast_team_colors = enabled;
    }

    #[func]
    pub fn get_fow_r8_bytes(&self) -> PackedByteArray {
        let len = (self.curr_frame.fow_width as usize) * (self.curr_frame.fow_height as usize);
        let safe_len = len.min(self.curr_frame.fow_r8_grid.len());
        PackedByteArray::from(&self.curr_frame.fow_r8_grid[..safe_len])
    }

    #[func]
    pub fn get_terrain_minimap_rgba(&self) -> PackedByteArray {
        PackedByteArray::from(self.minimap_terrain_rgba.as_slice())
    }

    /// Composes the `(map_w x map_h)` RGBA8 North-Up Minimap buffer (Terrain + dynamic FoW + `radar_blips[600]` + `tactical_pings[16]`)
    /// strictly inside Rust so `hud_controller.gd` performs `0` per-unit loops and uploads at `4-10 Hz` sensor cadence!
    #[func]
    pub fn compose_minimap_rgba(&self) -> PackedByteArray {
        let w = self.curr_frame.fow_width as usize;
        let h = self.curr_frame.fow_height as usize;
        let total = w * h;
        if total == 0 {
            return PackedByteArray::new();
        }
        let mut rgba = vec![12_u8; total * 4];
        let has_terrain = self.minimap_terrain_rgba.len() >= total * 4;
        let fow_len = total.min(self.curr_frame.fow_r8_grid.len());

        for idx in 0..total {
            let fow = if idx < fow_len {
                self.curr_frame.fow_r8_grid[idx]
            } else {
                0
            };
            let base_off = idx * 4;
            let (tr, tg, tb) = if has_terrain {
                (
                    self.minimap_terrain_rgba[base_off] as u32,
                    self.minimap_terrain_rgba[base_off + 1] as u32,
                    self.minimap_terrain_rgba[base_off + 2] as u32,
                )
            } else {
                (76_u32, 108_u32, 74_u32)
            };
            let shade_num: u32 = if fow >= 200 {
                255
            } else if fow >= 64 {
                120
            } else {
                26
            };
            rgba[base_off] = ((tr * shade_num) / 255) as u8;
            rgba[base_off + 1] = ((tg * shade_num) / 255) as u8;
            rgba[base_off + 2] = ((tb * shade_num) / 255) as u8;
            rgba[base_off + 3] = 255;
        }

        // 2-tier Power Gate (`SPEC.md` §4.2 / §3.3): LowPower (1) or TotalBlackout (2) hides Radar blips while keeping Visual map interactive!
        let radar_online = self.curr_frame.hud.power_state == 0;
        let blip_len =
            (self.curr_frame.radar_blip_count as usize).min(self.curr_frame.radar_blips.len());
        for &packed in &self.curr_frame.radar_blips[..blip_len] {
            let tx = (packed & 0x1FF) as usize;
            let ty = ((packed >> 9) & 0x1FF) as usize;
            let relation = ((packed >> 25) & 0x03) as u8;
            if tx >= w || ty >= h {
                continue;
            }
            let fow_val = self
                .curr_frame
                .fow_r8_grid
                .get(ty * w + tx)
                .copied()
                .unwrap_or(0);
            if !radar_online && relation != 0 && fow_val < 200 {
                continue;
            }
            let (br, bg, bb): (u8, u8, u8) = match relation {
                0 => (48, 210, 255), // Self-owned Okabe-Ito sky-cyan
                1 => (48, 230, 148), // Ally green
                2 => (255, 102, 36), // Enemy vermilion
                _ => (235, 206, 86), // Neutral ore / tech
            };
            for dy in -1_isize..=1 {
                for dx in -1_isize..=1 {
                    let px = (tx as isize) + dx;
                    let py = (ty as isize) + dy;
                    if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                        let off = ((py as usize) * w + (px as usize)) * 4;
                        rgba[off] = br;
                        rgba[off + 1] = bg;
                        rgba[off + 2] = bb;
                        rgba[off + 3] = 255;
                    }
                }
            }
        }

        // Overlay active Tactical Pings (`tactical_pings[16]`)
        let ping_len = (self.curr_frame.tactical_ping_count as usize)
            .min(self.curr_frame.tactical_pings.len());
        for ping in &self.curr_frame.tactical_pings[..ping_len] {
            let tx = (ping.x_cm / 300).clamp(0, (w as i32) - 1) as isize;
            let ty = (ping.y_cm / 300).clamp(0, (h as i32) - 1) as isize;
            let (pr, pg, pb): (u8, u8, u8) = match ping.ping_type {
                0 => (255, 64, 64),
                1 => (64, 196, 255),
                2 => (255, 220, 48),
                _ => (180, 255, 96),
            };
            for dy in -2_isize..=2 {
                for dx in -2_isize..=2 {
                    if dx.abs() == 2 || dy.abs() == 2 {
                        let px = tx + dx;
                        let py = ty + dy;
                        if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                            let off = ((py as usize) * w + (px as usize)) * 4;
                            rgba[off] = pr;
                            rgba[off + 1] = pg;
                            rgba[off + 2] = pb;
                            rgba[off + 3] = 255;
                        }
                    }
                }
            }
        }

        PackedByteArray::from(rgba.as_slice())
    }

    /// Returns viewer-filtered entity IDs owned by `owner_slot` (`-1` = any) inside world `Rect` (`cm`),
    /// honoring `Unit > Structure` selection (units prioritized when any unit is inside lasso).
    #[func]
    pub fn query_entities_in_world_box_cm(
        &self,
        min_x_cm: i32,
        min_y_cm: i32,
        max_x_cm: i32,
        max_y_cm: i32,
        owner_slot_filter: i32,
    ) -> PackedInt32Array {
        let vis_len =
            (self.curr_frame.visible_entity_count as usize).min(self.curr_frame.entities.len());
        let mut units = Vec::new();
        let mut structures = Vec::new();
        for ent in &self.curr_frame.entities[..vis_len] {
            if ent.entity_id == 0 {
                continue;
            }
            if owner_slot_filter >= 0 && (ent.owner_slot as i32) != owner_slot_filter {
                continue;
            }
            if ent.pos_x_cm < min_x_cm
                || ent.pos_x_cm > max_x_cm
                || ent.pos_y_cm < min_y_cm
                || ent.pos_y_cm > max_y_cm
            {
                continue;
            }
            let is_struct = self
                .archetypes
                .get(&ent.archetype_bucket_id)
                .map(|a| a.is_structure)
                .unwrap_or(false);
            if is_struct {
                structures.push(ent.entity_id as i32);
            } else {
                units.push(ent.entity_id as i32);
            }
        }
        if !units.is_empty() {
            PackedInt32Array::from(units.as_slice())
        } else {
            PackedInt32Array::from(structures.as_slice())
        }
    }

    #[func]
    pub fn get_entity_atlas_vram_bytes(&self) -> i64 {
        self.multimesh_pools
            .as_ref()
            .map(|p| p.plan.total_entity_atlas_vram_bytes() as i64)
            .unwrap_or(0)
    }

    #[func]
    pub fn get_vfx_atlas_vram_bytes(&self) -> i64 {
        let (w, h) = self.material_binder.vfx_atlas_size_px;
        if w == 0 || h == 0 {
            0
        } else {
            vfx_flipbook_vram_bytes(w as u32, h as u32) as i64
        }
    }

    #[func]
    pub fn set_thermal_governor_tier(&mut self, tier: i32) {
        self.vfx_engine.thermal_governor_tier = tier.clamp(0, 3);
        self.sync_visual_frame_with_dt(self.render_interp_alpha, 0.0);
    }

    #[func]
    pub fn get_thermal_governor_tier(&self) -> i32 {
        self.vfx_engine.thermal_governor_tier
    }

    #[func]
    pub fn set_strategic_zoom_mode(&mut self, enabled: bool) {
        self.vfx_engine.strategic_zoom = enabled;
        self.sync_visual_frame_with_dt(self.render_interp_alpha, 0.0);
    }

    #[func]
    pub fn is_strategic_zoom_mode(&self) -> bool {
        self.vfx_engine.strategic_zoom
    }

    #[func]
    pub fn set_competitive_clarity_mode(&mut self, enabled: bool) {
        self.vfx_engine.competitive_clarity_mode = enabled;
        self.sync_visual_frame_with_dt(self.render_interp_alpha, 0.0);
    }

    #[func]
    pub fn is_competitive_clarity_mode(&self) -> bool {
        self.vfx_engine.competitive_clarity_mode
    }

    #[func]
    pub fn set_night_combat_mode(&mut self, enabled: bool) {
        self.vfx_engine.night_combat_mode = enabled;
        self.sync_visual_frame_with_dt(self.render_interp_alpha, 0.0);
    }

    #[func]
    pub fn is_night_combat_mode(&self) -> bool {
        self.vfx_engine.night_combat_mode
    }

    #[func]
    pub fn emit_test_vfx_showcase(
        &mut self,
        center_x_cm: i32,
        center_y_cm: i32,
        spectacle_kind: i32,
    ) {
        let z_cm = self
            .sim_world
            .as_deref()
            .map(|w| {
                w.terrain
                    .sample_surface_z_cm(center_x_cm, center_y_cm, NavDomain::Ground)
            })
            .unwrap_or(0);
        self.vfx_engine
            .emit_test_vfx_showcase(center_x_cm, center_y_cm, z_cm, spectacle_kind);
        self.sync_visual_frame_with_dt(self.render_interp_alpha, 0.05);
    }

    #[func]
    pub fn spawn_test_hazmat_zone(
        &mut self,
        x_cm: i32,
        y_cm: i32,
        is_hazmat: bool,
        duration_sec: f32,
    ) {
        let z_cm = self
            .sim_world
            .as_deref()
            .map(|w| w.terrain.sample_surface_z_cm(x_cm, y_cm, NavDomain::Ground))
            .unwrap_or(0);
        self.vfx_engine
            .spawn_persistent_tactical_zone(x_cm, y_cm, z_cm, is_hazmat, duration_sec);
        self.sync_visual_frame_with_dt(self.render_interp_alpha, 0.0);
    }

    #[func]
    pub fn get_vfx_telemetry_dictionary(&self) -> VarDictionary {
        let mut d = VarDictionary::new();
        let t = &self.vfx_engine.telemetry;
        d.set("vfx_atlas_loaded", self.material_binder.vfx_atlas_loaded);
        d.set(
            "vfx_atlas_from_external",
            self.material_binder.vfx_atlas_from_external,
        );
        d.set(
            "vfx_atlas_width",
            self.material_binder.vfx_atlas_size_px.0 as i32,
        );
        d.set(
            "vfx_atlas_height",
            self.material_binder.vfx_atlas_size_px.1 as i32,
        );
        d.set("vfx_atlas_vram_bytes", self.get_vfx_atlas_vram_bytes());
        d.set("vfx_clips_count", t.vfx_clips_count as i32);
        d.set("thermal_governor_tier", t.thermal_governor_tier);
        d.set("strategic_zoom", t.strategic_zoom);
        d.set("competitive_clarity_mode", t.competitive_clarity_mode);
        d.set("night_combat_mode", t.night_combat_mode);
        d.set("active_additive_count", t.active_additive_count);
        d.set("cap_additive", CAP_VFX_ADDITIVE);
        d.set("active_alpha_cosmetic_count", t.active_alpha_cosmetic_count);
        d.set("cap_alpha_cosmetic", CAP_VFX_ALPHA_COSMETIC);
        d.set(
            "active_persistent_zones_count",
            t.active_persistent_zones_count,
        );
        d.set("cap_persistent_zones", CAP_VFX_PERSISTENT_ZONES);
        d.set("active_ribbons_count", t.active_ribbons_count);
        d.set("cap_ribbons", CAP_VFX_RIBBONS);
        d.set("active_scorch_decals_count", t.active_scorch_decals_count);
        d.set("cap_scorch_decals", CAP_VFX_SCORCH_DECALS);
        d.set("active_tank_treads_count", t.active_tank_treads_count);
        d.set("cap_tank_treads", CAP_VFX_TANK_TREADS);
        d.set("active_water_wakes_count", t.active_water_wakes_count);
        d.set("cap_water_wakes", CAP_VFX_WATER_WAKES);
        d.set("active_turret_popoff_count", t.active_turret_popoff_count);
        d.set("cap_turret_popoff", CAP_VFX_TURRET_POPOFF);
        d.set(
            "active_night_headlights_count",
            t.active_night_headlights_count,
        );
        d.set("cap_night_headlights", CAP_VFX_NIGHT_HEADLIGHTS);
        d.set("active_omni_lights_count", t.active_omni_lights_count);
        d.set("pool_omni_lights", POOL_OMNI_LIGHTS as i32);
        d.set("active_rubble_count", t.active_rubble_count);
        d.set("total_vfx_events_routed", t.total_vfx_events_routed as i64);
        d.set(
            "superweapon_spectacles_triggered",
            t.superweapon_spectacles_triggered as i64,
        );
        d
    }

    #[func]
    pub fn get_recent_audio_events_array(&self) -> VarArray {
        let mut arr = VarArray::new();
        let events: &[SimAudioEvent] = if !self.recent_audio_events.is_empty() {
            &self.recent_audio_events
        } else {
            let count = (self.curr_frame.audio_event_count as usize)
                .min(self.curr_frame.audio_events.len());
            &self.curr_frame.audio_events[..count]
        };
        for ev in events {
            let mut d = VarDictionary::new();
            d.set("cue_id", ev.cue_id as i32);
            d.set("bus_id", ev.bus_id as i32);
            d.set("priority", ev.priority as i32);
            d.set("x_cm", ev.x_cm);
            d.set("y_cm", ev.y_cm);
            d.set("source_entity_id", ev.source_entity_id as i64);
            arr.push(&d.to_variant());
        }
        arr
    }

    #[func]
    pub fn is_world_cm_visible_to_viewer(&self, x_cm: i32, y_cm: i32) -> bool {
        let w = self.curr_frame.fow_width as i32;
        let h = self.curr_frame.fow_height as i32;
        if w <= 0 || h <= 0 {
            return false;
        }
        let tx = x_cm.div_euclid(TILE_SIZE_CM).clamp(0, w - 1) as usize;
        let ty = y_cm.div_euclid(TILE_SIZE_CM).clamp(0, h - 1) as usize;
        let idx = ty * (w as usize) + tx;
        self.curr_frame.fow_r8_grid.get(idx).copied().unwrap_or(0) == FOW_R8_VISIBLE
    }

    #[func]
    pub fn set_formation_preview_slots(&mut self, packed_xy_cm: PackedInt32Array) {
        self.formation_preview_slots_cm.clear();
        let slice = packed_xy_cm.as_slice();
        for &[x_cm, y_cm] in slice.as_chunks::<2>().0 {
            self.formation_preview_slots_cm.push((x_cm, y_cm));
        }
    }

    #[func]
    pub fn set_build_and_range_preview(
        &mut self,
        preview_rect_m: Vector4,
        preview_valid_state: i32,
        radius_ring_m: Vector4,
    ) {
        self.material_binder.update_build_and_range_preview(
            preview_rect_m,
            preview_valid_state,
            radius_ring_m,
        );
    }

    #[func]
    pub fn get_hud_telemetry(&self) -> VarDictionary {
        let mut d = VarDictionary::new();
        let h = &self.curr_frame.hud;
        d.set("tick", self.curr_frame.tick);
        d.set("fow_width", self.curr_frame.fow_width as i32);
        d.set("fow_height", self.curr_frame.fow_height as i32);
        d.set("visible_entity_count", self.curr_frame.visible_entity_count);
        d.set("projectile_count", self.curr_frame.projectile_count);
        d.set("cash", h.cash);
        d.set("power_produced", h.power_produced);
        d.set("power_consumed", h.power_consumed);
        d.set("power_state", h.power_state as i32);
        d.set("commander_xp_points", h.commander_xp_points as i32);
        d.set("active_doctrine_id", h.active_doctrine_id as i32);
        d.set("unlocked_powers_mask", h.unlocked_powers_mask as i32);
        d.set("xp_progress_pts", h.xp_progress_pts);
        d.set("entity_count", h.entity_count as i32);
        d.set("entity_cap", h.entity_cap as i32);
        d.set("match_outcome", h.match_outcome as i32);
        d.set("match_end_reason", h.match_end_reason as i32);
        d.set("anti_hide_reveal_ticks", h.anti_hide_reveal_ticks as i32);
        d.set("stalemate_warning_ticks", h.stalemate_warning_ticks as i32);
        d.set(
            "active_superweapon_count",
            h.active_superweapon_count as i32,
        );
        d.set(
            "superweapon_remaining_ticks",
            h.superweapon_remaining_ticks as i64,
        );
        d.set(
            "waypoint_segment_count",
            self.curr_frame.waypoint_segment_count as i32,
        );
        d.set(
            "rally_point_count",
            self.curr_frame.rally_point_count as i32,
        );
        d.set(
            "confirmation_line_count",
            self.confirmation_lines.len() as i32,
        );
        d.set(
            "external_hot_swap_atlases_loaded",
            self.material_binder.external_hot_swap_count as i32,
        );

        let power_cds: [i32; 6] = [
            h.power_cooldown_ticks[0] as i32,
            h.power_cooldown_ticks[1] as i32,
            h.power_cooldown_ticks[2] as i32,
            h.power_cooldown_ticks[3] as i32,
            h.power_cooldown_ticks[4] as i32,
            h.power_cooldown_ticks[5] as i32,
        ];
        d.set(
            "power_cooldown_ticks",
            &PackedInt32Array::from(power_cds.as_slice()),
        );

        let mut sw_arr = VarArray::new();
        let sw_count = (h.active_superweapon_count as usize).min(h.superweapons.len());
        for sw in &h.superweapons[..sw_count] {
            let mut swd = VarDictionary::new();
            swd.set("owner_slot", sw.owner_slot as i32);
            swd.set("state", sw.state as i32);
            swd.set("archetype_id", sw.archetype_id as i32);
            swd.set("remaining_ticks", sw.remaining_ticks as i64);
            sw_arr.push(&swd.to_variant());
        }
        d.set("superweapons", &sw_arr);

        let sel = &h.selected_entity;
        let mut sel_dict = VarDictionary::new();
        sel_dict.set("entity_id", sel.entity_id as i64);
        sel_dict.set("archetype_id", sel.archetype_id as i32);
        let sel_proto = self
            .archetypes
            .get(&sel.archetype_id)
            .map(|a| a.prototype_id.as_str())
            .unwrap_or("");
        let sel_proto_gs = GString::from(sel_proto);
        sel_dict.set("prototype_id", &sel_proto_gs);
        sel_dict.set("owner_slot", sel.owner_slot as i32);
        sel_dict.set("armor_class", sel.armor_class as i32);
        sel_dict.set("hp_current", sel.hp_current);
        sel_dict.set("hp_max", sel.hp_max);
        sel_dict.set("veterancy_rank", sel.veterancy_rank as i32);
        sel_dict.set("squad_alive", sel.squad_alive as i32);
        sel_dict.set("squad_max", sel.squad_max as i32);
        sel_dict.set("ammo_current", sel.ammo_current as i32);
        sel_dict.set("ammo_max", sel.ammo_max as i32);
        sel_dict.set("cargo_used", sel.cargo_used as i32);
        sel_dict.set("cargo_cap", sel.cargo_cap as i32);
        sel_dict.set("stance", sel.stance as i32);
        sel_dict.set("ability_count", sel.ability_count as i32);
        sel_dict.set("flags", sel.flags as i32);
        let ab_cds = [
            sel.ability_cooldown_ticks[0] as i32,
            sel.ability_cooldown_ticks[1] as i32,
        ];
        sel_dict.set(
            "ability_cooldown_ticks",
            &PackedInt32Array::from(ab_cds.as_slice()),
        );
        d.set("selected_entity", &sel_dict);

        let mut queues = VarArray::new();
        let q_len = (self.curr_frame.production_queue_count as usize)
            .min(self.curr_frame.production_queues.len());
        for q in &self.curr_frame.production_queues[..q_len] {
            let mut qd = VarDictionary::new();
            qd.set("producer_entity_id", q.producer_entity_id as i64);
            qd.set("prototype_hash_id", q.prototype_hash_id as i64);
            qd.set("category", q.category as i32);
            qd.set("queued_count", q.queued_count as i32);
            qd.set("is_paused", q.is_paused != 0);
            qd.set("progress_bps", q.progress_bps as i32);
            qd.set("remaining_ticks", q.remaining_ticks as i32);
            queues.push(&qd.to_variant());
        }
        d.set("production_queues", &queues);

        let mut pings = VarArray::new();
        let p_len = (self.curr_frame.tactical_ping_count as usize)
            .min(self.curr_frame.tactical_pings.len());
        for p in &self.curr_frame.tactical_pings[..p_len] {
            let mut pd = VarDictionary::new();
            pd.set("ping_type", p.ping_type as i32);
            pd.set("owner_slot", p.owner_slot as i32);
            pd.set("remaining_ticks", p.remaining_ticks as i32);
            pd.set("x_cm", p.x_cm);
            pd.set("y_cm", p.y_cm);
            pings.push(&pd.to_variant());
        }
        d.set("tactical_pings", &pings);

        let sh = &self.curr_frame.scenario_hud;
        let mut sh_dict = VarDictionary::new();
        sh_dict.set("active_scenario_hash", sh.active_scenario_hash as i64);
        sh_dict.set("highlight_control_hash", sh.highlight_control_hash as i64);
        sh_dict.set("objective_count", sh.objective_count as i32);
        let mut obj_arr = VarArray::new();
        let obj_len = (sh.objective_count as usize).min(sh.objectives.len());
        for obj in &sh.objectives[..obj_len] {
            let mut od = VarDictionary::new();
            od.set("objective_hash_id", obj.objective_hash_id as i64);
            od.set("state", obj.state as i32);
            od.set("is_bonus", obj.is_bonus != 0);
            od.set("progress_current", obj.progress_current as i32);
            od.set("progress_target", obj.progress_target as i32);
            obj_arr.push(&od.to_variant());
        }
        sh_dict.set("objectives", &obj_arr);
        d.set("scenario_hud", &sh_dict);

        let blip_len =
            (self.curr_frame.radar_blip_count as usize).min(self.curr_frame.radar_blips.len());
        let mut packed_blips = Vec::with_capacity(blip_len);
        for &b in &self.curr_frame.radar_blips[..blip_len] {
            packed_blips.push(b as i32);
        }
        let blips_arr = PackedInt32Array::from(packed_blips.as_slice());
        d.set("radar_blips", &blips_arr);

        d
    }
}

impl IronHorizonSimBridge {
    fn sculpt_vertical_slice_terrain(world: &mut SimWorld, map_w: u16, map_h: u16) {
        let cx = map_w / 2;
        let cy = map_h / 2;
        // Central elevated Tier-1 ridge with North & South ramps so terrain_chunk_builder renders cliffs & ramps.
        for ty in cy.saturating_sub(4)..=(cy + 4).min(map_h - 2) {
            for tx in cx.saturating_sub(5)..=(cx + 5).min(map_w - 2) {
                if ty == cy.saturating_sub(4) {
                    world
                        .terrain
                        .set_tile(tx, ty, TilePacked4B::ramp(0, CardinalDir::South, 2), 0);
                } else if ty == (cy + 4).min(map_h - 2) {
                    world
                        .terrain
                        .set_tile(tx, ty, TilePacked4B::ramp(0, CardinalDir::North, 2), 0);
                } else {
                    world
                        .terrain
                        .set_tile(tx, ty, TilePacked4B::flat_dry_land(1, 2), 0);
                }
            }
        }
    }

    fn populate_vertical_slice_forces(world: &mut SimWorld, map_w: u16, map_h: u16) {
        // Player 0 (ATC, South-West / West base)
        let _hq0 =
            world.spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 6, 8);
        let _pwr0 = world.spawn_starting_structure(
            0,
            prototype_hash_id_from_str("atc_fusion_plant"),
            12,
            8,
        );
        let _pwr0b = world.spawn_starting_structure(
            0,
            prototype_hash_id_from_str("atc_fusion_plant"),
            15,
            8,
        );
        let ref0 = world
            .spawn_starting_structure(0, prototype_hash_id_from_str("atc_supply_refinery"), 6, 14)
            .unwrap_or(INVALID_ENTITY_ID);
        let _bar0 = world.spawn_starting_structure(
            0,
            prototype_hash_id_from_str("atc_infantry_barracks"),
            11,
            14,
        );
        let _wf0 = world.spawn_starting_structure(
            0,
            prototype_hash_id_from_str("atc_war_factory"),
            15,
            14,
        );
        let _rad0 = world.spawn_starting_structure(
            0,
            prototype_hash_id_from_str("atc_drone_ew_hub"),
            20,
            8,
        );
        let _af0 = world.spawn_starting_structure(
            0,
            prototype_hash_id_from_str("atc_tactical_airfield"),
            20,
            13,
        );
        let _tur0 = world.spawn_starting_structure(
            0,
            prototype_hash_id_from_str("atc_laser_ciws_turret"),
            19,
            20,
        );

        let _ = world.spawn_supply_node(7, 21, 36_000, false);
        let _ = world.spawn_unit(
            0,
            prototype_hash_id_from_str("atc_mule_harvester"),
            2_400,
            5_700,
            ref0,
        );
        let _ = world.spawn_unit(
            0,
            prototype_hash_id_from_str("atc_sentinel_squad"),
            3_600,
            6_300,
            INVALID_ENTITY_ID,
        );
        let _ = world.spawn_unit(
            0,
            prototype_hash_id_from_str("atc_lancer_missile_squad"),
            4_200,
            6_300,
            INVALID_ENTITY_ID,
        );
        let _ = world.spawn_unit(
            0,
            prototype_hash_id_from_str("atc_vanguard_mbt"),
            5_100,
            6_600,
            INVALID_ENTITY_ID,
        );
        let _ = world.spawn_unit(
            0,
            prototype_hash_id_from_str("atc_hound_ew_rover"),
            5_700,
            6_300,
            INVALID_ENTITY_ID,
        );
        let _ = world.spawn_unit(
            0,
            prototype_hash_id_from_str("atc_command_mcr"),
            4_500,
            3_300,
            INVALID_ENTITY_ID,
        );
        let _ = world.spawn_unit(
            0,
            prototype_hash_id_from_str("atc_talon_strike_jet"),
            6_600,
            4_500,
            INVALID_ENTITY_ID,
        );

        // Player 1 (VID, opposing corner)
        let bx = map_w.saturating_sub(24);
        let by = map_h.saturating_sub(24);
        let _hq1 = world.spawn_starting_structure(
            1,
            prototype_hash_id_from_str("vid_command_hq"),
            bx + 12,
            by + 8,
        );
        let _pwr1 = world.spawn_starting_structure(
            1,
            prototype_hash_id_from_str("vid_reactor_core"),
            bx + 8,
            by + 8,
        );
        let ref1 = world
            .spawn_starting_structure(
                1,
                prototype_hash_id_from_str("vid_supply_refinery"),
                bx + 12,
                by + 14,
            )
            .unwrap_or(INVALID_ENTITY_ID);
        let _wf1 = world.spawn_starting_structure(
            1,
            prototype_hash_id_from_str("vid_war_factory"),
            bx + 6,
            by + 14,
        );
        let _ = world.spawn_supply_node(bx + 13, by + 20, 36_000, false);
        let _ = world.spawn_unit(
            1,
            prototype_hash_id_from_str("vid_titan_ore_crawler"),
            ((bx + 13) as i32) * 300,
            ((by + 18) as i32) * 300,
            ref1,
        );
        let _ = world.spawn_unit(
            1,
            prototype_hash_id_from_str("vid_shock_guards"),
            ((bx + 4) as i32) * 300,
            ((by + 12) as i32) * 300,
            INVALID_ENTITY_ID,
        );
        let _ = world.spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_mbt"),
            ((bx + 5) as i32) * 300,
            ((by + 16) as i32) * 300,
            INVALID_ENTITY_ID,
        );
    }

    fn build_archetype_visual_catalog(
        &mut self,
        registry: &FactionRegistry,
        manifest: &AssetManifest,
    ) {
        self.archetypes.clear();
        self.proto_hash_by_name.clear();

        // Archetype IDs in SimWorld::register_faction_registry start at 1 in exact BTreeMap order!
        let mut next_arch: u16 = 1;
        let mut next_unit_frame_by_faction = [0_u16; 3];
        let mut next_bldg_frame_by_faction = [0_u16; 3];

        for fb in registry.factions.values() {
            let f_slot = FactionVisualSlot::from_id_prefix(&fb.faction_id);

            for s in fb.structures.values() {
                let arch = next_arch;
                next_arch = next_arch.saturating_add(1);
                self.proto_hash_by_name
                    .insert(s.id.clone(), s.prototype_hash_id);

                let fw = s.footprint_tiles[0].max(1);
                let fh = s.footprint_tiles[1].max(1);
                let default_wh = match (fw.max(fh), fw.min(fh)) {
                    (1, 1) => (64, 64),
                    (2, _) => (112, 112),
                    (3, _) => (160, 144),
                    _ => (208, 192),
                };

                let f_idx = f_slot.map(|f| f as usize).unwrap_or(0);
                let mf_rec = manifest.entities.get(&s.id);
                let frame_wh = mf_rec.map(|r| r.frame_size_px).unwrap_or(default_wh);
                let base_frame = mf_rec
                    .map(|r| r.resolved_base_frame_idx)
                    .unwrap_or_else(|| {
                        let b = next_bldg_frame_by_faction[f_idx];
                        next_bldg_frame_by_faction[f_idx] = b.saturating_add(4);
                        b
                    });

                let has_turret = !s.weapons.is_empty();
                let (turret_base, droop_frame, pivot_m) = if let Some(r) = mf_rec {
                    (
                        r.turret_base_frame_idx,
                        r.barrel_droop_frame_idx,
                        sim_cm_to_godot_yup(
                            r.turret_pivot_cm[0],
                            r.turret_pivot_cm[1],
                            r.turret_pivot_cm[2],
                        ),
                    )
                } else if has_turret {
                    let tb = next_bldg_frame_by_faction[f_idx];
                    next_bldg_frame_by_faction[f_idx] = tb.saturating_add(17);
                    (tb, tb + 16, Vector3::new(0.0, 0.90, 0.0))
                } else {
                    (0, 0, Vector3::ZERO)
                };

                let half_x = (fw as f32) * 1.5;
                let half_z = (fh as f32) * 1.5;
                self.archetypes.insert(
                    arch,
                    ArchetypeVisualEntry {
                        archetype_id: arch,
                        prototype_id: s.id.clone(),
                        prototype_hash_id: s.prototype_hash_id,
                        faction: f_slot,
                        is_structure: true,
                        is_naval_only: s.id.ends_with("_naval_shipyard"),
                        is_infantry_or_hero: false,
                        is_aircraft: false,
                        is_strike_jet: false,
                        is_optical_stealth: false,
                        has_turret,
                        hull_directions: 1,
                        turret_directions: if has_turret { 16 } else { 0 },
                        base_frame_idx: base_frame,
                        turret_base_frame_idx: turret_base,
                        barrel_droop_frame_idx: droop_frame,
                        frame_size_px: frame_wh,
                        turret_pivot_offset_m: pivot_m,
                        pick_profile: ArchetypePickProfile {
                            is_structure: true,
                            is_aircraft: false,
                            half_extents_m: Vector3::new(half_x, 2.2, half_z),
                            ground_disc_radius_m: 0.0,
                        },
                    },
                );
            }

            for u in fb.units.values() {
                let arch = next_arch;
                next_arch = next_arch.saturating_add(1);
                self.proto_hash_by_name
                    .insert(u.id.clone(), u.prototype_hash_id);

                let is_infantry = matches!(u.production_category, ProductionCategory::Infantry)
                    || u.is_commando
                    || u.is_engineer;
                let is_aircraft = matches!(u.domain, NavDomain::Air);
                let is_strike_jet = is_aircraft && matches!(u.altitude_band, AltitudeBand::HighAlt);
                let is_optical_stealth = u.traits.iter().any(|t| {
                    t.starts_with("CloakRule") || t.contains("Cloak") || t == "optical_stealth"
                });
                let is_naval_only = matches!(u.domain, NavDomain::Naval);
                let has_turret = !is_infantry && !is_strike_jet && !u.weapons.is_empty();

                let f_idx = f_slot.map(|f| f as usize).unwrap_or(0);
                let mf_rec = manifest.entities.get(&u.id);

                let (hull_dirs, default_wh, consumed_frames) = if is_infantry {
                    (8_u8, (24_u16, 24_u16), 128_u16)
                } else if is_strike_jet {
                    (16_u8, (64_u16, 64_u16), 48_u16)
                } else {
                    let wh = if u.max_hp >= 1_800 {
                        (80_u16, 80_u16)
                    } else if u.max_hp >= 650 || u.is_harvester || u.is_mcr || is_aircraft {
                        (64_u16, 64_u16)
                    } else {
                        (48_u16, 48_u16)
                    };
                    (16_u8, wh, 16_u16)
                };

                let frame_wh = mf_rec.map(|r| r.frame_size_px).unwrap_or(default_wh);
                let base_frame = mf_rec
                    .map(|r| r.resolved_base_frame_idx)
                    .unwrap_or_else(|| {
                        let b = next_unit_frame_by_faction[f_idx];
                        next_unit_frame_by_faction[f_idx] = b.saturating_add(consumed_frames);
                        b
                    });

                let turret_dirs: u8 =
                    mf_rec
                        .map(|r| r.turret_directions)
                        .unwrap_or(if has_turret {
                            if u.max_hp >= 1_800 { 32 } else { 16 }
                        } else {
                            0
                        });
                let actual_has_turret = turret_dirs > 0;
                let (turret_base, droop_frame, pivot_m) = if let Some(r) = mf_rec {
                    (
                        r.turret_base_frame_idx,
                        r.barrel_droop_frame_idx,
                        sim_cm_to_godot_yup(
                            r.turret_pivot_cm[0],
                            r.turret_pivot_cm[1],
                            r.turret_pivot_cm[2],
                        ),
                    )
                } else if actual_has_turret {
                    let tb = next_unit_frame_by_faction[f_idx];
                    let count = (turret_dirs as u16) + 1;
                    next_unit_frame_by_faction[f_idx] = tb.saturating_add(count);
                    (tb, tb + (turret_dirs as u16), Vector3::new(0.0, 0.55, 0.0))
                } else {
                    (0, 0, Vector3::ZERO)
                };

                let half_extent = if is_infantry {
                    Vector3::new(0.95, 1.15, 0.95)
                } else if is_aircraft {
                    Vector3::new(1.55, 1.05, 1.55)
                } else {
                    Vector3::new(1.45, 1.25, 1.45)
                };

                self.archetypes.insert(
                    arch,
                    ArchetypeVisualEntry {
                        archetype_id: arch,
                        prototype_id: u.id.clone(),
                        prototype_hash_id: u.prototype_hash_id,
                        faction: f_slot,
                        is_structure: false,
                        is_naval_only,
                        is_infantry_or_hero: is_infantry,
                        is_aircraft,
                        is_strike_jet,
                        is_optical_stealth,
                        has_turret: actual_has_turret,
                        hull_directions: hull_dirs,
                        turret_directions: turret_dirs,
                        base_frame_idx: base_frame,
                        turret_base_frame_idx: turret_base,
                        barrel_droop_frame_idx: droop_frame,
                        frame_size_px: frame_wh,
                        turret_pivot_offset_m: pivot_m,
                        pick_profile: ArchetypePickProfile {
                            is_structure: false,
                            is_aircraft,
                            half_extents_m: half_extent,
                            ground_disc_radius_m: if is_aircraft { 1.85 } else { 1.35 },
                        },
                    },
                );
            }
        }

        // Also mirror `SimWorld::register_neutral_and_sub_entities_json` (`next_arch = 4000..`)
        if let Ok(doc) = parse_pure_int_json(NEUTRAL_SUB_JSON) {
            let mut neutral_arch: u16 = 4_000;
            for key in ["sub_entities", "neutral_entities", "entities"] {
                if let Some(arr) = doc.get_field(key).and_then(PureIntJsonValue::as_array) {
                    for item in arr {
                        let Some(id_str) = item.get_field("id").and_then(PureIntJsonValue::as_str)
                        else {
                            continue;
                        };
                        let arch = neutral_arch;
                        neutral_arch = neutral_arch.saturating_add(1);
                        let proto_hash = prototype_hash_id_from_str(id_str);
                        self.proto_hash_by_name
                            .insert(String::from(id_str), proto_hash);
                        let mf_rec = manifest.entities.get(id_str);
                        let f_slot =
                            mf_rec.and_then(|r| FactionVisualSlot::from_id_prefix(&r.atlas_id));
                        let category = item
                            .get_field("category")
                            .and_then(PureIntJsonValue::as_str)
                            .unwrap_or("");
                        let is_structure =
                            matches!(category, "SupplyNode" | "NeutralStructure" | "CivGarrison");
                        let domain_str = item
                            .get_field("domain")
                            .and_then(PureIntJsonValue::as_str)
                            .unwrap_or("Ground");
                        let is_aircraft = domain_str == "Air";
                        let is_naval_only = domain_str == "Naval";
                        let hull_dirs = mf_rec.map(|r| r.hull_directions).unwrap_or(1);
                        let frame_wh = mf_rec.map(|r| r.frame_size_px).unwrap_or((64, 64));
                        let base_frame = mf_rec.map(|r| r.resolved_base_frame_idx).unwrap_or(0);

                        self.archetypes.insert(
                            arch,
                            ArchetypeVisualEntry {
                                archetype_id: arch,
                                prototype_id: String::from(id_str),
                                prototype_hash_id: proto_hash,
                                faction: f_slot,
                                is_structure,
                                is_naval_only,
                                is_infantry_or_hero: false,
                                is_aircraft,
                                is_strike_jet: false,
                                is_optical_stealth: false,
                                has_turret: false,
                                hull_directions: hull_dirs,
                                turret_directions: 0,
                                base_frame_idx: base_frame,
                                turret_base_frame_idx: 0,
                                barrel_droop_frame_idx: 0,
                                frame_size_px: frame_wh,
                                turret_pivot_offset_m: Vector3::ZERO,
                                pick_profile: ArchetypePickProfile {
                                    is_structure,
                                    is_aircraft,
                                    half_extents_m: Vector3::new(1.5, 1.5, 1.5),
                                    ground_disc_radius_m: if is_aircraft { 1.4 } else { 1.2 },
                                },
                            },
                        );
                    }
                }
            }
        }
    }

    fn advance_single_sim_tick(&mut self) {
        let Some(turn_id) = self.sim_world.as_deref().map(SimulationWorld::current_tick) else {
            return;
        };
        let Some(player_count) = self
            .transport
            .poll_ready_turn(turn_id, &mut self.turn_batches_scratch)
        else {
            return;
        };

        // Swap prev_frame <-> curr_frame with 0 heap allocations (`SPEC.md` §3 / §8.2).
        core::mem::swap(&mut self.prev_frame, &mut self.curr_frame);
        self.rebuild_prev_lookup_indices_from_prev();

        let mut all_cmd_views: Vec<LockstepCommandView<'_>> = Vec::with_capacity(16);
        for batch in self.turn_batches_scratch.iter().take(player_count as usize) {
            for idx in 0..(batch.command_count() as u32) {
                if let Some(view) = batch.command_at(idx) {
                    all_cmd_views.push(view);
                }
            }
        }

        let Some(world) = self.sim_world.as_mut() else {
            return;
        };
        world.step_tick(&all_cmd_views);
        let viewer = self.local_viewer_slot;
        let inspected = self.inspected_entity_id;
        self.curr_frame.with_buffer(|buf| {
            world.extract_render_state(viewer, buf, inspected);
        });
        if self.terrain_chunks.sync_dirty_chunks(&**world) > 0 {
            self.minimap_terrain_rgba = Self::bake_terrain_minimap_rgba(world);
        }

        let fow_len = (self.curr_frame.fow_width as usize) * (self.curr_frame.fow_height as usize);
        self.material_binder.on_sim_tick_advanced(
            self.curr_frame.tick,
            &self.curr_frame.fow_r8_grid[..fow_len],
        );

        let aud_len =
            (self.curr_frame.audio_event_count as usize).min(self.curr_frame.audio_events.len());
        for ev in &self.curr_frame.audio_events[..aud_len] {
            if self.recent_audio_events.len() < 128 {
                self.recent_audio_events.push(*ev);
            }
        }
        self.vfx_engine.on_sim_tick(
            &self.curr_frame,
            Some(&**world),
            &self.archetypes,
            self.local_viewer_slot,
        );
    }

    fn rebuild_prev_lookup_indices_from_curr(&mut self) {
        self.prev_entity_index_by_id.fill(u16::MAX);
        let count =
            (self.curr_frame.visible_entity_count as usize).min(self.curr_frame.entities.len());
        for (idx, ent) in self.curr_frame.entities[..count].iter().enumerate() {
            let eid = ent.entity_id as usize;
            if eid >= self.prev_entity_index_by_id.len() {
                self.prev_entity_index_by_id.resize(eid + 256, u16::MAX);
            }
            self.prev_entity_index_by_id[eid] = idx as u16;
        }
        self.prev_proj_index_by_id.clear();
        let p_count =
            (self.curr_frame.projectile_count as usize).min(self.curr_frame.projectiles.len());
        for (idx, p) in self.curr_frame.projectiles[..p_count].iter().enumerate() {
            self.prev_proj_index_by_id
                .insert(p.projectile_id, idx as u16);
        }
    }

    fn rebuild_prev_lookup_indices_from_prev(&mut self) {
        self.prev_entity_index_by_id.fill(u16::MAX);
        let count =
            (self.prev_frame.visible_entity_count as usize).min(self.prev_frame.entities.len());
        for (idx, ent) in self.prev_frame.entities[..count].iter().enumerate() {
            let eid = ent.entity_id as usize;
            if eid >= self.prev_entity_index_by_id.len() {
                self.prev_entity_index_by_id.resize(eid + 256, u16::MAX);
            }
            self.prev_entity_index_by_id[eid] = idx as u16;
        }
        self.prev_proj_index_by_id.clear();
        let p_count =
            (self.prev_frame.projectile_count as usize).min(self.prev_frame.projectiles.len());
        for (idx, p) in self.prev_frame.projectiles[..p_count].iter().enumerate() {
            self.prev_proj_index_by_id
                .insert(p.projectile_id, idx as u16);
        }
    }

    fn prev_entity(&self, entity_id: u32) -> Option<&RenderEntityPacked> {
        let idx = *self.prev_entity_index_by_id.get(entity_id as usize)?;
        if idx == u16::MAX {
            return None;
        }
        let ent = self.prev_frame.entities.get(idx as usize)?;
        if ent.entity_id == entity_id {
            Some(ent)
        } else {
            None
        }
    }

    fn decay_confirmation_lines(&mut self, dt_sec: f32) {
        if dt_sec <= 0.0 {
            return;
        }
        self.confirmation_lines.retain_mut(|line| {
            line.remaining_sec -= dt_sec;
            line.remaining_sec > 0.01
        });
    }

    ///Interpolated `384` Projectiles (`map_neutral_props_atlas` frames `2..18`) + Formation Markers + `dev_inspector` accessors.
    pub fn sim_world_ref(&self) -> Option<&SimWorld> {
        self.sim_world.as_deref()
    }

    pub fn curr_frame_ref(&self) -> &RenderFrameArena {
        &self.curr_frame
    }

    pub fn multimesh_pools_ref(&self) -> Option<&MultiMeshPoolManager> {
        self.multimesh_pools.as_ref()
    }

    pub fn external_hot_swap_atlas_count(&self) -> u32 {
        self.material_binder.external_hot_swap_count
    }

    fn sync_visual_frame(&mut self, alpha: f32) {
        self.sync_visual_frame_with_dt(alpha, 0.0);
    }

    fn sync_visual_frame_with_dt(&mut self, alpha: f32, dt_sec: f32) {
        if self.multimesh_pools.is_none() {
            return;
        }
        let snap = self.snap_quarter_turn;
        let viewer = self.local_viewer_slot;
        let high_contrast = self.high_contrast_team_colors;

        let vis_count =
            (self.curr_frame.visible_entity_count as usize).min(self.curr_frame.entities.len());

        if let Some(pools) = self.multimesh_pools.as_mut() {
            pools.begin_all_frames();
        }

        for idx in 0..vis_count {
            let ent = self.curr_frame.entities[idx];
            if ent.entity_id == 0 {
                continue;
            }
            let prev = self.prev_entity(ent.entity_id);
            let pose = interpolate_entity_pose(prev, &ent, alpha);
            let team_color = okabe_ito_team_color(ent.owner_slot, viewer, high_contrast);

            let arch = self.archetypes.get(&ent.archetype_bucket_id).cloned();
            let Some(arch) = arch else {
                // Neutral supply node / crate / prop -> NeutralProps (`0 = standard`, `1 = rich`)
                let neutral_frame: u16 = u16::from((ent.custom_state & 1) != 0);
                let custom = pack_entity_instance_custom_fp16_safe(neutral_frame, &ent, false);
                if let Some(pools) = self.multimesh_pools.as_mut()
                    && let Some(b) = pools.bucket_mut(MultiMeshBucketKey::NeutralProps)
                {
                    let _ = b.push_instance(
                        Transform3D::new(Basis::IDENTITY, pose.world_pos),
                        team_color,
                        custom,
                    );
                }
                continue;
            };

            let w_m = (arch.frame_size_px.0 as f32) * METERS_PER_PIXEL;
            let faction_opt = arch.faction;
            let faction = faction_opt.unwrap_or(FactionVisualSlot::Atc);

            if arch.is_structure {
                let dmg_offset = if ent.hp_ratio_bps == 0 {
                    3
                } else if ent.hp_ratio_bps < 2_500 {
                    2
                } else if ent.hp_ratio_bps < 5_000 {
                    1
                } else {
                    0
                };
                let frame_idx = arch.base_frame_idx.saturating_add(dmg_offset);
                let custom = pack_entity_instance_custom_fp16_safe(frame_idx, &ent, true);
                let body_key = if faction_opt.is_none() {
                    MultiMeshBucketKey::NeutralProps
                } else if arch.is_naval_only {
                    MultiMeshBucketKey::NavalHull(faction)
                } else {
                    MultiMeshBucketKey::BuildingsBody(faction)
                };
                if let Some(pools) = self.multimesh_pools.as_mut()
                    && let Some(b) = pools.bucket_mut(body_key)
                {
                    let _ = b.push_instance(
                        Transform3D::new(Basis::IDENTITY, pose.world_pos),
                        team_color,
                        custom,
                    );
                }

                if arch.has_turret {
                    let blackout_or_emp = (ent.flags
                        & (core_sim::RenderEntityFlags::TOTAL_BLACKOUT_DROOP
                            | core_sim::RenderEntityFlags::EMP_DISABLED))
                        != 0;
                    let t_frame = if blackout_or_emp {
                        arch.barrel_droop_frame_idx
                    } else {
                        let t_dir = quantize_direction_index(
                            pose.turret_yaw_cdeg,
                            snap,
                            arch.turret_directions,
                        );
                        arch.turret_base_frame_idx + (t_dir as u16)
                    };
                    let t_custom = pack_entity_instance_custom_fp16_safe(t_frame, &ent, false);
                    let t_key = if arch.is_naval_only {
                        MultiMeshBucketKey::NavalTurret(faction)
                    } else {
                        MultiMeshBucketKey::BuildingsTurret(faction)
                    };
                    if let Some(pools) = self.multimesh_pools.as_mut()
                        && let Some(tb) = pools.bucket_mut(t_key)
                    {
                        let _ = tb.push_instance(
                            Transform3D::new(
                                Basis::IDENTITY,
                                pose.world_pos + arch.turret_pivot_offset_m,
                            ),
                            team_color,
                            t_custom,
                        );
                    }
                }
            } else if arch.is_infantry_or_hero {
                let dir_8 = quantize_direction_index(pose.hull_yaw_cdeg, snap, 8);
                let members = ent.squad_alive.clamp(1, 5);
                for m_idx in 0..members {
                    let (fwd_m, right_m) = squad_member_local_offset_m(m_idx, members);
                    let world_offset =
                        rotate_local_offset_to_godot_xz(fwd_m, right_m, pose.hull_yaw_cdeg);
                    let phase_frame = ent.anim_frame.wrapping_add(m_idx & 1);
                    let frame_idx = compute_infantry_128_frame_idx(
                        arch.base_frame_idx,
                        ent.anim_clip,
                        dir_8,
                        phase_frame,
                    );
                    let custom = pack_entity_instance_custom_fp16_safe(frame_idx, &ent, false);
                    if let Some(pools) = self.multimesh_pools.as_mut()
                        && let Some(b) = pools.bucket_mut(MultiMeshBucketKey::UnitsHull(faction))
                    {
                        let _ = b.push_instance(
                            Transform3D::new(Basis::IDENTITY, pose.world_pos + world_offset),
                            team_color,
                            custom,
                        );
                    }
                }
            } else {
                let dir = quantize_direction_index(pose.hull_yaw_cdeg, snap, arch.hull_directions);
                let frame_idx = if arch.is_strike_jet {
                    let bank = quantize_strike_jet_bank_state(pose.roll_cdeg);
                    arch.base_frame_idx + (bank as u16) * 16 + (dir as u16)
                } else {
                    arch.base_frame_idx + (dir as u16)
                };
                let custom = pack_entity_instance_custom_fp16_safe(frame_idx, &ent, false);
                let hull_key = if faction_opt.is_none() {
                    MultiMeshBucketKey::NeutralProps
                } else if arch.is_naval_only {
                    MultiMeshBucketKey::NavalHull(faction)
                } else {
                    MultiMeshBucketKey::UnitsHull(faction)
                };
                if let Some(pools) = self.multimesh_pools.as_mut()
                    && let Some(b) = pools.bucket_mut(hull_key)
                {
                    let _ = b.push_instance(
                        Transform3D::new(Basis::IDENTITY, pose.world_pos),
                        team_color,
                        custom,
                    );
                }

                if arch.has_turret {
                    let blackout_or_emp = (ent.flags
                        & (core_sim::RenderEntityFlags::TOTAL_BLACKOUT_DROOP
                            | core_sim::RenderEntityFlags::EMP_DISABLED))
                        != 0;
                    let t_frame = if blackout_or_emp {
                        arch.barrel_droop_frame_idx
                    } else {
                        let t_dir = quantize_direction_index(
                            pose.turret_yaw_cdeg,
                            snap,
                            arch.turret_directions,
                        );
                        arch.turret_base_frame_idx + (t_dir as u16)
                    };
                    let t_custom = pack_entity_instance_custom_fp16_safe(t_frame, &ent, false);
                    let t_key = if arch.is_naval_only {
                        MultiMeshBucketKey::NavalTurret(faction)
                    } else {
                        MultiMeshBucketKey::UnitsTurret(faction)
                    };
                    if let Some(pools) = self.multimesh_pools.as_mut()
                        && let Some(tb) = pools.bucket_mut(t_key)
                    {
                        let _ = tb.push_instance(
                            Transform3D::new(
                                Basis::IDENTITY,
                                pose.world_pos + arch.turret_pivot_offset_m,
                            ),
                            team_color,
                            t_custom,
                        );
                    }
                }
            }

            // Selection ring overlay + floating Health/Veterancy bar (`Damaged & Selected`)
            if self.selected_unit_ids.contains(&ent.entity_id) {
                let ring_scale = if arch.is_structure { w_m * 1.18 } else { 3.45 };
                let ring_xform =
                    selection_ring_transform(pose.world_pos, ring_scale, self.cam_azimuth_cdeg);
                let ring_custom = pack_selection_ring_custom_fp16_safe(10_000, 0);
                if let Some(pools) = self.multimesh_pools.as_mut()
                    && let Some(rb) = pools.bucket_mut(MultiMeshBucketKey::OverlaySelectionRings)
                {
                    let _ = rb.push_instance(
                        ring_xform,
                        Color::from_rgba(0.22, 0.95, 0.55, 0.92),
                        ring_custom,
                    );
                    if ent.hp_ratio_bps < 10_000 || ent.veterancy_rank > 0 {
                        let (bar_w, bar_h, lift_y, fwd_bias) = health_bar_billboard_layout(
                            arch.frame_size_px,
                            arch.is_structure,
                            arch.has_turret,
                        );
                        let bar_xform = health_bar_billboard_transform(
                            pose.world_pos,
                            bar_w,
                            bar_h,
                            lift_y,
                            fwd_bias,
                            self.cam_azimuth_cdeg,
                        );
                        let bar_custom =
                            pack_health_bar_custom_fp16_safe(ent.hp_ratio_bps, ent.veterancy_rank);
                        let _ = rb.push_instance(
                            bar_xform,
                            Color::from_rgba(0.22, 0.95, 0.55, 0.96),
                            bar_custom,
                        );
                    }
                }
            }
        }

        // Interpolated Projectiles (`<= 384`, frames `2..18` in `map_neutral_props_atlas`)
        let p_count =
            (self.curr_frame.projectile_count as usize).min(self.curr_frame.projectiles.len());
        for idx in 0..p_count {
            let proj = self.curr_frame.projectiles[idx];
            let prev_p = self
                .prev_proj_index_by_id
                .get(&proj.projectile_id)
                .and_then(|&pi| self.prev_frame.projectiles.get(pi as usize))
                .filter(|cand| cand.projectile_id == proj.projectile_id);
            let (pos_g, yaw_cdeg, _) = interpolate_projectile_pose(prev_p, &proj, alpha);
            let dir_16 = quantize_direction_index(yaw_cdeg, snap, 16) as u16;
            let proj_frame = (2 + dir_16) as f32;
            let p_col = okabe_ito_team_color(proj.owner_slot, viewer, high_contrast);
            let p_custom = Color::from_rgba(proj_frame, 31.0, 63.0, 255.0);
            if let Some(pools) = self.multimesh_pools.as_mut()
                && let Some(pb) = pools.bucket_mut(MultiMeshBucketKey::Projectiles)
            {
                let _ = pb.push_instance(Transform3D::new(Basis::IDENTITY, pos_g), p_col, p_custom);
            }
        }

        // Waypoint segments (`<= 256`), Rally points (`<= 32`), `1.0s` Fading Confirmation Lines, & Formation Markers
        let sample_z_cm = |x_cm: i32, y_cm: i32| -> i32 {
            self.sim_world
                .as_deref()
                .map(|w| w.terrain.sample_surface_z_cm(x_cm, y_cm, NavDomain::Ground))
                .unwrap_or(0)
        };
        let wp_len = (self.curr_frame.waypoint_segment_count as usize)
            .min(self.curr_frame.waypoint_segments.len());
        for idx in 0..wp_len {
            let seg = self.curr_frame.waypoint_segments[idx];
            let z0_cm = sample_z_cm(seg.x0_cm, seg.y0_cm);
            let z1_cm = sample_z_cm(seg.x1_cm, seg.y1_cm);
            if let Some(xform) = Self::ribbon_segment_transform(
                seg.x0_cm, seg.y0_cm, z0_cm, seg.x1_cm, seg.y1_cm, z1_cm, 0.24,
            ) {
                let col = match seg.order_type {
                    1 | 2 => Color::from_rgba(1.0, 0.32, 0.20, 0.85),
                    _ => Color::from_rgba(0.25, 0.90, 0.48, 0.82),
                };
                let custom = Color::from_rgba(1.0, 2_047.0, seg.order_type as f32, 2_047.0);
                if let Some(pools) = self.multimesh_pools.as_mut()
                    && let Some(wb) = pools.bucket_mut(MultiMeshBucketKey::OverlayWaypointSegments)
                {
                    let _ = wb.push_instance(xform, col, custom);
                }
            }
        }

        let rl_len =
            (self.curr_frame.rally_point_count as usize).min(self.curr_frame.rally_points.len());
        for idx in 0..rl_len {
            let rl = self.curr_frame.rally_points[idx];
            let z0_cm = sample_z_cm(rl.origin_x_cm, rl.origin_y_cm);
            let z1_cm = sample_z_cm(rl.target_x_cm, rl.target_y_cm);
            if let Some(xform) = Self::ribbon_segment_transform(
                rl.origin_x_cm,
                rl.origin_y_cm,
                z0_cm,
                rl.target_x_cm,
                rl.target_y_cm,
                z1_cm,
                0.28,
            ) {
                let col = Color::from_rgba(0.98, 0.78, 0.18, 0.85);
                let custom = Color::from_rgba(2.0, 2_047.0, rl.category as f32, 2_047.0);
                if let Some(pools) = self.multimesh_pools.as_mut()
                    && let Some(rb) = pools.bucket_mut(MultiMeshBucketKey::OverlayRallySegments)
                {
                    let _ = rb.push_instance(xform, col, custom);
                }
            }
        }

        for line in &self.confirmation_lines {
            let z0_cm = sample_z_cm(line.x0_cm, line.y0_cm);
            let z1_cm = sample_z_cm(line.x1_cm, line.y1_cm);
            if let Some(xform) = Self::ribbon_segment_transform(
                line.x0_cm, line.y0_cm, z0_cm, line.x1_cm, line.y1_cm, z1_cm, 0.30,
            ) {
                let fade = line.remaining_sec.clamp(0.0, 1.0);
                let col = match line.order_kind {
                    1 | 2 => Color::from_rgba(1.0, 0.30, 0.18, fade),
                    _ => Color::from_rgba(0.20, 0.96, 0.58, fade),
                };
                let fade_u11 = ((fade * 2_047.0).round() as i32).clamp(0, 2_047) as f32;
                let custom = Color::from_rgba(3.0, fade_u11, line.order_kind as f32, 2_047.0);
                if let Some(pools) = self.multimesh_pools.as_mut()
                    && let Some(cb) = pools.bucket_mut(MultiMeshBucketKey::OverlayConfirmationLines)
                {
                    let _ = cb.push_instance(xform, col, custom);
                }
            }
        }

        let marker_basis = Basis::IDENTITY.scaled(Vector3::new(1.3, 1.0, 1.3));
        for &(fx_cm, fy_cm) in &self.formation_preview_slots_cm {
            let fz_cm = sample_z_cm(fx_cm, fy_cm);
            let gp = sim_cm_to_godot_yup(fx_cm, fy_cm, fz_cm);
            let custom = Color::from_rgba(4.0, 2_047.0, 0.0, 2_047.0);
            if let Some(pools) = self.multimesh_pools.as_mut()
                && let Some(fb) = pools.bucket_mut(MultiMeshBucketKey::OverlayFormationMarkers)
            {
                let _ = fb.push_instance(
                    Transform3D::new(marker_basis, Vector3::new(gp.x, gp.y + 0.05, gp.z)),
                    Color::from_rgba(0.26, 0.90, 0.98, 0.88),
                    custom,
                );
            }
        }

        if let Some(pools) = self.multimesh_pools.as_mut() {
            self.vfx_engine.update_and_emit(
                dt_sec,
                alpha,
                &self.curr_frame,
                &self.prev_frame,
                &self.prev_entity_index_by_id,
                self.sim_world.as_deref(),
                &self.archetypes,
                pools,
                viewer,
                self.cam_azimuth_cdeg,
                snap,
            );
            pools.finalize_all_frames();
        }
    }

    fn ribbon_segment_transform(
        x0_cm: i32,
        y0_cm: i32,
        z0_cm: i32,
        x1_cm: i32,
        y1_cm: i32,
        z1_cm: i32,
        thickness_m: f32,
    ) -> Option<Transform3D> {
        let p0 = sim_cm_to_godot_yup(x0_cm, y0_cm, z0_cm);
        let p1 = sim_cm_to_godot_yup(x1_cm, y1_cm, z1_cm);
        let delta = p1 - p0;
        let len = (delta.x * delta.x + delta.z * delta.z).sqrt();
        if len < 0.05 {
            return None;
        }
        let dir_x = delta.x / len;
        let dir_z = delta.z / len;
        let right = Vector3::new(-dir_z * thickness_m, 0.0, dir_x * thickness_m);
        let up = Vector3::new(0.0, 1.0, 0.0);
        let fwd = Vector3::new(dir_x * len, delta.y, dir_z * len);
        let mid = Vector3::new(
            (p0.x + p1.x) * 0.5,
            (p0.y + p1.y) * 0.5 + 0.06,
            (p0.z + p1.z) * 0.5,
        );
        Some(Transform3D::new(Basis::from_cols(right, up, fwd), mid))
    }

    fn bake_terrain_minimap_rgba(world: &SimWorld) -> Vec<u8> {
        let tiles = world.terrain_tiles();
        let mut rgba = Vec::with_capacity(tiles.len() * 4);
        for tile in tiles {
            let (r, g, b): (u8, u8, u8) = if tile.is_deep_naval_only() {
                (28, 72, 118)
            } else if tile.is_flooded()
                || ((tile.passability_mask() & core_sim::PassabilityBits::GROUND) == 0
                    && (tile.passability_mask() & core_sim::PassabilityBits::AMPHIBIOUS) != 0)
            {
                (44, 102, 134)
            } else {
                let tier_boost = tile.base_elevation().saturating_mul(22);
                match tile.biome_splat() & 0x03 {
                    1 => (
                        140_u8.saturating_add(tier_boost),
                        126_u8.saturating_add(tier_boost),
                        94_u8.saturating_add(tier_boost),
                    ),
                    2 => (
                        108_u8.saturating_add(tier_boost),
                        114_u8.saturating_add(tier_boost),
                        102_u8.saturating_add(tier_boost),
                    ),
                    3 => (
                        116_u8.saturating_add(tier_boost),
                        102_u8.saturating_add(tier_boost),
                        88_u8.saturating_add(tier_boost),
                    ),
                    _ => (
                        76_u8.saturating_add(tier_boost),
                        110_u8.saturating_add(tier_boost),
                        74_u8.saturating_add(tier_boost),
                    ),
                }
            };
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
        rgba
    }

    #[allow(clippy::too_many_arguments)]
    fn finalize_world_boot(
        &mut self,
        world: Box<SimWorld>,
        registry: FactionRegistry,
        manifest: AssetManifest,
        player_count: u8,
        has_navigable_water: bool,
        map_id: String,
        map_hash_sha256: String,
        preset_id: String,
    ) {
        let has_naval =
            has_navigable_water || world.terrain_tiles().iter().any(|t| t.is_deep_naval_only());
        let plan =
            MatchAtlasLoadPlan::new(&[FactionVisualSlot::Atc, FactionVisualSlot::Vid], has_naval);
        self.finalize_world_boot_with_plan(
            world,
            registry,
            manifest,
            player_count,
            has_naval,
            map_id,
            map_hash_sha256,
            preset_id,
            plan,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn finalize_world_boot_with_plan(
        &mut self,
        world: Box<SimWorld>,
        registry: FactionRegistry,
        manifest: AssetManifest,
        player_count: u8,
        has_navigable_water: bool,
        map_id: String,
        map_hash_sha256: String,
        preset_id: String,
        plan: MatchAtlasLoadPlan,
    ) {
        let width = world.map_width();
        let height = world.map_height();

        self.build_archetype_visual_catalog(&registry, &manifest);
        self.asset_manifest = Some(manifest);
        self.faction_registry = registry;
        self.local_viewer_slot = 0;
        self.inspected_entity_id = INVALID_ENTITY_ID;
        self.selected_unit_ids.clear();
        self.confirmation_lines.clear();
        self.formation_preview_slots_cm.clear();
        self.transport = LocalLoopbackTransport::new(player_count.clamp(1, 8), 0);
        self.prev_frame = RenderFrameArena::new(width, height);
        self.curr_frame = RenderFrameArena::new(width, height);
        self.tick_accum_sec = 0.0;
        self.render_interp_alpha = 1.0;
        self.loaded_map_id = map_id;
        self.loaded_map_hash_sha256 = map_hash_sha256;
        self.loaded_preset_id = preset_id;
        self.loaded_player_count = player_count.clamp(1, 8);
        self.loaded_has_navigable_water = has_navigable_water;
        self.active_scenario_meta = None;

        // Initial render-state extraction into both prev_frame & curr_frame (0 mid-match heap allocs).
        let viewer = self.local_viewer_slot;
        let inspected = self.inspected_entity_id;
        self.curr_frame.with_buffer(|buf| {
            world.extract_render_state(viewer, buf, inspected);
        });
        self.rebuild_prev_lookup_indices_from_curr();
        self.prev_frame.with_buffer(|buf| {
            world.extract_render_state(viewer, buf, inspected);
        });

        let has_naval =
            has_navigable_water || world.terrain_tiles().iter().any(|t| t.is_deep_naval_only());
        self.loaded_has_navigable_water = has_naval;

        self.terrain_chunks.teardown();
        self.material_binder.teardown();
        self.vfx_engine.teardown();
        self.recent_audio_events.clear();
        if let Some(mut old_pools) = self.multimesh_pools.take() {
            old_pools.teardown();
        }
        if let Some(old_root) = self.world_visual_root.take() {
            let mut base = self.base_mut();
            if old_root.get_parent().is_some() {
                base.remove_child(&old_root);
            }
            drop(base);
            old_root.free();
        }
        let mut visual_root = Node3D::new_alloc();
        visual_root.set_name("WorldVisualRoot");
        self.base_mut().add_child(&visual_root);

        let mut pools = MultiMeshPoolManager::allocate_for_match(plan.clone(), visual_root.clone());
        let fow_total = (width as usize) * (height as usize);
        if let Some(mf) = self.asset_manifest.as_ref() {
            self.material_binder.initialize_for_match(
                (width, height),
                &self.curr_frame.fow_r8_grid[..fow_total],
                &plan,
                mf,
                &mut self.terrain_chunks,
                &mut pools,
            );
            self.vfx_engine
                .initialize_for_match(&mf.vfx_clips, Some(visual_root.clone()));
        }
        self.terrain_chunks
            .initialize_all_chunks(&*world, visual_root.clone());

        let cx_m = (self.loaded_first_spawn_cm.0 as f32) * 0.01;
        let cz_m = (self.loaded_first_spawn_cm.1 as f32) * 0.01;
        self.terrain_chunks.apply_chunk_frustum_culling(
            cx_m - 160.0,
            cz_m - 160.0,
            cx_m + 160.0,
            cz_m + 160.0,
        );

        self.minimap_terrain_rgba = Self::bake_terrain_minimap_rgba(&world);
        self.multimesh_pools = Some(pools);
        self.world_visual_root = Some(visual_root);
        self.sim_world = Some(world);

        self.sync_visual_frame(1.0);
    }

    fn boot_official_map_data(
        &mut self,
        map: OfficialMapData,
        preset_name: &str,
        seed: u64,
        ai_enabled: bool,
    ) -> bool {
        let Ok(built) =
            Self::build_official_map_world_and_meta(&map, preset_name, seed, ai_enabled)
        else {
            return false;
        };
        self.loaded_first_spawn_cm = built.first_spawn_cm;
        self.finalize_world_boot(
            built.world,
            built.registry,
            built.manifest,
            built.player_count,
            built.has_navigable_water,
            built.map_id,
            built.map_hash_sha256,
            built.preset_id,
        );
        true
    }

    fn build_official_map_world_and_meta(
        map: &OfficialMapData,
        preset_name: &str,
        seed: u64,
        ai_enabled: bool,
    ) -> Result<BuiltOfficialMapState, &'static str> {
        let balance = BalanceMatrix::from_json_str(BALANCE_JSON).map_err(|_| "bad_balance")?;
        let sockets = SocketTables::from_json_str(SOCKETS_JSON).map_err(|_| "bad_sockets")?;
        let mut registry = FactionRegistry::new();
        registry
            .load_json_str(MINI_FACTIONS_JSON, true)
            .map_err(|_| "bad_factions")?;
        let manifest = AssetManifest::from_json_str(ASSET_MANIFEST_JSON).map_err(|_| "bad_mf")?;

        let requested = preset_name.trim();
        let resolved_preset = if !requested.is_empty() && map.find_preset(requested).is_some() {
            requested
        } else {
            map.spawn_presets
                .first()
                .map(|p| p.preset_id.as_str())
                .ok_or("no_presets")?
        };
        let preset = map.find_preset(resolved_preset).ok_or("missing_preset")?;
        let player_count = preset.spawns.len().clamp(2, 8);
        let mut faction_ids: Vec<&'static str> = Vec::with_capacity(player_count);
        for idx in 0..player_count {
            faction_ids.push(if idx % 2 == 0 { "atc" } else { "vid" });
        }

        let mut world = Box::new(SimWorld::new(
            map.width, map.height, seed, true, balance, sockets,
        ));
        world
            .register_faction_registry(&registry)
            .map_err(|_| "build_world_failed")?;
        apply_official_map_to_world(map, &mut world, resolved_preset, &registry, &faction_ids)
            .map_err(|_| "build_world_failed")?;

        if ai_enabled {
            let personalities = [
                AiPersonality::Balanced,
                AiPersonality::ArmorSpearhead,
                AiPersonality::AirDrone,
                AiPersonality::SiegeTurtle,
                AiPersonality::AmbushSwarm,
            ];
            for (idx, spawn) in preset.spawns.iter().enumerate() {
                if spawn.slot_index == 0 {
                    continue;
                }
                let cfg = AiPlayerConfig {
                    difficulty: AiDifficulty::Standard,
                    personality: personalities[idx % personalities.len()],
                    weather: AiWeatherModifiers::default(),
                    sub_commander_hash: 0,
                };
                let _ = world.configure_ai_player_from_registry(
                    spawn.slot_index,
                    &registry,
                    Some(faction_ids[idx % faction_ids.len()]),
                    cfg,
                );
            }
        }
        world.refresh_sensors_now();

        let first_spawn_cm = preset
            .spawns
            .first()
            .map(|s| {
                (
                    (s.hq_tile_x as i32) * TILE_SIZE_CM + TILE_SIZE_CM * 2,
                    (s.hq_tile_y as i32) * TILE_SIZE_CM + TILE_SIZE_CM * 2,
                )
            })
            .unwrap_or((4_200, 4_800));

        Ok(BuiltOfficialMapState {
            world,
            registry,
            manifest,
            player_count: player_count as u8,
            has_navigable_water: map.has_navigable_water,
            map_id: map.map_id.clone(),
            map_hash_sha256: map.canonical_hash_sha256.clone(),
            preset_id: String::from(resolved_preset),
            first_spawn_cm,
        })
    }

    fn resolve_official_map_data(raw: &str) -> Option<OfficialMapData> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let file_name = if trimmed.ends_with(".json") {
            Path::new(trimmed)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| String::from(trimmed))
        } else {
            format!("{trimmed}.json")
        };
        let slug = file_name.trim_end_matches(".json");

        // (a) Godot FileAccess for res:// and user:// (including Android APK assets/.pck)
        #[cfg(not(test))]
        {
            let mut vfs_candidates: Vec<String> = Vec::new();
            if trimmed.starts_with("res://") || trimmed.starts_with("user://") {
                vfs_candidates.push(String::from(trimmed));
            }
            vfs_candidates.push(format!("res://data/maps/{file_name}"));
            vfs_candidates.push(format!("res://../data/maps/{file_name}"));
            for cand in vfs_candidates {
                let gs = GString::from(cand.as_str());
                if let Some(fh) = FileAccess::open(&gs, ModeFlags::READ) {
                    let text = fh.get_as_text().to_string();
                    if let Ok(map) = OfficialMapData::from_json_str(&text) {
                        return Some(map);
                    }
                }
            }
        }

        // (b) Host filesystem path resolution
        if let Some(resolved) = Self::resolve_map_json_path(trimmed)
            && let Ok(json_text) = std::fs::read_to_string(&resolved)
            && let Ok(map) = OfficialMapData::from_json_str(&json_text)
        {
            return Some(map);
        }

        // (c) Direct built-in fallback for the 4 canonical official maps
        OfficialMapId::from_slug(slug).map(OfficialMapBuilder::build)
    }

    fn resolve_scenario_definition(raw: &str) -> Option<ScenarioDefinition> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let file_name = if trimmed.ends_with(".json") {
            Path::new(trimmed)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| String::from(trimmed))
        } else {
            format!("{trimmed}.json")
        };
        let slug = file_name.trim_end_matches(".json");

        // (a) Godot FileAccess for res:// and user:// (Android APK / .pck compatible)
        #[cfg(not(test))]
        {
            let mut vfs_candidates: Vec<String> = Vec::new();
            if trimmed.starts_with("res://") || trimmed.starts_with("user://") {
                vfs_candidates.push(String::from(trimmed));
            }
            vfs_candidates.push(format!("res://data/scenarios/{file_name}"));
            vfs_candidates.push(format!("res://../data/scenarios/{file_name}"));
            for cand in vfs_candidates {
                let gs = GString::from(cand.as_str());
                if let Some(fh) = FileAccess::open(&gs, ModeFlags::READ) {
                    let text = fh.get_as_text().to_string();
                    if let Ok(def) = ScenarioDefinition::from_json_str(&text) {
                        return Some(def);
                    }
                }
            }
        }

        // (b) Host filesystem path fallback
        let host_candidates = [
            PathBuf::from(trimmed),
            PathBuf::from("data/scenarios").join(&file_name),
            PathBuf::from("../data/scenarios").join(&file_name),
            PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/scenarios"))
                .join(&file_name),
        ];
        for cand in host_candidates {
            if cand.is_file()
                && let Ok(text) = std::fs::read_to_string(&cand)
                && let Ok(def) = ScenarioDefinition::from_json_str(&text)
            {
                return Some(def);
            }
        }

        // (c) Built-in include_str! registry fallback (guaranteed 100% Android APK offline parity)
        for &(builtin_slug, json_str) in BUILTIN_SCENARIO_JSONS {
            if builtin_slug == slug
                && let Ok(def) = ScenarioDefinition::from_json_str(json_str)
            {
                return Some(def);
            }
        }
        None
    }

    fn build_scenario_world_and_meta(
        scenario: &ScenarioDefinition,
    ) -> Result<BuiltScenarioState, &'static str> {
        let map = Self::resolve_official_map_data(&scenario.map_id).ok_or("unknown_map_id")?;
        let balance = BalanceMatrix::from_json_str(BALANCE_JSON).map_err(|_| "bad_balance")?;
        let sockets = SocketTables::from_json_str(SOCKETS_JSON).map_err(|_| "bad_sockets")?;
        let registry = Self::load_full_canonical_faction_registry()?;
        let manifest = AssetManifest::from_json_str(ASSET_MANIFEST_JSON).map_err(|_| "bad_mf")?;

        let mut world = Box::new(SimWorld::new(
            map.width,
            map.height,
            scenario.seed,
            scenario.enable_stalemate_detector,
            balance,
            sockets,
        ));
        world
            .register_faction_registry(&registry)
            .map_err(|_| "register_factions_failed")?;
        world
            .register_neutral_and_sub_entities_json(NEUTRAL_SUB_JSON)
            .map_err(|_| "register_neutral_failed")?;
        world
            .load_scenario(scenario, &map, &registry)
            .map_err(|_| "load_scenario_failed")?;

        let mut active_factions: Vec<FactionVisualSlot> = Vec::new();
        for p in &scenario.players {
            if let Some(fslot) = FactionVisualSlot::from_id_prefix(&p.faction_id)
                && !active_factions.contains(&fslot)
            {
                active_factions.push(fslot);
            }
        }
        let has_naval =
            map.has_navigable_water || world.terrain_tiles().iter().any(|t| t.is_deep_naval_only());
        let atlas_plan = MatchAtlasLoadPlan::new(&active_factions, has_naval);
        let player_count = scenario
            .players
            .iter()
            .map(|p| p.slot.saturating_add(1))
            .max()
            .unwrap_or(2)
            .clamp(2, 8);

        Ok(BuiltScenarioState {
            world,
            registry,
            manifest,
            player_count,
            has_navigable_water: has_naval,
            map_id: map.map_id,
            map_hash_sha256: map.canonical_hash_sha256,
            preset_id: scenario.spawn_preset.clone(),
            first_spawn_cm: (
                scenario.initial_camera_focus_cm[0],
                scenario.initial_camera_focus_cm[1],
            ),
            atlas_plan,
        })
    }

    fn resolve_map_json_path(raw: &str) -> Option<PathBuf> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        #[cfg(not(test))]
        if trimmed.starts_with("res://") || trimmed.starts_with("user://") {
            let globalized = ProjectSettings::singleton()
                .globalize_path(trimmed)
                .to_string();
            let candidate = PathBuf::from(&globalized);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        let direct = PathBuf::from(trimmed);
        if direct.is_file() {
            return Some(direct);
        }
        let slug = trimmed.trim_end_matches(".json");
        let file_name = if trimmed.ends_with(".json") {
            Path::new(trimmed)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| format!("{slug}.json"))
        } else {
            format!("{slug}.json")
        };
        let candidates = [
            PathBuf::from(trimmed),
            PathBuf::from("data/maps").join(&file_name),
            PathBuf::from("../data/maps").join(&file_name),
            PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/maps")).join(&file_name),
        ];
        candidates.into_iter().find(|p| p.is_file())
    }

    fn ai_config_from_ints(difficulty: i32, personality: i32) -> AiPlayerConfig {
        let diff = match difficulty {
            0 => AiDifficulty::Recruit,
            1 => AiDifficulty::Standard,
            2 => AiDifficulty::Veteran,
            3 => AiDifficulty::Brutal,
            _ => AiDifficulty::Adaptive,
        };
        let pers = match personality {
            1 => AiPersonality::ArmorSpearhead,
            2 => AiPersonality::AirDrone,
            3 => AiPersonality::SiegeTurtle,
            4 => AiPersonality::AmbushSwarm,
            _ => AiPersonality::Balanced,
        };
        AiPlayerConfig {
            difficulty: diff,
            personality: pers,
            weather: AiWeatherModifiers::default(),
            sub_commander_hash: 0,
        }
    }

    fn load_full_canonical_faction_registry() -> Result<FactionRegistry, &'static str> {
        let mut registry = FactionRegistry::new();
        registry
            .load_full_canonical_bundle(
                ATC_FACTION_JSON,
                VID_FACTION_JSON,
                HFS_FACTION_JSON,
                NEUTRAL_SUB_JSON,
                GENERAL_POWERS_JSON,
            )
            .map_err(|_| "load_full_canonical_bundle_failed")?;
        Ok(registry)
    }

    fn check_manifest_entry_bounds(
        manifest: &AssetManifest,
        entity_id: &str,
        missing_out: &mut VarArray,
        overflow_out: &mut VarArray,
    ) {
        let Some(rec) = manifest.entities.get(entity_id) else {
            let gs = GString::from(entity_id);
            missing_out.push(&gs.to_variant());
            return;
        };
        if !manifest.atlases.contains_key(&rec.atlas_id) {
            let gs = GString::from(entity_id);
            missing_out.push(&gs.to_variant());
            return;
        }
        let max_idx = rec
            .resolved_base_frame_idx
            .max(rec.turret_base_frame_idx)
            .max(rec.barrel_droop_frame_idx);
        if max_idx > 2_047 {
            let gs = GString::from(entity_id);
            overflow_out.push(&gs.to_variant());
        }
    }

    fn resolve_embedded_data_json_string(raw: &str) -> Option<String> {
        let clean = raw
            .trim()
            .trim_start_matches("res://../")
            .trim_start_matches("res://")
            .trim_start_matches("./")
            .trim_start_matches('/');
        if clean.is_empty() {
            return None;
        }

        #[cfg(not(test))]
        {
            for cand in [format!("res://../{clean}"), format!("res://{clean}")] {
                let gs = GString::from(cand.as_str());
                if let Some(fh) = FileAccess::open(&gs, ModeFlags::READ) {
                    let text = fh.get_as_text().to_string();
                    if !text.trim().is_empty() {
                        return Some(text);
                    }
                }
            }
        }

        let host_candidates = [
            PathBuf::from(clean),
            PathBuf::from("..").join(clean),
            PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).join(clean),
        ];
        for cand in host_candidates {
            if cand.is_file()
                && let Ok(text) = std::fs::read_to_string(&cand)
                && !text.trim().is_empty()
            {
                return Some(text);
            }
        }

        match clean {
            "data/i18n/en.json" => Some(String::from(I18N_EN_JSON)),
            "data/i18n/ar.json" => Some(String::from(I18N_AR_JSON)),
            "data/factions/atc.json" => Some(String::from(ATC_FACTION_JSON)),
            "data/factions/vid.json" => Some(String::from(VID_FACTION_JSON)),
            "data/factions/hfs.json" => Some(String::from(HFS_FACTION_JSON)),
            "data/neutral_and_sub_entities.json" => Some(String::from(NEUTRAL_SUB_JSON)),
            "data/general_powers.json" => Some(String::from(GENERAL_POWERS_JSON)),
            "data/balance_matrix.json" => Some(String::from(BALANCE_JSON)),
            "data/asset_manifest.json" => Some(String::from(ASSET_MANIFEST_JSON)),
            _ => None,
        }
    }

    fn build_600_combat_stress_world(
        map_w: u16,
        map_h: u16,
        seed: u64,
    ) -> Result<BuiltOfficialMapState, &'static str> {
        let balance = BalanceMatrix::from_json_str(BALANCE_JSON).map_err(|_| "bad_balance")?;
        let sockets = SocketTables::from_json_str(SOCKETS_JSON).map_err(|_| "bad_sockets")?;
        let registry = Self::load_full_canonical_faction_registry()?;
        let manifest = AssetManifest::from_json_str(ASSET_MANIFEST_JSON).map_err(|_| "bad_mf")?;

        let mut world = Box::new(SimWorld::new(map_w, map_h, seed, false, balance, sockets));
        world
            .register_faction_registry(&registry)
            .map_err(|_| "register_factions_failed")?;
        world
            .register_neutral_and_sub_entities_json(NEUTRAL_SUB_JSON)
            .map_err(|_| "register_neutral_failed")?;

        // Sculpt navigable Deep Naval channel in the south and elevated central plateau.
        let water_y0 = ((map_h as u32 * 2) / 3).clamp(48, map_h.saturating_sub(14) as u32) as u16;
        for ty in water_y0..map_h {
            for tx in 0..map_w {
                let tile = if ty <= water_y0 + 1 {
                    TilePacked4B::shallow_amphib_water(0, 0)
                } else {
                    TilePacked4B::deep_naval_water(0, 0)
                };
                world.terrain.set_tile(tx, ty, tile, 0);
            }
        }
        let cx = map_w / 2;
        for ty in 28..=34_u16 {
            for tx in cx.saturating_sub(6)..=(cx + 6).min(map_w - 2) {
                world
                    .terrain
                    .set_tile(tx, ty, TilePacked4B::flat_dry_land(1, 1), 0);
            }
        }

        world.economy.configure_player(
            0,
            0,
            50_000,
            prototype_hash_id_from_str("atc_command_hq"),
            prototype_hash_id_from_str("atc_command_mcr"),
        );
        world.economy.configure_player(
            1,
            1,
            50_000,
            prototype_hash_id_from_str("vid_command_hq"),
            prototype_hash_id_from_str("vid_command_mcr"),
        );
        world.economy.configure_player(
            2,
            2,
            50_000,
            prototype_hash_id_from_str("hfs_command_hq"),
            prototype_hash_id_from_str("hfs_command_mcr"),
        );

        // Structures across all 3 factions + durable ATC sensor/power outposts + shipyards in navigable water
        // Ensure Slot 0 has ample power (+1150 vs ~680 draw) so Radar & sensors stay 100% Normal Power.
        for (slot, proto, tx, ty) in [
            (0_u8, "atc_command_hq", 10_u16, 14_u16),
            (0, "atc_fusion_plant", 15, 14),
            (0, "atc_fusion_plant", 18, 14),
            (0, "atc_fusion_plant", 21, 14),
            (0, "atc_fusion_plant", 24, 14),
            (0, "atc_fusion_plant", 27, 14),
            (0, "atc_fusion_plant", 15, 17),
            (0, "atc_fusion_plant", 18, 17),
            (0, "atc_fusion_plant", 21, 17),
            (0, "atc_fusion_plant", 24, 17),
            (0, "atc_fusion_plant", 27, 17),
            (0, "atc_war_factory", 10, 20),
            (0, "atc_infantry_barracks", 14, 20),
            (0, "atc_drone_ew_hub", 18, 20),
            (0, "atc_drone_ew_hub", 34, 6),
            (0, "atc_drone_ew_hub", 56, 6),
            (0, "atc_drone_ew_hub", 74, 6),
            (0, "atc_drone_ew_hub", 84, 22),
            (0, "atc_drone_ew_hub", 84, 40),
            (0, "atc_drone_ew_hub", 84, 56),
            (0, "atc_drone_ew_hub", 34, 58),
            (0, "atc_drone_ew_hub", 56, 58),
            (0, "atc_drone_ew_hub", 74, 58),
            (0, "atc_drone_ew_hub", 38, 24),
            (0, "atc_drone_ew_hub", 58, 24),
            (0, "atc_orbital_uplink", 10, 25),
            (0, "atc_solaris_orbital_lance", 14, 25),
            (0, "atc_tactical_airfield", 18, 25),
            (0, "atc_naval_shipyard", 14, water_y0 + 3),
            (1, "vid_command_hq", 42, 10),
            (1, "vid_reactor_core", 47, 10),
            (1, "vid_reactor_core", 50, 10),
            (1, "vid_war_factory", 42, 15),
            (1, "vid_infantry_barracks", 46, 15),
            (1, "vid_tremor_siege_salvo", 50, 15),
            (1, "vid_tactical_airfield", 54, 10),
            (1, "vid_naval_shipyard", 46, water_y0 + 3),
            (2, "hfs_command_hq", 72, 10),
            (2, "hfs_modular_generator", 77, 10),
            (2, "hfs_modular_generator", 80, 10),
            (2, "hfs_war_factory", 72, 15),
            (2, "hfs_tbm_tunnel_hub", 76, 15),
            (2, "hfs_eclipse_tectonic_swarm", 72, 21),
            (2, "hfs_tactical_airfield", 80, 15),
            (2, "hfs_naval_shipyard", 74, water_y0 + 3),
        ] {
            let _ = world.spawn_starting_structure(slot, prototype_hash_id_from_str(proto), tx, ty);
        }

        // Neutral ore nodes & crates
        for (nx, ny, rich) in [
            (32_u16, 26_u16, false),
            (62, 26, true),
            (38, 55, false),
            (58, 55, true),
        ] {
            let _ = world.spawn_supply_node(nx, ny, 40_000, rich);
        }

        // Recon UAVs over the southern naval strait (away from ground AA) + central watch
        for (ux, uy) in [(28_i32, 72_i32), (48, 72), (68, 72), (48, 42)] {
            let _ = world.spawn_unit(
                0,
                prototype_hash_id_from_str("atc_owl_recon_uav"),
                ux * TILE_SIZE_CM + 150,
                uy * TILE_SIZE_CM + 150,
                INVALID_ENTITY_ID,
            );
        }

        // 174 ground/air combat units per faction (522 total + structures/naval/UAVs/drones -> ~615-630 live)
        let atc_roster = [
            "atc_vanguard_mbt",
            "atc_helion_beam_tank",
            "atc_striker_ifv",
            "atc_phalanx_aa_carrier",
            "atc_centurion_rail_tank",
            "atc_hound_ew_rover",
            "atc_sentinel_squad",
            "atc_lancer_missile_squad",
            "atc_falcon_gunship",
            "atc_vanguard_mbt",
        ];
        let vid_roster = [
            "vid_ursus_mbt",
            "vid_goliath_colossus",
            "vid_bulwark_apc",
            "vid_hailstorm_flak_sam",
            "vid_inferno_thermo_mlrs",
            "vid_wolfhound_recon",
            "vid_shock_guards",
            "vid_anvil_heavy_at",
            "vid_bison_heavy_gunship",
            "vid_ursus_mbt",
        ];
        let hfs_roster = [
            "hfs_hyena_salvage_tank",
            "hfs_basilisk_siege_crawler",
            "hfs_nomad_gun_rig",
            "hfs_mantis_aa_truck",
            "hfs_jackal_buggy",
            "hfs_raider_cell",
            "hfs_viper_ambush_team",
            "hfs_vulture_twin_raider",
            "hfs_hyena_salvage_tank",
            "hfs_nomad_gun_rig",
        ];

        let mut atc_ids: Vec<u32> = Vec::with_capacity(195);
        let mut vid_ids: Vec<u32> = Vec::with_capacity(195);
        let mut hfs_ids: Vec<u32> = Vec::with_capacity(195);

        for idx in 0..174_usize {
            let col = (idx % 10) as i32;
            let row = (idx / 10) as i32;
            let y_cm = (28 * TILE_SIZE_CM) + row * 450;

            let x0_cm = (21 * TILE_SIZE_CM) + col * 450;
            if let Some(id0) = world.spawn_unit(
                0,
                prototype_hash_id_from_str(atc_roster[idx % atc_roster.len()]),
                x0_cm,
                y_cm,
                INVALID_ENTITY_ID,
            ) {
                atc_ids.push(id0);
            }

            let x1_cm = (41 * TILE_SIZE_CM) + col * 420;
            if let Some(id1) = world.spawn_unit(
                1,
                prototype_hash_id_from_str(vid_roster[idx % vid_roster.len()]),
                x1_cm,
                y_cm,
                INVALID_ENTITY_ID,
            ) {
                vid_ids.push(id1);
            }

            let x2_cm = (60 * TILE_SIZE_CM) + col * 450;
            if let Some(id2) = world.spawn_unit(
                2,
                prototype_hash_id_from_str(hfs_roster[idx % hfs_roster.len()]),
                x2_cm,
                y_cm,
                INVALID_ENTITY_ID,
            ) {
                hfs_ids.push(id2);
            }
        }

        // Naval warships across all 3 factions in the Deep Naval channel (`ty >= water_y0 + 5`)
        let naval_y_base = ((water_y0 as i32) + 5) * TILE_SIZE_CM;
        for ni in 0..10_i32 {
            let y_cm = naval_y_base + (ni / 5) * 600;
            let col = ni % 5;
            let p0 = if ni % 2 == 0 {
                "atc_trident_laser_corvette"
            } else {
                "atc_poseidon_ucav_carrier"
            };
            if let Some(nid0) = world.spawn_unit(
                0,
                prototype_hash_id_from_str(p0),
                (20 + col * 3) * TILE_SIZE_CM,
                y_cm,
                INVALID_ENTITY_ID,
            ) {
                atc_ids.push(nid0);
            }
            let p1 = if ni % 2 == 0 {
                "vid_storm_arc_frigate"
            } else {
                "vid_typhoon_siege_cruiser"
            };
            if let Some(nid1) = world.spawn_unit(
                1,
                prototype_hash_id_from_str(p1),
                (40 + col * 3) * TILE_SIZE_CM,
                y_cm,
                INVALID_ENTITY_ID,
            ) {
                vid_ids.push(nid1);
            }
            let p2 = if ni % 2 == 0 {
                "hfs_corsair_rocket_boat"
            } else {
                "hfs_hydra_drone_barge"
            };
            if let Some(nid2) = world.spawn_unit(
                2,
                prototype_hash_id_from_str(p2),
                (58 + col * 3) * TILE_SIZE_CM,
                y_cm,
                INVALID_ENTITY_ID,
            ) {
                hfs_ids.push(nid2);
            }
        }

        // Refresh sensors and issue deterministic AttackMove orders across ground & naval groups
        world.refresh_sensors_now();
        let atc_g1_end = atc_ids.len().min(174);
        let vid_g1_end = vid_ids.len().min(174);
        let hfs_g1_end = hfs_ids.len().min(174);

        let atc_ground_a = &atc_ids[..atc_g1_end.min(100)];
        let atc_ground_b = &atc_ids[atc_g1_end.min(100)..atc_g1_end];
        let atc_naval = &atc_ids[atc_g1_end..];

        let vid_ground_a = &vid_ids[..vid_g1_end.min(100)];
        let vid_ground_b = &vid_ids[vid_g1_end.min(100)..vid_g1_end];
        let vid_naval = &vid_ids[vid_g1_end..];

        let hfs_ground_a = &hfs_ids[..hfs_g1_end.min(100)];
        let hfs_ground_b = &hfs_ids[hfs_g1_end.min(100)..hfs_g1_end];
        let hfs_naval = &hfs_ids[hfs_g1_end..];

        let center_x_cm = 48 * TILE_SIZE_CM;
        let center_y_cm = 42 * TILE_SIZE_CM;
        let naval_tgt_y_cm = ((water_y0 as i32) + 6) * TILE_SIZE_CM;

        let cmds = [
            LockstepCommandView {
                hdr: CommandHeader {
                    turn_id: 0,
                    player_slot: 0,
                    opcode: CommandOpcode::AttackMove,
                    target_x_cm: center_x_cm,
                    target_y_cm: center_y_cm,
                    sel_count: atc_ground_a.len() as u16,
                    ..CommandHeader::default()
                },
                unit_ids: atc_ground_a,
            },
            LockstepCommandView {
                hdr: CommandHeader {
                    turn_id: 0,
                    player_slot: 0,
                    opcode: CommandOpcode::AttackMove,
                    target_x_cm: center_x_cm,
                    target_y_cm: center_y_cm + 600,
                    sel_count: atc_ground_b.len() as u16,
                    ..CommandHeader::default()
                },
                unit_ids: atc_ground_b,
            },
            LockstepCommandView {
                hdr: CommandHeader {
                    turn_id: 0,
                    player_slot: 0,
                    opcode: CommandOpcode::AttackMove,
                    target_x_cm: center_x_cm,
                    target_y_cm: naval_tgt_y_cm,
                    sel_count: atc_naval.len() as u16,
                    ..CommandHeader::default()
                },
                unit_ids: atc_naval,
            },
            LockstepCommandView {
                hdr: CommandHeader {
                    turn_id: 0,
                    player_slot: 1,
                    opcode: CommandOpcode::AttackMove,
                    target_x_cm: 38 * TILE_SIZE_CM,
                    target_y_cm: center_y_cm,
                    sel_count: vid_ground_a.len() as u16,
                    ..CommandHeader::default()
                },
                unit_ids: vid_ground_a,
            },
            LockstepCommandView {
                hdr: CommandHeader {
                    turn_id: 0,
                    player_slot: 1,
                    opcode: CommandOpcode::AttackMove,
                    target_x_cm: 58 * TILE_SIZE_CM,
                    target_y_cm: center_y_cm,
                    sel_count: vid_ground_b.len() as u16,
                    ..CommandHeader::default()
                },
                unit_ids: vid_ground_b,
            },
            LockstepCommandView {
                hdr: CommandHeader {
                    turn_id: 0,
                    player_slot: 1,
                    opcode: CommandOpcode::AttackMove,
                    target_x_cm: 36 * TILE_SIZE_CM,
                    target_y_cm: naval_tgt_y_cm,
                    sel_count: vid_naval.len() as u16,
                    ..CommandHeader::default()
                },
                unit_ids: vid_naval,
            },
            LockstepCommandView {
                hdr: CommandHeader {
                    turn_id: 0,
                    player_slot: 2,
                    opcode: CommandOpcode::AttackMove,
                    target_x_cm: center_x_cm,
                    target_y_cm: center_y_cm,
                    sel_count: hfs_ground_a.len() as u16,
                    ..CommandHeader::default()
                },
                unit_ids: hfs_ground_a,
            },
            LockstepCommandView {
                hdr: CommandHeader {
                    turn_id: 0,
                    player_slot: 2,
                    opcode: CommandOpcode::AttackMove,
                    target_x_cm: center_x_cm,
                    target_y_cm: center_y_cm + 600,
                    sel_count: hfs_ground_b.len() as u16,
                    ..CommandHeader::default()
                },
                unit_ids: hfs_ground_b,
            },
            LockstepCommandView {
                hdr: CommandHeader {
                    turn_id: 0,
                    player_slot: 2,
                    opcode: CommandOpcode::AttackMove,
                    target_x_cm: center_x_cm,
                    target_y_cm: naval_tgt_y_cm,
                    sel_count: hfs_naval.len() as u16,
                    ..CommandHeader::default()
                },
                unit_ids: hfs_naval,
            },
        ];
        world.step_tick(&cmds);
        world.refresh_sensors_now();

        Ok(BuiltOfficialMapState {
            world,
            registry,
            manifest,
            player_count: 3,
            has_navigable_water: true,
            map_id: String::from("m09c_600_combat_stress"),
            map_hash_sha256: String::new(),
            preset_id: String::from("3faction_naval_stress"),
            first_spawn_cm: (48 * TILE_SIZE_CM, 46 * TILE_SIZE_CM),
        })
    }

    fn build_full_roster_showcase_world(
        map_w: u16,
        map_h: u16,
        seed: u64,
        sub_cmdr_slot0: &str,
        sub_cmdr_slot1: &str,
        sub_cmdr_slot2: &str,
    ) -> Result<BuiltOfficialMapState, &'static str> {
        let balance = BalanceMatrix::from_json_str(BALANCE_JSON).map_err(|_| "bad_balance")?;
        let sockets = SocketTables::from_json_str(SOCKETS_JSON).map_err(|_| "bad_sockets")?;
        let registry = Self::load_full_canonical_faction_registry()?;
        let manifest = AssetManifest::from_json_str(ASSET_MANIFEST_JSON).map_err(|_| "bad_mf")?;

        let mut world = Box::new(SimWorld::new(map_w, map_h, seed, true, balance, sockets));
        world
            .register_faction_registry(&registry)
            .map_err(|_| "register_factions_failed")?;
        world
            .register_neutral_and_sub_entities_json(NEUTRAL_SUB_JSON)
            .map_err(|_| "register_neutral_failed")?;

        // Sculpt coastal water strip starting at y = 36 so land bases, cliffs, and naval fleets
        // across ALL 3 factions (`ATC`, `VID`, `HFS`) sit cleanly in view and within sensor range.
        let water_y0 = (map_h / 2).clamp(32, 36);
        for ty in water_y0..map_h {
            for tx in 0..map_w {
                let tile = if ty <= water_y0 + 1 {
                    TilePacked4B::shallow_amphib_water(0, 0)
                } else {
                    TilePacked4B::deep_naval_water(0, 0)
                };
                world.terrain.set_tile(tx, ty, tile, 0);
            }
        }
        for ty in 16..=21_u16 {
            for tx in 24..=32_u16 {
                world
                    .terrain
                    .set_tile(tx, ty, TilePacked4B::flat_dry_land(1, 1), 0);
            }
        }

        world.economy.configure_player(
            0,
            0,
            10_000,
            prototype_hash_id_from_str("atc_command_hq"),
            prototype_hash_id_from_str("atc_command_mcr"),
        );
        world.economy.configure_player(
            1,
            1,
            10_000,
            prototype_hash_id_from_str("vid_command_hq"),
            prototype_hash_id_from_str("vid_command_mcr"),
        );
        world.economy.configure_player(
            2,
            2,
            10_000,
            prototype_hash_id_from_str("hfs_command_hq"),
            prototype_hash_id_from_str("hfs_command_mcr"),
        );

        // Slot 0: ATC showcase (west)
        let _ =
            world.spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 12, 14);
        let _ = world.spawn_starting_structure(
            0,
            prototype_hash_id_from_str("atc_fusion_plant"),
            17,
            14,
        );
        let _ = world.spawn_starting_structure(
            0,
            prototype_hash_id_from_str("atc_war_factory"),
            12,
            20,
        );
        let _ = world.spawn_starting_structure(
            0,
            prototype_hash_id_from_str("atc_solaris_orbital_lance"),
            17,
            20,
        );
        let _ = world.spawn_starting_structure(
            0,
            prototype_hash_id_from_str("atc_naval_shipyard"),
            14,
            water_y0 + 2,
        );
        for (idx, uid) in [
            "atc_sentinel_squad",
            "atc_pathfinder_squad",
            "atc_cmdr_solis",
            "atc_vanguard_mbt",
            "atc_vanguard_prism_mbt",
            "atc_helios_citadel_tank",
            "atc_riptide_hover_ifv",
            "atc_pegasus_drone_carrier",
            "atc_talon_strike_jet",
            "atc_owl_recon_uav",
        ]
        .iter()
        .enumerate()
        {
            let x_cm = ((12 + (idx as i32) * 2) * TILE_SIZE_CM) + 150;
            let y_cm = (25 * TILE_SIZE_CM) + 150;
            let _ = world.spawn_unit(
                0,
                prototype_hash_id_from_str(uid),
                x_cm,
                y_cm,
                INVALID_ENTITY_ID,
            );
        }
        // Recon UAVs illuminating VID/HFS bases and southern naval strait for viewer 0
        for (ux, uy) in [
            (28_i32, (water_y0 + 6) as i32),
            (38_i32, 18_i32),
            (38_i32, 30_i32),
            (38_i32, (water_y0 + 2) as i32),
        ] {
            let _ = world.spawn_unit(
                0,
                prototype_hash_id_from_str("atc_owl_recon_uav"),
                ux * TILE_SIZE_CM,
                uy * TILE_SIZE_CM,
                INVALID_ENTITY_ID,
            );
        }
        let _ = world.spawn_unit(
            0,
            prototype_hash_id_from_str("atc_trident_laser_corvette"),
            18 * TILE_SIZE_CM,
            ((water_y0 + 6) as i32) * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        );

        // Slot 1: VID showcase (center)
        let _ =
            world.spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 24, 14);
        let _ = world.spawn_starting_structure(
            1,
            prototype_hash_id_from_str("vid_reactor_core"),
            29,
            14,
        );
        let _ = world.spawn_starting_structure(
            1,
            prototype_hash_id_from_str("vid_war_factory"),
            24,
            20,
        );
        let _ = world.spawn_starting_structure(
            1,
            prototype_hash_id_from_str("vid_tremor_siege_salvo"),
            29,
            20,
        );
        let _ = world.spawn_starting_structure(
            1,
            prototype_hash_id_from_str("vid_naval_shipyard"),
            26,
            water_y0 + 2,
        );
        for (idx, uid) in [
            "vid_shock_guards",
            "vid_pyro_assault_guards",
            "vid_marshal_volkov",
            "vid_ursus_era_mbt",
            "vid_magnetar_arc_colossus",
            "vid_wolfhound_emp_rover",
            "vid_kraken_amphib_apc",
            "vid_korsar_air_cruiser",
        ]
        .iter()
        .enumerate()
        {
            let x_cm = ((20 + (idx as i32) * 2) * TILE_SIZE_CM) + 150;
            let y_cm = (28 * TILE_SIZE_CM) + 150;
            let _ = world.spawn_unit(
                1,
                prototype_hash_id_from_str(uid),
                x_cm,
                y_cm,
                INVALID_ENTITY_ID,
            );
        }
        let _ = world.spawn_unit(
            1,
            prototype_hash_id_from_str("vid_storm_arc_frigate"),
            26 * TILE_SIZE_CM,
            ((water_y0 + 6) as i32) * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        );

        // Slot 2: HFS showcase (east)
        let _ =
            world.spawn_starting_structure(2, prototype_hash_id_from_str("hfs_command_hq"), 36, 14);
        let _ = world.spawn_starting_structure(
            2,
            prototype_hash_id_from_str("hfs_tbm_tunnel_hub"),
            41,
            14,
        );
        let _ = world.spawn_starting_structure(
            2,
            prototype_hash_id_from_str("hfs_war_factory"),
            36,
            20,
        );
        let _ = world.spawn_starting_structure(
            2,
            prototype_hash_id_from_str("hfs_eclipse_tectonic_swarm"),
            41,
            20,
        );
        let _ = world.spawn_starting_structure(
            2,
            prototype_hash_id_from_str("hfs_naval_shipyard"),
            36,
            water_y0 + 2,
        );
        for (idx, uid) in [
            "hfs_raider_cell",
            "hfs_sapper_raider_cell",
            "hfs_zero_trace",
            "hfs_hyena_ambush_tank",
            "hfs_eclipse_holo_tank",
            "hfs_termite_assault_borer",
            "hfs_barracuda_hover_skiff",
            "hfs_shrike_rocket_jet",
        ]
        .iter()
        .enumerate()
        {
            let x_cm = ((30 + (idx as i32) * 2) * TILE_SIZE_CM) + 150;
            let y_cm = (31 * TILE_SIZE_CM) + 150;
            let _ = world.spawn_unit(
                2,
                prototype_hash_id_from_str(uid),
                x_cm,
                y_cm,
                INVALID_ENTITY_ID,
            );
        }
        let _ = world.spawn_unit(
            2,
            prototype_hash_id_from_str("hfs_hydra_drone_barge"),
            34 * TILE_SIZE_CM,
            ((water_y0 + 6) as i32) * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        );

        // Neutral & sub-entities showcase
        let _ = world.spawn_supply_node(20, 22, 36_000, false);
        let _ = world.spawn_supply_node(22, 22, 45_000, true);
        let _ = world.spawn_unit(
            0,
            prototype_hash_id_from_str("sub_pegasus_micro_drone"),
            24 * TILE_SIZE_CM,
            24 * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        );
        let _ = world.spawn_unit(
            2,
            prototype_hash_id_from_str("sub_eclipse_holo_decoy"),
            32 * TILE_SIZE_CM,
            27 * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        );
        let _ = world.spawn_unit(
            8,
            prototype_hash_id_from_str("sub_salvage_crate"),
            26 * TILE_SIZE_CM,
            24 * TILE_SIZE_CM,
            INVALID_ENTITY_ID,
        );

        for (slot, fid, sc_str) in [
            (0_u8, "atc", sub_cmdr_slot0),
            (1_u8, "vid", sub_cmdr_slot1),
            (2_u8, "hfs", sub_cmdr_slot2),
        ] {
            if slot == 0 && sc_str.trim().is_empty() {
                continue;
            }
            let sc_hash = if sc_str.trim().is_empty() {
                0
            } else {
                prototype_hash_id_from_str(sc_str.trim())
            };
            let _ = world.configure_ai_player_from_registry(
                slot,
                &registry,
                Some(fid),
                AiPlayerConfig {
                    difficulty: AiDifficulty::Standard,
                    personality: AiPersonality::Balanced,
                    weather: AiWeatherModifiers::default(),
                    sub_commander_hash: sc_hash,
                },
            );
        }

        world.refresh_sensors_now();

        Ok(BuiltOfficialMapState {
            world,
            registry,
            manifest,
            player_count: 3,
            has_navigable_water: true,
            map_id: String::from("m07a_full_roster_showcase"),
            map_hash_sha256: String::new(),
            preset_id: String::from("3faction_naval"),
            first_spawn_cm: (26 * TILE_SIZE_CM, 28 * TILE_SIZE_CM),
        })
    }

    fn run_149_entity_and_9_sub_commander_audit() -> Result<FullRosterAuditReport, &'static str> {
        let balance = BalanceMatrix::from_json_str(BALANCE_JSON).map_err(|_| "bad_balance")?;
        let sockets = SocketTables::from_json_str(SOCKETS_JSON).map_err(|_| "bad_sockets")?;
        let registry = Self::load_full_canonical_faction_registry()?;
        let manifest = AssetManifest::from_json_str(ASSET_MANIFEST_JSON).map_err(|_| "bad_mf")?;

        let mut world = Box::new(SimWorld::new(128, 128, 77_070, false, balance, sockets));
        world
            .register_faction_registry(&registry)
            .map_err(|_| "register_factions_failed")?;
        let neutral_cnt = world
            .register_neutral_and_sub_entities_json(NEUTRAL_SUB_JSON)
            .map_err(|_| "register_neutral_failed")?;

        for ty in 96..128_u16 {
            for tx in 0..128_u16 {
                world
                    .terrain
                    .set_tile(tx, ty, TilePacked4B::deep_naval_water(0, 0), 0);
            }
        }

        let mut verified_structures = 0_i32;
        let mut verified_units = 0_i32;
        let mut verified_sub_commanders = 0_i32;
        let mut max_lut_frame_idx = 0_i32;

        for (f_idx, fb) in registry.factions.values().enumerate() {
            let slot = f_idx as u8;
            let hq_id = format!("{}_command_hq", fb.faction_id);
            let mcr_id = format!("{}_command_mcr", fb.faction_id);
            world.economy.configure_player(
                slot,
                slot,
                50_000,
                prototype_hash_id_from_str(&hq_id),
                prototype_hash_id_from_str(&mcr_id),
            );

            for sc in &fb.sub_commanders {
                let ok_sc = world.configure_ai_player_from_registry(
                    slot,
                    &registry,
                    Some(&fb.faction_id),
                    AiPlayerConfig {
                        difficulty: AiDifficulty::Standard,
                        personality: AiPersonality::Balanced,
                        weather: AiWeatherModifiers::default(),
                        sub_commander_hash: prototype_hash_id_from_str(&sc.id),
                    },
                );
                if ok_sc {
                    verified_sub_commanders += 1;
                }
            }

            for (si, s) in fb.structures.values().enumerate() {
                let Some(rec) = manifest.entities.get(&s.id) else {
                    return Err("missing_structure_manifest");
                };
                max_lut_frame_idx = max_lut_frame_idx.max(
                    rec.resolved_base_frame_idx
                        .max(rec.turret_base_frame_idx)
                        .max(rec.barrel_droop_frame_idx) as i32,
                );
                let tx = 4 + ((si as u16) % 8) * 6 + (f_idx as u16) * 2;
                let ty = 4 + ((si as u16) / 8) * 6 + (f_idx as u16) * 18;
                if world
                    .spawn_starting_structure(slot, s.prototype_hash_id, tx, ty)
                    .is_some()
                {
                    verified_structures += 1;
                }
            }

            for (ui, u) in fb.units.values().enumerate() {
                let Some(rec) = manifest.entities.get(&u.id) else {
                    return Err("missing_unit_manifest");
                };
                max_lut_frame_idx = max_lut_frame_idx.max(
                    rec.resolved_base_frame_idx
                        .max(rec.turret_base_frame_idx)
                        .max(rec.barrel_droop_frame_idx) as i32,
                );
                let x_cm = (6 + ((ui as i32) % 10) * 3) * TILE_SIZE_CM;
                let y_cm = if u.domain == NavDomain::Naval {
                    (104 + (f_idx as i32) * 3) * TILE_SIZE_CM
                } else {
                    (58 + (f_idx as i32) * 8 + ((ui as i32) / 10) * 2) * TILE_SIZE_CM
                };
                if world
                    .spawn_unit(slot, u.prototype_hash_id, x_cm, y_cm, INVALID_ENTITY_ID)
                    .is_some()
                {
                    verified_units += 1;
                }
            }
        }

        let mut verified_neutral_sub = 0_i32;
        for nid in registry.neutral_entities.keys() {
            let Some(rec) = manifest.entities.get(nid) else {
                return Err("missing_neutral_manifest");
            };
            max_lut_frame_idx = max_lut_frame_idx.max(rec.resolved_base_frame_idx as i32);
            verified_neutral_sub += 1;
        }

        for _ in 0..4 {
            world.step_tick(&[]);
        }

        let ok = verified_structures == 48
            && verified_units == 87
            && neutral_cnt == 14
            && verified_neutral_sub == 14
            && verified_sub_commanders == 9
            && manifest.atlases.len() == 10
            && max_lut_frame_idx <= 2_047;

        Ok(FullRosterAuditReport {
            ok,
            verified_structures,
            verified_units,
            verified_neutral_sub,
            verified_sub_commanders,
            verified_atlases: manifest.atlases.len() as i32,
            max_lut_frame_idx,
        })
    }
}

struct FullRosterAuditReport {
    ok: bool,
    verified_structures: i32,
    verified_units: i32,
    verified_neutral_sub: i32,
    verified_sub_commanders: i32,
    verified_atlases: i32,
    max_lut_frame_idx: i32,
}

struct BuiltOfficialMapState {
    world: Box<SimWorld>,
    registry: FactionRegistry,
    manifest: AssetManifest,
    player_count: u8,
    has_navigable_water: bool,
    map_id: String,
    map_hash_sha256: String,
    preset_id: String,
    first_spawn_cm: (i32, i32),
}

struct BuiltScenarioState {
    world: Box<SimWorld>,
    registry: FactionRegistry,
    manifest: AssetManifest,
    player_count: u8,
    has_navigable_water: bool,
    map_id: String,
    map_hash_sha256: String,
    preset_id: String,
    first_spawn_cm: (i32, i32),
    atlas_plan: MatchAtlasLoadPlan,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_sub_hashes_hex_formats_exact_16_char_lowercase_hex_strings() {
        let hashes = SplitSubHashes {
            world: 0x0123_4567_89ab_cdef,
            entities: 0xfedc_ba98_7654_3210,
            economy: 0x0000_0000_0000_000a,
            projectiles: u64::MAX,
            sensors: 0,
            prng: 0xdead_beef_cafe_babe,
            terrain: 42,
        };
        let hex_map = format_split_sub_hashes_hex_map(&hashes);
        assert_eq!(hex_map.len(), 7);
        assert_eq!(hex_map["world"], "0x0123456789abcdef");
        assert_eq!(hex_map["entities"], "0xfedcba9876543210");
        assert_eq!(hex_map["economy"], "0x000000000000000a");
        assert_eq!(hex_map["projectiles"], "0xffffffffffffffff");
        assert_eq!(hex_map["sensors"], "0x0000000000000000");
        for val in hex_map.values() {
            assert_eq!(val.len(), 18, "expected 0x + 16 hex chars, got {val}");
            assert!(val.starts_with("0x"));
        }
    }

    #[test]
    fn official_maps_load_via_bridge_helper_with_expected_geometry_and_dams() {
        let cases = [
            (
                "official_metro_crossing",
                "2v2",
                192_u16,
                192_u16,
                4_u8,
                true,
                true,
                0_usize,
            ),
            (
                "official_scorched_wadi",
                "1v1",
                128,
                128,
                2,
                false,
                false,
                0,
            ),
            (
                "official_highland_hydro_dam",
                "2v2",
                192,
                192,
                4,
                true,
                false,
                2,
            ),
            (
                "official_archipelago_strait",
                "4v4",
                256,
                256,
                8,
                true,
                true,
                0,
            ),
        ];
        for (slug, preset, exp_w, exp_h, exp_players, exp_bridges, exp_water, exp_dams) in cases {
            let resolved = IronHorizonSimBridge::resolve_map_json_path(slug)
                .expect("resolve official map slug");
            let json_text = std::fs::read_to_string(&resolved).expect("read official map json");
            let map = OfficialMapData::from_json_str(&json_text).expect("parse official map json");
            let mut built =
                IronHorizonSimBridge::build_official_map_world_and_meta(&map, preset, 9001, true)
                    .expect("build official map world");
            assert_eq!(built.world.map_width(), exp_w);
            assert_eq!(built.world.map_height(), exp_h);
            assert_eq!(built.player_count, exp_players);
            assert_eq!(built.has_navigable_water, exp_water);
            let bridges = built
                .world
                .bridge_spans()
                .iter()
                .filter(|b| b.is_configured())
                .count();
            assert_eq!(bridges > 0, exp_bridges, "bridges mismatch on {slug}");
            let dams = built
                .world
                .dam_breach_states()
                .iter()
                .filter(|d| d.dam_entity_id != 0)
                .count();
            assert_eq!(dams, exp_dams, "dams mismatch on {slug}");
            if exp_dams > 0 {
                let basin_count = built
                    .world
                    .terrain_tiles()
                    .iter()
                    .filter(|t| t.is_flood_basin())
                    .count();
                assert!(basin_count > 100, "expected flood basin on {slug}");
                assert!(built.world.terrain.breach_hydro_dam(0, 1));
                for _ in 0..40 {
                    built.world.step_tick(&[]);
                }
                let flooded_count = built
                    .world
                    .terrain_tiles()
                    .iter()
                    .filter(|t| t.is_flooded())
                    .count();
                assert!(
                    flooded_count > 0,
                    "expected flood propagation after breach on {slug}"
                );
            } else {
                for _ in 0..10 {
                    built.world.step_tick(&[]);
                }
            }
        }
    }

    #[test]
    fn resolve_official_map_data_supports_res_and_slug_builtin_fallback() {
        let m1 = IronHorizonSimBridge::resolve_official_map_data(
            "res://nonexistent_apk_assets/official_highland_hydro_dam.json",
        )
        .expect("res:// APK fallback should load via OfficialMapBuilder");
        assert_eq!(m1.map_id, "official_highland_hydro_dam");
        assert_eq!(m1.width, 192);

        let m2 = IronHorizonSimBridge::resolve_official_map_data("official_archipelago_strait")
            .expect("slug should load");
        assert_eq!(m2.map_id, "official_archipelago_strait");
        assert_eq!(m2.width, 256);

        assert!(IronHorizonSimBridge::resolve_official_map_data("nonexistent_map_xyz").is_none());
    }

    #[test]
    fn full_149_roster_and_9_sub_commanders_bake_all_10_atlases_without_lut_overflow() {
        let audit = IronHorizonSimBridge::run_149_entity_and_9_sub_commander_audit()
            .expect("149-entity + 9-sub-commander audit");
        assert!(audit.ok, "audit failed");
        assert_eq!(audit.verified_structures, 48);
        assert_eq!(audit.verified_units, 87);
        assert_eq!(audit.verified_neutral_sub, 14);
        assert_eq!(audit.verified_sub_commanders, 9);
        assert_eq!(audit.verified_atlases, 10);
        assert!(audit.max_lut_frame_idx <= 2_047);

        let manifest = AssetManifest::from_json_str(ASSET_MANIFEST_JSON).expect("manifest");
        for faction in FactionVisualSlot::ALL {
            let units_id = format!("{}_units_atlas", faction.code());
            let (uw, uh) = (
                manifest.atlases[&units_id].logical_size_px.0 as u32,
                manifest.atlases[&units_id].logical_size_px.1 as u32,
            );
            let units_bundle = crate::visual_material_binder::bake_faction_atlas_from_manifest(
                &manifest, &units_id, faction, false, uw, uh,
            )
            .expect("bake units atlas");
            assert!(units_bundle.frame_count <= 2_048);

            let bldgs_id = format!("{}_buildings_atlas", faction.code());
            let (bw, bh) = (
                manifest.atlases[&bldgs_id].logical_size_px.0 as u32,
                manifest.atlases[&bldgs_id].logical_size_px.1 as u32,
            );
            let bldgs_bundle = crate::visual_material_binder::bake_faction_atlas_from_manifest(
                &manifest, &bldgs_id, faction, true, bw, bh,
            )
            .expect("bake buildings atlas");
            assert!(bldgs_bundle.frame_count <= 2_048);

            let naval_id = format!("{}_naval_atlas", faction.code());
            let (nw, nh) = (
                manifest.atlases[&naval_id].logical_size_px.0 as u32,
                manifest.atlases[&naval_id].logical_size_px.1 as u32,
            );
            let naval_bundle = crate::visual_material_binder::bake_faction_atlas_from_manifest(
                &manifest, &naval_id, faction, false, nw, nh,
            )
            .expect("bake naval atlas");
            assert!(naval_bundle.frame_count <= 2_048);

            // Also assert exact procedural binder sizes (`2048x1280`, `1536x1024`, `1024x512`) succeed!
            let u_tight = crate::visual_material_binder::bake_faction_atlas_from_manifest(
                &manifest, &units_id, faction, false, 2_048, 1_280,
            )
            .expect("tight units atlas");
            assert!(u_tight.frame_count <= 2_048);
            let b_tight = crate::visual_material_binder::bake_faction_atlas_from_manifest(
                &manifest, &bldgs_id, faction, true, 1_536, 1_024,
            )
            .expect("tight buildings atlas");
            assert!(b_tight.frame_count <= 2_048);
            let n_tight = crate::visual_material_binder::bake_faction_atlas_from_manifest(
                &manifest, &naval_id, faction, false, 1_024, 512,
            )
            .expect("tight naval atlas");
            assert!(n_tight.frame_count <= 2_048);
            assert_eq!(
                (n_tight.entries[0].width_px, n_tight.entries[0].height_px),
                (208, 192),
                "{naval_id} frame 0 shipyard must be 208x192"
            );
            assert_eq!(
                (n_tight.entries[4].width_px, n_tight.entries[4].height_px),
                (64, 64),
                "{naval_id} frame 4 ship must be 64x64 (not overwritten by shipyard!)"
            );
        }

        let neutral_bundle =
            crate::greybox_pixel_atlas_factory::bake_neutral_and_projectile_atlas_from_manifest(
                &manifest,
            )
            .expect("bake neutral atlas");
        assert!(neutral_bundle.frame_count >= 44);

        let plan_all_10 = MatchAtlasLoadPlan::new(
            &[
                FactionVisualSlot::Atc,
                FactionVisualSlot::Vid,
                FactionVisualSlot::Hfs,
            ],
            true,
        );
        assert_eq!(plan_all_10.loaded_atlas_count(), 10);
        assert!(plan_all_10.total_entity_atlas_vram_bytes() < 256 * 1024 * 1024);

        let built = IronHorizonSimBridge::build_full_roster_showcase_world(
            96,
            96,
            420_701,
            "atc_sterling_helion_def",
            "vid_chen_arc_emp",
            "hfs_nyx_ew_chameleon",
        )
        .expect("build showcase world");
        assert_eq!(built.player_count, 3);
        assert!(built.has_navigable_water);
    }

    #[test]
    fn all_7_scenarios_resolve_and_boot_via_bridge_android_apk_registry() {
        assert_eq!(BUILTIN_SCENARIO_JSONS.len(), 7);
        for (slug, _) in BUILTIN_SCENARIO_JSONS {
            let def = IronHorizonSimBridge::resolve_scenario_definition(slug)
                .expect("resolve scenario by slug");
            assert_eq!(def.scenario_id, *slug);
            // Also verify res:// non-existent APK path falls back cleanly to include_str!
            let res_def = IronHorizonSimBridge::resolve_scenario_definition(&format!(
                "res://nonexistent_apk_dir/{slug}.json"
            ))
            .expect("resolve scenario via res:// include_str! fallback");
            assert_eq!(res_def.scenario_id, *slug);

            let built = IronHorizonSimBridge::build_scenario_world_and_meta(&def)
                .expect("build scenario world");
            assert!(built.world.scenario.enabled);
            assert_eq!(
                built.world.scenario.active_scenario_hash,
                prototype_hash_id_from_str(slug)
            );
            assert!(!built.world.economy.stalemate.enabled);
            let mut arena =
                RenderFrameArena::new(built.world.map_width(), built.world.map_height());
            arena.with_buffer(|buf| {
                built.world.extract_render_state(0, buf, 0);
            });
            assert_eq!(
                arena.scenario_hud.active_scenario_hash,
                prototype_hash_id_from_str(slug)
            );
            assert!(arena.scenario_hud.objective_count > 0);
            let meta = ActiveScenarioMetadata::from_definition(&def);
            assert_eq!(meta.scenario_id, *slug);
            assert!(!meta.objectives_by_hash.is_empty());
        }
        assert!(
            IronHorizonSimBridge::resolve_scenario_definition("missing_scenario_xyz").is_none()
        );
    }

    #[test]
    fn combat_stress_600_and_embedded_data_json_work() {
        for rel in [
            "data/i18n/en.json",
            "data/i18n/ar.json",
            "data/factions/atc.json",
            "data/factions/vid.json",
            "data/factions/hfs.json",
            "data/neutral_and_sub_entities.json",
            "data/general_powers.json",
            "data/balance_matrix.json",
            "data/asset_manifest.json",
        ] {
            let txt = IronHorizonSimBridge::resolve_embedded_data_json_string(rel)
                .unwrap_or_else(|| panic!("expected embedded JSON for {rel}"));
            assert!(!txt.trim().is_empty(), "empty embedded JSON for {rel}");
            assert!(
                parse_pure_int_json(&txt).is_ok(),
                "invalid pure-int JSON for {rel}"
            );
        }
        assert!(
            IronHorizonSimBridge::resolve_embedded_data_json_string("data/does_not_exist.json")
                .is_none()
        );

        let mut built_a = IronHorizonSimBridge::build_600_combat_stress_world(96, 96, 420_903)
            .expect("build_600_combat_stress_world A");
        let mut built_b = IronHorizonSimBridge::build_600_combat_stress_world(96, 96, 420_903)
            .expect("build_600_combat_stress_world B");
        let live_init = built_a.world.entities.len();
        assert!(
            (600..=660).contains(&live_init),
            "expected >=600 and <=660 live entities at boot, got {live_init}"
        );

        let mut arena = RenderFrameArena::new(96, 96);
        arena.with_buffer(|buf| {
            built_a.world.extract_render_state(0, buf, 0);
        });
        assert!(
            arena.visible_entity_count >= 600,
            "expected >=600 visible entities at boot, got {}",
            arena.visible_entity_count
        );

        let mut total_proj = 0_u32;
        let mut total_vfx = 0_u32;
        let mut total_audio = 0_u32;
        for _ in 0..12 {
            built_a.world.step_tick(&[]);
            built_b.world.step_tick(&[]);
            total_proj += built_a.world.ballistics.active_projectile_count();
            total_vfx += built_a.world.vfx_count_this_tick;
            total_audio += built_a.world.audio_count_this_tick;
        }
        assert_eq!(
            built_a.world.compute_hashes(),
            built_b.world.compute_hashes(),
            "600-entity stress simulation must be bit-identical across runs"
        );
        arena.with_buffer(|buf| {
            built_a.world.extract_render_state(0, buf, 0);
        });
        let live_after = built_a.world.entities.len();
        assert!(
            live_after >= 600,
            "expected >=600 live entities after 12 ticks, got {live_after}"
        );
        assert!(
            arena.visible_entity_count >= 600,
            "expected >=600 visible entities after 12 ticks, got {}",
            arena.visible_entity_count
        );
        assert!(
            total_proj > 0 && total_vfx > 0 && total_audio > 0,
            "expected live combat projectiles ({total_proj}), vfx ({total_vfx}), and audio ({total_audio})"
        );
    }
}
