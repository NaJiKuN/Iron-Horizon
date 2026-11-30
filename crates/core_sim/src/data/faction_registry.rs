use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use crate::data::balance_matrix::{
    ArmorClass, EMP_DISABLE_MAX_TICKS_CANONICAL, EMP_DISABLE_MIN_TICKS_CANONICAL, WeaponDamageType,
};
use crate::data::pure_int_json::{PureIntJsonError, PureIntJsonValue, parse_pure_int_json};
use crate::pathfinding::tile_packed::NavDomain;
use crate::serialization::codec::xxh64_canonical;

pub const SUB_COMMANDER_MIN_MODIFIER_BPS: i32 = 8_500;
pub const SUB_COMMANDER_MAX_MODIFIER_BPS: i32 = 11_500;
pub const MIN_MOBILE_DETECTOR_RADIUS_CM: i32 = 2_400; // 8 tiles * 300 cm
pub const CANONICAL_FULL_ROSTER_STRUCTURE_COUNT: u32 = 48;
pub const CANONICAL_FULL_ROSTER_UNIT_COUNT: u32 = 87;

/// Computes deterministic non-zero `u32` prototype hash ID from canonical string entity ID.
pub fn prototype_hash_id_from_str(entity_id: &str) -> u32 {
    let raw = (xxh64_canonical(entity_id.as_bytes()) & 0xFFFF_FFFF) as u32;
    if raw == 0 { 1 } else { raw }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProductionCategory {
    #[default]
    Infantry = 0,
    Vehicles = 1,
    Air = 2,
    Naval = 3,
}

impl ProductionCategory {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Infantry),
            1 => Some(Self::Vehicles),
            2 => Some(Self::Air),
            3 => Some(Self::Naval),
            _ => None,
        }
    }

    pub fn from_canonical_str(s: &str) -> Option<Self> {
        match s {
            "Infantry" => Some(Self::Infantry),
            "Vehicles" => Some(Self::Vehicles),
            "Air" => Some(Self::Air),
            "Naval" => Some(Self::Naval),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum BuildLineKind {
    #[default]
    BaseAndTech = 0,
    DefensesAndStrategic = 1,
}

impl BuildLineKind {
    pub fn from_canonical_str(s: &str) -> Option<Self> {
        match s {
            "Base_And_Tech" | "BaseAndTech" => Some(Self::BaseAndTech),
            "Defenses_And_Strategic" | "DefensesAndStrategic" => Some(Self::DefensesAndStrategic),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum AltitudeBand {
    #[default]
    Surface = 0,
    LowAlt = 1,
    HighAlt = 2,
}

impl AltitudeBand {
    pub fn from_canonical_str(s: &str) -> Option<Self> {
        match s {
            "Surface" => Some(Self::Surface),
            "LowAlt" | "Low_Alt" => Some(Self::LowAlt),
            "HighAlt" | "High_Alt" => Some(Self::HighAlt),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum CounterPillar {
    AntiArmor = 0,
    DualAltAntiAir = 1,
    DualStealthDetection = 2,
    ClearsCover = 3,
    AntiInfantryOrCiws = 4,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct WeaponBlueprint {
    pub damage_type: WeaponDamageType,
    pub damage_hp: i32,
    pub cooldown_ticks: u16,
    pub range_cm: i32,
    pub splash_radius_cm: i32,
    pub clears_cover: bool,
    pub can_target_ground: bool,
    pub can_target_low_alt: bool,
    pub can_target_high_alt: bool,
    pub is_ciws: bool,
    pub emp_pulse_disable_ticks: u16,
    pub emp_slow_bps: i32,
    pub emp_slow_ticks: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructureBlueprint {
    pub id: String,
    pub prototype_hash_id: u32,
    pub tech_tier: u8,
    pub armor_class: ArmorClass,
    pub build_line: BuildLineKind,
    pub footprint_tiles: [u8; 2],
    pub max_hp: i32,
    pub max_shield: i32,
    pub cost_credits: i32,
    pub build_ticks: u16,
    pub power_output: i32,
    pub power_draw: i32,
    pub sight_radius_cm: i32,
    pub stealth_detect_radius_cm: i32,
    pub build_radius_tiles: u8,
    pub is_hq: bool,
    pub is_war_factory: bool,
    pub is_refinery: bool,
    pub is_radar: bool,
    pub is_tactical_dome: bool,
    pub is_superweapon: bool,
    pub is_late_econ: bool,
    pub is_energy_defense: bool,
    pub prerequisites: Vec<String>,
    pub weapons: Vec<WeaponBlueprint>,
    pub traits: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitBlueprint {
    pub id: String,
    pub prototype_hash_id: u32,
    pub extends: Option<String>,
    pub tech_tier: u8,
    pub domain: NavDomain,
    pub altitude_band: AltitudeBand,
    pub production_category: ProductionCategory,
    pub armor_class: ArmorClass,
    pub max_hp: i32,
    pub max_shield: i32,
    pub cost_credits: i32,
    pub build_ticks: u16,
    pub speed_cm_per_sec: i32,
    pub sight_radius_cm: i32,
    pub stealth_detect_radius_cm: i32,
    pub squad_max: u8,
    pub rvo_mass: u8,
    pub clearance_tier: u8,
    pub is_mcr: bool,
    pub is_harvester: bool,
    pub is_engineer: bool,
    pub is_commando: bool,
    pub produced_by: Vec<String>,
    pub prerequisites: Vec<String>,
    pub weapons: Vec<WeaponBlueprint>,
    pub traits: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubCommanderBlueprint {
    pub id: String,
    pub cost_bps: i32,
    pub hp_bps: i32,
    pub damage_bps: i32,
    pub speed_bps: i32,
    pub build_time_bps: i32,
    pub category_modifiers_bps: BTreeMap<String, i32>,
    pub disabled_units: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoctrineBlueprint {
    pub id: String,
    pub cost_credits: i32,
    pub research_ticks: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneralPowerBlueprint {
    pub id: String,
    pub power_index: u8,
    pub unlock_xp_cost: u8,
    pub cooldown_ticks: u16,
    pub credit_cost: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FactionBlueprint {
    pub faction_id: String,
    pub structures: BTreeMap<String, StructureBlueprint>,
    pub units: BTreeMap<String, UnitBlueprint>,
    pub sub_commanders: Vec<SubCommanderBlueprint>,
    pub doctrines: Vec<DoctrineBlueprint>,
    pub general_powers: Vec<GeneralPowerBlueprint>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FactionRegistryError {
    JsonParse(PureIntJsonError),
    MissingFactionId,
    DuplicateEntityId(String),
    InvalidStructureArmorClass {
        structure_id: String,
    },
    TooManyNativeWeapons {
        entity_id: String,
        count: u32,
    },
    EmpPulseOutOfBounds {
        entity_id: String,
        ticks: u16,
    },
    MissingOrInvalidProducedBy {
        unit_id: String,
    },
    UnknownProducerStructure {
        unit_id: String,
        producer_id: String,
    },
    UnknownPrerequisite {
        entity_id: String,
        prerequisite_id: String,
    },
    UnknownExtendsParent {
        unit_id: String,
        parent_id: String,
    },
    ExtendsCycleDetected {
        unit_id: String,
    },
    OutOfBoundsSubCommanderModifierBps {
        commander_id: String,
        value_bps: i32,
    },
    MissingBaselineCounterPillar {
        faction_id: String,
        sub_commander_id: Option<String>,
        pillar: CounterPillar,
    },
    InvalidFullRosterCounts {
        structures: u32,
        units: u32,
    },
    InvalidField {
        entity_id: String,
        field: &'static str,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FactionRegistry {
    pub factions: BTreeMap<String, FactionBlueprint>,
    pub structures_by_hash: BTreeMap<u32, (String, String)>,
    pub units_by_hash: BTreeMap<u32, (String, String)>,
}

fn parse_nav_domain(s: &str) -> Option<NavDomain> {
    match s {
        "Ground" => Some(NavDomain::Ground),
        "Naval" => Some(NavDomain::Naval),
        "Amphibious" => Some(NavDomain::Amphibious),
        "Air" => Some(NavDomain::Air),
        _ => None,
    }
}

fn parse_string_vec(val: Option<&PureIntJsonValue>) -> Option<Vec<String>> {
    let arr = val?.as_array()?;
    let mut out = Vec::new();
    let len = arr.len() as u32;
    let mut i: u32 = 0;
    while i < len {
        let s = arr[i as usize].as_str()?;
        out.push(String::from(s));
        i += 1;
    }
    Some(out)
}

fn parse_weapons_vec(
    entity_id: &str,
    val: Option<&PureIntJsonValue>,
) -> Result<Option<Vec<WeaponBlueprint>>, FactionRegistryError> {
    let Some(v) = val else {
        return Ok(None);
    };
    let arr = v
        .as_array()
        .ok_or_else(|| FactionRegistryError::InvalidField {
            entity_id: String::from(entity_id),
            field: "weapons",
        })?;
    let count = arr.len() as u32;
    if count > 2 {
        return Err(FactionRegistryError::TooManyNativeWeapons {
            entity_id: String::from(entity_id),
            count,
        });
    }
    let mut out = Vec::new();
    let mut i: u32 = 0;
    while i < count {
        let w = &arr[i as usize];
        let dtype_str = w
            .get_field("damage_type")
            .and_then(PureIntJsonValue::as_str)
            .ok_or_else(|| FactionRegistryError::InvalidField {
                entity_id: String::from(entity_id),
                field: "weapons.damage_type",
            })?;
        let damage_type = WeaponDamageType::from_canonical_str(dtype_str).ok_or_else(|| {
            FactionRegistryError::InvalidField {
                entity_id: String::from(entity_id),
                field: "weapons.damage_type",
            }
        })?;
        let damage_hp = w
            .get_field("damage_hp")
            .and_then(PureIntJsonValue::as_i32)
            .unwrap_or(0);
        let cooldown_ticks = w
            .get_field("cooldown_ticks")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|x| u16::try_from(x).ok())
            .unwrap_or(20);
        let range_cm = w
            .get_field("range_cm")
            .and_then(PureIntJsonValue::as_i32)
            .unwrap_or(1_200);
        let splash_radius_cm = w
            .get_field("splash_radius_cm")
            .and_then(PureIntJsonValue::as_i32)
            .unwrap_or(0);
        let clears_cover = w
            .get_field("clears_cover")
            .and_then(PureIntJsonValue::as_bool)
            .unwrap_or(false);
        let can_target_ground = w
            .get_field("can_target_ground")
            .and_then(PureIntJsonValue::as_bool)
            .unwrap_or(true);
        let can_target_low_alt = w
            .get_field("can_target_low_alt")
            .and_then(PureIntJsonValue::as_bool)
            .unwrap_or(false);
        let can_target_high_alt = w
            .get_field("can_target_high_alt")
            .and_then(PureIntJsonValue::as_bool)
            .unwrap_or(false);
        let is_ciws = w
            .get_field("is_ciws")
            .and_then(PureIntJsonValue::as_bool)
            .unwrap_or(false);
        let emp_pulse_disable_ticks = w
            .get_field("emp_pulse_disable_ticks")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|x| u16::try_from(x).ok())
            .unwrap_or(0);
        if emp_pulse_disable_ticks != 0
            && !(EMP_DISABLE_MIN_TICKS_CANONICAL..=EMP_DISABLE_MAX_TICKS_CANONICAL)
                .contains(&emp_pulse_disable_ticks)
        {
            return Err(FactionRegistryError::EmpPulseOutOfBounds {
                entity_id: String::from(entity_id),
                ticks: emp_pulse_disable_ticks,
            });
        }
        let emp_slow_bps = w
            .get_field("emp_slow_bps")
            .and_then(PureIntJsonValue::as_i32)
            .unwrap_or(0);
        let emp_slow_ticks = w
            .get_field("emp_slow_ticks")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|x| u16::try_from(x).ok())
            .unwrap_or(0);

        out.push(WeaponBlueprint {
            damage_type,
            damage_hp,
            cooldown_ticks: cooldown_ticks.max(1),
            range_cm,
            splash_radius_cm,
            clears_cover,
            can_target_ground,
            can_target_low_alt,
            can_target_high_alt,
            is_ciws,
            emp_pulse_disable_ticks,
            emp_slow_bps,
            emp_slow_ticks,
        });
        i += 1;
    }
    Ok(Some(out))
}

fn check_subcommander_bps(commander_id: &str, v: i32) -> Result<i32, FactionRegistryError> {
    if !(SUB_COMMANDER_MIN_MODIFIER_BPS..=SUB_COMMANDER_MAX_MODIFIER_BPS).contains(&v) {
        return Err(FactionRegistryError::OutOfBoundsSubCommanderModifierBps {
            commander_id: String::from(commander_id),
            value_bps: v,
        });
    }
    Ok(v)
}

impl FactionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load_json_str(
        &mut self,
        src: &str,
        require_counter_pillars: bool,
    ) -> Result<u32, FactionRegistryError> {
        let doc = parse_pure_int_json(src).map_err(FactionRegistryError::JsonParse)?;
        self.load_json_value(&doc, require_counter_pillars)
    }

    pub fn load_json_value(
        &mut self,
        doc: &PureIntJsonValue,
        require_counter_pillars: bool,
    ) -> Result<u32, FactionRegistryError> {
        if let Some(factions_arr) = doc
            .get_field("factions")
            .and_then(PureIntJsonValue::as_array)
        {
            let count = factions_arr.len() as u32;
            let mut i: u32 = 0;
            while i < count {
                let fb =
                    Self::parse_single_faction(&factions_arr[i as usize], require_counter_pillars)?;
                self.register_faction(fb)?;
                i += 1;
            }
            Ok(count)
        } else {
            let fb = Self::parse_single_faction(doc, require_counter_pillars)?;
            self.register_faction(fb)?;
            Ok(1)
        }
    }

    fn register_faction(&mut self, fb: FactionBlueprint) -> Result<(), FactionRegistryError> {
        let fid = fb.faction_id.clone();
        for (sid, s) in &fb.structures {
            if self.structures_by_hash.contains_key(&s.prototype_hash_id)
                || self.units_by_hash.contains_key(&s.prototype_hash_id)
            {
                return Err(FactionRegistryError::DuplicateEntityId(sid.clone()));
            }
            self.structures_by_hash
                .insert(s.prototype_hash_id, (fid.clone(), sid.clone()));
        }
        for (uid, u) in &fb.units {
            if self.structures_by_hash.contains_key(&u.prototype_hash_id)
                || self.units_by_hash.contains_key(&u.prototype_hash_id)
            {
                return Err(FactionRegistryError::DuplicateEntityId(uid.clone()));
            }
            self.units_by_hash
                .insert(u.prototype_hash_id, (fid.clone(), uid.clone()));
        }
        self.factions.insert(fid, fb);
        Ok(())
    }

    pub fn parse_single_faction(
        doc: &PureIntJsonValue,
        require_counter_pillars: bool,
    ) -> Result<FactionBlueprint, FactionRegistryError> {
        let faction_id = doc
            .get_field("faction_id")
            .and_then(PureIntJsonValue::as_str)
            .ok_or(FactionRegistryError::MissingFactionId)?;

        // 1. Parse structures (every structure MUST declare Structure_Light or Structure_Reinforced)
        let mut structures = BTreeMap::new();
        if let Some(struct_arr) = doc
            .get_field("structures")
            .and_then(PureIntJsonValue::as_array)
        {
            let s_len = struct_arr.len() as u32;
            let mut i: u32 = 0;
            while i < s_len {
                let sv = &struct_arr[i as usize];
                let id_str = sv
                    .get_field("id")
                    .and_then(PureIntJsonValue::as_str)
                    .ok_or(FactionRegistryError::InvalidField {
                        entity_id: String::from("<missing_structure_id>"),
                        field: "id",
                    })?;
                if structures.contains_key(id_str) {
                    return Err(FactionRegistryError::DuplicateEntityId(String::from(
                        id_str,
                    )));
                }
                let armor_str = sv
                    .get_field("armor_class")
                    .and_then(PureIntJsonValue::as_str)
                    .ok_or_else(|| FactionRegistryError::InvalidStructureArmorClass {
                        structure_id: String::from(id_str),
                    })?;
                let armor_class = ArmorClass::from_canonical_str(armor_str).ok_or_else(|| {
                    FactionRegistryError::InvalidStructureArmorClass {
                        structure_id: String::from(id_str),
                    }
                })?;
                if !armor_class.is_structure_armor() {
                    return Err(FactionRegistryError::InvalidStructureArmorClass {
                        structure_id: String::from(id_str),
                    });
                }

                let fp_arr = sv
                    .get_field("footprint_tiles")
                    .and_then(PureIntJsonValue::as_array);
                let footprint_tiles = if let Some(a) = fp_arr
                    && (a.len() as u32) == 2
                {
                    let w = a[0]
                        .as_u32()
                        .and_then(|v| u8::try_from(v).ok())
                        .unwrap_or(2);
                    let h = a[1]
                        .as_u32()
                        .and_then(|v| u8::try_from(v).ok())
                        .unwrap_or(2);
                    [w.max(1), h.max(1)]
                } else {
                    [2, 2]
                };

                let build_line = sv
                    .get_field("build_line")
                    .and_then(PureIntJsonValue::as_str)
                    .and_then(BuildLineKind::from_canonical_str)
                    .unwrap_or(BuildLineKind::BaseAndTech);
                let tech_tier = sv
                    .get_field("tech_tier")
                    .and_then(PureIntJsonValue::as_u32)
                    .and_then(|v| u8::try_from(v).ok())
                    .unwrap_or(1);
                let max_hp = sv
                    .get_field("max_hp")
                    .and_then(PureIntJsonValue::as_i32)
                    .unwrap_or(2_000);
                let max_shield = sv
                    .get_field("max_shield")
                    .and_then(PureIntJsonValue::as_i32)
                    .unwrap_or(0);
                let cost_credits = sv
                    .get_field("cost_credits")
                    .and_then(PureIntJsonValue::as_i32)
                    .unwrap_or(500);
                let build_ticks = sv
                    .get_field("build_ticks")
                    .and_then(PureIntJsonValue::as_u32)
                    .and_then(|v| u16::try_from(v).ok())
                    .unwrap_or(200);
                let power_output = sv
                    .get_field("power_output")
                    .and_then(PureIntJsonValue::as_i32)
                    .unwrap_or(0);
                let power_draw = sv
                    .get_field("power_draw")
                    .and_then(PureIntJsonValue::as_i32)
                    .unwrap_or(0);
                let sight_radius_cm = sv
                    .get_field("sight_radius_cm")
                    .and_then(PureIntJsonValue::as_i32)
                    .unwrap_or(2_400);
                let stealth_detect_radius_cm = sv
                    .get_field("stealth_detect_radius_cm")
                    .and_then(PureIntJsonValue::as_i32)
                    .unwrap_or(0);
                let is_hq = sv
                    .get_field("is_hq")
                    .and_then(PureIntJsonValue::as_bool)
                    .unwrap_or_else(|| id_str.ends_with("_command_hq"));
                let is_war_factory = sv
                    .get_field("is_war_factory")
                    .and_then(PureIntJsonValue::as_bool)
                    .unwrap_or_else(|| id_str.ends_with("_war_factory"));
                let is_refinery = sv
                    .get_field("is_refinery")
                    .and_then(PureIntJsonValue::as_bool)
                    .unwrap_or_else(|| id_str.ends_with("_supply_refinery"));
                let default_build_radius: u8 = if is_hq {
                    12
                } else if is_war_factory
                    || is_refinery
                    || id_str.ends_with("_barracks")
                    || id_str.ends_with("_tactical_airfield")
                    || id_str.ends_with("_shipyard")
                    || id_str.ends_with("_naval_yard")
                {
                    5
                } else {
                    0
                };
                let build_radius_tiles = sv
                    .get_field("build_radius_tiles")
                    .and_then(PureIntJsonValue::as_u32)
                    .and_then(|v| u8::try_from(v).ok())
                    .unwrap_or(default_build_radius);

                let prerequisites =
                    parse_string_vec(sv.get_field("prerequisites")).unwrap_or_default();
                let traits = parse_string_vec(sv.get_field("traits")).unwrap_or_default();
                let weapons =
                    parse_weapons_vec(id_str, sv.get_field("weapons"))?.unwrap_or_default();

                let sb = StructureBlueprint {
                    id: String::from(id_str),
                    prototype_hash_id: prototype_hash_id_from_str(id_str),
                    tech_tier,
                    armor_class,
                    build_line,
                    footprint_tiles,
                    max_hp,
                    max_shield,
                    cost_credits,
                    build_ticks,
                    power_output,
                    power_draw,
                    sight_radius_cm,
                    stealth_detect_radius_cm,
                    build_radius_tiles,
                    is_hq,
                    is_war_factory,
                    is_refinery,
                    is_radar: sv
                        .get_field("is_radar")
                        .and_then(PureIntJsonValue::as_bool)
                        .unwrap_or(false),
                    is_tactical_dome: sv
                        .get_field("is_tactical_dome")
                        .and_then(PureIntJsonValue::as_bool)
                        .unwrap_or(false),
                    is_superweapon: sv
                        .get_field("is_superweapon")
                        .and_then(PureIntJsonValue::as_bool)
                        .unwrap_or(false),
                    is_late_econ: sv
                        .get_field("is_late_econ")
                        .and_then(PureIntJsonValue::as_bool)
                        .unwrap_or(false),
                    is_energy_defense: sv
                        .get_field("is_energy_defense")
                        .and_then(PureIntJsonValue::as_bool)
                        .unwrap_or(false),
                    prerequisites,
                    weapons,
                    traits,
                };
                structures.insert(String::from(id_str), sb);
                i += 1;
            }
        }

        // 2. Parse raw unit JSON objects first so `"extends"` can resolve in any topological order
        let mut raw_units: BTreeMap<String, &PureIntJsonValue> = BTreeMap::new();
        if let Some(unit_arr) = doc.get_field("units").and_then(PureIntJsonValue::as_array) {
            let u_len = unit_arr.len() as u32;
            let mut i: u32 = 0;
            while i < u_len {
                let uv = &unit_arr[i as usize];
                let id_str = uv
                    .get_field("id")
                    .and_then(PureIntJsonValue::as_str)
                    .ok_or(FactionRegistryError::InvalidField {
                        entity_id: String::from("<missing_unit_id>"),
                        field: "id",
                    })?;
                if structures.contains_key(id_str) || raw_units.contains_key(id_str) {
                    return Err(FactionRegistryError::DuplicateEntityId(String::from(
                        id_str,
                    )));
                }
                raw_units.insert(String::from(id_str), uv);
                i += 1;
            }
        }

        let mut units: BTreeMap<String, UnitBlueprint> = BTreeMap::new();
        let mut visiting: BTreeSet<String> = BTreeSet::new();
        let unit_ids: Vec<String> = raw_units.keys().cloned().collect();
        let u_total = unit_ids.len() as u32;
        let mut idx: u32 = 0;
        while idx < u_total {
            let uid = &unit_ids[idx as usize];
            Self::resolve_unit_recursive(uid, &raw_units, &mut units, &mut visiting)?;
            idx += 1;
        }

        // 3. Validate doctrines & general powers & sub-commanders
        let mut doctrines = Vec::new();
        if let Some(doc_arr) = doc
            .get_field("doctrines")
            .and_then(PureIntJsonValue::as_array)
        {
            let d_len = doc_arr.len() as u32;
            let mut d_i: u32 = 0;
            while d_i < d_len {
                let dv = &doc_arr[d_i as usize];
                let did = dv
                    .get_field("id")
                    .and_then(PureIntJsonValue::as_str)
                    .ok_or(FactionRegistryError::InvalidField {
                        entity_id: String::from("<doctrine>"),
                        field: "id",
                    })?;
                doctrines.push(DoctrineBlueprint {
                    id: String::from(did),
                    cost_credits: dv
                        .get_field("cost_credits")
                        .and_then(PureIntJsonValue::as_i32)
                        .unwrap_or(1_200),
                    research_ticks: dv
                        .get_field("research_ticks")
                        .and_then(PureIntJsonValue::as_u32)
                        .and_then(|v| u16::try_from(v).ok())
                        .unwrap_or(600),
                });
                d_i += 1;
            }
        }

        let mut general_powers = Vec::new();
        if let Some(gp_arr) = doc
            .get_field("general_powers")
            .and_then(PureIntJsonValue::as_array)
        {
            let gp_len = gp_arr.len() as u32;
            let mut g_i: u32 = 0;
            while g_i < gp_len {
                let gv = &gp_arr[g_i as usize];
                let gid = gv
                    .get_field("id")
                    .and_then(PureIntJsonValue::as_str)
                    .ok_or(FactionRegistryError::InvalidField {
                        entity_id: String::from("<general_power>"),
                        field: "id",
                    })?;
                general_powers.push(GeneralPowerBlueprint {
                    id: String::from(gid),
                    power_index: gv
                        .get_field("power_index")
                        .and_then(PureIntJsonValue::as_u32)
                        .and_then(|v| u8::try_from(v).ok())
                        .unwrap_or(g_i as u8),
                    unlock_xp_cost: gv
                        .get_field("unlock_xp_cost")
                        .and_then(PureIntJsonValue::as_u32)
                        .and_then(|v| u8::try_from(v).ok())
                        .unwrap_or(1),
                    cooldown_ticks: gv
                        .get_field("cooldown_ticks")
                        .and_then(PureIntJsonValue::as_u32)
                        .and_then(|v| u16::try_from(v).ok())
                        .unwrap_or(1_200),
                    credit_cost: gv
                        .get_field("credit_cost")
                        .and_then(PureIntJsonValue::as_i32)
                        .unwrap_or(0),
                });
                g_i += 1;
            }
        }

        let mut sub_commanders = Vec::new();
        if let Some(sc_arr) = doc
            .get_field("sub_commanders")
            .and_then(PureIntJsonValue::as_array)
        {
            let sc_len = sc_arr.len() as u32;
            let mut sc_i: u32 = 0;
            while sc_i < sc_len {
                let sv = &sc_arr[sc_i as usize];
                let cid = sv
                    .get_field("id")
                    .and_then(PureIntJsonValue::as_str)
                    .ok_or(FactionRegistryError::InvalidField {
                        entity_id: String::from("<sub_commander>"),
                        field: "id",
                    })?;
                let cost_bps = check_subcommander_bps(
                    cid,
                    sv.get_field("cost_bps")
                        .and_then(PureIntJsonValue::as_i32)
                        .unwrap_or(10_000),
                )?;
                let hp_bps = check_subcommander_bps(
                    cid,
                    sv.get_field("hp_bps")
                        .and_then(PureIntJsonValue::as_i32)
                        .unwrap_or(10_000),
                )?;
                let damage_bps = check_subcommander_bps(
                    cid,
                    sv.get_field("damage_bps")
                        .and_then(PureIntJsonValue::as_i32)
                        .unwrap_or(10_000),
                )?;
                let speed_bps = check_subcommander_bps(
                    cid,
                    sv.get_field("speed_bps")
                        .and_then(PureIntJsonValue::as_i32)
                        .unwrap_or(10_000),
                )?;
                let build_time_bps = check_subcommander_bps(
                    cid,
                    sv.get_field("build_time_bps")
                        .and_then(PureIntJsonValue::as_i32)
                        .unwrap_or(10_000),
                )?;

                let mut category_modifiers_bps = BTreeMap::new();
                if let Some(cat_obj) = sv
                    .get_field("category_modifiers_bps")
                    .and_then(PureIntJsonValue::as_object)
                {
                    for (ckey, cval) in cat_obj {
                        let raw_bps = cval.as_i32().ok_or(FactionRegistryError::InvalidField {
                            entity_id: String::from(cid),
                            field: "category_modifiers_bps",
                        })?;
                        check_subcommander_bps(cid, raw_bps)?;
                        category_modifiers_bps.insert(ckey.clone(), raw_bps);
                    }
                }
                let disabled_units: BTreeSet<String> =
                    parse_string_vec(sv.get_field("disabled_units"))
                        .unwrap_or_default()
                        .into_iter()
                        .collect();

                sub_commanders.push(SubCommanderBlueprint {
                    id: String::from(cid),
                    cost_bps,
                    hp_bps,
                    damage_bps,
                    speed_bps,
                    build_time_bps,
                    category_modifiers_bps,
                    disabled_units,
                });
                sc_i += 1;
            }
        }

        // 4. Validate `produced_by[]` & `prerequisites[]` references
        let known_prereqs: BTreeSet<&str> = structures
            .keys()
            .map(String::as_str)
            .chain(doctrines.iter().map(|d| d.id.as_str()))
            .collect();

        for s in structures.values() {
            let plen = s.prerequisites.len() as u32;
            let mut p_i: u32 = 0;
            while p_i < plen {
                let pre = s.prerequisites[p_i as usize].as_str();
                if !known_prereqs.contains(pre) {
                    return Err(FactionRegistryError::UnknownPrerequisite {
                        entity_id: s.id.clone(),
                        prerequisite_id: String::from(pre),
                    });
                }
                p_i += 1;
            }
        }

        for u in units.values() {
            if u.produced_by.is_empty() {
                return Err(FactionRegistryError::MissingOrInvalidProducedBy {
                    unit_id: u.id.clone(),
                });
            }
            let prod_len = u.produced_by.len() as u32;
            let mut p_i: u32 = 0;
            while p_i < prod_len {
                let pid = u.produced_by[p_i as usize].as_str();
                if !structures.contains_key(pid) {
                    return Err(FactionRegistryError::UnknownProducerStructure {
                        unit_id: u.id.clone(),
                        producer_id: String::from(pid),
                    });
                }
                p_i += 1;
            }
            let pre_len = u.prerequisites.len() as u32;
            let mut q_i: u32 = 0;
            while q_i < pre_len {
                let pre = u.prerequisites[q_i as usize].as_str();
                if !known_prereqs.contains(pre) {
                    return Err(FactionRegistryError::UnknownPrerequisite {
                        entity_id: u.id.clone(),
                        prerequisite_id: String::from(pre),
                    });
                }
                q_i += 1;
            }
        }

        let fb = FactionBlueprint {
            faction_id: String::from(faction_id),
            structures,
            units,
            sub_commanders,
            doctrines,
            general_powers,
        };

        if require_counter_pillars {
            fb.validate_five_counter_pillars()?;
        }

        Ok(fb)
    }

    fn resolve_unit_recursive(
        unit_id: &str,
        raw_units: &BTreeMap<String, &PureIntJsonValue>,
        resolved: &mut BTreeMap<String, UnitBlueprint>,
        visiting: &mut BTreeSet<String>,
    ) -> Result<UnitBlueprint, FactionRegistryError> {
        if let Some(existing) = resolved.get(unit_id) {
            return Ok(existing.clone());
        }
        if !visiting.insert(String::from(unit_id)) {
            return Err(FactionRegistryError::ExtendsCycleDetected {
                unit_id: String::from(unit_id),
            });
        }

        let uv =
            *raw_units
                .get(unit_id)
                .ok_or_else(|| FactionRegistryError::UnknownExtendsParent {
                    unit_id: String::from(unit_id),
                    parent_id: String::from(unit_id),
                })?;

        let extends = uv
            .get_field("extends")
            .and_then(PureIntJsonValue::as_str)
            .map(String::from);

        let parent_opt = if let Some(ref parent_id) = extends {
            if !raw_units.contains_key(parent_id) {
                return Err(FactionRegistryError::UnknownExtendsParent {
                    unit_id: String::from(unit_id),
                    parent_id: parent_id.clone(),
                });
            }
            Some(Self::resolve_unit_recursive(
                parent_id, raw_units, resolved, visiting,
            )?)
        } else {
            None
        };

        let domain = if let Some(ds) = uv.get_field("domain").and_then(PureIntJsonValue::as_str) {
            parse_nav_domain(ds).ok_or_else(|| FactionRegistryError::InvalidField {
                entity_id: String::from(unit_id),
                field: "domain",
            })?
        } else if let Some(ref p) = parent_opt {
            p.domain
        } else {
            NavDomain::Ground
        };

        let altitude_band = if let Some(als) = uv
            .get_field("altitude_band")
            .and_then(PureIntJsonValue::as_str)
        {
            AltitudeBand::from_canonical_str(als).ok_or_else(|| {
                FactionRegistryError::InvalidField {
                    entity_id: String::from(unit_id),
                    field: "altitude_band",
                }
            })?
        } else if let Some(ref p) = parent_opt {
            p.altitude_band
        } else if domain == NavDomain::Air {
            AltitudeBand::LowAlt
        } else {
            AltitudeBand::Surface
        };

        let armor_class = if let Some(as_str) = uv
            .get_field("armor_class")
            .and_then(PureIntJsonValue::as_str)
        {
            ArmorClass::from_canonical_str(as_str).ok_or_else(|| {
                FactionRegistryError::InvalidField {
                    entity_id: String::from(unit_id),
                    field: "armor_class",
                }
            })?
        } else if let Some(ref p) = parent_opt {
            p.armor_class
        } else {
            return Err(FactionRegistryError::InvalidField {
                entity_id: String::from(unit_id),
                field: "armor_class",
            });
        };

        let production_category = if let Some(cs) = uv
            .get_field("production_category")
            .and_then(PureIntJsonValue::as_str)
        {
            ProductionCategory::from_canonical_str(cs).ok_or_else(|| {
                FactionRegistryError::InvalidField {
                    entity_id: String::from(unit_id),
                    field: "production_category",
                }
            })?
        } else if let Some(ref p) = parent_opt {
            p.production_category
        } else {
            match domain {
                NavDomain::Air => ProductionCategory::Air,
                NavDomain::Naval => ProductionCategory::Naval,
                NavDomain::Ground | NavDomain::Amphibious => {
                    if armor_class == ArmorClass::InfantryUnarmored {
                        ProductionCategory::Infantry
                    } else {
                        ProductionCategory::Vehicles
                    }
                }
            }
        };

        let produced_by = if let Some(pb_val) = uv.get_field("produced_by") {
            let parsed = parse_string_vec(Some(pb_val)).ok_or_else(|| {
                FactionRegistryError::MissingOrInvalidProducedBy {
                    unit_id: String::from(unit_id),
                }
            })?;
            if parsed.is_empty() {
                return Err(FactionRegistryError::MissingOrInvalidProducedBy {
                    unit_id: String::from(unit_id),
                });
            }
            parsed
        } else if let Some(ref p) = parent_opt {
            p.produced_by.clone()
        } else {
            return Err(FactionRegistryError::MissingOrInvalidProducedBy {
                unit_id: String::from(unit_id),
            });
        };

        let prerequisites = if uv.get_field("prerequisites").is_some() {
            parse_string_vec(uv.get_field("prerequisites")).ok_or_else(|| {
                FactionRegistryError::InvalidField {
                    entity_id: String::from(unit_id),
                    field: "prerequisites",
                }
            })?
        } else if let Some(ref p) = parent_opt {
            p.prerequisites.clone()
        } else {
            Vec::new()
        };

        let weapons = if let Some(w_parsed) = parse_weapons_vec(unit_id, uv.get_field("weapons"))? {
            w_parsed
        } else if let Some(ref p) = parent_opt {
            p.weapons.clone()
        } else {
            Vec::new()
        };

        let traits = if uv.get_field("traits").is_some() {
            parse_string_vec(uv.get_field("traits")).ok_or_else(|| {
                FactionRegistryError::InvalidField {
                    entity_id: String::from(unit_id),
                    field: "traits",
                }
            })?
        } else if let Some(ref p) = parent_opt {
            p.traits.clone()
        } else {
            Vec::new()
        };

        let tech_tier = uv
            .get_field("tech_tier")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|v| u8::try_from(v).ok())
            .unwrap_or_else(|| parent_opt.as_ref().map_or(1, |p| p.tech_tier));
        let max_hp = uv
            .get_field("max_hp")
            .and_then(PureIntJsonValue::as_i32)
            .unwrap_or_else(|| parent_opt.as_ref().map_or(500, |p| p.max_hp));
        let max_shield = uv
            .get_field("max_shield")
            .and_then(PureIntJsonValue::as_i32)
            .unwrap_or_else(|| parent_opt.as_ref().map_or(0, |p| p.max_shield));
        let cost_credits = uv
            .get_field("cost_credits")
            .and_then(PureIntJsonValue::as_i32)
            .unwrap_or_else(|| parent_opt.as_ref().map_or(400, |p| p.cost_credits));
        let build_ticks = uv
            .get_field("build_ticks")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|v| u16::try_from(v).ok())
            .unwrap_or_else(|| parent_opt.as_ref().map_or(120, |p| p.build_ticks));
        let speed_cm_per_sec = uv
            .get_field("speed_cm_per_sec")
            .and_then(PureIntJsonValue::as_i32)
            .unwrap_or_else(|| parent_opt.as_ref().map_or(450, |p| p.speed_cm_per_sec));
        let sight_radius_cm = uv
            .get_field("sight_radius_cm")
            .and_then(PureIntJsonValue::as_i32)
            .unwrap_or_else(|| parent_opt.as_ref().map_or(2_400, |p| p.sight_radius_cm));
        let stealth_detect_radius_cm = uv
            .get_field("stealth_detect_radius_cm")
            .and_then(PureIntJsonValue::as_i32)
            .unwrap_or_else(|| {
                parent_opt
                    .as_ref()
                    .map_or(0, |p| p.stealth_detect_radius_cm)
            });
        let squad_max = uv
            .get_field("squad_max")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|v| u8::try_from(v).ok())
            .unwrap_or_else(|| {
                parent_opt.as_ref().map_or(
                    if armor_class == ArmorClass::InfantryUnarmored {
                        4
                    } else {
                        1
                    },
                    |p| p.squad_max,
                )
            })
            .max(1);
        let rvo_mass = uv
            .get_field("rvo_mass")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|v| u8::try_from(v).ok())
            .unwrap_or_else(|| parent_opt.as_ref().map_or(2, |p| p.rvo_mass));
        let clearance_tier = uv
            .get_field("clearance_tier")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|v| u8::try_from(v).ok())
            .unwrap_or_else(|| parent_opt.as_ref().map_or(1, |p| p.clearance_tier));
        let is_mcr = uv
            .get_field("is_mcr")
            .and_then(PureIntJsonValue::as_bool)
            .unwrap_or_else(|| {
                parent_opt
                    .as_ref()
                    .map_or(unit_id.ends_with("_mcr"), |p| p.is_mcr)
            });
        let is_harvester = uv
            .get_field("is_harvester")
            .and_then(PureIntJsonValue::as_bool)
            .unwrap_or_else(|| {
                parent_opt
                    .as_ref()
                    .map_or(unit_id.contains("harvester"), |p| p.is_harvester)
            });
        let is_engineer = uv
            .get_field("is_engineer")
            .and_then(PureIntJsonValue::as_bool)
            .unwrap_or_else(|| {
                parent_opt
                    .as_ref()
                    .map_or(unit_id.contains("engineer"), |p| p.is_engineer)
            });
        let is_commando = uv
            .get_field("is_commando")
            .and_then(PureIntJsonValue::as_bool)
            .unwrap_or_else(|| parent_opt.as_ref().is_some_and(|p| p.is_commando));

        let bp = UnitBlueprint {
            id: String::from(unit_id),
            prototype_hash_id: prototype_hash_id_from_str(unit_id),
            extends,
            tech_tier,
            domain,
            altitude_band,
            production_category,
            armor_class,
            max_hp,
            max_shield,
            cost_credits,
            build_ticks,
            speed_cm_per_sec,
            sight_radius_cm,
            stealth_detect_radius_cm,
            squad_max,
            rvo_mass,
            clearance_tier,
            is_mcr,
            is_harvester,
            is_engineer,
            is_commando,
            produced_by,
            prerequisites,
            weapons,
            traits,
        };

        visiting.remove(unit_id);
        resolved.insert(String::from(unit_id), bp.clone());
        Ok(bp)
    }

    /// Validates the full `149`-entity roster faction slice (`48` structures + `87` units across `3` factions).
    pub fn validate_full_roster_counts(&self) -> Result<(), FactionRegistryError> {
        let mut total_structures: u32 = 0;
        let mut total_units: u32 = 0;
        for fb in self.factions.values() {
            for s in fb.structures.values() {
                if !s.armor_class.is_structure_armor() {
                    return Err(FactionRegistryError::InvalidStructureArmorClass {
                        structure_id: s.id.clone(),
                    });
                }
                total_structures += 1;
            }
            total_units += fb.units.len() as u32;
        }
        if total_structures != CANONICAL_FULL_ROSTER_STRUCTURE_COUNT
            || total_units != CANONICAL_FULL_ROSTER_UNIT_COUNT
        {
            return Err(FactionRegistryError::InvalidFullRosterCounts {
                structures: total_structures,
                units: total_units,
            });
        }
        Ok(())
    }
}

impl FactionBlueprint {
    /// Verifies all `5` Mandatory Baseline Counter Floor pillars (`docs/SPEC.md` §5.2)
    /// for the base faction AND every Sub-Commander's effective roster.
    pub fn validate_five_counter_pillars(&self) -> Result<(), FactionRegistryError> {
        let empty_disabled = BTreeSet::new();
        self.check_pillars_with_disabled(&empty_disabled, None)?;
        let sc_len = self.sub_commanders.len() as u32;
        let mut i: u32 = 0;
        while i < sc_len {
            let sc = &self.sub_commanders[i as usize];
            self.check_pillars_with_disabled(&sc.disabled_units, Some(sc.id.clone()))?;
            i += 1;
        }
        Ok(())
    }

    fn check_pillars_with_disabled(
        &self,
        disabled_units: &BTreeSet<String>,
        sub_commander_id: Option<String>,
    ) -> Result<(), FactionRegistryError> {
        let mut has_anti_armor = false;
        let mut has_low_alt_aa = false;
        let mut has_high_alt_aa = false;
        let mut has_mobile_detector = false;
        let mut has_static_detector = false;
        let mut has_clears_cover = false;
        let mut has_ai_or_ciws = false;

        let mut inspect_weapon = |w: &WeaponBlueprint| {
            if w.can_target_ground
                && matches!(
                    w.damage_type,
                    WeaponDamageType::AtKineticAp
                        | WeaponDamageType::AtgmTopAttack
                        | WeaponDamageType::HelionArcEnergy
                )
            {
                has_anti_armor = true;
            }
            if matches!(
                w.damage_type,
                WeaponDamageType::FlakSamAa | WeaponDamageType::AutoCannonCiws
            ) {
                if w.can_target_low_alt {
                    has_low_alt_aa = true;
                }
                if w.can_target_high_alt {
                    has_high_alt_aa = true;
                }
            }
            if w.clears_cover {
                has_clears_cover = true;
            }
            if w.is_ciws
                || (w.can_target_ground
                    && matches!(
                        w.damage_type,
                        WeaponDamageType::SmallArmsMg | WeaponDamageType::AutoCannonCiws
                    ))
            {
                has_ai_or_ciws = true;
            }
        };

        for u in self.units.values() {
            if disabled_units.contains(&u.id) {
                continue;
            }
            if u.speed_cm_per_sec > 0 && u.stealth_detect_radius_cm >= MIN_MOBILE_DETECTOR_RADIUS_CM
            {
                has_mobile_detector = true;
            }
            let w_len = u.weapons.len() as u32;
            let mut wi: u32 = 0;
            while wi < w_len {
                inspect_weapon(&u.weapons[wi as usize]);
                wi += 1;
            }
        }

        for s in self.structures.values() {
            if s.stealth_detect_radius_cm > 0 {
                has_static_detector = true;
            }
            let w_len = s.weapons.len() as u32;
            let mut wi: u32 = 0;
            while wi < w_len {
                inspect_weapon(&s.weapons[wi as usize]);
                wi += 1;
            }
        }

        if !has_anti_armor {
            return Err(FactionRegistryError::MissingBaselineCounterPillar {
                faction_id: self.faction_id.clone(),
                sub_commander_id,
                pillar: CounterPillar::AntiArmor,
            });
        }
        if !(has_low_alt_aa && has_high_alt_aa) {
            return Err(FactionRegistryError::MissingBaselineCounterPillar {
                faction_id: self.faction_id.clone(),
                sub_commander_id,
                pillar: CounterPillar::DualAltAntiAir,
            });
        }
        if !(has_mobile_detector && has_static_detector) {
            return Err(FactionRegistryError::MissingBaselineCounterPillar {
                faction_id: self.faction_id.clone(),
                sub_commander_id,
                pillar: CounterPillar::DualStealthDetection,
            });
        }
        if !has_clears_cover {
            return Err(FactionRegistryError::MissingBaselineCounterPillar {
                faction_id: self.faction_id.clone(),
                sub_commander_id,
                pillar: CounterPillar::ClearsCover,
            });
        }
        if !has_ai_or_ciws {
            return Err(FactionRegistryError::MissingBaselineCounterPillar {
                faction_id: self.faction_id.clone(),
                sub_commander_id,
                pillar: CounterPillar::AntiInfantryOrCiws,
            });
        }

        Ok(())
    }
}
