use alloc::string::String;
use alloc::vec::Vec;

use crate::ai::{AiDifficulty, AiPersonality, AiPlayerConfig};
use crate::data::balance_matrix::BalanceMatrix;
use crate::data::faction_registry::{
    FactionRegistry, ProductionCategory, prototype_hash_id_from_str,
};
use crate::data::pure_int_json::{PureIntJsonError, PureIntJsonValue, parse_pure_int_json};
use crate::data::socket_tables::SocketTables;
use crate::maps::{OfficialMapData, OfficialMapError, apply_official_map_environment_to_world};
use crate::pathfinding::terrain_grid::{
    MAX_BRIDGE_SPANS, MAX_HYDRO_DAMS, TILE_SIZE_CM, TerrainGrid,
};
use crate::serialization::codec::DeterministicXxh64;
use crate::serialization::lz4_snapshot::{SnapshotError, SnapshotReader, SnapshotWriter};
use crate::serialization::render_state_view::{ScenarioHudState, ScenarioObjectiveView};
use crate::world::economy_production::{
    EconomyProductionSystem, MAX_PLAYERS, MatchEndReason, MatchOutcome,
};
use crate::world::entity::{EntityKind, EntityState, EntityStatusFlags, NEUTRAL_OWNER_SLOT};
use crate::world::sim_world::SimWorld;
use crate::world::sparse_set::SparseSet;

pub const MAX_SCENARIO_OBJECTIVES: u32 = 8;
pub const MAX_SCENARIO_TRIGGERS: u32 = 32;
pub const MAX_TRIGGER_CONDITIONS: u32 = 4;
pub const MAX_TRIGGER_ACTIONS: u32 = 6;
pub const MAX_SCENARIO_PRODUCED_COUNTERS: u32 = 32;

/// Shared canonical HUD `control_id` whitelist across `ScenarioRunner`, `data/scenarios/*.json`,
/// `validate_ruleset.rs`, and Godot `scenario_hud_overlay.gd`.
pub const ALLOWED_HUD_CONTROL_IDS: &[&str] = &[
    "none",
    "btn_mcr",
    "btn_pwr",
    "btn_ref",
    "btn_bks",
    "btn_fac",
    "btn_tur",
    "btn_inf",
    "btn_mbt",
    "btn_amv",
    "btn_rally",
    "btn_ping",
    "btn_pause",
    "pill_lasso",
    "pill_form",
    "pill_clear",
    "radial_wheel",
    "minimap",
];

pub fn is_allowed_hud_control_id(id: &str) -> bool {
    if id.is_empty() {
        return true;
    }
    let len = ALLOWED_HUD_CONTROL_IDS.len() as u32;
    let mut i: u32 = 0;
    while i < len {
        if ALLOWED_HUD_CONTROL_IDS[i as usize] == id {
            return true;
        }
        i += 1;
    }
    false
}

/// Deterministic `u32` HUD control hash (`""` / `"none"` -> `0`).
pub fn hud_control_hash_from_str(id: &str) -> u32 {
    if id.is_empty() || id == "none" {
        0
    } else {
        prototype_hash_id_from_str(id)
    }
}

pub fn default_power_index_from_id(power_id: &str) -> Option<u8> {
    match power_id {
        "Tactical_Recon_Sweep" => Some(0),
        "Field_Repair_Drones" => Some(1),
        "Precision_Glide_Strike" => Some(2),
        "Cluster_Mine_Drop" | "Tunnel_Ambush_Pod" => Some(3),
        "HighAlt_Airborne_Drop" => Some(4),
        "Bastion_Overdrive_Surge" | "EMP_Swarm_Overload" => Some(5),
        _ => None,
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ScenarioCategory {
    #[default]
    Tutorial = 0,
    Campaign = 1,
    Challenge = 2,
}

impl ScenarioCategory {
    pub fn from_canonical_str(s: &str) -> Option<Self> {
        match s {
            "tutorial" | "Tutorial" => Some(Self::Tutorial),
            "campaign" | "Campaign" => Some(Self::Campaign),
            "challenge" | "Challenge" => Some(Self::Challenge),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tutorial => "tutorial",
            Self::Campaign => "campaign",
            Self::Challenge => "challenge",
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ScenarioEntityKindFilter {
    #[default]
    AnyNonNeutral = 0,
    Unit = 1,
    Structure = 2,
    Vital = 3,
}

impl ScenarioEntityKindFilter {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::AnyNonNeutral),
            1 => Some(Self::Unit),
            2 => Some(Self::Structure),
            3 => Some(Self::Vital),
            _ => None,
        }
    }

    pub fn from_canonical_str(s: &str) -> Option<Self> {
        match s {
            "Any" | "AnyNonNeutral" => Some(Self::AnyNonNeutral),
            "Unit" | "Units" => Some(Self::Unit),
            "Structure" | "Structures" => Some(Self::Structure),
            "Vital" | "VitalHqOrMcr" => Some(Self::Vital),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ScenarioTargetDomainKind {
    #[default]
    Bridge = 0,
    Dam = 1,
}

impl ScenarioTargetDomainKind {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Bridge),
            1 => Some(Self::Dam),
            _ => None,
        }
    }

    pub fn from_canonical_str(s: &str) -> Option<Self> {
        match s {
            "Bridge" | "bridge" => Some(Self::Bridge),
            "Dam" | "dam" => Some(Self::Dam),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ScenarioBridgeEventKind {
    #[default]
    DestroyOrBreach = 0,
    RepairBridge = 1,
}

impl ScenarioBridgeEventKind {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::DestroyOrBreach),
            1 => Some(Self::RepairBridge),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ScenarioConditionKind {
    #[default]
    TickReached = 0,
    AreaEntered = 1,
    EntityCountBelow = 2,
    EntityCountAtLeast = 3,
    BuildingDestroyedOrCaptured = 4,
    CashReached = 5,
    PowerStateEquals = 6,
    UnitTypeProduced = 7,
    DoctrineResearched = 8,
    BridgeOrDamStateChanged = 9,
}

impl ScenarioConditionKind {
    pub fn from_canonical_str(s: &str) -> Option<Self> {
        match s {
            "TickReached" => Some(Self::TickReached),
            "AreaEntered" => Some(Self::AreaEntered),
            "EntityCountBelow" => Some(Self::EntityCountBelow),
            "EntityCountAtLeast" => Some(Self::EntityCountAtLeast),
            "BuildingDestroyedOrCaptured" => Some(Self::BuildingDestroyedOrCaptured),
            "CashReached" => Some(Self::CashReached),
            "PowerStateEquals" => Some(Self::PowerStateEquals),
            "UnitTypeProduced" => Some(Self::UnitTypeProduced),
            "DoctrineResearched" => Some(Self::DoctrineResearched),
            "BridgeOrDamStateChanged" => Some(Self::BridgeOrDamStateChanged),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ScenarioActionKind {
    #[default]
    SpawnUnits = 0,
    RevealZone = 1,
    PlayTacComCue = 2,
    SetObjectiveState = 3,
    GrantGeneralPower = 4,
    HighlightHudControl = 5,
    SetAiProfile = 6,
    TriggerDamOrBridgeEvent = 7,
    EndMatch = 8,
}

impl ScenarioActionKind {
    pub fn from_canonical_str(s: &str) -> Option<Self> {
        match s {
            "SpawnUnits" => Some(Self::SpawnUnits),
            "RevealZone" => Some(Self::RevealZone),
            "PlayTacComCue" => Some(Self::PlayTacComCue),
            "SetObjectiveState" => Some(Self::SetObjectiveState),
            "GrantGeneralPower" => Some(Self::GrantGeneralPower),
            "HighlightHudControl" => Some(Self::HighlightHudControl),
            "SetAiProfile" => Some(Self::SetAiProfile),
            "TriggerDamOrBridgeEvent" => Some(Self::TriggerDamOrBridgeEvent),
            "EndMatch" => Some(Self::EndMatch),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioStartingStructure {
    pub building_id: String,
    pub tile_x: u16,
    pub tile_y: u16,
    pub facing_cdeg: i16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioStartingUnit {
    pub unit_id: String,
    pub tile_x: u16,
    pub tile_y: u16,
    pub count: u8,
    pub facing_cdeg: i16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioPlayerSpec {
    pub slot: u8,
    pub team_id: u8,
    pub faction_id: String,
    pub sub_commander_id: Option<String>,
    pub starting_credits: i32,
    pub is_ai: bool,
    pub ai_difficulty: AiDifficulty,
    pub ai_personality: AiPersonality,
    pub spawn_hq: bool,
    pub hq_tile_override: Option<[u16; 2]>,
    pub locked_prototypes: Vec<String>,
    pub starting_structures: Vec<ScenarioStartingStructure>,
    pub starting_units: Vec<ScenarioStartingUnit>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ScenarioBridgeInitialState {
    pub bridge_id: u8,
    pub intact: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ScenarioTunnelPair {
    pub src_tile_x: u16,
    pub src_tile_y: u16,
    pub dst_tile_x: u16,
    pub dst_tile_y: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioObjectiveSpec {
    pub id: String,
    pub title_key: String,
    pub is_bonus: bool,
    pub initial_state: u8,
    pub progress_current: u16,
    pub progress_target: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScenarioConditionSpec {
    pub kind: ScenarioConditionKind,
    pub player_slot: u8,
    pub team_id: u8,
    pub tick: u32,
    pub center_x_cm: i32,
    pub center_y_cm: i32,
    pub radius_cm: i32,
    pub threshold: u16,
    pub amount_credits: i32,
    pub power_state: u8,
    pub min_power_produced: i32,
    pub entity_kind_filter: ScenarioEntityKindFilter,
    pub include_scaffolds: bool,
    pub original_owner_slot: u8,
    pub captured_by_slot: u8,
    pub target_domain_kind: ScenarioTargetDomainKind,
    pub target_id: u8,
    pub expected_state: u8,
    pub prototype_id: Option<String>,
    pub doctrine_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScenarioActionSpec {
    pub kind: ScenarioActionKind,
    pub player_slot: u8,
    pub unit_id: Option<String>,
    pub tile_x: u16,
    pub tile_y: u16,
    pub count: u8,
    pub spread_cm: i32,
    pub facing_cdeg: i16,
    pub discontinuous_teleport: bool,
    pub center_x_cm: i32,
    pub center_y_cm: i32,
    pub radius_cm: i32,
    pub duration_ticks: u16,
    pub cue_key: Option<String>,
    pub cue_id: u16,
    pub bus_id: u8,
    pub x_cm: i32,
    pub y_cm: i32,
    pub objective_id: Option<String>,
    pub objective_state: u8,
    pub progress_current: Option<u16>,
    pub progress_target: Option<u16>,
    pub general_power_id: Option<String>,
    pub power_index: Option<u8>,
    pub xp_bonus: u8,
    pub reset_cooldown: bool,
    pub control_id: Option<String>,
    pub ai_difficulty: AiDifficulty,
    pub ai_personality: AiPersonality,
    pub ai_enabled: Option<bool>,
    pub target_domain_kind: ScenarioTargetDomainKind,
    pub target_id: u8,
    pub bridge_event: ScenarioBridgeEventKind,
    pub match_outcome: MatchOutcome,
    pub match_end_reason: MatchEndReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioTriggerSpec {
    pub id: String,
    pub once: bool,
    pub cooldown_ticks: u16,
    pub conditions: Vec<ScenarioConditionSpec>,
    pub actions: Vec<ScenarioActionSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioDefinition {
    pub schema_version: u32,
    pub scenario_id: String,
    pub category: ScenarioCategory,
    pub sort_order: u32,
    pub title_key: String,
    pub briefing_key: String,
    pub faction_id: String,
    pub sub_commander_id: Option<String>,
    pub map_id: String,
    pub spawn_preset: String,
    pub seed: u64,
    pub enable_stalemate_detector: bool,
    pub auto_elimination: bool,
    pub initial_camera_focus_cm: [i32; 2],
    pub players: Vec<ScenarioPlayerSpec>,
    pub initial_bridge_states: Vec<ScenarioBridgeInitialState>,
    pub tunnel_pairs: Vec<ScenarioTunnelPair>,
    pub objectives: Vec<ScenarioObjectiveSpec>,
    pub triggers: Vec<ScenarioTriggerSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScenarioError {
    JsonParse(PureIntJsonError),
    MissingOrInvalidField(&'static str),
    TooManyObjectives {
        count: u32,
    },
    TooManyTriggers {
        count: u32,
    },
    TooManyConditions {
        trigger_id: String,
        count: u32,
    },
    TooManyActions {
        trigger_id: String,
        count: u32,
    },
    InvalidControlId(String),
    UnknownObjectiveId(String),
    UnknownMapId(String),
    MapError(OfficialMapError),
    UnknownFaction(String),
    UnknownSubCommander {
        faction_id: String,
        sub_commander_id: String,
    },
    UnknownPrototype(String),
    WorldRegistrationFailed,
    SpawnPlacementFailed {
        slot: u8,
        proto_id: String,
        tile_x: u16,
        tile_y: u16,
    },
}

fn parse_ai_difficulty(s: &str) -> Option<AiDifficulty> {
    match s {
        "Recruit" => Some(AiDifficulty::Recruit),
        "Standard" => Some(AiDifficulty::Standard),
        "Veteran" => Some(AiDifficulty::Veteran),
        "Brutal" => Some(AiDifficulty::Brutal),
        "Adaptive" => Some(AiDifficulty::Adaptive),
        _ => None,
    }
}

fn parse_ai_personality(s: &str) -> Option<AiPersonality> {
    match s {
        "Balanced" => Some(AiPersonality::Balanced),
        "ArmorSpearhead" => Some(AiPersonality::ArmorSpearhead),
        "AirDrone" => Some(AiPersonality::AirDrone),
        "SiegeTurtle" => Some(AiPersonality::SiegeTurtle),
        "AmbushSwarm" => Some(AiPersonality::AmbushSwarm),
        _ => None,
    }
}

fn parse_objective_state_val(v: &PureIntJsonValue) -> Option<u8> {
    if let Some(n) = v.as_u32() {
        return if n <= 3 { Some(n as u8) } else { None };
    }
    match v.as_str()? {
        "Hidden" => Some(0),
        "Active" => Some(1),
        "Completed" => Some(2),
        "Failed" => Some(3),
        _ => None,
    }
}

fn parse_power_state_val(v: &PureIntJsonValue) -> Option<u8> {
    if let Some(n) = v.as_u32() {
        return if n <= 2 { Some(n as u8) } else { None };
    }
    match v.as_str()? {
        "Normal" => Some(0),
        "LowPower" | "Low_Power" => Some(1),
        "TotalBlackout" | "Total_Blackout" => Some(2),
        _ => None,
    }
}

fn parse_expected_bridge_dam_state(v: &PureIntJsonValue) -> Option<u8> {
    if let Some(n) = v.as_u32() {
        return if n == 0 || n == 1 || n == 255 {
            Some(n as u8)
        } else {
            None
        };
    }
    match v.as_str()? {
        "AnyChange" | "Changed" => Some(0xFF),
        "Destroyed" | "NotBreached" | "Dry" => Some(0),
        "Intact" | "Breached" | "Flooded" => Some(1),
        _ => None,
    }
}

fn parse_match_outcome_val(v: &PureIntJsonValue) -> Option<MatchOutcome> {
    if let Some(n) = v.as_u32() {
        return MatchOutcome::from_u8(u8::try_from(n).ok()?);
    }
    match v.as_str()? {
        "Ongoing" | "InProgress" => Some(MatchOutcome::Ongoing),
        "Victory" => Some(MatchOutcome::Victory),
        "Defeat" => Some(MatchOutcome::Defeat),
        "DrawNoContest" | "Draw" => Some(MatchOutcome::DrawNoContest),
        _ => None,
    }
}

fn parse_match_end_reason_val(v: &PureIntJsonValue) -> Option<MatchEndReason> {
    if let Some(n) = v.as_u32() {
        return MatchEndReason::from_u8(u8::try_from(n).ok()?);
    }
    match v.as_str()? {
        "None" => Some(MatchEndReason::None),
        "Elimination" => Some(MatchEndReason::Elimination),
        "Surrender" => Some(MatchEndReason::Surrender),
        "ScenarioObjective" => Some(MatchEndReason::ScenarioObjective),
        "DesyncNoContest" => Some(MatchEndReason::DesyncNoContest),
        "StalemateDraw" => Some(MatchEndReason::StalemateDraw),
        _ => None,
    }
}

fn opt_u8(obj: &PureIntJsonValue, field: &str, default: u8) -> Result<u8, ScenarioError> {
    let Some(v) = obj.get_field(field) else {
        return Ok(default);
    };
    let n = v
        .as_u32()
        .ok_or(ScenarioError::MissingOrInvalidField("u8_field"))?;
    u8::try_from(n).map_err(|_| ScenarioError::MissingOrInvalidField("u8_field"))
}

fn opt_u16(obj: &PureIntJsonValue, field: &str, default: u16) -> Result<u16, ScenarioError> {
    let Some(v) = obj.get_field(field) else {
        return Ok(default);
    };
    let n = v
        .as_u32()
        .ok_or(ScenarioError::MissingOrInvalidField("u16_field"))?;
    u16::try_from(n).map_err(|_| ScenarioError::MissingOrInvalidField("u16_field"))
}

fn opt_i16(obj: &PureIntJsonValue, field: &str, default: i16) -> Result<i16, ScenarioError> {
    let Some(v) = obj.get_field(field) else {
        return Ok(default);
    };
    let n = v
        .as_i32()
        .ok_or(ScenarioError::MissingOrInvalidField("i16_field"))?;
    i16::try_from(n).map_err(|_| ScenarioError::MissingOrInvalidField("i16_field"))
}

fn opt_i32(obj: &PureIntJsonValue, field: &str, default: i32) -> Result<i32, ScenarioError> {
    let Some(v) = obj.get_field(field) else {
        return Ok(default);
    };
    v.as_i32()
        .ok_or(ScenarioError::MissingOrInvalidField("i32_field"))
}

fn req_u16(
    obj: &PureIntJsonValue,
    field: &str,
    err_tag: &'static str,
) -> Result<u16, ScenarioError> {
    let n = obj
        .get_field(field)
        .and_then(PureIntJsonValue::as_u32)
        .ok_or(ScenarioError::MissingOrInvalidField(err_tag))?;
    u16::try_from(n).map_err(|_| ScenarioError::MissingOrInvalidField(err_tag))
}

fn req_i32(
    obj: &PureIntJsonValue,
    field: &str,
    err_tag: &'static str,
) -> Result<i32, ScenarioError> {
    obj.get_field(field)
        .and_then(PureIntJsonValue::as_i32)
        .ok_or(ScenarioError::MissingOrInvalidField(err_tag))
}

fn req_str<'a>(
    obj: &'a PureIntJsonValue,
    field: &str,
    err_tag: &'static str,
) -> Result<&'a str, ScenarioError> {
    obj.get_field(field)
        .and_then(PureIntJsonValue::as_str)
        .ok_or(ScenarioError::MissingOrInvalidField(err_tag))
}

impl ScenarioDefinition {
    pub fn from_json_str(raw: &str) -> Result<Self, ScenarioError> {
        let doc = parse_pure_int_json(raw).map_err(ScenarioError::JsonParse)?;
        Self::from_json_value(&doc)
    }

    pub fn from_json_value(doc: &PureIntJsonValue) -> Result<Self, ScenarioError> {
        let schema_version = doc
            .get_field("schema_version")
            .and_then(PureIntJsonValue::as_u32)
            .ok_or(ScenarioError::MissingOrInvalidField("schema_version"))?;
        let scenario_id = String::from(req_str(doc, "scenario_id", "scenario_id")?);
        let category_str = req_str(doc, "category", "category")?;
        let category = ScenarioCategory::from_canonical_str(category_str)
            .ok_or(ScenarioError::MissingOrInvalidField("category"))?;
        let sort_order = doc
            .get_field("sort_order")
            .and_then(PureIntJsonValue::as_u32)
            .unwrap_or(0);
        let title_key = String::from(req_str(doc, "title_key", "title_key")?);
        let briefing_key = String::from(req_str(doc, "briefing_key", "briefing_key")?);
        let faction_id = String::from(req_str(doc, "faction_id", "faction_id")?);
        let sub_commander_id = doc
            .get_field("sub_commander_id")
            .and_then(PureIntJsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let map_id = String::from(req_str(doc, "map_id", "map_id")?);
        let spawn_preset = String::from(req_str(doc, "spawn_preset", "spawn_preset")?);
        let seed_i64 = doc
            .get_field("seed")
            .and_then(PureIntJsonValue::as_i64)
            .ok_or(ScenarioError::MissingOrInvalidField("seed"))?;
        if seed_i64 < 0 {
            return Err(ScenarioError::MissingOrInvalidField("seed"));
        }
        let seed = seed_i64 as u64;

        let enable_stalemate_detector = doc
            .get_field("enable_stalemate_detector")
            .and_then(PureIntJsonValue::as_bool)
            .unwrap_or(false);
        let auto_elimination = doc
            .get_field("auto_elimination")
            .and_then(PureIntJsonValue::as_bool)
            .unwrap_or(false);

        let cam_arr = doc
            .get_field("initial_camera_focus_cm")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(ScenarioError::MissingOrInvalidField(
                "initial_camera_focus_cm",
            ))?;
        if cam_arr.len() != 2 {
            return Err(ScenarioError::MissingOrInvalidField(
                "initial_camera_focus_cm",
            ));
        }
        let cam_x = cam_arr[0]
            .as_i32()
            .ok_or(ScenarioError::MissingOrInvalidField(
                "initial_camera_focus_cm",
            ))?;
        let cam_y = cam_arr[1]
            .as_i32()
            .ok_or(ScenarioError::MissingOrInvalidField(
                "initial_camera_focus_cm",
            ))?;

        // Players
        let players_arr = doc
            .get_field("players")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(ScenarioError::MissingOrInvalidField("players"))?;
        if players_arr.is_empty() || (players_arr.len() as u32) > MAX_PLAYERS {
            return Err(ScenarioError::MissingOrInvalidField("players"));
        }
        let mut players = Vec::new();
        let p_len = players_arr.len() as u32;
        let mut pi: u32 = 0;
        while pi < p_len {
            let pv = &players_arr[pi as usize];
            let slot = opt_u8(pv, "slot", pi as u8)?;
            if (slot as u32) >= MAX_PLAYERS {
                return Err(ScenarioError::MissingOrInvalidField("players.slot"));
            }
            let team_id = opt_u8(pv, "team_id", slot)?;
            let pfid = String::from(req_str(pv, "faction_id", "players.faction_id")?);
            let psc = pv
                .get_field("sub_commander_id")
                .and_then(PureIntJsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let starting_credits = opt_i32(pv, "starting_credits", 5_000)?;
            let is_ai = pv
                .get_field("is_ai")
                .and_then(PureIntJsonValue::as_bool)
                .unwrap_or(false);
            let ai_diff_str = pv
                .get_field("ai_difficulty")
                .and_then(PureIntJsonValue::as_str)
                .unwrap_or("Standard");
            let ai_difficulty = parse_ai_difficulty(ai_diff_str).ok_or(
                ScenarioError::MissingOrInvalidField("players.ai_difficulty"),
            )?;
            let ai_pers_str = pv
                .get_field("ai_personality")
                .and_then(PureIntJsonValue::as_str)
                .unwrap_or("Balanced");
            let ai_personality = parse_ai_personality(ai_pers_str).ok_or(
                ScenarioError::MissingOrInvalidField("players.ai_personality"),
            )?;
            let spawn_hq = pv
                .get_field("spawn_hq")
                .and_then(PureIntJsonValue::as_bool)
                .unwrap_or(true);
            let hq_tile_override = if let Some(arr) = pv
                .get_field("hq_tile_override")
                .and_then(PureIntJsonValue::as_array)
            {
                if arr.len() != 2 {
                    return Err(ScenarioError::MissingOrInvalidField(
                        "players.hq_tile_override",
                    ));
                }
                let hx = u16::try_from(arr[0].as_u32().ok_or(
                    ScenarioError::MissingOrInvalidField("players.hq_tile_override"),
                )?)
                .map_err(|_| ScenarioError::MissingOrInvalidField("players.hq_tile_override"))?;
                let hy = u16::try_from(arr[1].as_u32().ok_or(
                    ScenarioError::MissingOrInvalidField("players.hq_tile_override"),
                )?)
                .map_err(|_| ScenarioError::MissingOrInvalidField("players.hq_tile_override"))?;
                Some([hx, hy])
            } else {
                None
            };

            let mut locked_prototypes = Vec::new();
            if let Some(larr) = pv
                .get_field("locked_prototypes")
                .and_then(PureIntJsonValue::as_array)
            {
                let llen = larr.len() as u32;
                let mut li: u32 = 0;
                while li < llen {
                    let s =
                        larr[li as usize]
                            .as_str()
                            .ok_or(ScenarioError::MissingOrInvalidField(
                                "players.locked_prototypes",
                            ))?;
                    locked_prototypes.push(String::from(s));
                    li += 1;
                }
            }

            let mut starting_structures = Vec::new();
            if let Some(sarr) = pv
                .get_field("starting_structures")
                .and_then(PureIntJsonValue::as_array)
            {
                let slen = sarr.len() as u32;
                let mut si: u32 = 0;
                while si < slen {
                    let sv = &sarr[si as usize];
                    let bid = String::from(req_str(
                        sv,
                        "building_id",
                        "players.starting_structures.building_id",
                    )?);
                    let tx = req_u16(sv, "tile_x", "players.starting_structures.tile_x")?;
                    let ty = req_u16(sv, "tile_y", "players.starting_structures.tile_y")?;
                    let facing = opt_i16(sv, "facing_cdeg", 9_000)?;
                    starting_structures.push(ScenarioStartingStructure {
                        building_id: bid,
                        tile_x: tx,
                        tile_y: ty,
                        facing_cdeg: facing,
                    });
                    si += 1;
                }
            }

            let mut starting_units = Vec::new();
            if let Some(uarr) = pv
                .get_field("starting_units")
                .and_then(PureIntJsonValue::as_array)
            {
                let ulen = uarr.len() as u32;
                let mut ui: u32 = 0;
                while ui < ulen {
                    let uv = &uarr[ui as usize];
                    let uid =
                        String::from(req_str(uv, "unit_id", "players.starting_units.unit_id")?);
                    let tx = req_u16(uv, "tile_x", "players.starting_units.tile_x")?;
                    let ty = req_u16(uv, "tile_y", "players.starting_units.tile_y")?;
                    let count = opt_u8(uv, "count", 1)?.max(1);
                    let facing = opt_i16(uv, "facing_cdeg", 9_000)?;
                    starting_units.push(ScenarioStartingUnit {
                        unit_id: uid,
                        tile_x: tx,
                        tile_y: ty,
                        count,
                        facing_cdeg: facing,
                    });
                    ui += 1;
                }
            }

            players.push(ScenarioPlayerSpec {
                slot,
                team_id,
                faction_id: pfid,
                sub_commander_id: psc,
                starting_credits,
                is_ai,
                ai_difficulty,
                ai_personality,
                spawn_hq,
                hq_tile_override,
                locked_prototypes,
                starting_structures,
                starting_units,
            });
            pi += 1;
        }

        // Initial bridge states
        let mut initial_bridge_states = Vec::new();
        if let Some(barr) = doc
            .get_field("initial_bridge_states")
            .and_then(PureIntJsonValue::as_array)
        {
            let blen = barr.len() as u32;
            let mut bi: u32 = 0;
            while bi < blen {
                let bv = &barr[bi as usize];
                let bridge_id = opt_u8(bv, "bridge_id", 0)?;
                let intact = bv
                    .get_field("intact")
                    .and_then(PureIntJsonValue::as_bool)
                    .ok_or(ScenarioError::MissingOrInvalidField(
                        "initial_bridge_states.intact",
                    ))?;
                initial_bridge_states.push(ScenarioBridgeInitialState { bridge_id, intact });
                bi += 1;
            }
        }

        // Tunnel pairs (explicit non-Deep_Naval path checks)
        let mut tunnel_pairs = Vec::new();
        if let Some(tarr) = doc
            .get_field("tunnel_pairs")
            .and_then(PureIntJsonValue::as_array)
        {
            let tlen = tarr.len() as u32;
            let mut ti: u32 = 0;
            while ti < tlen {
                let tv = &tarr[ti as usize];
                tunnel_pairs.push(ScenarioTunnelPair {
                    src_tile_x: req_u16(tv, "src_tile_x", "tunnel_pairs.src_tile_x")?,
                    src_tile_y: req_u16(tv, "src_tile_y", "tunnel_pairs.src_tile_y")?,
                    dst_tile_x: req_u16(tv, "dst_tile_x", "tunnel_pairs.dst_tile_x")?,
                    dst_tile_y: req_u16(tv, "dst_tile_y", "tunnel_pairs.dst_tile_y")?,
                });
                ti += 1;
            }
        }

        // Objectives (<= 8)
        let obj_arr = doc
            .get_field("objectives")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(ScenarioError::MissingOrInvalidField("objectives"))?;
        let obj_len = obj_arr.len() as u32;
        if obj_len > MAX_SCENARIO_OBJECTIVES {
            return Err(ScenarioError::TooManyObjectives { count: obj_len });
        }
        let mut objectives = Vec::new();
        let mut oi: u32 = 0;
        while oi < obj_len {
            let ov = &obj_arr[oi as usize];
            let id = String::from(req_str(ov, "id", "objectives.id")?);
            let title_key = String::from(req_str(ov, "title_key", "objectives.title_key")?);
            let is_bonus = ov
                .get_field("is_bonus")
                .and_then(PureIntJsonValue::as_bool)
                .unwrap_or(false);
            let initial_state = if let Some(sv) = ov.get_field("initial_state") {
                parse_objective_state_val(sv).ok_or(ScenarioError::MissingOrInvalidField(
                    "objectives.initial_state",
                ))?
            } else {
                1
            };
            let progress_current = opt_u16(ov, "progress_current", 0)?;
            let progress_target = opt_u16(ov, "progress_target", 1)?;
            objectives.push(ScenarioObjectiveSpec {
                id,
                title_key,
                is_bonus,
                initial_state,
                progress_current,
                progress_target,
            });
            oi += 1;
        }

        // Triggers (<= 32)
        let trg_arr = doc
            .get_field("triggers")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(ScenarioError::MissingOrInvalidField("triggers"))?;
        let trg_len = trg_arr.len() as u32;
        if trg_len > MAX_SCENARIO_TRIGGERS {
            return Err(ScenarioError::TooManyTriggers { count: trg_len });
        }
        let mut triggers = Vec::new();
        let mut ti: u32 = 0;
        while ti < trg_len {
            let tv = &trg_arr[ti as usize];
            let id = String::from(req_str(tv, "id", "triggers.id")?);
            let once = tv
                .get_field("once")
                .and_then(PureIntJsonValue::as_bool)
                .unwrap_or(true);
            let cooldown_ticks = opt_u16(tv, "cooldown_ticks", 0)?;

            let cond_arr = tv
                .get_field("conditions")
                .and_then(PureIntJsonValue::as_array)
                .ok_or(ScenarioError::MissingOrInvalidField("triggers.conditions"))?;
            let cond_len = cond_arr.len() as u32;
            if cond_len == 0 || cond_len > MAX_TRIGGER_CONDITIONS {
                return Err(ScenarioError::TooManyConditions {
                    trigger_id: id,
                    count: cond_len,
                });
            }
            let mut conditions = Vec::new();
            let mut ci: u32 = 0;
            while ci < cond_len {
                conditions.push(Self::parse_condition(&cond_arr[ci as usize])?);
                ci += 1;
            }

            let act_arr = tv
                .get_field("actions")
                .and_then(PureIntJsonValue::as_array)
                .ok_or(ScenarioError::MissingOrInvalidField("triggers.actions"))?;
            let act_len = act_arr.len() as u32;
            if act_len == 0 || act_len > MAX_TRIGGER_ACTIONS {
                return Err(ScenarioError::TooManyActions {
                    trigger_id: id,
                    count: act_len,
                });
            }
            let mut actions = Vec::new();
            let mut ai: u32 = 0;
            while ai < act_len {
                actions.push(Self::parse_action(&act_arr[ai as usize])?);
                ai += 1;
            }

            triggers.push(ScenarioTriggerSpec {
                id,
                once,
                cooldown_ticks,
                conditions,
                actions,
            });
            ti += 1;
        }

        Ok(Self {
            schema_version,
            scenario_id,
            category,
            sort_order,
            title_key,
            briefing_key,
            faction_id,
            sub_commander_id,
            map_id,
            spawn_preset,
            seed,
            enable_stalemate_detector,
            auto_elimination,
            initial_camera_focus_cm: [cam_x, cam_y],
            players,
            initial_bridge_states,
            tunnel_pairs,
            objectives,
            triggers,
        })
    }

    fn parse_condition(cv: &PureIntJsonValue) -> Result<ScenarioConditionSpec, ScenarioError> {
        let kind_str = req_str(cv, "kind", "conditions.kind")?;
        let kind = ScenarioConditionKind::from_canonical_str(kind_str)
            .ok_or(ScenarioError::MissingOrInvalidField("conditions.kind"))?;

        let mut spec = ScenarioConditionSpec {
            kind,
            player_slot: opt_u8(cv, "player_slot", 0)?,
            team_id: opt_u8(cv, "team_id", 0xFF)?,
            original_owner_slot: opt_u8(cv, "original_owner_slot", 0xFF)?,
            captured_by_slot: opt_u8(cv, "captured_by_slot", 0xFF)?,
            ..ScenarioConditionSpec::default()
        };

        let proto_opt = cv
            .get_field("prototype_id")
            .or_else(|| cv.get_field("unit_id"))
            .or_else(|| cv.get_field("building_id"))
            .and_then(PureIntJsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(String::from);
        spec.prototype_id = proto_opt;

        match kind {
            ScenarioConditionKind::TickReached => {
                spec.tick = cv
                    .get_field("tick")
                    .and_then(PureIntJsonValue::as_u32)
                    .ok_or(ScenarioError::MissingOrInvalidField("conditions.tick"))?;
            }
            ScenarioConditionKind::AreaEntered => {
                spec.center_x_cm = req_i32(cv, "center_x_cm", "conditions.center_x_cm")?;
                spec.center_y_cm = req_i32(cv, "center_y_cm", "conditions.center_y_cm")?;
                spec.radius_cm = req_i32(cv, "radius_cm", "conditions.radius_cm")?;
                if spec.radius_cm <= 0 {
                    return Err(ScenarioError::MissingOrInvalidField("conditions.radius_cm"));
                }
                spec.threshold = opt_u16(cv, "min_count", 1)?.max(1);
            }
            ScenarioConditionKind::EntityCountBelow | ScenarioConditionKind::EntityCountAtLeast => {
                if cv.get_field("player_slot").is_none() {
                    spec.player_slot = 0xFF;
                }
                spec.threshold = req_u16(cv, "threshold", "conditions.threshold")?;
                if let Some(ek) = cv
                    .get_field("entity_kind")
                    .and_then(PureIntJsonValue::as_str)
                {
                    spec.entity_kind_filter = ScenarioEntityKindFilter::from_canonical_str(ek)
                        .ok_or(ScenarioError::MissingOrInvalidField(
                            "conditions.entity_kind",
                        ))?;
                }
                spec.include_scaffolds = cv
                    .get_field("include_scaffolds")
                    .and_then(PureIntJsonValue::as_bool)
                    .unwrap_or(false);
                spec.center_x_cm = opt_i32(cv, "center_x_cm", 0)?;
                spec.center_y_cm = opt_i32(cv, "center_y_cm", 0)?;
                spec.radius_cm = opt_i32(cv, "radius_cm", 0)?;
            }
            ScenarioConditionKind::BuildingDestroyedOrCaptured => {
                spec.center_x_cm = opt_i32(cv, "center_x_cm", 0)?;
                spec.center_y_cm = opt_i32(cv, "center_y_cm", 0)?;
                spec.radius_cm = opt_i32(cv, "radius_cm", 0)?;
            }
            ScenarioConditionKind::CashReached => {
                spec.amount_credits = req_i32(cv, "amount_credits", "conditions.amount_credits")?;
            }
            ScenarioConditionKind::PowerStateEquals => {
                let pv =
                    cv.get_field("power_state")
                        .ok_or(ScenarioError::MissingOrInvalidField(
                            "conditions.power_state",
                        ))?;
                spec.power_state = parse_power_state_val(pv).ok_or(
                    ScenarioError::MissingOrInvalidField("conditions.power_state"),
                )?;
                spec.min_power_produced = opt_i32(cv, "min_power_produced", 0)?;
            }
            ScenarioConditionKind::UnitTypeProduced => {
                spec.threshold = opt_u16(cv, "count", 1)?.max(1);
            }
            ScenarioConditionKind::DoctrineResearched => {
                spec.doctrine_id = cv
                    .get_field("doctrine_id")
                    .and_then(PureIntJsonValue::as_str)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
            }
            ScenarioConditionKind::BridgeOrDamStateChanged => {
                let tk_str = req_str(cv, "target_kind", "conditions.target_kind")?;
                spec.target_domain_kind = ScenarioTargetDomainKind::from_canonical_str(tk_str)
                    .ok_or(ScenarioError::MissingOrInvalidField(
                        "conditions.target_kind",
                    ))?;
                spec.target_id = opt_u8(cv, "target_id", 0)?;
                spec.expected_state = if let Some(ev) = cv.get_field("expected_state") {
                    parse_expected_bridge_dam_state(ev).ok_or(
                        ScenarioError::MissingOrInvalidField("conditions.expected_state"),
                    )?
                } else {
                    0xFF
                };
            }
        }
        Ok(spec)
    }

    fn parse_action(av: &PureIntJsonValue) -> Result<ScenarioActionSpec, ScenarioError> {
        let kind_str = req_str(av, "kind", "actions.kind")?;
        let kind = ScenarioActionKind::from_canonical_str(kind_str)
            .ok_or(ScenarioError::MissingOrInvalidField("actions.kind"))?;

        let mut spec = ScenarioActionSpec {
            kind,
            player_slot: opt_u8(av, "player_slot", 0)?,
            ..ScenarioActionSpec::default()
        };

        match kind {
            ScenarioActionKind::SpawnUnits => {
                let uid = av
                    .get_field("unit_id")
                    .or_else(|| av.get_field("prototype_id"))
                    .and_then(PureIntJsonValue::as_str)
                    .ok_or(ScenarioError::MissingOrInvalidField("actions.unit_id"))?;
                spec.unit_id = Some(String::from(uid));
                spec.tile_x = req_u16(av, "tile_x", "actions.tile_x")?;
                spec.tile_y = req_u16(av, "tile_y", "actions.tile_y")?;
                spec.count = opt_u8(av, "count", 1)?.max(1);
                spec.spread_cm = opt_i32(av, "spread_cm", 300)?;
                spec.facing_cdeg = opt_i16(av, "facing_cdeg", 9_000)?;
                spec.discontinuous_teleport = av
                    .get_field("discontinuous_teleport")
                    .and_then(PureIntJsonValue::as_bool)
                    .unwrap_or(false);
            }
            ScenarioActionKind::RevealZone => {
                spec.center_x_cm = req_i32(av, "center_x_cm", "actions.center_x_cm")?;
                spec.center_y_cm = req_i32(av, "center_y_cm", "actions.center_y_cm")?;
                spec.radius_cm = req_i32(av, "radius_cm", "actions.radius_cm")?;
                if spec.radius_cm <= 0 {
                    return Err(ScenarioError::MissingOrInvalidField("actions.radius_cm"));
                }
                spec.duration_ticks = opt_u16(av, "duration_ticks", 600)?;
            }
            ScenarioActionKind::PlayTacComCue => {
                let cue_key = req_str(av, "cue_key", "actions.cue_key")?;
                spec.cue_key = Some(String::from(cue_key));
                spec.cue_id = opt_u16(av, "cue_id", 0)?;
                spec.bus_id = opt_u8(av, "bus_id", 4)?;
                spec.x_cm = opt_i32(av, "x_cm", 0)?;
                spec.y_cm = opt_i32(av, "y_cm", 0)?;
            }
            ScenarioActionKind::SetObjectiveState => {
                let oid = req_str(av, "objective_id", "actions.objective_id")?;
                spec.objective_id = Some(String::from(oid));
                let sv = av
                    .get_field("state")
                    .ok_or(ScenarioError::MissingOrInvalidField("actions.state"))?;
                spec.objective_state = parse_objective_state_val(sv)
                    .ok_or(ScenarioError::MissingOrInvalidField("actions.state"))?;
                spec.progress_current = if av.get_field("progress_current").is_some() {
                    Some(opt_u16(av, "progress_current", 0)?)
                } else {
                    None
                };
                spec.progress_target = if av.get_field("progress_target").is_some() {
                    Some(opt_u16(av, "progress_target", 1)?)
                } else {
                    None
                };
            }
            ScenarioActionKind::GrantGeneralPower => {
                spec.general_power_id = av
                    .get_field("general_power_id")
                    .and_then(PureIntJsonValue::as_str)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                spec.power_index = if av.get_field("power_index").is_some() {
                    Some(opt_u8(av, "power_index", 0)?)
                } else {
                    None
                };
                if spec.general_power_id.is_none() && spec.power_index.is_none() {
                    return Err(ScenarioError::MissingOrInvalidField(
                        "actions.general_power_id",
                    ));
                }
                spec.xp_bonus = opt_u8(av, "xp_bonus", 0)?;
                spec.reset_cooldown = av
                    .get_field("reset_cooldown")
                    .and_then(PureIntJsonValue::as_bool)
                    .unwrap_or(true);
            }
            ScenarioActionKind::HighlightHudControl => {
                let cid = req_str(av, "control_id", "actions.control_id")?;
                if !is_allowed_hud_control_id(cid) {
                    return Err(ScenarioError::InvalidControlId(String::from(cid)));
                }
                spec.control_id = Some(String::from(cid));
            }
            ScenarioActionKind::SetAiProfile => {
                let diff_str = req_str(av, "ai_difficulty", "actions.ai_difficulty")?;
                spec.ai_difficulty = parse_ai_difficulty(diff_str).ok_or(
                    ScenarioError::MissingOrInvalidField("actions.ai_difficulty"),
                )?;
                let pers_str = req_str(av, "ai_personality", "actions.ai_personality")?;
                spec.ai_personality = parse_ai_personality(pers_str).ok_or(
                    ScenarioError::MissingOrInvalidField("actions.ai_personality"),
                )?;
                spec.ai_enabled = av.get_field("enabled").and_then(PureIntJsonValue::as_bool);
            }
            ScenarioActionKind::TriggerDamOrBridgeEvent => {
                let tk_str = req_str(av, "target_kind", "actions.target_kind")?;
                spec.target_domain_kind = ScenarioTargetDomainKind::from_canonical_str(tk_str)
                    .ok_or(ScenarioError::MissingOrInvalidField("actions.target_kind"))?;
                spec.target_id = opt_u8(av, "target_id", 0)?;
                let ev_str = req_str(av, "event", "actions.event")?;
                spec.bridge_event = match ev_str {
                    "DestroyBridge" | "BreachDam" => ScenarioBridgeEventKind::DestroyOrBreach,
                    "RepairBridge" => ScenarioBridgeEventKind::RepairBridge,
                    _ => {
                        return Err(ScenarioError::MissingOrInvalidField("actions.event"));
                    }
                };
            }
            ScenarioActionKind::EndMatch => {
                let ov = av
                    .get_field("outcome")
                    .ok_or(ScenarioError::MissingOrInvalidField("actions.outcome"))?;
                spec.match_outcome = parse_match_outcome_val(ov)
                    .ok_or(ScenarioError::MissingOrInvalidField("actions.outcome"))?;
                spec.match_end_reason = if let Some(rv) = av.get_field("reason") {
                    parse_match_end_reason_val(rv)
                        .ok_or(ScenarioError::MissingOrInvalidField("actions.reason"))?
                } else {
                    MatchEndReason::ScenarioObjective
                };
            }
        }
        Ok(spec)
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ScenarioObjectiveRuntime {
    pub objective_hash_id: u32,
    pub state: u8,
    pub is_bonus: u8,
    pub progress_current: u16,
    pub progress_target: u16,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ScenarioProducedCounter {
    pub player_slot: u8,
    pub unit_proto_hash: u32,
    pub count: u16,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct CompiledScenarioCondition {
    pub kind: ScenarioConditionKind,
    pub player_slot: u8,
    pub team_id: u8,
    pub entity_kind_filter: ScenarioEntityKindFilter,
    pub include_scaffolds: bool,
    pub original_owner_slot: u8,
    pub captured_by_slot: u8,
    pub target_domain_kind: ScenarioTargetDomainKind,
    pub target_id: u8,
    pub expected_state: u8,
    pub power_state: u8,
    pub threshold: u16,
    pub tick: u32,
    pub proto_or_doctrine_hash: u32,
    pub center_x_cm: i32,
    pub center_y_cm: i32,
    pub radius_cm: i32,
    pub amount_credits: i32,
    pub min_power_produced: i32,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct CompiledScenarioAction {
    pub kind: ScenarioActionKind,
    pub player_slot: u8,
    pub count: u8,
    pub discontinuous_teleport: bool,
    pub bus_id: u8,
    pub objective_state: u8,
    pub power_index: u8,
    pub xp_bonus: u8,
    pub reset_cooldown: bool,
    pub ai_difficulty: AiDifficulty,
    pub ai_personality: AiPersonality,
    pub ai_enabled_override: u8, // 0=unchanged, 1=disable, 2=enable
    pub target_domain_kind: ScenarioTargetDomainKind,
    pub target_id: u8,
    pub bridge_event: ScenarioBridgeEventKind,
    pub match_outcome: MatchOutcome,
    pub match_end_reason: MatchEndReason,
    pub tile_x: u16,
    pub tile_y: u16,
    pub facing_cdeg: i16,
    pub duration_ticks: u16,
    pub cue_id: u16,
    pub progress_current_opt: u16, // u16::MAX = unchanged
    pub progress_target_opt: u16,  // u16::MAX = unchanged
    pub proto_or_obj_or_ctrl_hash: u32,
    pub spread_cm: i32,
    pub center_x_cm: i32,
    pub center_y_cm: i32,
    pub radius_cm: i32,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct CompiledScenarioTrigger {
    pub trigger_hash_id: u32,
    pub once: bool,
    pub cooldown_ticks: u16,
    pub condition_count: u8,
    pub action_count: u8,
    pub conditions: [CompiledScenarioCondition; 4],
    pub actions: [CompiledScenarioAction; 6],
}

/// Zero-heap-allocation `#![no_std]` + `#![forbid(unsafe_code)]` deterministic scenario state machine.
/// Dynamic runtime state serializes in `< 2 KB` inside `Lz4Snapshot` and hashes into `SplitSubHashes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioRunner {
    pub enabled: bool,
    pub disable_auto_elimination: bool,
    pub match_ended_by_scenario: bool,
    pub active_scenario_hash: u32,
    pub highlight_control_hash: u32,
    pub objective_count: u8,
    pub objectives: [ScenarioObjectiveRuntime; 8],
    pub trigger_count: u8,
    pub trigger_fired_mask: u32,
    pub trigger_cooldowns: [u16; 32],
    pub triggers: [CompiledScenarioTrigger; 32],
    pub produced_counter_count: u8,
    pub produced_counters: [ScenarioProducedCounter; 32],
    pub last_tac_com_cue_id: u16,
    pub last_tac_com_cue_hash: u32,
    pub last_tac_com_cue_tick: u32,
    pub bridge_initial_intact: [bool; 16],
    pub dam_initial_breached: [u8; 4],
}

impl Default for ScenarioRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl ScenarioRunner {
    pub const fn new() -> Self {
        Self {
            enabled: false,
            disable_auto_elimination: false,
            match_ended_by_scenario: false,
            active_scenario_hash: 0,
            highlight_control_hash: 0,
            objective_count: 0,
            objectives: [ScenarioObjectiveRuntime {
                objective_hash_id: 0,
                state: 0,
                is_bonus: 0,
                progress_current: 0,
                progress_target: 0,
            }; 8],
            trigger_count: 0,
            trigger_fired_mask: 0,
            trigger_cooldowns: [0; 32],
            triggers: [CompiledScenarioTrigger {
                trigger_hash_id: 0,
                once: true,
                cooldown_ticks: 0,
                condition_count: 0,
                action_count: 0,
                conditions: [CompiledScenarioCondition {
                    kind: ScenarioConditionKind::TickReached,
                    player_slot: 0,
                    team_id: 0xFF,
                    entity_kind_filter: ScenarioEntityKindFilter::AnyNonNeutral,
                    include_scaffolds: false,
                    original_owner_slot: 0xFF,
                    captured_by_slot: 0xFF,
                    target_domain_kind: ScenarioTargetDomainKind::Bridge,
                    target_id: 0,
                    expected_state: 0xFF,
                    power_state: 0,
                    threshold: 0,
                    tick: 0,
                    proto_or_doctrine_hash: 0,
                    center_x_cm: 0,
                    center_y_cm: 0,
                    radius_cm: 0,
                    amount_credits: 0,
                    min_power_produced: 0,
                }; 4],
                actions: [CompiledScenarioAction {
                    kind: ScenarioActionKind::SpawnUnits,
                    player_slot: 0,
                    count: 1,
                    discontinuous_teleport: false,
                    bus_id: 4,
                    objective_state: 0,
                    power_index: 0,
                    xp_bonus: 0,
                    reset_cooldown: true,
                    ai_difficulty: AiDifficulty::Standard,
                    ai_personality: AiPersonality::Balanced,
                    ai_enabled_override: 0,
                    target_domain_kind: ScenarioTargetDomainKind::Bridge,
                    target_id: 0,
                    bridge_event: ScenarioBridgeEventKind::DestroyOrBreach,
                    match_outcome: MatchOutcome::Ongoing,
                    match_end_reason: MatchEndReason::ScenarioObjective,
                    tile_x: 0,
                    tile_y: 0,
                    facing_cdeg: 9_000,
                    duration_ticks: 600,
                    cue_id: 0,
                    progress_current_opt: u16::MAX,
                    progress_target_opt: u16::MAX,
                    proto_or_obj_or_ctrl_hash: 0,
                    spread_cm: 300,
                    center_x_cm: 0,
                    center_y_cm: 0,
                    radius_cm: 0,
                }; 6],
            }; 32],
            produced_counter_count: 0,
            produced_counters: [ScenarioProducedCounter {
                player_slot: 0,
                unit_proto_hash: 0,
                count: 0,
            }; 32],
            last_tac_com_cue_id: 0,
            last_tac_com_cue_hash: 0,
            last_tac_com_cue_tick: 0,
            bridge_initial_intact: [false; 16],
            dam_initial_breached: [0; 4],
        }
    }

    pub fn load_definition(
        &mut self,
        def: &ScenarioDefinition,
        terrain: &TerrainGrid,
        registry: &FactionRegistry,
    ) -> Result<(), ScenarioError> {
        *self = Self::new();
        self.enabled = true;
        self.disable_auto_elimination = !def.auto_elimination;
        self.active_scenario_hash = prototype_hash_id_from_str(&def.scenario_id);

        let b_spans = terrain.bridge_spans();
        let mut bi: u32 = 0;
        while bi < MAX_BRIDGE_SPANS {
            self.bridge_initial_intact[bi as usize] = b_spans[bi as usize].is_intact();
            bi += 1;
        }
        let dams = terrain.dam_breach_states();
        let mut di: u32 = 0;
        while di < MAX_HYDRO_DAMS {
            self.dam_initial_breached[di as usize] = dams[di as usize].is_breached;
            di += 1;
        }

        let obj_len = def.objectives.len() as u32;
        if obj_len > MAX_SCENARIO_OBJECTIVES {
            return Err(ScenarioError::TooManyObjectives { count: obj_len });
        }
        self.objective_count = obj_len as u8;
        let mut oi: u32 = 0;
        while oi < obj_len {
            let o = &def.objectives[oi as usize];
            self.objectives[oi as usize] = ScenarioObjectiveRuntime {
                objective_hash_id: prototype_hash_id_from_str(&o.id),
                state: o.initial_state,
                is_bonus: u8::from(o.is_bonus),
                progress_current: o.progress_current,
                progress_target: o.progress_target,
            };
            oi += 1;
        }

        let trg_len = def.triggers.len() as u32;
        if trg_len > MAX_SCENARIO_TRIGGERS {
            return Err(ScenarioError::TooManyTriggers { count: trg_len });
        }
        self.trigger_count = trg_len as u8;
        let mut ti: u32 = 0;
        while ti < trg_len {
            let src_t = &def.triggers[ti as usize];
            let mut dst_t = CompiledScenarioTrigger {
                trigger_hash_id: prototype_hash_id_from_str(&src_t.id),
                once: src_t.once,
                cooldown_ticks: src_t.cooldown_ticks,
                condition_count: src_t.conditions.len() as u8,
                action_count: src_t.actions.len() as u8,
                ..CompiledScenarioTrigger::default()
            };

            let clen = (src_t.conditions.len() as u32).min(MAX_TRIGGER_CONDITIONS);
            let mut ci: u32 = 0;
            while ci < clen {
                let c = &src_t.conditions[ci as usize];
                let proto_or_doctrine_hash = match c.kind {
                    ScenarioConditionKind::DoctrineResearched => c
                        .doctrine_id
                        .as_deref()
                        .map_or(0, prototype_hash_id_from_str),
                    _ => c
                        .prototype_id
                        .as_deref()
                        .map_or(0, prototype_hash_id_from_str),
                };
                if c.kind == ScenarioConditionKind::UnitTypeProduced {
                    self.register_watched_produced_counter(c.player_slot, proto_or_doctrine_hash);
                }
                dst_t.conditions[ci as usize] = CompiledScenarioCondition {
                    kind: c.kind,
                    player_slot: c.player_slot,
                    team_id: c.team_id,
                    entity_kind_filter: c.entity_kind_filter,
                    include_scaffolds: c.include_scaffolds,
                    original_owner_slot: c.original_owner_slot,
                    captured_by_slot: c.captured_by_slot,
                    target_domain_kind: c.target_domain_kind,
                    target_id: c.target_id,
                    expected_state: c.expected_state,
                    power_state: c.power_state,
                    threshold: c.threshold,
                    tick: c.tick,
                    proto_or_doctrine_hash,
                    center_x_cm: c.center_x_cm,
                    center_y_cm: c.center_y_cm,
                    radius_cm: c.radius_cm,
                    amount_credits: c.amount_credits,
                    min_power_produced: c.min_power_produced,
                };
                ci += 1;
            }

            let alen = (src_t.actions.len() as u32).min(MAX_TRIGGER_ACTIONS);
            let mut ai: u32 = 0;
            while ai < alen {
                let a = &src_t.actions[ai as usize];
                let proto_or_obj_or_ctrl_hash = match a.kind {
                    ScenarioActionKind::SpawnUnits => {
                        a.unit_id.as_deref().map_or(0, prototype_hash_id_from_str)
                    }
                    ScenarioActionKind::PlayTacComCue => {
                        a.cue_key.as_deref().map_or(0, prototype_hash_id_from_str)
                    }
                    ScenarioActionKind::SetObjectiveState => {
                        let oid = a.objective_id.as_deref().unwrap_or("");
                        let ohash = prototype_hash_id_from_str(oid);
                        if !self.has_objective_hash(ohash) {
                            return Err(ScenarioError::UnknownObjectiveId(String::from(oid)));
                        }
                        ohash
                    }
                    ScenarioActionKind::HighlightHudControl => {
                        let cid = a.control_id.as_deref().unwrap_or("none");
                        if !is_allowed_hud_control_id(cid) {
                            return Err(ScenarioError::InvalidControlId(String::from(cid)));
                        }
                        hud_control_hash_from_str(cid)
                    }
                    _ => 0,
                };

                let resolved_power_index = if a.kind == ScenarioActionKind::GrantGeneralPower {
                    if let Some(pidx) = a.power_index {
                        pidx
                    } else if let Some(ref gp_id) = a.general_power_id {
                        registry
                            .global_general_powers
                            .get(gp_id)
                            .map(|g| g.power_index)
                            .or_else(|| default_power_index_from_id(gp_id))
                            .ok_or_else(|| ScenarioError::UnknownPrototype(gp_id.clone()))?
                    } else {
                        0
                    }
                } else {
                    0
                };

                let resolved_cue_id = if a.kind == ScenarioActionKind::PlayTacComCue {
                    if a.cue_id != 0 {
                        a.cue_id
                    } else {
                        ((proto_or_obj_or_ctrl_hash & 0x3FFF) as u16).max(100)
                    }
                } else {
                    0
                };

                dst_t.actions[ai as usize] = CompiledScenarioAction {
                    kind: a.kind,
                    player_slot: a.player_slot,
                    count: a.count.max(1),
                    discontinuous_teleport: a.discontinuous_teleport,
                    bus_id: a.bus_id,
                    objective_state: a.objective_state,
                    power_index: resolved_power_index,
                    xp_bonus: a.xp_bonus,
                    reset_cooldown: a.reset_cooldown,
                    ai_difficulty: a.ai_difficulty,
                    ai_personality: a.ai_personality,
                    ai_enabled_override: match a.ai_enabled {
                        None => 0,
                        Some(false) => 1,
                        Some(true) => 2,
                    },
                    target_domain_kind: a.target_domain_kind,
                    target_id: a.target_id,
                    bridge_event: a.bridge_event,
                    match_outcome: a.match_outcome,
                    match_end_reason: a.match_end_reason,
                    tile_x: a.tile_x,
                    tile_y: a.tile_y,
                    facing_cdeg: a.facing_cdeg,
                    duration_ticks: a.duration_ticks,
                    cue_id: resolved_cue_id,
                    progress_current_opt: a.progress_current.unwrap_or(u16::MAX),
                    progress_target_opt: a.progress_target.unwrap_or(u16::MAX),
                    proto_or_obj_or_ctrl_hash,
                    spread_cm: a.spread_cm,
                    center_x_cm: if a.kind == ScenarioActionKind::PlayTacComCue {
                        a.x_cm
                    } else {
                        a.center_x_cm
                    },
                    center_y_cm: if a.kind == ScenarioActionKind::PlayTacComCue {
                        a.y_cm
                    } else {
                        a.center_y_cm
                    },
                    radius_cm: a.radius_cm,
                };
                ai += 1;
            }

            self.triggers[ti as usize] = dst_t;
            ti += 1;
        }

        Ok(())
    }

    fn has_objective_hash(&self, obj_hash: u32) -> bool {
        let mut i: u32 = 0;
        while i < (self.objective_count as u32) {
            if self.objectives[i as usize].objective_hash_id == obj_hash {
                return true;
            }
            i += 1;
        }
        false
    }

    fn register_watched_produced_counter(&mut self, player_slot: u8, unit_proto_hash: u32) {
        let mut i: u32 = 0;
        while i < (self.produced_counter_count as u32) {
            let c = &self.produced_counters[i as usize];
            if c.player_slot == player_slot && c.unit_proto_hash == unit_proto_hash {
                return;
            }
            i += 1;
        }
        if (self.produced_counter_count as u32) < MAX_SCENARIO_PRODUCED_COUNTERS {
            self.produced_counters[self.produced_counter_count as usize] =
                ScenarioProducedCounter {
                    player_slot,
                    unit_proto_hash,
                    count: 0,
                };
            self.produced_counter_count += 1;
        }
    }

    pub fn record_produced_unit(&mut self, player_slot: u8, unit_proto_hash: u32) {
        if !self.enabled {
            return;
        }
        let mut i: u32 = 0;
        while i < (self.produced_counter_count as u32) {
            let c = &mut self.produced_counters[i as usize];
            if (c.player_slot == player_slot || c.player_slot == 0xFF)
                && (c.unit_proto_hash == unit_proto_hash || c.unit_proto_hash == 0)
            {
                c.count = c.count.saturating_add(1);
            }
            i += 1;
        }
    }

    pub fn produced_unit_count(&self, player_slot: u8, unit_proto_hash: u32) -> u16 {
        let mut i: u32 = 0;
        while i < (self.produced_counter_count as u32) {
            let c = &self.produced_counters[i as usize];
            if c.player_slot == player_slot && c.unit_proto_hash == unit_proto_hash {
                return c.count;
            }
            i += 1;
        }
        0
    }

    pub fn tick_cooldowns(&mut self) {
        if !self.enabled {
            return;
        }
        let mut i: u32 = 0;
        while i < (self.trigger_count as u32) {
            self.trigger_cooldowns[i as usize] =
                self.trigger_cooldowns[i as usize].saturating_sub(1);
            i += 1;
        }
    }

    pub fn can_evaluate_trigger(&self, trigger_idx: u32) -> bool {
        if !self.enabled || trigger_idx >= (self.trigger_count as u32) {
            return false;
        }
        let bit = 1_u32 << trigger_idx;
        let trig = &self.triggers[trigger_idx as usize];
        if trig.once && (self.trigger_fired_mask & bit) != 0 {
            return false;
        }
        self.trigger_cooldowns[trigger_idx as usize] == 0
    }

    pub fn is_trigger_fired(&self, trigger_idx: u32) -> bool {
        trigger_idx < (self.trigger_count as u32)
            && (self.trigger_fired_mask & (1_u32 << trigger_idx)) != 0
    }

    pub fn is_trigger_fired_by_id(&self, trigger_id: &str) -> bool {
        let h = prototype_hash_id_from_str(trigger_id);
        let mut i: u32 = 0;
        while i < (self.trigger_count as u32) {
            if self.triggers[i as usize].trigger_hash_id == h {
                return self.is_trigger_fired(i);
            }
            i += 1;
        }
        false
    }

    pub fn mark_trigger_fired(&mut self, trigger_idx: u32, once: bool, cooldown_ticks: u16) {
        if trigger_idx >= (self.trigger_count as u32) {
            return;
        }
        self.trigger_fired_mask |= 1_u32 << trigger_idx;
        if !once {
            self.trigger_cooldowns[trigger_idx as usize] = cooldown_ticks.max(1);
        }
    }

    pub fn evaluate_trigger_conditions(
        &self,
        trig: &CompiledScenarioTrigger,
        current_tick: u32,
        economy: &EconomyProductionSystem,
        entities: &SparseSet<EntityState>,
        terrain: &TerrainGrid,
    ) -> bool {
        let mut i: u32 = 0;
        while i < (trig.condition_count as u32) {
            if !self.evaluate_condition(
                &trig.conditions[i as usize],
                current_tick,
                economy,
                entities,
                terrain,
            ) {
                return false;
            }
            i += 1;
        }
        trig.condition_count > 0
    }

    pub fn evaluate_condition(
        &self,
        c: &CompiledScenarioCondition,
        current_tick: u32,
        economy: &EconomyProductionSystem,
        entities: &SparseSet<EntityState>,
        terrain: &TerrainGrid,
    ) -> bool {
        match c.kind {
            ScenarioConditionKind::TickReached => current_tick >= c.tick,
            ScenarioConditionKind::AreaEntered => {
                let r_sq = (c.radius_cm as i64) * (c.radius_cm as i64);
                let mut count: u16 = 0;
                let slice = entities.as_slice();
                let len = slice.len() as u32;
                let mut i: u32 = 0;
                while i < len {
                    let e = &slice[i as usize];
                    if e.hp_current > 0
                        && !e.is_scaffold
                        && (e.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) == 0
                        && Self::entity_matches_owner_filter(e, c.player_slot, c.team_id)
                        && ((c.proto_or_doctrine_hash == 0 && e.kind == EntityKind::Unit)
                            || (c.proto_or_doctrine_hash != 0
                                && e.prototype_hash_id == c.proto_or_doctrine_hash))
                    {
                        let dx = (e.pos_x_cm - c.center_x_cm) as i64;
                        let dy = (e.pos_y_cm - c.center_y_cm) as i64;
                        if dx * dx + dy * dy <= r_sq {
                            count = count.saturating_add(1);
                            if count >= c.threshold {
                                return true;
                            }
                        }
                    }
                    i += 1;
                }
                false
            }
            ScenarioConditionKind::EntityCountBelow => {
                let count = Self::count_matching_entities(c, entities);
                count < c.threshold
            }
            ScenarioConditionKind::EntityCountAtLeast => {
                let count = Self::count_matching_entities(c, entities);
                count >= c.threshold
            }
            ScenarioConditionKind::BuildingDestroyedOrCaptured => {
                let slice = entities.as_slice();
                let len = slice.len() as u32;
                let use_radius = c.radius_cm > 0;
                let r_sq = (c.radius_cm as i64) * (c.radius_cm as i64);

                if c.captured_by_slot < (MAX_PLAYERS as u8) {
                    let mut i: u32 = 0;
                    while i < len {
                        let e = &slice[i as usize];
                        if e.hp_current > 0
                            && !e.is_scaffold
                            && e.owner_slot == c.captured_by_slot
                            && matches!(
                                e.kind,
                                EntityKind::Structure
                                    | EntityKind::NeutralTechOilDerrick
                                    | EntityKind::NeutralGarrison
                            )
                            && (c.proto_or_doctrine_hash == 0
                                || e.prototype_hash_id == c.proto_or_doctrine_hash)
                        {
                            if !use_radius {
                                return true;
                            }
                            let dx = (e.pos_x_cm - c.center_x_cm) as i64;
                            let dy = (e.pos_y_cm - c.center_y_cm) as i64;
                            if dx * dx + dy * dy <= r_sq {
                                return true;
                            }
                        }
                        i += 1;
                    }
                    false
                } else {
                    // Destroyed OR captured away from `original_owner_slot`
                    let mut i: u32 = 0;
                    while i < len {
                        let e = &slice[i as usize];
                        if e.hp_current > 0
                            && matches!(
                                e.kind,
                                EntityKind::Structure
                                    | EntityKind::NeutralTechOilDerrick
                                    | EntityKind::NeutralGarrison
                            )
                            && (c.original_owner_slot == 0xFF
                                || e.owner_slot == c.original_owner_slot)
                            && (c.proto_or_doctrine_hash == 0
                                || e.prototype_hash_id == c.proto_or_doctrine_hash)
                        {
                            if !use_radius {
                                return false;
                            }
                            let dx = (e.pos_x_cm - c.center_x_cm) as i64;
                            let dy = (e.pos_y_cm - c.center_y_cm) as i64;
                            if dx * dx + dy * dy <= r_sq {
                                return false;
                            }
                        }
                        i += 1;
                    }
                    true
                }
            }
            ScenarioConditionKind::CashReached => {
                if (c.player_slot as u32) >= MAX_PLAYERS {
                    return false;
                }
                let ps = &economy.players[c.player_slot as usize];
                ps.active && ps.credits >= c.amount_credits
            }
            ScenarioConditionKind::PowerStateEquals => {
                if (c.player_slot as u32) >= MAX_PLAYERS {
                    return false;
                }
                let ps = &economy.players[c.player_slot as usize];
                ps.active
                    && (ps.power_tier as u8) == c.power_state
                    && ps.power_produced >= c.min_power_produced
            }
            ScenarioConditionKind::UnitTypeProduced => {
                self.produced_unit_count(c.player_slot, c.proto_or_doctrine_hash) >= c.threshold
            }
            ScenarioConditionKind::DoctrineResearched => {
                if (c.player_slot as u32) >= MAX_PLAYERS {
                    return false;
                }
                let doc = economy.players[c.player_slot as usize].researched_doctrine_id;
                if c.proto_or_doctrine_hash == 0 {
                    doc != 0
                } else {
                    doc == c.proto_or_doctrine_hash
                }
            }
            ScenarioConditionKind::BridgeOrDamStateChanged => match c.target_domain_kind {
                ScenarioTargetDomainKind::Bridge => {
                    let bid = (c.target_id as u32).min(MAX_BRIDGE_SPANS - 1);
                    let span = terrain.bridge_spans()[bid as usize];
                    if !span.is_configured() {
                        return false;
                    }
                    let intact = span.is_intact();
                    if c.expected_state == 0xFF {
                        intact != self.bridge_initial_intact[bid as usize]
                    } else {
                        u8::from(intact) == c.expected_state
                    }
                }
                ScenarioTargetDomainKind::Dam => {
                    let did = (c.target_id as u32).min(MAX_HYDRO_DAMS - 1);
                    let dam = terrain.dam_breach_states()[did as usize];
                    if c.expected_state == 0xFF {
                        dam.is_breached != self.dam_initial_breached[did as usize]
                    } else {
                        dam.is_breached == c.expected_state
                    }
                }
            },
        }
    }

    fn entity_matches_owner_filter(e: &EntityState, player_slot: u8, team_id: u8) -> bool {
        if e.owner_slot == NEUTRAL_OWNER_SLOT {
            return false;
        }
        if player_slot < (MAX_PLAYERS as u8) {
            return e.owner_slot == player_slot;
        }
        if team_id < (MAX_PLAYERS as u8) {
            return e.team_id == team_id;
        }
        true
    }

    fn count_matching_entities(
        c: &CompiledScenarioCondition,
        entities: &SparseSet<EntityState>,
    ) -> u16 {
        let mut count: u16 = 0;
        let use_radius = c.radius_cm > 0;
        let r_sq = (c.radius_cm as i64) * (c.radius_cm as i64);
        let slice = entities.as_slice();
        let len = slice.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let e = &slice[i as usize];
            if e.hp_current > 0
                && (c.include_scaffolds || !e.is_scaffold)
                && Self::entity_matches_owner_filter(e, c.player_slot, c.team_id)
            {
                let kind_ok = if c.proto_or_doctrine_hash != 0 {
                    e.prototype_hash_id == c.proto_or_doctrine_hash
                } else {
                    match c.entity_kind_filter {
                        ScenarioEntityKindFilter::AnyNonNeutral => {
                            matches!(e.kind, EntityKind::Unit | EntityKind::Structure)
                        }
                        ScenarioEntityKindFilter::Unit => e.kind == EntityKind::Unit,
                        ScenarioEntityKindFilter::Structure => e.kind == EntityKind::Structure,
                        ScenarioEntityKindFilter::Vital => e.is_vital_hq_or_mcr,
                    }
                };
                if kind_ok {
                    if !use_radius {
                        count = count.saturating_add(1);
                    } else {
                        let dx = (e.pos_x_cm - c.center_x_cm) as i64;
                        let dy = (e.pos_y_cm - c.center_y_cm) as i64;
                        if dx * dx + dy * dy <= r_sq {
                            count = count.saturating_add(1);
                        }
                    }
                }
            }
            i += 1;
        }
        count
    }

    pub fn set_objective_state(
        &mut self,
        objective_hash_id: u32,
        state: u8,
        progress_current_opt: u16,
        progress_target_opt: u16,
    ) {
        let mut i: u32 = 0;
        while i < (self.objective_count as u32) {
            let obj = &mut self.objectives[i as usize];
            if obj.objective_hash_id == objective_hash_id {
                obj.state = state.min(3);
                if progress_current_opt != u16::MAX {
                    obj.progress_current = progress_current_opt;
                } else if obj.state == 2 && obj.progress_current < obj.progress_target {
                    obj.progress_current = obj.progress_target;
                }
                if progress_target_opt != u16::MAX {
                    obj.progress_target = progress_target_opt;
                }
                return;
            }
            i += 1;
        }
    }

    pub fn objective_view_by_id(&self, objective_id: &str) -> Option<ScenarioObjectiveView> {
        let h = prototype_hash_id_from_str(objective_id);
        let mut i: u32 = 0;
        while i < (self.objective_count as u32) {
            let o = &self.objectives[i as usize];
            if o.objective_hash_id == h {
                return Some(ScenarioObjectiveView {
                    objective_hash_id: o.objective_hash_id,
                    state: o.state,
                    is_bonus: o.is_bonus,
                    progress_current: o.progress_current,
                    progress_target: o.progress_target,
                    reserved: 0,
                });
            }
            i += 1;
        }
        None
    }

    pub fn sync_to_hud(&self, out: &mut ScenarioHudState) {
        if !self.enabled {
            return;
        }
        out.active_scenario_hash = self.active_scenario_hash;
        out.highlight_control_hash = self.highlight_control_hash;
        out.objective_count = self.objective_count.min(MAX_SCENARIO_OBJECTIVES as u8);
        out.reserved = [0; 3];
        let mut i: u32 = 0;
        while i < MAX_SCENARIO_OBJECTIVES {
            if i < (out.objective_count as u32) {
                let o = &self.objectives[i as usize];
                out.objectives[i as usize] = ScenarioObjectiveView {
                    objective_hash_id: o.objective_hash_id,
                    state: o.state,
                    is_bonus: o.is_bonus,
                    progress_current: o.progress_current,
                    progress_target: o.progress_target,
                    reserved: 0,
                };
            } else {
                out.objectives[i as usize] = ScenarioObjectiveView::default();
            }
            i += 1;
        }
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        if !self.enabled {
            return;
        }
        h.write_u8(u8::from(self.enabled));
        h.write_u8(u8::from(self.disable_auto_elimination));
        h.write_u8(u8::from(self.match_ended_by_scenario));
        h.write_u32_le(self.active_scenario_hash);
        h.write_u32_le(self.highlight_control_hash);
        h.write_u8(self.objective_count);
        let mut oi: u32 = 0;
        while oi < (self.objective_count as u32) {
            let o = &self.objectives[oi as usize];
            h.write_u32_le(o.objective_hash_id);
            h.write_u8(o.state);
            h.write_u8(o.is_bonus);
            h.write_u16_le(o.progress_current);
            h.write_u16_le(o.progress_target);
            oi += 1;
        }
        h.write_u8(self.trigger_count);
        h.write_u32_le(self.trigger_fired_mask);
        let mut ti: u32 = 0;
        while ti < (self.trigger_count as u32) {
            h.write_u16_le(self.trigger_cooldowns[ti as usize]);
            ti += 1;
        }
        h.write_u8(self.produced_counter_count);
        let mut pi: u32 = 0;
        while pi < (self.produced_counter_count as u32) {
            let pc = &self.produced_counters[pi as usize];
            h.write_u8(pc.player_slot);
            h.write_u32_le(pc.unit_proto_hash);
            h.write_u16_le(pc.count);
            pi += 1;
        }
        h.write_u16_le(self.last_tac_com_cue_id);
        h.write_u32_le(self.last_tac_com_cue_hash);
        h.write_u32_le(self.last_tac_com_cue_tick);
        let mut bi: u32 = 0;
        while bi < MAX_BRIDGE_SPANS {
            h.write_u8(u8::from(self.bridge_initial_intact[bi as usize]));
            bi += 1;
        }
        let mut di: u32 = 0;
        while di < MAX_HYDRO_DAMS {
            h.write_u8(self.dam_initial_breached[di as usize]);
            di += 1;
        }
    }

    pub fn write_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_bool(self.enabled)?;
        if !self.enabled {
            return Ok(());
        }
        w.write_bool(self.disable_auto_elimination)?;
        w.write_bool(self.match_ended_by_scenario)?;
        w.write_u32_le(self.active_scenario_hash)?;
        w.write_u32_le(self.highlight_control_hash)?;
        w.write_u8(self.objective_count)?;
        let mut oi: u32 = 0;
        while oi < (self.objective_count as u32) {
            let o = &self.objectives[oi as usize];
            w.write_u32_le(o.objective_hash_id)?;
            w.write_u8(o.state)?;
            w.write_u8(o.is_bonus)?;
            w.write_u16_le(o.progress_current)?;
            w.write_u16_le(o.progress_target)?;
            oi += 1;
        }
        w.write_u8(self.trigger_count)?;
        w.write_u32_le(self.trigger_fired_mask)?;
        let mut ti: u32 = 0;
        while ti < (self.trigger_count as u32) {
            w.write_u16_le(self.trigger_cooldowns[ti as usize])?;
            ti += 1;
        }
        w.write_u8(self.produced_counter_count)?;
        let mut pi: u32 = 0;
        while pi < (self.produced_counter_count as u32) {
            let pc = &self.produced_counters[pi as usize];
            w.write_u8(pc.player_slot)?;
            w.write_u32_le(pc.unit_proto_hash)?;
            w.write_u16_le(pc.count)?;
            pi += 1;
        }
        w.write_u16_le(self.last_tac_com_cue_id)?;
        w.write_u32_le(self.last_tac_com_cue_hash)?;
        w.write_u32_le(self.last_tac_com_cue_tick)?;
        let mut bi: u32 = 0;
        while bi < MAX_BRIDGE_SPANS {
            w.write_bool(self.bridge_initial_intact[bi as usize])?;
            bi += 1;
        }
        let mut di: u32 = 0;
        while di < MAX_HYDRO_DAMS {
            w.write_u8(self.dam_initial_breached[di as usize])?;
            di += 1;
        }
        Ok(())
    }

    pub fn read_snapshot(&mut self, r: &mut SnapshotReader<'_>) -> Result<(), SnapshotError> {
        let enabled = r.read_bool()?;
        if !enabled {
            self.enabled = false;
            return Ok(());
        }
        let disable_auto_elim = r.read_bool()?;
        let match_ended = r.read_bool()?;
        let scenario_hash = r.read_u32_le()?;
        if !self.enabled || self.active_scenario_hash != scenario_hash {
            return Err(SnapshotError::InvalidData);
        }
        self.disable_auto_elimination = disable_auto_elim;
        self.match_ended_by_scenario = match_ended;
        self.highlight_control_hash = r.read_u32_le()?;

        let obj_cnt = r.read_u8()?;
        if (obj_cnt as u32) > MAX_SCENARIO_OBJECTIVES || obj_cnt != self.objective_count {
            return Err(SnapshotError::InvalidData);
        }
        let mut oi: u32 = 0;
        while oi < (obj_cnt as u32) {
            let ohash = r.read_u32_le()?;
            let st = r.read_u8()?;
            let bonus = r.read_u8()?;
            let cur = r.read_u16_le()?;
            let tgt = r.read_u16_le()?;
            if st > 3 {
                return Err(SnapshotError::InvalidData);
            }
            self.objectives[oi as usize] = ScenarioObjectiveRuntime {
                objective_hash_id: ohash,
                state: st,
                is_bonus: bonus,
                progress_current: cur,
                progress_target: tgt,
            };
            oi += 1;
        }

        let trg_cnt = r.read_u8()?;
        if (trg_cnt as u32) > MAX_SCENARIO_TRIGGERS || trg_cnt != self.trigger_count {
            return Err(SnapshotError::InvalidData);
        }
        self.trigger_fired_mask = r.read_u32_le()?;
        let mut ti: u32 = 0;
        while ti < (trg_cnt as u32) {
            self.trigger_cooldowns[ti as usize] = r.read_u16_le()?;
            ti += 1;
        }

        let prod_cnt = r.read_u8()?;
        if (prod_cnt as u32) > MAX_SCENARIO_PRODUCED_COUNTERS {
            return Err(SnapshotError::InvalidData);
        }
        self.produced_counter_count = prod_cnt;
        let mut pi: u32 = 0;
        while pi < (prod_cnt as u32) {
            self.produced_counters[pi as usize] = ScenarioProducedCounter {
                player_slot: r.read_u8()?,
                unit_proto_hash: r.read_u32_le()?,
                count: r.read_u16_le()?,
            };
            pi += 1;
        }

        self.last_tac_com_cue_id = r.read_u16_le()?;
        self.last_tac_com_cue_hash = r.read_u32_le()?;
        self.last_tac_com_cue_tick = r.read_u32_le()?;

        let mut bi: u32 = 0;
        while bi < MAX_BRIDGE_SPANS {
            self.bridge_initial_intact[bi as usize] = r.read_bool()?;
            bi += 1;
        }
        let mut di: u32 = 0;
        while di < MAX_HYDRO_DAMS {
            self.dam_initial_breached[di as usize] = r.read_u8()?;
            di += 1;
        }
        Ok(())
    }
}

/// Boots a complete `SimWorld` from a `ScenarioDefinition` + `OfficialMapData` + `FactionRegistry`
/// (with `StalemateDetector` disabled unless explicitly opted in via `enable_stalemate_detector`).
pub fn boot_scenario_world(
    scenario: &ScenarioDefinition,
    map: &OfficialMapData,
    balance: BalanceMatrix,
    sockets: SocketTables,
    registry: &FactionRegistry,
) -> Result<SimWorld, ScenarioError> {
    let mut world = SimWorld::new(
        map.width,
        map.height,
        scenario.seed,
        scenario.enable_stalemate_detector,
        balance,
        sockets,
    );
    world
        .register_faction_registry(registry)
        .map_err(|_| ScenarioError::WorldRegistrationFailed)?;
    world.load_scenario(scenario, map, registry)?;
    Ok(world)
}

pub fn apply_scenario_to_world(
    world: &mut SimWorld,
    scenario: &ScenarioDefinition,
    map: &OfficialMapData,
    registry: &FactionRegistry,
) -> Result<(), ScenarioError> {
    if map.map_id != scenario.map_id {
        return Err(ScenarioError::UnknownMapId(scenario.map_id.clone()));
    }
    let preset = map.find_preset(&scenario.spawn_preset).ok_or_else(|| {
        ScenarioError::MapError(OfficialMapError::UnknownSpawnPreset(
            scenario.spawn_preset.clone(),
        ))
    })?;

    apply_official_map_environment_to_world(map, world).map_err(ScenarioError::MapError)?;

    let ib_len = scenario.initial_bridge_states.len() as u32;
    let mut ib_i: u32 = 0;
    while ib_i < ib_len {
        let bs = scenario.initial_bridge_states[ib_i as usize];
        let _ = world.terrain.set_bridge_intact(bs.bridge_id, bs.intact, 0);
        ib_i += 1;
    }

    world.economy.stalemate.enabled = scenario.enable_stalemate_detector;
    world.economy.disable_auto_elimination = !scenario.auto_elimination;
    world.economy.clear_scenario_locks();

    let p_len = scenario.players.len() as u32;
    let mut p_i: u32 = 0;
    while p_i < p_len {
        let p = &scenario.players[p_i as usize];
        let fb = registry
            .factions
            .get(&p.faction_id)
            .ok_or_else(|| ScenarioError::UnknownFaction(p.faction_id.clone()))?;

        let mut hq_hash: u32 = 0;
        for s in fb.structures.values() {
            if s.is_hq {
                hq_hash = s.prototype_hash_id;
                break;
            }
        }
        let mut mcr_hash: u32 = 0;
        let mut airdrop_inf_hash: u32 = 0;
        for u in fb.units.values() {
            if u.is_mcr && mcr_hash == 0 {
                mcr_hash = u.prototype_hash_id;
            }
            if airdrop_inf_hash == 0
                && u.production_category == ProductionCategory::Infantry
                && !u.is_engineer
                && !u.is_commando
            {
                airdrop_inf_hash = u.prototype_hash_id;
            }
        }

        if airdrop_inf_hash != 0 {
            world.set_player_default_airdrop_infantry(p.slot, airdrop_inf_hash);
        }

        world
            .economy
            .configure_player(p.slot, p.team_id, p.starting_credits, hq_hash, mcr_hash);

        if let Some(ref sc_id) = p.sub_commander_id
            && !world.configure_player_sub_commander(p.slot, registry, &p.faction_id, Some(sc_id))
        {
            return Err(ScenarioError::UnknownSubCommander {
                faction_id: p.faction_id.clone(),
                sub_commander_id: sc_id.clone(),
            });
        }

        let lock_len = p.locked_prototypes.len() as u32;
        let mut li: u32 = 0;
        while li < lock_len {
            let l_id = &p.locked_prototypes[li as usize];
            let l_hash = prototype_hash_id_from_str(l_id);
            if world.economy.find_structure_spec(l_hash).is_none()
                && world.economy.find_unit_spec(l_hash).is_none()
            {
                return Err(ScenarioError::UnknownPrototype(l_id.clone()));
            }
            world.economy.lock_prototype_for_slot(p.slot, l_hash);
            li += 1;
        }

        if p.spawn_hq {
            let (hq_x, hq_y, facing) = if let Some([ox, oy]) = p.hq_tile_override {
                (ox, oy, 9_000)
            } else {
                let mut found = None;
                let sp_len = preset.spawns.len() as u32;
                let mut si: u32 = 0;
                while si < sp_len {
                    if preset.spawns[si as usize].slot_index == p.slot {
                        found = Some(preset.spawns[si as usize]);
                        break;
                    }
                    si += 1;
                }
                let sp =
                    found.unwrap_or(preset.spawns[(p_i % (preset.spawns.len() as u32)) as usize]);
                (sp.hq_tile_x, sp.hq_tile_y, sp.facing_cdeg)
            };
            let hq_id = world
                .spawn_starting_structure(p.slot, hq_hash, hq_x, hq_y)
                .ok_or(ScenarioError::SpawnPlacementFailed {
                    slot: p.slot,
                    proto_id: String::from("hq"),
                    tile_x: hq_x,
                    tile_y: hq_y,
                })?;
            if let Some(hq_mut) = world.entities.get_mut(hq_id) {
                hq_mut.hull_yaw_cdeg = facing;
                hq_mut.turret_yaw_cdeg = facing;
            }
        }

        let ss_len = p.starting_structures.len() as u32;
        let mut ssi: u32 = 0;
        while ssi < ss_len {
            let st = &p.starting_structures[ssi as usize];
            let shash = prototype_hash_id_from_str(&st.building_id);
            if world.economy.find_structure_spec(shash).is_none() {
                return Err(ScenarioError::UnknownPrototype(st.building_id.clone()));
            }
            let eid = world
                .spawn_starting_structure(p.slot, shash, st.tile_x, st.tile_y)
                .ok_or_else(|| ScenarioError::SpawnPlacementFailed {
                    slot: p.slot,
                    proto_id: st.building_id.clone(),
                    tile_x: st.tile_x,
                    tile_y: st.tile_y,
                })?;
            if let Some(e_mut) = world.entities.get_mut(eid) {
                e_mut.hull_yaw_cdeg = st.facing_cdeg;
                e_mut.turret_yaw_cdeg = st.facing_cdeg;
            }
            ssi += 1;
        }

        let su_len = p.starting_units.len() as u32;
        let mut sui: u32 = 0;
        while sui < su_len {
            let su = &p.starting_units[sui as usize];
            let uhash = prototype_hash_id_from_str(&su.unit_id);
            if world.economy.find_unit_spec(uhash).is_none() {
                return Err(ScenarioError::UnknownPrototype(su.unit_id.clone()));
            }
            let mut k: u8 = 0;
            while k < su.count {
                let ox = ((k % 3) as i32) * TILE_SIZE_CM;
                let oy = ((k / 3) as i32) * TILE_SIZE_CM;
                let px_cm = (su.tile_x as i32) * TILE_SIZE_CM + (TILE_SIZE_CM / 2) + ox;
                let py_cm = (su.tile_y as i32) * TILE_SIZE_CM + (TILE_SIZE_CM / 2) + oy;
                let eid = world
                    .spawn_unit(
                        p.slot,
                        uhash,
                        px_cm,
                        py_cm,
                        crate::world::sparse_set::INVALID_ENTITY_ID,
                    )
                    .ok_or_else(|| ScenarioError::SpawnPlacementFailed {
                        slot: p.slot,
                        proto_id: su.unit_id.clone(),
                        tile_x: su.tile_x,
                        tile_y: su.tile_y,
                    })?;
                if let Some(e_mut) = world.entities.get_mut(eid) {
                    e_mut.hull_yaw_cdeg = su.facing_cdeg;
                    e_mut.turret_yaw_cdeg = su.facing_cdeg;
                }
                k += 1;
            }
            sui += 1;
        }

        if p.is_ai {
            let cfg = AiPlayerConfig {
                difficulty: p.ai_difficulty,
                personality: p.ai_personality,
                ..AiPlayerConfig::default()
            };
            if !world.configure_ai_player_with_sub_commander(
                p.slot,
                registry,
                Some(&p.faction_id),
                p.sub_commander_id.as_deref(),
                cfg,
            ) {
                return Err(ScenarioError::UnknownFaction(p.faction_id.clone()));
            }
        }
        p_i += 1;
    }

    world
        .scenario
        .load_definition(scenario, &world.terrain, registry)?;
    world.scenario.sync_to_hud(&mut world.scenario_hud);
    world.refresh_sensors_now();
    Ok(())
}
