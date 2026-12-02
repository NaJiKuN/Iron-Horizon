use wire_protocol::{CommandHeader, CommandOpcode, LockstepCommandView, MAX_SELECTION_UNIT_IDS};

use crate::ai::counter_telemetry_30s::CounterTelemetry30s;
use crate::ai::influence_map::AiInfluenceMap;
use crate::combat::airfield_fsm::{AircraftFlightState, AirfieldFsmArena};
use crate::combat::ballistics_384::{BallisticsArena384, ProjectileArchetype, ProjectileFlags};
use crate::combat::per_player_ghost_map::PerPlayerGhostMap;
use crate::combat::sensor_grid_4hz::{SensorGrid4Hz, SensorMask};
use crate::data::balance_matrix::{ArmorClass, BPS_SCALE, BalanceMatrix};
use crate::data::faction_registry::{
    AltitudeBand, BuildLineKind, FactionBlueprint, ProductionCategory, WeaponBlueprint,
    prototype_hash_id_from_str,
};
use crate::data::socket_tables::SocketTables;
use crate::pathfinding::chunked_hpa::{
    TargetTileResolution, resolve_destination_with_radial_fallback,
};
use crate::pathfinding::terrain_grid::{TILE_SIZE_CM, TerrainGrid};
use crate::pathfinding::tile_packed::{NavDomain, PassabilityBits, TileCoord};
use crate::serialization::codec::DeterministicXxh64;
use crate::serialization::lz4_snapshot::{SnapshotError, SnapshotReader, SnapshotWriter};
use crate::traits::trait_registry::{TraitBits, TraitRegistry};
use crate::world::economy_production::{
    BRIDGE_REPAIR_COST_CREDITS, EconomyProductionSystem, MAX_LATE_ECON_PER_PLAYER, MAX_PLAYERS,
    PowerGridTier,
};
use crate::world::entity::{
    BuildingUpgradeFlags, EntityKind, EntityState, EntityStatusFlags, NEUTRAL_OWNER_SLOT,
    UnitStance,
};
use crate::world::harvester_tunnel::validate_hfs_tunnel_bore_placement;
use crate::world::sparse_set::{INVALID_ENTITY_ID, SnapshotSerialize, SparseSet};

pub const AI_MAX_COMMANDS_PER_TURN: u32 = 16;
pub const AI_MAX_UNIT_IDS_ARENA: u32 = 512;
pub const AI_MAX_CATALOG_STRUCTURES: u32 = 32;
pub const AI_MAX_CATALOG_UNITS: u32 = 48;
pub const AI_MAX_CATALOG_DOCTRINES: u32 = 8;
pub const AI_MAX_CATALOG_POWERS: u32 = 6;
pub const AI_MIN_CADENCE_TICKS: u64 = 8;

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum AiDifficulty {
    Recruit = 0,
    #[default]
    Standard = 1,
    Veteran = 2,
    Brutal = 3,
    Adaptive = 4,
}

impl AiDifficulty {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Recruit),
            1 => Some(Self::Standard),
            2 => Some(Self::Veteran),
            3 => Some(Self::Brutal),
            4 => Some(Self::Adaptive),
            _ => None,
        }
    }

    pub const fn macro_cadence_ticks(self) -> u64 {
        match self {
            Self::Recruit => 32,
            Self::Standard => 20,
            Self::Veteran => 16,
            Self::Adaptive => 12,
            Self::Brutal => 8,
        }
    }

    pub const fn production_cadence_ticks(self) -> u64 {
        match self {
            Self::Recruit => 24,
            Self::Standard => 16,
            Self::Veteran => 12,
            Self::Adaptive => 10,
            Self::Brutal => 8,
        }
    }

    pub const fn tactical_cadence_ticks(self) -> u64 {
        match self {
            Self::Recruit => 16,
            Self::Standard => 12,
            Self::Veteran => 10,
            Self::Adaptive => 8,
            Self::Brutal => 8,
        }
    }

    pub const fn counter_weight_bps(self) -> i32 {
        match self {
            Self::Recruit => 3_500,
            Self::Standard => 8_500,
            Self::Veteran => 11_500,
            Self::Brutal => 13_000,
            Self::Adaptive => 15_000,
        }
    }

    pub const fn attack_wave_threshold(self) -> u32 {
        match self {
            Self::Recruit => 6,
            Self::Standard => 4,
            Self::Veteran => 4,
            Self::Adaptive => 3,
            Self::Brutal => 3,
        }
    }

    pub const fn enables_retreat_micro(self) -> bool {
        !matches!(self, Self::Recruit)
    }

    pub const fn enables_overkill_micro(self) -> bool {
        !matches!(self, Self::Recruit)
    }

    pub const fn enables_emcon_and_dodge(self) -> bool {
        matches!(self, Self::Veteran | Self::Brutal | Self::Adaptive)
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum AiPersonality {
    #[default]
    Balanced = 0,
    ArmorSpearhead = 1,
    AirDrone = 2,
    SiegeTurtle = 3,
    AmbushSwarm = 4,
}

impl AiPersonality {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Balanced),
            1 => Some(Self::ArmorSpearhead),
            2 => Some(Self::AirDrone),
            3 => Some(Self::SiegeTurtle),
            4 => Some(Self::AmbushSwarm),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AiWeatherModifiers {
    pub air_priority_bps: i32,
    pub stealth_ambush_bonus_bps: i32,
    pub recon_priority_bps: i32,
    pub artillery_caution_bps: i32,
}

impl Default for AiWeatherModifiers {
    fn default() -> Self {
        Self {
            air_priority_bps: BPS_SCALE,
            stealth_ambush_bonus_bps: BPS_SCALE,
            recon_priority_bps: BPS_SCALE,
            artillery_caution_bps: BPS_SCALE,
        }
    }
}

impl AiWeatherModifiers {
    pub const fn night_ops() -> Self {
        Self {
            air_priority_bps: 9_000,
            stealth_ambush_bonus_bps: 13_500,
            recon_priority_bps: 13_000,
            artillery_caution_bps: 10_000,
        }
    }

    pub const fn heavy_storm() -> Self {
        Self {
            air_priority_bps: 6_500,
            stealth_ambush_bonus_bps: 11_000,
            recon_priority_bps: 11_500,
            artillery_caution_bps: 12_000,
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AiPlayerConfig {
    pub difficulty: AiDifficulty,
    pub personality: AiPersonality,
    pub weather: AiWeatherModifiers,
    pub sub_commander_hash: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AiCommandSliceDesc {
    pub offset: u16,
    pub len: u16,
}

/// Pre-allocated fixed-capacity command buffer (`[CommandHeader; 16]` + `[u32; 512]` flat arena +
/// `16` slice descriptors) emitting valid `LockstepCommandView`s with **`0` heap allocations**.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAiCommandBuffer {
    pub headers: [CommandHeader; 16],
    pub unit_ids_arena: [u32; 512],
    pub slices: [AiCommandSliceDesc; 16],
    pub cmd_count: u8,
    pub unit_ids_used: u16,
}

impl Default for FixedAiCommandBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl FixedAiCommandBuffer {
    pub const fn new() -> Self {
        Self {
            headers: [CommandHeader {
                turn_id: 0,
                player_slot: 0,
                opcode: CommandOpcode::NoOp,
                flags: 0,
                primary_id: 0,
                target_entity_id: 0,
                target_x_cm: 0,
                target_y_cm: 0,
                aux_x_cm: 0,
                aux_y_cm: 0,
                sel_count: 0,
                reserved: 0,
            }; 16],
            unit_ids_arena: [0; 512],
            slices: [AiCommandSliceDesc { offset: 0, len: 0 }; 16],
            cmd_count: 0,
            unit_ids_used: 0,
        }
    }

    pub fn clear(&mut self) {
        self.cmd_count = 0;
        self.unit_ids_used = 0;
    }

    pub fn len(&self) -> u8 {
        self.cmd_count
    }

    pub fn is_empty(&self) -> bool {
        self.cmd_count == 0
    }

    pub fn push_command(&mut self, mut hdr: CommandHeader, unit_ids: &[u32]) -> bool {
        if (self.cmd_count as u32) >= AI_MAX_COMMANDS_PER_TURN {
            return false;
        }
        let req_len = (unit_ids.len() as u32).min(MAX_SELECTION_UNIT_IDS as u32);
        let arena_rem = AI_MAX_UNIT_IDS_ARENA.saturating_sub(self.unit_ids_used as u32);
        if req_len > 0 && arena_rem == 0 {
            return false;
        }
        let copy_len = req_len.min(arena_rem);
        let start = self.unit_ids_used as u32;
        let end = start + copy_len;
        if copy_len > 0 {
            self.unit_ids_arena[start as usize..end as usize]
                .copy_from_slice(&unit_ids[0..copy_len as usize]);
        }
        hdr.sel_count = copy_len as u16;
        let slot_idx = self.cmd_count as u32;
        self.headers[slot_idx as usize] = hdr;
        self.slices[slot_idx as usize] = AiCommandSliceDesc {
            offset: start as u16,
            len: copy_len as u16,
        };
        self.cmd_count += 1;
        self.unit_ids_used = end as u16;
        true
    }

    pub fn command_view(&self, idx: u8) -> Option<LockstepCommandView<'_>> {
        if idx >= self.cmd_count {
            return None;
        }
        let desc = self.slices[idx as usize];
        let start = desc.offset as u32;
        let end = start + (desc.len as u32);
        if end > AI_MAX_UNIT_IDS_ARENA {
            return None;
        }
        Some(LockstepCommandView {
            hdr: self.headers[idx as usize],
            unit_ids: &self.unit_ids_arena[start as usize..end as usize],
        })
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AiStructureEntry {
    pub proto_hash: u32,
    pub tech_tier: u8,
    pub build_line: BuildLineKind,
    pub footprint_w: u8,
    pub footprint_h: u8,
    pub cost_credits: i32,
    pub power_output: i32,
    pub power_draw: i32,
    pub prereq_count: u8,
    pub prereq_hashes: [u32; 4],
    pub produces_categories_mask: u8,
    pub is_hq: bool,
    pub is_power_plant: bool,
    pub is_refinery: bool,
    pub is_war_factory: bool,
    pub is_radar: bool,
    pub is_tactical_dome: bool,
    pub is_superweapon: bool,
    pub is_late_econ: bool,
    pub is_airfield: bool,
    pub is_naval_yard: bool,
    pub is_barracks: bool,
    pub is_tunnel_hub: bool,
    pub is_strategy_center: bool,
    pub has_anti_armor: bool,
    pub has_anti_low_air: bool,
    pub has_anti_high_air: bool,
    pub has_ciws: bool,
    pub has_stealth_detect: bool,
    pub is_defense: bool,
    pub trait_mask: u64,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AiUnitEntry {
    pub proto_hash: u32,
    pub tech_tier: u8,
    pub domain: NavDomain,
    pub altitude_band: AltitudeBand,
    pub production_category: ProductionCategory,
    pub armor_class: ArmorClass,
    pub cost_credits: i32,
    pub max_hp: i32,
    pub speed_cm_per_sec: i32,
    pub stealth_detect_radius_cm: i32,
    pub max_range_cm: i32,
    pub is_mcr: bool,
    pub is_harvester: bool,
    pub is_engineer: bool,
    pub is_commando: bool,
    pub is_disabled_by_subcmd: bool,
    pub producer_hashes: [u32; 2],
    pub prereq_count: u8,
    pub prereq_hashes: [u32; 4],
    pub trait_mask: u64,
    pub anti_infantry_score: i32,
    pub anti_light_score: i32,
    pub anti_armor_score: i32,
    pub anti_low_air_score: i32,
    pub anti_high_air_score: i32,
    pub anti_structure_score: i32,
    pub clears_cover: bool,
    pub is_ciws: bool,
    pub is_stealth_unit: bool,
    pub is_detector: bool,
    pub is_artillery_or_siege: bool,
    pub is_fast_recon: bool,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AiDoctrineEntry {
    pub proto_hash: u32,
    pub cost_credits: i32,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AiPowerEntry {
    pub power_index: u8,
    pub unlock_xp_cost: u8,
    pub cooldown_ticks: u16,
    pub credit_cost: i32,
}

/// Faction-agnostic runtime capability catalog populated at match setup directly from
/// `FactionRegistry`, `TraitRegistry`, and `BalanceMatrix` (zero hardcoded faction strings!).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AiCatalog {
    pub populated: bool,
    pub hq_proto_hash: u32,
    pub mcr_proto_hash: u32,
    pub default_airdrop_infantry_proto: u32,
    pub structure_count: u8,
    pub structures: [AiStructureEntry; 32],
    pub unit_count: u8,
    pub units: [AiUnitEntry; 48],
    pub doctrine_count: u8,
    pub doctrines: [AiDoctrineEntry; 8],
    pub power_count: u8,
    pub powers: [AiPowerEntry; 6],
    pub category_cost_bps: [i32; 4],
    pub structure_cost_bps: i32,
    pub superweapon_cost_bps: i32,
    pub global_cost_bps: i32,
}

impl Default for AiCatalog {
    fn default() -> Self {
        Self::new()
    }
}

impl AiCatalog {
    pub const fn new() -> Self {
        Self {
            populated: false,
            hq_proto_hash: 0,
            mcr_proto_hash: 0,
            default_airdrop_infantry_proto: 0,
            structure_count: 0,
            structures: [AiStructureEntry {
                proto_hash: 0,
                tech_tier: 1,
                build_line: BuildLineKind::BaseAndTech,
                footprint_w: 2,
                footprint_h: 2,
                cost_credits: 0,
                power_output: 0,
                power_draw: 0,
                prereq_count: 0,
                prereq_hashes: [0; 4],
                produces_categories_mask: 0,
                is_hq: false,
                is_power_plant: false,
                is_refinery: false,
                is_war_factory: false,
                is_radar: false,
                is_tactical_dome: false,
                is_superweapon: false,
                is_late_econ: false,
                is_airfield: false,
                is_naval_yard: false,
                is_barracks: false,
                is_tunnel_hub: false,
                is_strategy_center: false,
                has_anti_armor: false,
                has_anti_low_air: false,
                has_anti_high_air: false,
                has_ciws: false,
                has_stealth_detect: false,
                is_defense: false,
                trait_mask: 0,
            }; 32],
            unit_count: 0,
            units: [AiUnitEntry {
                proto_hash: 0,
                tech_tier: 1,
                domain: NavDomain::Ground,
                altitude_band: AltitudeBand::Surface,
                production_category: ProductionCategory::Infantry,
                armor_class: ArmorClass::InfantryUnarmored,
                cost_credits: 0,
                max_hp: 0,
                speed_cm_per_sec: 0,
                stealth_detect_radius_cm: 0,
                max_range_cm: 0,
                is_mcr: false,
                is_harvester: false,
                is_engineer: false,
                is_commando: false,
                is_disabled_by_subcmd: false,
                producer_hashes: [0; 2],
                prereq_count: 0,
                prereq_hashes: [0; 4],
                trait_mask: 0,
                anti_infantry_score: 0,
                anti_light_score: 0,
                anti_armor_score: 0,
                anti_low_air_score: 0,
                anti_high_air_score: 0,
                anti_structure_score: 0,
                clears_cover: false,
                is_ciws: false,
                is_stealth_unit: false,
                is_detector: false,
                is_artillery_or_siege: false,
                is_fast_recon: false,
            }; 48],
            doctrine_count: 0,
            doctrines: [AiDoctrineEntry {
                proto_hash: 0,
                cost_credits: 0,
            }; 8],
            power_count: 0,
            powers: [AiPowerEntry {
                power_index: 0,
                unlock_xp_cost: 0,
                cooldown_ticks: 0,
                credit_cost: 0,
            }; 6],
            category_cost_bps: [BPS_SCALE; 4],
            structure_cost_bps: BPS_SCALE,
            superweapon_cost_bps: BPS_SCALE,
            global_cost_bps: BPS_SCALE,
        }
    }

    pub fn from_faction_blueprint(
        fb: &FactionBlueprint,
        traits: &TraitRegistry,
        balance: &BalanceMatrix,
        sub_commander_hash: u32,
    ) -> Self {
        let mut cat = Self::new();
        cat.populated = true;

        // Collect all exclusive prototypes in this faction and apply matching sub-commander modifiers
        let mut exclusive_pairs = [(0_u32, 0_u32); 16];
        let mut exclusive_count: u32 = 0;
        let mut disabled_hashes = [0_u32; 16];
        let mut disabled_count: u32 = 0;
        {
            let sc_len = fb.sub_commanders.len() as u32;
            let mut si: u32 = 0;
            while si < sc_len {
                let sc = &fb.sub_commanders[si as usize];
                let sc_hash = prototype_hash_id_from_str(&sc.id);
                if let Some(ref excl_id) = sc.exclusive_prototype
                    && exclusive_count < 16
                {
                    exclusive_pairs[exclusive_count as usize] =
                        (prototype_hash_id_from_str(excl_id), sc_hash);
                    exclusive_count += 1;
                }
                if sub_commander_hash != 0 && sc_hash == sub_commander_hash {
                    cat.global_cost_bps = sc.cost_bps;
                    for (ckey, cval) in &sc.category_modifiers_bps {
                        if let Some(pcat) = ProductionCategory::from_canonical_str(ckey) {
                            cat.category_cost_bps[pcat as usize] = *cval;
                        } else if matches!(ckey.as_str(), "Vehicle" | "Vehicles") {
                            cat.category_cost_bps[ProductionCategory::Vehicles as usize] = *cval;
                        } else if matches!(ckey.as_str(), "Structure" | "Structures") {
                            cat.structure_cost_bps = *cval;
                        } else if matches!(ckey.as_str(), "Superweapon" | "Superweapons") {
                            cat.superweapon_cost_bps = *cval;
                        }
                    }
                    for du in &sc.disabled_units {
                        if disabled_count < 16 {
                            disabled_hashes[disabled_count as usize] =
                                prototype_hash_id_from_str(du);
                            disabled_count += 1;
                        }
                    }
                }
                si += 1;
            }
        }

        // First collect producer -> category mask purely from unit `produced_by` declarations
        let mut prod_cat_pairs: [(u32, u8); 48] = [(0, 0); 48];
        let mut pair_count: u32 = 0;
        for u in fb.units.values() {
            let bit = 1_u8 << (u.production_category as u8);
            let plen = u.produced_by.len() as u32;
            let mut pi: u32 = 0;
            while pi < plen {
                let ph = prototype_hash_id_from_str(&u.produced_by[pi as usize]);
                let mut found = false;
                let mut k: u32 = 0;
                while k < pair_count {
                    if prod_cat_pairs[k as usize].0 == ph {
                        prod_cat_pairs[k as usize].1 |= bit;
                        found = true;
                        break;
                    }
                    k += 1;
                }
                if !found && pair_count < 48 {
                    prod_cat_pairs[pair_count as usize] = (ph, bit);
                    pair_count += 1;
                }
                pi += 1;
            }
        }

        // Populate structures purely from blueprint & traits
        for s in fb.structures.values() {
            if (cat.structure_count as u32) >= AI_MAX_CATALOG_STRUCTURES {
                break;
            }
            let trait_mask = traits.trait_mask_for(s.prototype_hash_id);
            let mut prod_mask: u8 = 0;
            let mut pk: u32 = 0;
            while pk < pair_count {
                if prod_cat_pairs[pk as usize].0 == s.prototype_hash_id {
                    prod_mask = prod_cat_pairs[pk as usize].1;
                    break;
                }
                pk += 1;
            }
            let mut prereq_hashes = [0_u32; 4];
            let plen = (s.prerequisites.len() as u32).min(4);
            let mut pri: u32 = 0;
            while pri < plen {
                prereq_hashes[pri as usize] =
                    prototype_hash_id_from_str(&s.prerequisites[pri as usize]);
                pri += 1;
            }

            let mut has_aa_armor = false;
            let mut has_low_air = false;
            let mut has_high_air = false;
            let mut has_ciws = false;
            let wlen = s.weapons.len() as u32;
            let mut wi: u32 = 0;
            while wi < wlen {
                let w = &s.weapons[wi as usize];
                if w.can_target_ground
                    && balance.base_multiplier_bps(w.damage_type, ArmorClass::HeavyArmor) >= 10_000
                {
                    has_aa_armor = true;
                }
                if w.can_target_low_alt {
                    has_low_air = true;
                }
                if w.can_target_high_alt {
                    has_high_air = true;
                }
                if w.is_ciws {
                    has_ciws = true;
                }
                wi += 1;
            }

            let is_tunnel = (trait_mask & TraitBits::TUNNEL_NETWORK) != 0;
            let is_power_plant = s.power_output > 0 && !s.is_hq;
            let is_barracks = (prod_mask & (1_u8 << (ProductionCategory::Infantry as u8))) != 0;
            let is_airfield = (prod_mask & (1_u8 << (ProductionCategory::Air as u8))) != 0;
            let is_naval_yard = (prod_mask & (1_u8 << (ProductionCategory::Naval as u8))) != 0;
            let is_defense = s.build_line == BuildLineKind::DefensesAndStrategic
                && !s.weapons.is_empty()
                && !s.is_superweapon;
            let is_strategy_center = s.tech_tier >= 3
                && s.build_line == BuildLineKind::BaseAndTech
                && !s.is_hq
                && !is_power_plant
                && !s.is_refinery
                && !s.is_war_factory
                && !s.is_radar
                && !is_airfield
                && !is_naval_yard
                && !s.is_late_econ
                && !s.is_superweapon;

            if s.is_hq {
                cat.hq_proto_hash = s.prototype_hash_id;
            }

            cat.structures[cat.structure_count as usize] = AiStructureEntry {
                proto_hash: s.prototype_hash_id,
                tech_tier: s.tech_tier,
                build_line: s.build_line,
                footprint_w: s.footprint_tiles[0].max(1),
                footprint_h: s.footprint_tiles[1].max(1),
                cost_credits: s.cost_credits,
                power_output: s.power_output,
                power_draw: s.power_draw,
                prereq_count: plen as u8,
                prereq_hashes,
                produces_categories_mask: prod_mask,
                is_hq: s.is_hq,
                is_power_plant,
                is_refinery: s.is_refinery,
                is_war_factory: s.is_war_factory,
                is_radar: s.is_radar,
                is_tactical_dome: s.is_tactical_dome,
                is_superweapon: s.is_superweapon,
                is_late_econ: s.is_late_econ,
                is_airfield,
                is_naval_yard,
                is_barracks,
                is_tunnel_hub: is_tunnel,
                is_strategy_center,
                has_anti_armor: has_aa_armor,
                has_anti_low_air: has_low_air,
                has_anti_high_air: has_high_air,
                has_ciws,
                has_stealth_detect: s.stealth_detect_radius_cm > 0,
                is_defense,
                trait_mask,
            };
            cat.structure_count += 1;
        }

        // Populate units purely from blueprint, weapons, balance matrix & traits
        for u in fb.units.values() {
            if (cat.unit_count as u32) >= AI_MAX_CATALOG_UNITS {
                break;
            }
            let trait_mask = traits.trait_mask_for(u.prototype_hash_id);
            let mut is_disabled = false;
            if let Some(ref req_sc) = u.required_sub_commander
                && prototype_hash_id_from_str(req_sc) != sub_commander_hash
            {
                is_disabled = true;
            }
            let mut ex_i: u32 = 0;
            while ex_i < exclusive_count && !is_disabled {
                let (ex_u, ex_sc) = exclusive_pairs[ex_i as usize];
                if ex_u == u.prototype_hash_id && ex_sc != sub_commander_hash {
                    is_disabled = true;
                }
                ex_i += 1;
            }
            let mut di: u32 = 0;
            while di < disabled_count && !is_disabled {
                if disabled_hashes[di as usize] == u.prototype_hash_id {
                    is_disabled = true;
                }
                di += 1;
            }

            let mut prod_hashes = [0_u32; 2];
            let p_len = (u.produced_by.len() as u32).min(2);
            let mut pi: u32 = 0;
            while pi < p_len {
                prod_hashes[pi as usize] = prototype_hash_id_from_str(&u.produced_by[pi as usize]);
                pi += 1;
            }

            let mut prereq_hashes = [0_u32; 4];
            let pr_len = (u.prerequisites.len() as u32).min(4);
            let mut pri: u32 = 0;
            while pri < pr_len {
                prereq_hashes[pri as usize] =
                    prototype_hash_id_from_str(&u.prerequisites[pri as usize]);
                pri += 1;
            }

            let scores = Self::score_unit_weapons(&u.weapons, balance);
            let is_stealth_unit = (trait_mask & TraitBits::CLOAK_RULE) != 0;
            let is_detector = u.stealth_detect_radius_cm > 0;
            let is_artillery_or_siege = scores.max_range_cm >= 4_500 || scores.clears_cover;
            let is_fast_recon =
                u.speed_cm_per_sec >= 850 && !u.is_harvester && !u.is_mcr && !u.is_engineer;

            if u.is_mcr && cat.mcr_proto_hash == 0 {
                cat.mcr_proto_hash = u.prototype_hash_id;
            }
            if u.production_category == ProductionCategory::Infantry
                && !u.is_commando
                && !u.is_engineer
                && u.tech_tier == 1
                && cat.default_airdrop_infantry_proto == 0
            {
                cat.default_airdrop_infantry_proto = u.prototype_hash_id;
            }

            cat.units[cat.unit_count as usize] = AiUnitEntry {
                proto_hash: u.prototype_hash_id,
                tech_tier: u.tech_tier,
                domain: u.domain,
                altitude_band: u.altitude_band,
                production_category: u.production_category,
                armor_class: u.armor_class,
                cost_credits: u.cost_credits,
                max_hp: u.max_hp,
                speed_cm_per_sec: u.speed_cm_per_sec,
                stealth_detect_radius_cm: u.stealth_detect_radius_cm,
                max_range_cm: scores.max_range_cm,
                is_mcr: u.is_mcr,
                is_harvester: u.is_harvester,
                is_engineer: u.is_engineer,
                is_commando: u.is_commando,
                is_disabled_by_subcmd: is_disabled,
                producer_hashes: prod_hashes,
                prereq_count: pr_len as u8,
                prereq_hashes,
                trait_mask,
                anti_infantry_score: scores.anti_infantry,
                anti_light_score: scores.anti_light,
                anti_armor_score: scores.anti_armor,
                anti_low_air_score: scores.anti_low_air,
                anti_high_air_score: scores.anti_high_air,
                anti_structure_score: scores.anti_structure,
                clears_cover: scores.clears_cover,
                is_ciws: scores.is_ciws,
                is_stealth_unit,
                is_detector,
                is_artillery_or_siege,
                is_fast_recon,
            };
            cat.unit_count += 1;
        }

        // Doctrines
        let d_len = (fb.doctrines.len() as u32).min(AI_MAX_CATALOG_DOCTRINES);
        let mut di: u32 = 0;
        while di < d_len {
            let d = &fb.doctrines[di as usize];
            cat.doctrines[di as usize] = AiDoctrineEntry {
                proto_hash: prototype_hash_id_from_str(&d.id),
                cost_credits: d.cost_credits,
            };
            di += 1;
        }
        cat.doctrine_count = d_len as u8;

        // General powers
        let gp_len = (fb.general_powers.len() as u32).min(AI_MAX_CATALOG_POWERS);
        let mut gi: u32 = 0;
        while gi < gp_len {
            let g = &fb.general_powers[gi as usize];
            cat.powers[gi as usize] = AiPowerEntry {
                power_index: g.power_index,
                unlock_xp_cost: g.unlock_xp_cost,
                cooldown_ticks: g.cooldown_ticks,
                credit_cost: g.credit_cost,
            };
            gi += 1;
        }
        cat.power_count = gp_len as u8;

        cat
    }

    fn score_unit_weapons(weapons: &[WeaponBlueprint], balance: &BalanceMatrix) -> WeaponScoreSet {
        let mut out = WeaponScoreSet::default();
        let wlen = weapons.len() as u32;
        let mut i: u32 = 0;
        while i < wlen {
            let w = &weapons[i as usize];
            let cd = (w.cooldown_ticks as i32).max(1);
            let dps20 = (w.damage_hp * 20) / cd;
            if w.range_cm > out.max_range_cm {
                out.max_range_cm = w.range_cm;
            }
            if w.clears_cover {
                out.clears_cover = true;
            }
            if w.is_ciws {
                out.is_ciws = true;
            }
            if w.can_target_ground {
                let m_inf =
                    balance.base_multiplier_bps(w.damage_type, ArmorClass::InfantryUnarmored);
                let m_lgt =
                    balance.base_multiplier_bps(w.damage_type, ArmorClass::LightVehicleDrone);
                let m_arm = balance.base_multiplier_bps(w.damage_type, ArmorClass::HeavyArmor);
                let m_str =
                    balance.base_multiplier_bps(w.damage_type, ArmorClass::StructureReinforced);
                out.anti_infantry += (dps20 * m_inf) / BPS_SCALE;
                out.anti_light += (dps20 * m_lgt) / BPS_SCALE;
                out.anti_armor += (dps20 * m_arm) / BPS_SCALE;
                out.anti_structure += (dps20 * m_str) / BPS_SCALE;
            }
            if w.can_target_low_alt {
                let m_air =
                    balance.base_multiplier_bps(w.damage_type, ArmorClass::AircraftLightAir);
                out.anti_low_air += (dps20 * m_air) / BPS_SCALE;
            }
            if w.can_target_high_alt {
                let m_air =
                    balance.base_multiplier_bps(w.damage_type, ArmorClass::AircraftLightAir);
                out.anti_high_air += (dps20 * m_air) / BPS_SCALE;
            }
            i += 1;
        }
        out
    }

    pub fn effective_unit_cost(&self, u: &AiUnitEntry) -> i32 {
        if u.cost_credits <= 0 {
            return 0;
        }
        let cat_bps = self.category_cost_bps[u.production_category as usize] as i64;
        let glob_bps = self.global_cost_bps as i64;
        ((((u.cost_credits as i64) * cat_bps) / (BPS_SCALE as i64)) * glob_bps / (BPS_SCALE as i64))
            .max(1) as i32
    }

    pub fn effective_structure_cost(&self, st: &AiStructureEntry) -> i32 {
        if st.cost_credits <= 0 {
            return 0;
        }
        let cat_bps = if st.is_superweapon && self.superweapon_cost_bps != BPS_SCALE {
            self.superweapon_cost_bps
        } else {
            self.structure_cost_bps
        } as i64;
        let glob_bps = self.global_cost_bps as i64;
        ((((st.cost_credits as i64) * cat_bps) / (BPS_SCALE as i64)) * glob_bps
            / (BPS_SCALE as i64))
            .max(1) as i32
    }

    pub fn find_structure(&self, proto_hash: u32) -> Option<&AiStructureEntry> {
        let mut i: u32 = 0;
        while i < (self.structure_count as u32) {
            if self.structures[i as usize].proto_hash == proto_hash {
                return Some(&self.structures[i as usize]);
            }
            i += 1;
        }
        None
    }

    pub fn find_unit(&self, proto_hash: u32) -> Option<&AiUnitEntry> {
        let mut i: u32 = 0;
        while i < (self.unit_count as u32) {
            if self.units[i as usize].proto_hash == proto_hash {
                return Some(&self.units[i as usize]);
            }
            i += 1;
        }
        None
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u8(u8::from(self.populated));
        h.write_u32_le(self.hq_proto_hash);
        h.write_u32_le(self.mcr_proto_hash);
        h.write_u32_le(self.default_airdrop_infantry_proto);
        h.write_u8(self.structure_count);
        let mut si: u32 = 0;
        while si < (self.structure_count as u32) {
            let s = &self.structures[si as usize];
            h.write_u32_le(s.proto_hash);
            h.write_u8(s.tech_tier);
            h.write_i32_le(s.cost_credits);
            h.write_u64_le(s.trait_mask);
            si += 1;
        }
        h.write_u8(self.unit_count);
        let mut ui: u32 = 0;
        while ui < (self.unit_count as u32) {
            let u = &self.units[ui as usize];
            h.write_u32_le(u.proto_hash);
            h.write_i32_le(u.cost_credits);
            h.write_u8(u8::from(u.is_disabled_by_subcmd));
            h.write_u64_le(u.trait_mask);
            ui += 1;
        }
        h.write_u8(self.doctrine_count);
        h.write_u8(self.power_count);
        h.write_i32_le(self.category_cost_bps[0]);
        h.write_i32_le(self.category_cost_bps[1]);
        h.write_i32_le(self.category_cost_bps[2]);
        h.write_i32_le(self.category_cost_bps[3]);
        h.write_i32_le(self.structure_cost_bps);
        h.write_i32_le(self.superweapon_cost_bps);
        h.write_i32_le(self.global_cost_bps);
    }
}

impl SnapshotSerialize for AiCatalog {
    fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_bool(self.populated)?;
        w.write_u32_le(self.hq_proto_hash)?;
        w.write_u32_le(self.mcr_proto_hash)?;
        w.write_u32_le(self.default_airdrop_infantry_proto)?;
        w.write_u8(self.structure_count)?;
        let mut si: u32 = 0;
        while si < (self.structure_count as u32) {
            let s = &self.structures[si as usize];
            w.write_u32_le(s.proto_hash)?;
            w.write_u8(s.tech_tier)?;
            w.write_u8(s.build_line as u8)?;
            w.write_u8(s.footprint_w)?;
            w.write_u8(s.footprint_h)?;
            w.write_i32_le(s.cost_credits)?;
            w.write_i32_le(s.power_output)?;
            w.write_i32_le(s.power_draw)?;
            w.write_u8(s.prereq_count)?;
            let mut p: u32 = 0;
            while p < 4 {
                w.write_u32_le(s.prereq_hashes[p as usize])?;
                p += 1;
            }
            w.write_u8(s.produces_categories_mask)?;
            w.write_bool(s.is_hq)?;
            w.write_bool(s.is_power_plant)?;
            w.write_bool(s.is_refinery)?;
            w.write_bool(s.is_war_factory)?;
            w.write_bool(s.is_radar)?;
            w.write_bool(s.is_tactical_dome)?;
            w.write_bool(s.is_superweapon)?;
            w.write_bool(s.is_late_econ)?;
            w.write_bool(s.is_airfield)?;
            w.write_bool(s.is_naval_yard)?;
            w.write_bool(s.is_barracks)?;
            w.write_bool(s.is_tunnel_hub)?;
            w.write_bool(s.is_strategy_center)?;
            w.write_bool(s.has_anti_armor)?;
            w.write_bool(s.has_anti_low_air)?;
            w.write_bool(s.has_anti_high_air)?;
            w.write_bool(s.has_ciws)?;
            w.write_bool(s.has_stealth_detect)?;
            w.write_bool(s.is_defense)?;
            w.write_u64_le(s.trait_mask)?;
            si += 1;
        }
        w.write_u8(self.unit_count)?;
        let mut ui: u32 = 0;
        while ui < (self.unit_count as u32) {
            let u = &self.units[ui as usize];
            w.write_u32_le(u.proto_hash)?;
            w.write_u8(u.tech_tier)?;
            w.write_u8(u.domain as u8)?;
            w.write_u8(u.altitude_band as u8)?;
            w.write_u8(u.production_category as u8)?;
            w.write_u8(u.armor_class as u8)?;
            w.write_i32_le(u.cost_credits)?;
            w.write_i32_le(u.max_hp)?;
            w.write_i32_le(u.speed_cm_per_sec)?;
            w.write_i32_le(u.stealth_detect_radius_cm)?;
            w.write_i32_le(u.max_range_cm)?;
            w.write_bool(u.is_mcr)?;
            w.write_bool(u.is_harvester)?;
            w.write_bool(u.is_engineer)?;
            w.write_bool(u.is_commando)?;
            w.write_bool(u.is_disabled_by_subcmd)?;
            w.write_u32_le(u.producer_hashes[0])?;
            w.write_u32_le(u.producer_hashes[1])?;
            w.write_u8(u.prereq_count)?;
            let mut p: u32 = 0;
            while p < 4 {
                w.write_u32_le(u.prereq_hashes[p as usize])?;
                p += 1;
            }
            w.write_u64_le(u.trait_mask)?;
            w.write_i32_le(u.anti_infantry_score)?;
            w.write_i32_le(u.anti_light_score)?;
            w.write_i32_le(u.anti_armor_score)?;
            w.write_i32_le(u.anti_low_air_score)?;
            w.write_i32_le(u.anti_high_air_score)?;
            w.write_i32_le(u.anti_structure_score)?;
            w.write_bool(u.clears_cover)?;
            w.write_bool(u.is_ciws)?;
            w.write_bool(u.is_stealth_unit)?;
            w.write_bool(u.is_detector)?;
            w.write_bool(u.is_artillery_or_siege)?;
            w.write_bool(u.is_fast_recon)?;
            ui += 1;
        }
        w.write_u8(self.doctrine_count)?;
        let mut di: u32 = 0;
        while di < (self.doctrine_count as u32) {
            w.write_u32_le(self.doctrines[di as usize].proto_hash)?;
            w.write_i32_le(self.doctrines[di as usize].cost_credits)?;
            di += 1;
        }
        w.write_u8(self.power_count)?;
        let mut gi: u32 = 0;
        while gi < (self.power_count as u32) {
            let g = &self.powers[gi as usize];
            w.write_u8(g.power_index)?;
            w.write_u8(g.unlock_xp_cost)?;
            w.write_u16_le(g.cooldown_ticks)?;
            w.write_i32_le(g.credit_cost)?;
            gi += 1;
        }
        let mut ci: u32 = 0;
        while ci < 4 {
            w.write_i32_le(self.category_cost_bps[ci as usize])?;
            ci += 1;
        }
        w.write_i32_le(self.structure_cost_bps)?;
        w.write_i32_le(self.superweapon_cost_bps)?;
        w.write_i32_le(self.global_cost_bps)?;
        Ok(())
    }

    fn read_from_snapshot(r: &mut SnapshotReader<'_>) -> Result<Self, SnapshotError> {
        let mut cat = Self::new();
        cat.populated = r.read_bool()?;
        cat.hq_proto_hash = r.read_u32_le()?;
        cat.mcr_proto_hash = r.read_u32_le()?;
        cat.default_airdrop_infantry_proto = r.read_u32_le()?;
        cat.structure_count = r.read_u8()?;
        if (cat.structure_count as u32) > AI_MAX_CATALOG_STRUCTURES {
            return Err(SnapshotError::InvalidData);
        }
        let mut si: u32 = 0;
        while si < (cat.structure_count as u32) {
            let proto_hash = r.read_u32_le()?;
            let tech_tier = r.read_u8()?;
            let bl_raw = r.read_u8()?;
            let build_line = if bl_raw == 0 {
                BuildLineKind::BaseAndTech
            } else {
                BuildLineKind::DefensesAndStrategic
            };
            let footprint_w = r.read_u8()?;
            let footprint_h = r.read_u8()?;
            let cost_credits = r.read_i32_le()?;
            let power_output = r.read_i32_le()?;
            let power_draw = r.read_i32_le()?;
            let prereq_count = r.read_u8()?;
            let mut prereq_hashes = [0_u32; 4];
            let mut p: u32 = 0;
            while p < 4 {
                prereq_hashes[p as usize] = r.read_u32_le()?;
                p += 1;
            }
            cat.structures[si as usize] = AiStructureEntry {
                proto_hash,
                tech_tier,
                build_line,
                footprint_w,
                footprint_h,
                cost_credits,
                power_output,
                power_draw,
                prereq_count,
                prereq_hashes,
                produces_categories_mask: r.read_u8()?,
                is_hq: r.read_bool()?,
                is_power_plant: r.read_bool()?,
                is_refinery: r.read_bool()?,
                is_war_factory: r.read_bool()?,
                is_radar: r.read_bool()?,
                is_tactical_dome: r.read_bool()?,
                is_superweapon: r.read_bool()?,
                is_late_econ: r.read_bool()?,
                is_airfield: r.read_bool()?,
                is_naval_yard: r.read_bool()?,
                is_barracks: r.read_bool()?,
                is_tunnel_hub: r.read_bool()?,
                is_strategy_center: r.read_bool()?,
                has_anti_armor: r.read_bool()?,
                has_anti_low_air: r.read_bool()?,
                has_anti_high_air: r.read_bool()?,
                has_ciws: r.read_bool()?,
                has_stealth_detect: r.read_bool()?,
                is_defense: r.read_bool()?,
                trait_mask: r.read_u64_le()?,
            };
            si += 1;
        }
        cat.unit_count = r.read_u8()?;
        if (cat.unit_count as u32) > AI_MAX_CATALOG_UNITS {
            return Err(SnapshotError::InvalidData);
        }
        let mut ui: u32 = 0;
        while ui < (cat.unit_count as u32) {
            let proto_hash = r.read_u32_le()?;
            let tech_tier = r.read_u8()?;
            let domain = NavDomain::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
            let altitude_band = match r.read_u8()? {
                0 => AltitudeBand::Surface,
                1 => AltitudeBand::LowAlt,
                2 => AltitudeBand::HighAlt,
                _ => return Err(SnapshotError::InvalidData),
            };
            let production_category =
                ProductionCategory::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
            let armor_class =
                ArmorClass::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
            let cost_credits = r.read_i32_le()?;
            let max_hp = r.read_i32_le()?;
            let speed_cm_per_sec = r.read_i32_le()?;
            let stealth_detect_radius_cm = r.read_i32_le()?;
            let max_range_cm = r.read_i32_le()?;
            let is_mcr = r.read_bool()?;
            let is_harvester = r.read_bool()?;
            let is_engineer = r.read_bool()?;
            let is_commando = r.read_bool()?;
            let is_disabled_by_subcmd = r.read_bool()?;
            let producer_hashes = [r.read_u32_le()?, r.read_u32_le()?];
            let prereq_count = r.read_u8()?;
            let mut prereq_hashes = [0_u32; 4];
            let mut p: u32 = 0;
            while p < 4 {
                prereq_hashes[p as usize] = r.read_u32_le()?;
                p += 1;
            }
            cat.units[ui as usize] = AiUnitEntry {
                proto_hash,
                tech_tier,
                domain,
                altitude_band,
                production_category,
                armor_class,
                cost_credits,
                max_hp,
                speed_cm_per_sec,
                stealth_detect_radius_cm,
                max_range_cm,
                is_mcr,
                is_harvester,
                is_engineer,
                is_commando,
                is_disabled_by_subcmd,
                producer_hashes,
                prereq_count,
                prereq_hashes,
                trait_mask: r.read_u64_le()?,
                anti_infantry_score: r.read_i32_le()?,
                anti_light_score: r.read_i32_le()?,
                anti_armor_score: r.read_i32_le()?,
                anti_low_air_score: r.read_i32_le()?,
                anti_high_air_score: r.read_i32_le()?,
                anti_structure_score: r.read_i32_le()?,
                clears_cover: r.read_bool()?,
                is_ciws: r.read_bool()?,
                is_stealth_unit: r.read_bool()?,
                is_detector: r.read_bool()?,
                is_artillery_or_siege: r.read_bool()?,
                is_fast_recon: r.read_bool()?,
            };
            ui += 1;
        }
        cat.doctrine_count = r.read_u8()?;
        if (cat.doctrine_count as u32) > AI_MAX_CATALOG_DOCTRINES {
            return Err(SnapshotError::InvalidData);
        }
        let mut di: u32 = 0;
        while di < (cat.doctrine_count as u32) {
            cat.doctrines[di as usize] = AiDoctrineEntry {
                proto_hash: r.read_u32_le()?,
                cost_credits: r.read_i32_le()?,
            };
            di += 1;
        }
        cat.power_count = r.read_u8()?;
        if (cat.power_count as u32) > AI_MAX_CATALOG_POWERS {
            return Err(SnapshotError::InvalidData);
        }
        let mut gi: u32 = 0;
        while gi < (cat.power_count as u32) {
            cat.powers[gi as usize] = AiPowerEntry {
                power_index: r.read_u8()?,
                unlock_xp_cost: r.read_u8()?,
                cooldown_ticks: r.read_u16_le()?,
                credit_cost: r.read_i32_le()?,
            };
            gi += 1;
        }
        let mut ci: u32 = 0;
        while ci < 4 {
            cat.category_cost_bps[ci as usize] = r.read_i32_le()?;
            ci += 1;
        }
        cat.structure_cost_bps = r.read_i32_le()?;
        cat.superweapon_cost_bps = r.read_i32_le()?;
        cat.global_cost_bps = r.read_i32_le()?;
        Ok(cat)
    }
}

#[derive(Copy, Clone, Debug, Default)]
struct WeaponScoreSet {
    anti_infantry: i32,
    anti_light: i32,
    anti_armor: i32,
    anti_low_air: i32,
    anti_high_air: i32,
    anti_structure: i32,
    max_range_cm: i32,
    clears_cover: bool,
    is_ciws: bool,
}

#[derive(Copy, Clone, Debug)]
struct PlayerOwnedSummary {
    home_x_cm: i32,
    home_y_cm: i32,
    has_hq: bool,
    mcr_entity_id: u32,
    completed_struct_hashes: [u32; 48],
    completed_struct_count: u8,
    completed_struct_counts: [u8; 32],
    refinery_count: u8,
    power_plant_count: u8,
    war_factory_count: u8,
    barracks_count: u8,
    radar_count: u8,
    airfield_count: u8,
    naval_yard_count: u8,
    strategy_center_count: u8,
    late_econ_count: u8,
    superweapon_count: u8,
    defense_count: u8,
    tunnel_hub_count: u8,
    harvester_count: u8,
    combat_unit_count: u16,
    scout_unit_count: u8,
    unit_proto_counts: [u16; 48],
    nearest_enemy_near_base_id: u32,
    nearest_enemy_near_base_x: i32,
    nearest_enemy_near_base_y: i32,
    nearest_visible_enemy_id: u32,
    nearest_visible_enemy_x: i32,
    nearest_visible_enemy_y: i32,
}

impl Default for PlayerOwnedSummary {
    fn default() -> Self {
        Self {
            home_x_cm: 0,
            home_y_cm: 0,
            has_hq: false,
            mcr_entity_id: INVALID_ENTITY_ID,
            completed_struct_hashes: [0; 48],
            completed_struct_count: 0,
            completed_struct_counts: [0; 32],
            refinery_count: 0,
            power_plant_count: 0,
            war_factory_count: 0,
            barracks_count: 0,
            radar_count: 0,
            airfield_count: 0,
            naval_yard_count: 0,
            strategy_center_count: 0,
            late_econ_count: 0,
            superweapon_count: 0,
            defense_count: 0,
            tunnel_hub_count: 0,
            harvester_count: 0,
            combat_unit_count: 0,
            scout_unit_count: 0,
            unit_proto_counts: [0; 48],
            nearest_enemy_near_base_id: INVALID_ENTITY_ID,
            nearest_enemy_near_base_x: 0,
            nearest_enemy_near_base_y: 0,
            nearest_visible_enemy_id: INVALID_ENTITY_ID,
            nearest_visible_enemy_x: 0,
            nearest_visible_enemy_y: 0,
        }
    }
}

/// Complete `4`-Layer Adaptive AI state for `1` player slot (`0` heap allocations during `step_tick`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AiCommander4Layer {
    pub enabled: bool,
    pub player_slot: u8,
    pub config: AiPlayerConfig,
    pub catalog: AiCatalog,
    pub influence: AiInfluenceMap,
    pub telemetry: CounterTelemetry30s,
    pub wave_counter: u32,
    pub scout_entity_id: u32,
    pub committed_frontier_cidx: u16,
    pub emcon_cooldown_ticks: u16,
    pub tunnel_attempt_cooldown: u16,
    pub last_attack_wave_tick: u32,
    pub commands_emitted_total: u32,
}

impl Default for AiCommander4Layer {
    fn default() -> Self {
        Self::new(0)
    }
}

impl AiCommander4Layer {
    pub fn new(player_slot: u8) -> Self {
        Self {
            enabled: false,
            player_slot,
            config: AiPlayerConfig::default(),
            catalog: AiCatalog::new(),
            influence: AiInfluenceMap::default(),
            telemetry: CounterTelemetry30s::new(),
            wave_counter: 0,
            scout_entity_id: INVALID_ENTITY_ID,
            committed_frontier_cidx: u16::MAX,
            emcon_cooldown_ticks: 0,
            tunnel_attempt_cooldown: 0,
            last_attack_wave_tick: 0,
            commands_emitted_total: 0,
        }
    }

    pub fn configure(
        &mut self,
        player_slot: u8,
        config: AiPlayerConfig,
        catalog: AiCatalog,
        terrain: &TerrainGrid,
    ) {
        self.enabled = true;
        self.player_slot = player_slot;
        self.config = config;
        self.catalog = catalog;
        self.influence = AiInfluenceMap::new(terrain.width(), terrain.height());
        self.influence.sync_dimensions_from_terrain(terrain);
        self.telemetry = CounterTelemetry30s::new();
        self.wave_counter = 0;
        self.scout_entity_id = INVALID_ENTITY_ID;
        self.committed_frontier_cidx = u16::MAX;
        self.emcon_cooldown_ticks = 0;
        self.tunnel_attempt_cooldown = 0;
        self.last_attack_wave_tick = 0;
        self.commands_emitted_total = 0;
    }

    /// Evaluates AI decision layers on **Slot-Staggered AI Cadence** (`((tick as u64) + (slot as u64)).is_multiple_of(cadence)`
    /// with `cadence >= 8`), pushing valid `LockstepCommandView` commands into `cmd_buf` (`0` heap allocations).
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_tick(
        &mut self,
        current_tick: u32,
        terrain: &TerrainGrid,
        sensors: &SensorGrid4Hz,
        ghost_map: &PerPlayerGhostMap,
        economy: &EconomyProductionSystem,
        entities: &SparseSet<EntityState>,
        ballistics: &BallisticsArena384,
        airfields: &AirfieldFsmArena,
        balance: &BalanceMatrix,
        sockets: &SocketTables,
        power_cooldown_ticks: &[u16; 6],
        cmd_buf: &mut FixedAiCommandBuffer,
    ) {
        cmd_buf.clear();
        if !self.enabled || !self.catalog.populated || (self.player_slot as u32) >= MAX_PLAYERS {
            return;
        }
        let ps = &economy.players[self.player_slot as usize];
        if !ps.active || ps.eliminated {
            return;
        }

        self.emcon_cooldown_ticks = self.emcon_cooldown_ticks.saturating_sub(1);
        self.tunnel_attempt_cooldown = self.tunnel_attempt_cooldown.saturating_sub(1);

        let slot64 = self.player_slot as u64;
        let tick64 = current_tick as u64;

        // Telemetry & Influence Map update (cadence = 20 >= 8)
        let telemetry_due = (tick64 + slot64).is_multiple_of(20);
        let macro_cadence = self
            .config
            .difficulty
            .macro_cadence_ticks()
            .max(AI_MIN_CADENCE_TICKS);
        let prod_cadence = self
            .config
            .difficulty
            .production_cadence_ticks()
            .max(AI_MIN_CADENCE_TICKS);
        let tact_cadence = self
            .config
            .difficulty
            .tactical_cadence_ticks()
            .max(AI_MIN_CADENCE_TICKS);

        let macro_due = (tick64 + slot64).is_multiple_of(macro_cadence);
        let prod_due = (tick64 + slot64).is_multiple_of(prod_cadence);
        let tact_due = (tick64 + slot64).is_multiple_of(tact_cadence);

        if telemetry_due {
            self.influence.update_from_world(
                self.player_slot,
                ps.team_id,
                current_tick,
                terrain,
                sensors,
                ghost_map,
                entities,
            );
            self.telemetry.observe_visible_enemies(
                self.player_slot,
                ps.team_id,
                current_tick,
                sensors,
                entities,
            );
        }

        if !macro_due && !prod_due && !tact_due {
            return;
        }

        let summary = self.collect_owned_summary(ps.team_id, sensors, entities, economy);
        let turn_id = current_tick / 2;

        if macro_due {
            self.run_layer1_macro(
                turn_id,
                current_tick,
                &summary,
                terrain,
                sensors,
                economy,
                entities,
                cmd_buf,
            );
        }
        if prod_due {
            self.run_layer2_production(turn_id, &summary, economy, entities, cmd_buf);
        }
        if tact_due {
            self.run_layer3_combined_arms(
                turn_id,
                current_tick,
                &summary,
                terrain,
                sensors,
                ghost_map,
                economy,
                entities,
                airfields,
                sockets,
                cmd_buf,
            );
            self.run_layer4_micro_and_powers(
                turn_id,
                &summary,
                terrain,
                sensors,
                ghost_map,
                economy,
                entities,
                ballistics,
                balance,
                power_cooldown_ticks,
                cmd_buf,
            );
        }

        self.commands_emitted_total = self
            .commands_emitted_total
            .saturating_add(cmd_buf.len() as u32);
    }

    fn collect_owned_summary(
        &self,
        team_id: u8,
        sensors: &SensorGrid4Hz,
        entities: &SparseSet<EntityState>,
        economy: &EconomyProductionSystem,
    ) -> PlayerOwnedSummary {
        let mut s = PlayerOwnedSummary {
            mcr_entity_id: INVALID_ENTITY_ID,
            nearest_enemy_near_base_id: INVALID_ENTITY_ID,
            nearest_visible_enemy_id: INVALID_ENTITY_ID,
            ..PlayerOwnedSummary::default()
        };

        let slice = entities.as_slice();
        let len = slice.len() as u32;
        let mut hq_found = false;
        let mut sum_x: i64 = 0;
        let mut sum_y: i64 = 0;
        let mut own_struct_n: i64 = 0;

        let mut i: u32 = 0;
        while i < len {
            let e = &slice[i as usize];
            if e.hp_current <= 0 {
                i += 1;
                continue;
            }
            if e.owner_slot == self.player_slot {
                if e.kind == EntityKind::Structure {
                    if e.is_hq_structure && e.is_completed_structure() {
                        s.home_x_cm = e.pos_x_cm;
                        s.home_y_cm = e.pos_y_cm;
                        s.has_hq = true;
                        hq_found = true;
                    }
                    sum_x += e.pos_x_cm as i64;
                    sum_y += e.pos_y_cm as i64;
                    own_struct_n += 1;

                    if e.is_completed_structure() && (s.completed_struct_count as u32) < 48 {
                        s.completed_struct_hashes[s.completed_struct_count as usize] =
                            e.prototype_hash_id;
                        s.completed_struct_count += 1;
                    }
                    self.increment_structure_role_count(&mut s, e.prototype_hash_id);
                } else if e.kind == EntityKind::Unit {
                    if e.is_mcr_unit && s.mcr_entity_id == INVALID_ENTITY_ID {
                        s.mcr_entity_id = e.entity_id;
                    }
                    if !hq_found && own_struct_n == 0 {
                        s.home_x_cm = e.pos_x_cm;
                        s.home_y_cm = e.pos_y_cm;
                    }
                    if e.is_harvester {
                        s.harvester_count = s.harvester_count.saturating_add(1);
                    } else if !e.is_mcr_unit && !e.is_engineer {
                        s.combat_unit_count = s.combat_unit_count.saturating_add(1);
                        if let Some(uidx) = self.catalog_unit_index(e.prototype_hash_id) {
                            s.unit_proto_counts[uidx as usize] =
                                s.unit_proto_counts[uidx as usize].saturating_add(1);
                            if self.catalog.units[uidx as usize].is_fast_recon {
                                s.scout_unit_count = s.scout_unit_count.saturating_add(1);
                            }
                        }
                    }
                }
            }
            i += 1;
        }

        if !hq_found && own_struct_n > 0 {
            s.home_x_cm = (sum_x / own_struct_n) as i32;
            s.home_y_cm = (sum_y / own_struct_n) as i32;
        }

        // Count queued harvesters & units so AI doesn't over-queue
        let mut q: u32 = 0;
        while q < economy.producer_queue_count {
            let pq = &economy.producer_queues[q as usize];
            if pq.active && pq.owner_slot == self.player_slot {
                let mut k: u32 = 0;
                while k < (pq.queue_len as u32) {
                    let ph = pq.items[k as usize].unit_proto_hash;
                    if let Some(uidx) = self.catalog_unit_index(ph) {
                        if self.catalog.units[uidx as usize].is_harvester {
                            s.harvester_count = s.harvester_count.saturating_add(1);
                        }
                        s.unit_proto_counts[uidx as usize] =
                            s.unit_proto_counts[uidx as usize].saturating_add(1);
                    }
                    k += 1;
                }
            }
            q += 1;
        }

        // Find nearest visible enemy (strictly respecting `SensorGrid4Hz`!)
        let mut best_dist_sq: i64 = i64::MAX;
        let mut best_base_threat_sq: i64 = 3_600_i64 * 3_600_i64;
        let mut j: u32 = 0;
        while j < len {
            let e = &slice[j as usize];
            if e.hp_current > 0
                && e.owner_slot != NEUTRAL_OWNER_SLOT
                && e.owner_slot != self.player_slot
                && e.team_id != team_id
                && (e.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) == 0
                && sensors.is_entity_visible_visual_or_radar(self.player_slot, e.entity_id)
            {
                let dx = (e.pos_x_cm - s.home_x_cm) as i64;
                let dy = (e.pos_y_cm - s.home_y_cm) as i64;
                let dsq = dx * dx + dy * dy;
                if dsq < best_dist_sq {
                    best_dist_sq = dsq;
                    s.nearest_visible_enemy_id = e.entity_id;
                    s.nearest_visible_enemy_x = e.pos_x_cm;
                    s.nearest_visible_enemy_y = e.pos_y_cm;
                }
                if e.kind == EntityKind::Unit && dsq < best_base_threat_sq {
                    best_base_threat_sq = dsq;
                    s.nearest_enemy_near_base_id = e.entity_id;
                    s.nearest_enemy_near_base_x = e.pos_x_cm;
                    s.nearest_enemy_near_base_y = e.pos_y_cm;
                }
            }
            j += 1;
        }

        s
    }

    fn increment_structure_role_count(&self, s: &mut PlayerOwnedSummary, proto_hash: u32) {
        let mut i: u32 = 0;
        while i < (self.catalog.structure_count as u32) {
            let st = &self.catalog.structures[i as usize];
            if st.proto_hash == proto_hash {
                s.completed_struct_counts[i as usize] =
                    s.completed_struct_counts[i as usize].saturating_add(1);
                if st.is_power_plant {
                    s.power_plant_count = s.power_plant_count.saturating_add(1);
                }
                if st.is_refinery {
                    s.refinery_count = s.refinery_count.saturating_add(1);
                }
                if st.is_war_factory {
                    s.war_factory_count = s.war_factory_count.saturating_add(1);
                }
                if st.is_barracks {
                    s.barracks_count = s.barracks_count.saturating_add(1);
                }
                if st.is_radar {
                    s.radar_count = s.radar_count.saturating_add(1);
                }
                if st.is_airfield {
                    s.airfield_count = s.airfield_count.saturating_add(1);
                }
                if st.is_naval_yard {
                    s.naval_yard_count = s.naval_yard_count.saturating_add(1);
                }
                if st.is_strategy_center {
                    s.strategy_center_count = s.strategy_center_count.saturating_add(1);
                }
                if st.is_late_econ {
                    s.late_econ_count = s.late_econ_count.saturating_add(1);
                }
                if st.is_superweapon {
                    s.superweapon_count = s.superweapon_count.saturating_add(1);
                }
                if st.is_defense {
                    s.defense_count = s.defense_count.saturating_add(1);
                }
                if st.is_tunnel_hub {
                    s.tunnel_hub_count = s.tunnel_hub_count.saturating_add(1);
                }
                break;
            }
            i += 1;
        }
    }

    fn catalog_unit_index(&self, proto_hash: u32) -> Option<u32> {
        let mut i: u32 = 0;
        while i < (self.catalog.unit_count as u32) {
            if self.catalog.units[i as usize].proto_hash == proto_hash {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn are_prereqs_met(
        &self,
        prereqs: &[u32; 4],
        prereq_count: u8,
        summary: &PlayerOwnedSummary,
        researched_doctrine_id: u32,
    ) -> bool {
        let mut p: u32 = 0;
        while p < (prereq_count as u32) && p < 4 {
            let req = prereqs[p as usize];
            if req != 0 && req != researched_doctrine_id {
                let mut found = false;
                let mut k: u32 = 0;
                while k < (summary.completed_struct_count as u32) {
                    if summary.completed_struct_hashes[k as usize] == req {
                        found = true;
                        break;
                    }
                    k += 1;
                }
                if !found {
                    return false;
                }
            }
            p += 1;
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn run_layer1_macro(
        &mut self,
        turn_id: u32,
        current_tick: u32,
        summary: &PlayerOwnedSummary,
        terrain: &TerrainGrid,
        sensors: &SensorGrid4Hz,
        economy: &EconomyProductionSystem,
        entities: &SparseSet<EntityState>,
        cmd_buf: &mut FixedAiCommandBuffer,
    ) {
        let ps = &economy.players[self.player_slot as usize];

        // 1. Deploy MCR if we have no HQ
        if !summary.has_hq && summary.mcr_entity_id != INVALID_ENTITY_ID {
            let _ = cmd_buf.push_command(
                CommandHeader {
                    turn_id,
                    player_slot: self.player_slot,
                    opcode: CommandOpcode::DeployOrPackMcr,
                    primary_id: summary.mcr_entity_id,
                    ..CommandHeader::default()
                },
                &[],
            );
            return;
        }

        // 2. Overcharge safety management (`2`-tier power grid safety)
        if ps.power_tier != PowerGridTier::Normal && !ps.scaffolds[0].active {
            // Try toggling Overcharge on a healthy power plant if low on credits
            if let Some(pp_id) = self.find_power_plant_for_overcharge(entities, true) {
                let _ = cmd_buf.push_command(
                    CommandHeader {
                        turn_id,
                        player_slot: self.player_slot,
                        opcode: CommandOpcode::ToggleOvercharge,
                        primary_id: pp_id,
                        ..CommandHeader::default()
                    },
                    &[],
                );
            }
        } else if ps.power_produced - ps.power_consumed > 45
            && let Some(pp_id) = self.find_power_plant_for_overcharge(entities, false)
        {
            let _ = cmd_buf.push_command(
                CommandHeader {
                    turn_id,
                    player_slot: self.player_slot,
                    opcode: CommandOpcode::ToggleOvercharge,
                    primary_id: pp_id,
                    ..CommandHeader::default()
                },
                &[],
            );
        }

        // 3. Base & Tech scaffold line (`scaffolds[0]`)
        if !ps.scaffolds[0].active
            && let Some(st) =
                self.pick_next_base_structure(summary, ps, current_tick, economy, entities)
        {
            let eff_cost = self.catalog.effective_structure_cost(&st);
            let down_payment = (((eff_cost as i64) * 1_500) / (BPS_SCALE as i64)).max(1) as i32;
            if ps.credits >= down_payment
                && let Some((tx0, ty0)) =
                    self.find_structure_build_tile(st, summary, terrain, economy, entities, false)
            {
                let _ = cmd_buf.push_command(
                    CommandHeader {
                        turn_id,
                        player_slot: self.player_slot,
                        opcode: CommandOpcode::PlaceScaffold,
                        primary_id: st.proto_hash,
                        target_x_cm: (tx0 as i32) * TILE_SIZE_CM,
                        target_y_cm: (ty0 as i32) * TILE_SIZE_CM,
                        ..CommandHeader::default()
                    },
                    &[],
                );
            }
        }

        // 4. Defenses & Strategic scaffold line (`scaffolds[1]`)
        if !ps.scaffolds[1].active
            && summary.refinery_count >= 1
            && let Some(st) = self.pick_next_defense_structure(summary, ps, economy)
        {
            let eff_cost = self.catalog.effective_structure_cost(&st);
            let down_payment = (((eff_cost as i64) * 1_500) / (BPS_SCALE as i64)).max(1) as i32;
            if ps.credits >= down_payment + 300
                && let Some((tx0, ty0)) =
                    self.find_structure_build_tile(st, summary, terrain, economy, entities, true)
            {
                let _ = cmd_buf.push_command(
                    CommandHeader {
                        turn_id,
                        player_slot: self.player_slot,
                        opcode: CommandOpcode::PlaceScaffold,
                        primary_id: st.proto_hash,
                        target_x_cm: (tx0 as i32) * TILE_SIZE_CM,
                        target_y_cm: (ty0 as i32) * TILE_SIZE_CM,
                        ..CommandHeader::default()
                    },
                    &[],
                );
            }
        }

        // 5. Harvester saturation (`2` per Refinery, capped by active supply nodes)
        let active_nodes = self.count_visible_supply_nodes(sensors, entities, summary);
        let desired_harvesters = ((summary.refinery_count as u32) * 2)
            .min(active_nodes.max(1) * 2)
            .min(6);
        if (summary.harvester_count as u32) < desired_harvesters
            && ps.credits >= 800
            && let Some(harv_u) =
                self.find_eligible_harvester(summary, ps.researched_doctrine_id, economy)
        {
            let _ = cmd_buf.push_command(
                CommandHeader {
                    turn_id,
                    player_slot: self.player_slot,
                    opcode: CommandOpcode::EnqueueOrCancelUnit,
                    primary_id: harv_u.proto_hash,
                    ..CommandHeader::default()
                },
                &[],
            );
        }

        // 6. Doctrine research when T3 Strategy Center is ready and credits are healthy
        if ps.researched_doctrine_id == 0
            && ps.doctrine_in_progress_id == 0
            && self.catalog.doctrine_count > 0
            && ps.credits >= 600
            && summary.strategy_center_count > 0
        {
            let doc_idx = (self.config.personality as u32) % (self.catalog.doctrine_count as u32);
            let doc = self.catalog.doctrines[doc_idx as usize];
            if doc.proto_hash != 0 {
                let _ = cmd_buf.push_command(
                    CommandHeader {
                        turn_id,
                        player_slot: self.player_slot,
                        opcode: CommandOpcode::ResearchDoctrine,
                        primary_id: doc.proto_hash,
                        ..CommandHeader::default()
                    },
                    &[],
                );
            }
        }

        // 7. Building upgrades on vital structures once economy is flowing
        if ps.credits >= 1_500 && summary.combat_unit_count >= 3 {
            self.try_buy_building_upgrade(turn_id, entities, economy, cmd_buf);
        }

        // 8. Replacement MCR if HQ was lost and War Factory survives
        if !summary.has_hq
            && summary.mcr_entity_id == INVALID_ENTITY_ID
            && summary.war_factory_count > 0
            && self.catalog.mcr_proto_hash != 0
            && ps.credits >= 2_500
        {
            let _ = cmd_buf.push_command(
                CommandHeader {
                    turn_id,
                    player_slot: self.player_slot,
                    opcode: CommandOpcode::EnqueueOrCancelUnit,
                    primary_id: self.catalog.mcr_proto_hash,
                    ..CommandHeader::default()
                },
                &[],
            );
        }
    }

    fn find_power_plant_for_overcharge(
        &self,
        entities: &SparseSet<EntityState>,
        turn_on: bool,
    ) -> Option<u32> {
        let slice = entities.as_slice();
        let len = slice.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let e = &slice[i as usize];
            if e.owner_slot == self.player_slot
                && e.hp_current > 0
                && e.is_completed_structure()
                && e.power_output_base > 0
                && !e.is_hq_structure
            {
                let is_on = (e.status_flags & EntityStatusFlags::OVERCHARGE_ACTIVE) != 0;
                if turn_on && !is_on && e.hp_current * 100 > e.hp_max_effective * 70 {
                    return Some(e.entity_id);
                }
                if !turn_on && is_on {
                    return Some(e.entity_id);
                }
            }
            i += 1;
        }
        None
    }

    fn pick_next_base_structure(
        &self,
        summary: &PlayerOwnedSummary,
        ps: &crate::world::economy_production::PlayerEconomyState,
        current_tick: u32,
        economy: &EconomyProductionSystem,
        entities: &SparseSet<EntityState>,
    ) -> Option<AiStructureEntry> {
        let power_headroom = ps.power_produced - ps.power_consumed;
        let need_power = ps.power_tier != PowerGridTier::Normal
            || power_headroom < 35
            || summary.power_plant_count == 0;

        let desired_refineries: u8 = if current_tick > 2_400 { 2 } else { 1 };
        let desired_wf: u8 = if matches!(self.config.personality, AiPersonality::ArmorSpearhead)
            && current_tick > 1_800
        {
            2
        } else {
            1
        };

        let mut best: Option<(i32, AiStructureEntry)> = None;
        let mut i: u32 = 0;
        while i < (self.catalog.structure_count as u32) {
            let st = self.catalog.structures[i as usize];
            if st.build_line != BuildLineKind::BaseAndTech
                || st.is_hq
                || economy.is_prototype_locked_for_slot(self.player_slot, st.proto_hash)
            {
                i += 1;
                continue;
            }
            if !self.are_prereqs_met(
                &st.prereq_hashes,
                st.prereq_count,
                summary,
                ps.researched_doctrine_id,
            ) {
                i += 1;
                continue;
            }
            if st.is_late_econ && summary.late_econ_count >= MAX_LATE_ECON_PER_PLAYER {
                i += 1;
                continue;
            }
            if st.is_superweapon && summary.superweapon_count >= 1 {
                i += 1;
                continue;
            }
            if st.is_naval_yard && !self.influence.has_navigable_water {
                i += 1;
                continue;
            }

            let count = summary.completed_struct_counts[i as usize];
            let mut score: i32 = 0;

            if st.is_power_plant {
                if need_power {
                    score = 1_000;
                } else if power_headroom < 50 {
                    score = 350;
                }
            } else if st.is_refinery {
                if count < desired_refineries {
                    score = if count == 0 { 920 } else { 640 };
                }
            } else if st.is_barracks {
                if count == 0 {
                    score = if matches!(self.config.personality, AiPersonality::AmbushSwarm) {
                        880
                    } else {
                        780
                    };
                }
            } else if st.is_war_factory {
                if count < desired_wf {
                    score = if count == 0 { 850 } else { 420 };
                }
            } else if st.is_radar {
                if count == 0 {
                    score = 720;
                }
            } else if st.is_airfield {
                if count == 0 {
                    let air_pref = if matches!(self.config.personality, AiPersonality::AirDrone) {
                        760
                    } else {
                        540
                    };
                    score = (air_pref * self.config.weather.air_priority_bps) / BPS_SCALE;
                }
            } else if st.is_naval_yard {
                if count == 0 && self.influence.has_navigable_water {
                    score = 520;
                }
            } else if st.is_strategy_center {
                if count == 0 {
                    score = 620;
                }
            } else if st.is_late_econ
                && summary.late_econ_count < MAX_LATE_ECON_PER_PLAYER
                && ps.credits >= 1_200
            {
                score = 480;
            }

            // Avoid stalling if we need power badly
            if need_power && !st.is_power_plant && st.power_draw > 0 {
                score = 0;
            }
            // Don't exceed entity cap
            if entities.len() >= 1_800 {
                score = 0;
            }

            if score > 0 && best.is_none_or(|(b_score, _)| score > b_score) {
                best = Some((score, st));
            }
            i += 1;
        }
        best.map(|(_, st)| st)
    }

    fn pick_next_defense_structure(
        &self,
        summary: &PlayerOwnedSummary,
        ps: &crate::world::economy_production::PlayerEconomyState,
        economy: &EconomyProductionSystem,
    ) -> Option<AiStructureEntry> {
        let tel = self.telemetry.sum_counts();
        let air_threat = tel.air_high_ratio_bps() + tel.air_low_ratio_bps();
        let armor_threat = tel.armor_ratio_bps();
        let defense_cap: u8 = if matches!(self.config.personality, AiPersonality::SiegeTurtle) {
            6
        } else {
            3
        };

        let mut best: Option<(i32, AiStructureEntry)> = None;
        let mut i: u32 = 0;
        while i < (self.catalog.structure_count as u32) {
            let st = self.catalog.structures[i as usize];
            if st.build_line != BuildLineKind::DefensesAndStrategic
                || economy.is_prototype_locked_for_slot(self.player_slot, st.proto_hash)
            {
                i += 1;
                continue;
            }
            if st.is_tunnel_hub {
                // Forward tunnel hubs are handled by Layer 3
                i += 1;
                continue;
            }
            if !self.are_prereqs_met(
                &st.prereq_hashes,
                st.prereq_count,
                summary,
                ps.researched_doctrine_id,
            ) {
                i += 1;
                continue;
            }
            if st.is_superweapon {
                if summary.superweapon_count >= 1 || ps.credits < 3_500 {
                    i += 1;
                    continue;
                }
                let sw_score = if matches!(self.config.personality, AiPersonality::SiegeTurtle) {
                    850
                } else {
                    500
                };
                if best.is_none_or(|(b, _)| sw_score > b) {
                    best = Some((sw_score, st));
                }
                i += 1;
                continue;
            }

            if summary.defense_count >= defense_cap && !st.is_tactical_dome {
                i += 1;
                continue;
            }

            let mut score: i32 = 0;
            if st.is_tactical_dome {
                if summary.completed_struct_counts[i as usize] == 0 && summary.war_factory_count > 0
                {
                    score = 450;
                }
            } else if st.is_defense {
                score = 220;
                if (st.has_anti_high_air || st.has_anti_low_air) && air_threat > 1_200 {
                    score += 360;
                }
                if st.has_ciws && (tel.stealth_sightings > 0 || air_threat > 800) {
                    score += 240;
                }
                if st.has_anti_armor && armor_threat > 2_500 {
                    score += 260;
                }
                if matches!(self.config.personality, AiPersonality::SiegeTurtle) {
                    score += 200;
                }
            }

            if score > 0 && best.is_none_or(|(b, _)| score > b) {
                best = Some((score, st));
            }
            i += 1;
        }
        best.map(|(_, st)| st)
    }

    fn find_structure_build_tile(
        &self,
        st: AiStructureEntry,
        summary: &PlayerOwnedSummary,
        terrain: &TerrainGrid,
        economy: &EconomyProductionSystem,
        entities: &SparseSet<EntityState>,
        prefer_frontline: bool,
    ) -> Option<(u16, u16)> {
        let hq_tx = (summary.home_x_cm / TILE_SIZE_CM).clamp(0, (terrain.width() as i32) - 1);
        let hq_ty = (summary.home_y_cm / TILE_SIZE_CM).clamp(0, (terrain.height() as i32) - 1);
        let map_center_x = (terrain.width() as i32) * TILE_SIZE_CM / 2;
        let map_center_y = (terrain.height() as i32) * TILE_SIZE_CM / 2;

        // If refinery, pull toward nearest supply node
        let mut target_x = summary.home_x_cm;
        let mut target_y = summary.home_y_cm;
        if st.is_refinery {
            let mut best_node_dsq = i64::MAX;
            let slice = entities.as_slice();
            let mut ni: u32 = 0;
            while ni < (slice.len() as u32) {
                let ne = &slice[ni as usize];
                if ne.kind == EntityKind::NeutralSupplyNode && ne.remaining_supply_credits > 0 {
                    let dx = (ne.pos_x_cm - summary.home_x_cm) as i64;
                    let dy = (ne.pos_y_cm - summary.home_y_cm) as i64;
                    let dsq = dx * dx + dy * dy;
                    if dsq < best_node_dsq {
                        best_node_dsq = dsq;
                        target_x = ne.pos_x_cm;
                        target_y = ne.pos_y_cm;
                    }
                }
                ni += 1;
            }
        } else if prefer_frontline {
            target_x = (summary.home_x_cm * 2 + map_center_x) / 3;
            target_y = (summary.home_y_cm * 2 + map_center_y) / 3;
        }

        let r_tiles: i32 = 14;
        let min_x = (hq_tx - r_tiles).max(1);
        let max_x = (hq_tx + r_tiles).min((terrain.width() as i32) - (st.footprint_w as i32) - 1);
        let min_y = (hq_ty - r_tiles).max(1);
        let max_y = (hq_ty + r_tiles).min((terrain.height() as i32) - (st.footprint_h as i32) - 1);

        let mut best_score = i64::MAX;
        let mut best_tile: Option<(u16, u16)> = None;

        let mut ty = min_y;
        while ty <= max_y {
            let mut tx = min_x;
            while tx <= max_x {
                let ux = tx as u16;
                let uy = ty as u16;
                if self.is_footprint_valid_for_build(
                    ux,
                    uy,
                    st.footprint_w,
                    st.footprint_h,
                    terrain,
                    economy,
                    entities,
                ) {
                    let cx = tx * TILE_SIZE_CM + ((st.footprint_w as i32) * TILE_SIZE_CM) / 2;
                    let cy = ty * TILE_SIZE_CM + ((st.footprint_h as i32) * TILE_SIZE_CM) / 2;
                    let dx = (cx - target_x) as i64;
                    let dy = (cy - target_y) as i64;
                    let mut dist_score = (dx * dx + dy * dy) / 10_000;
                    if st.is_naval_yard {
                        // Prefer coastal tiles near naval water
                        if !self.has_nearby_naval_tile(terrain, ux, uy, 8) {
                            dist_score += 50_000;
                        }
                    }
                    if dist_score < best_score {
                        best_score = dist_score;
                        best_tile = Some((ux, uy));
                    }
                }
                tx += 2;
            }
            ty += 2;
        }
        best_tile
    }

    fn has_nearby_naval_tile(
        &self,
        terrain: &TerrainGrid,
        tx0: u16,
        ty0: u16,
        radius: i32,
    ) -> bool {
        let mut dy = -radius;
        while dy <= radius {
            let mut dx = -radius;
            while dx <= radius {
                let nx = (tx0 as i32) + dx;
                let ny = (ty0 as i32) + dy;
                if terrain.in_bounds(nx, ny)
                    && (terrain.tile_at(nx as u16, ny as u16).passability_mask()
                        & PassabilityBits::NAVAL)
                        != 0
                {
                    return true;
                }
                dx += 2;
            }
            dy += 2;
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    fn is_footprint_valid_for_build(
        &self,
        tx0: u16,
        ty0: u16,
        fw: u8,
        fh: u8,
        terrain: &TerrainGrid,
        economy: &EconomyProductionSystem,
        entities: &SparseSet<EntityState>,
    ) -> bool {
        if (tx0 as i32) + (fw as i32) > (terrain.width() as i32)
            || (ty0 as i32) + (fh as i32) > (terrain.height() as i32)
        {
            return false;
        }
        let cx = (tx0 as i32) * TILE_SIZE_CM + ((fw as i32) * TILE_SIZE_CM) / 2;
        let cy = (ty0 as i32) * TILE_SIZE_CM + ((fh as i32) * TILE_SIZE_CM) / 2;
        if !economy.is_within_player_build_radius(self.player_slot, cx, cy, entities) {
            return false;
        }
        // Check 1-tile margin around footprint for ground passability (keeps base lanes open)
        let mut fy: u16 = 0;
        while fy < (fh as u16) {
            let mut fx: u16 = 0;
            while fx < (fw as u16) {
                let t = terrain.tile_at(tx0 + fx, ty0 + fy);
                if (t.passability_mask() & PassabilityBits::GROUND) == 0 {
                    return false;
                }
                fx += 1;
            }
            fy += 1;
        }
        // Don't build directly on top of supply nodes
        let slice = entities.as_slice();
        let mut i: u32 = 0;
        while i < (slice.len() as u32) {
            let e = &slice[i as usize];
            if e.hp_current > 0
                && matches!(
                    e.kind,
                    EntityKind::NeutralSupplyNode | EntityKind::NeutralTechOilDerrick
                )
            {
                let dx = (e.pos_x_cm - cx).abs();
                let dy = (e.pos_y_cm - cy).abs();
                if dx < TILE_SIZE_CM * 2 && dy < TILE_SIZE_CM * 2 {
                    return false;
                }
            }
            i += 1;
        }
        true
    }

    fn count_visible_supply_nodes(
        &self,
        sensors: &SensorGrid4Hz,
        entities: &SparseSet<EntityState>,
        summary: &PlayerOwnedSummary,
    ) -> u32 {
        let mut count: u32 = 0;
        let slice = entities.as_slice();
        let mut i: u32 = 0;
        while i < (slice.len() as u32) {
            let e = &slice[i as usize];
            if e.kind == EntityKind::NeutralSupplyNode && e.remaining_supply_credits > 0 {
                let dx = ((e.pos_x_cm - summary.home_x_cm) / TILE_SIZE_CM) as i64;
                let dy = ((e.pos_y_cm - summary.home_y_cm) / TILE_SIZE_CM) as i64;
                if dx * dx + dy * dy <= 32 * 32
                    || sensors.is_entity_visible_visual_or_radar(self.player_slot, e.entity_id)
                {
                    count += 1;
                }
            }
            i += 1;
        }
        count
    }

    fn find_eligible_harvester(
        &self,
        summary: &PlayerOwnedSummary,
        researched_doctrine_id: u32,
        economy: &EconomyProductionSystem,
    ) -> Option<AiUnitEntry> {
        let mut i: u32 = 0;
        while i < (self.catalog.unit_count as u32) {
            let u = self.catalog.units[i as usize];
            if u.is_harvester
                && !u.is_disabled_by_subcmd
                && self.are_prereqs_met(
                    &u.prereq_hashes,
                    u.prereq_count,
                    summary,
                    researched_doctrine_id,
                )
                && self.has_free_producer_for(u.producer_hashes, economy)
            {
                return Some(u);
            }
            i += 1;
        }
        None
    }

    fn has_free_producer_for(
        &self,
        producer_hashes: [u32; 2],
        economy: &EconomyProductionSystem,
    ) -> bool {
        let mut q: u32 = 0;
        while q < economy.producer_queue_count {
            let pq = &economy.producer_queues[q as usize];
            if pq.active
                && pq.owner_slot == self.player_slot
                && pq.queue_len < 2
                && (pq.producer_proto_hash == producer_hashes[0]
                    || (producer_hashes[1] != 0 && pq.producer_proto_hash == producer_hashes[1]))
            {
                return true;
            }
            q += 1;
        }
        false
    }

    fn try_buy_building_upgrade(
        &self,
        turn_id: u32,
        entities: &SparseSet<EntityState>,
        economy: &EconomyProductionSystem,
        cmd_buf: &mut FixedAiCommandBuffer,
    ) {
        let mut i: u32 = 0;
        let slice = entities.as_slice();
        while i < (slice.len() as u32) {
            let e = &slice[i as usize];
            if e.owner_slot == self.player_slot
                && e.hp_current > 0
                && e.is_completed_structure()
                && (e.is_hq_structure || e.native_weapon_count > 0 || e.is_radar)
            {
                let mut already_queued = false;
                let mut j: u32 = 0;
                while j < 64 {
                    if economy.upgrade_jobs[j as usize].active
                        && economy.upgrade_jobs[j as usize].target_entity_id == e.entity_id
                    {
                        already_queued = true;
                        break;
                    }
                    j += 1;
                }
                if !already_queued {
                    let upg_idx_opt = if e.is_hq_structure
                        && (e.upgrade_flags & BuildingUpgradeFlags::PERIMETER_MINEFIELD) == 0
                    {
                        Some(0_u16)
                    } else if e.native_weapon_count > 0
                        && (e.upgrade_flags & BuildingUpgradeFlags::FORTIFIED_MASONRY) == 0
                    {
                        Some(1_u16)
                    } else if e.is_radar
                        && (e.upgrade_flags & BuildingUpgradeFlags::SENSOR_MAST_EXTENSION) == 0
                    {
                        Some(2_u16)
                    } else {
                        None
                    };
                    if let Some(u_idx) = upg_idx_opt {
                        let _ = cmd_buf.push_command(
                            CommandHeader {
                                turn_id,
                                player_slot: self.player_slot,
                                opcode: CommandOpcode::BuyBuildingUpgrade,
                                flags: u_idx,
                                primary_id: e.entity_id,
                                ..CommandHeader::default()
                            },
                            &[],
                        );
                        return;
                    }
                }
            }
            i += 1;
        }
    }

    fn run_layer2_production(
        &self,
        turn_id: u32,
        summary: &PlayerOwnedSummary,
        economy: &EconomyProductionSystem,
        entities: &SparseSet<EntityState>,
        cmd_buf: &mut FixedAiCommandBuffer,
    ) {
        let ps = &economy.players[self.player_slot as usize];
        // Reserve modest buffer if BaseAndTech scaffold is idle & we lack refinery/power
        let reserve = if !ps.scaffolds[0].active
            && (summary.power_plant_count == 0 || summary.refinery_count == 0)
        {
            350
        } else {
            100
        };
        if ps.credits <= reserve {
            return;
        }

        let tel = self.telemetry.sum_counts();
        let counter_w = self.config.difficulty.counter_weight_bps();
        let mut wf_idle = false;
        let mut wq: u32 = 0;
        while wq < economy.producer_queue_count {
            let wpq = &economy.producer_queues[wq as usize];
            if wpq.active
                && wpq.owner_slot == self.player_slot
                && wpq.queue_len == 0
                && self
                    .catalog
                    .find_structure(wpq.producer_proto_hash)
                    .is_some_and(|st| st.is_war_factory)
            {
                wf_idle = true;
                break;
            }
            wq += 1;
        }

        let mut q: u32 = 0;
        while q < economy.producer_queue_count {
            let pq = &economy.producer_queues[q as usize];
            if !pq.active || pq.owner_slot != self.player_slot || pq.queue_len >= 2 {
                q += 1;
                continue;
            }
            if entities
                .get(pq.producer_entity_id)
                .is_none_or(|e| !e.is_completed_structure() || e.hp_current <= 0)
            {
                q += 1;
                continue;
            }

            let is_heavy_producer = self
                .catalog
                .find_structure(pq.producer_proto_hash)
                .is_some_and(|st| st.is_war_factory || st.is_airfield || st.is_naval_yard);
            if !is_heavy_producer && pq.queue_len >= 1 {
                q += 1;
                continue;
            }
            let local_reserve = if is_heavy_producer {
                reserve
            } else if summary.war_factory_count == 0 && summary.combat_unit_count >= 4 {
                600
            } else if wf_idle && summary.combat_unit_count >= 6 {
                550
            } else if summary.combat_unit_count >= 12 {
                450
            } else {
                reserve
            };
            if ps.credits <= local_reserve {
                q += 1;
                continue;
            }

            let mut best_score = i32::MIN;
            let mut best_unit_hash: u32 = 0;

            let mut ui: u32 = 0;
            while ui < (self.catalog.unit_count as u32) {
                let u = &self.catalog.units[ui as usize];
                if u.is_disabled_by_subcmd
                    || u.is_mcr
                    || u.is_harvester
                    || !economy.can_player_produce_unit(self.player_slot, u.proto_hash)
                {
                    ui += 1;
                    continue;
                }
                if u.producer_hashes[0] != pq.producer_proto_hash
                    && u.producer_hashes[1] != pq.producer_proto_hash
                {
                    ui += 1;
                    continue;
                }
                if u.domain == NavDomain::Naval && !self.influence.has_navigable_water {
                    ui += 1;
                    continue;
                }
                if !self.are_prereqs_met(
                    &u.prereq_hashes,
                    u.prereq_count,
                    summary,
                    ps.researched_doctrine_id,
                ) {
                    ui += 1;
                    continue;
                }
                let eff_cost = self.catalog.effective_unit_cost(u);
                if eff_cost > ps.credits - local_reserve && (!is_heavy_producer || pq.queue_len > 0)
                {
                    ui += 1;
                    continue;
                }
                if u.is_commando && summary.unit_proto_counts[ui as usize] >= 1 {
                    ui += 1;
                    continue;
                }
                // Limit engineers to 1
                if u.is_engineer && summary.unit_proto_counts[ui as usize] >= 1 {
                    ui += 1;
                    continue;
                }
                // Cap unarmed recon/support UAVs to 2 per prototype so DroneHub does not starve economy
                if u.max_range_cm == 0 && summary.unit_proto_counts[ui as usize] >= 2 {
                    ui += 1;
                    continue;
                }
                // Cap suicide FPV/SelfDetonate swarms so armies retain durable frontline tanks/air
                if (u.trait_mask & TraitBits::SELF_DETONATE) != 0
                    && summary.unit_proto_counts[ui as usize] >= 6
                {
                    ui += 1;
                    continue;
                }

                let mut score = self.score_unit_for_counter_and_personality(
                    u,
                    summary.unit_proto_counts[ui as usize],
                    summary.scout_unit_count,
                    &tel,
                    counter_w,
                );
                if eff_cost > ps.credits {
                    score -= 180;
                }
                if score > best_score {
                    best_score = score;
                    best_unit_hash = u.proto_hash;
                }
                ui += 1;
            }

            if best_unit_hash != 0 && best_score > -500 {
                let _ = cmd_buf.push_command(
                    CommandHeader {
                        turn_id,
                        player_slot: self.player_slot,
                        opcode: CommandOpcode::EnqueueOrCancelUnit,
                        flags: 4, // Explicit building queue
                        primary_id: best_unit_hash,
                        target_entity_id: pq.producer_entity_id,
                        ..CommandHeader::default()
                    },
                    &[],
                );
            }

            q += 1;
        }
    }

    pub fn score_unit_for_counter_and_personality(
        &self,
        u: &AiUnitEntry,
        existing_count: u16,
        scout_count: u8,
        tel: &crate::ai::counter_telemetry_30s::TelemetrySummary,
        counter_weight_bps: i32,
    ) -> i32 {
        let mut score: i32 = 200 + (u.tech_tier as i32) * 40;

        // Personality weighting
        match self.config.personality {
            AiPersonality::Balanced => {
                if u.armor_class == ArmorClass::HeavyArmor {
                    score += 110;
                } else if u.is_artillery_or_siege {
                    score += 85;
                } else if u.domain == NavDomain::Air && u.max_range_cm > 0 {
                    score += 65;
                } else if u.armor_class == ArmorClass::InfantryUnarmored {
                    score += 45;
                }
                score += (u.anti_structure_score / 4).min(60);
            }
            AiPersonality::ArmorSpearhead => {
                if u.armor_class == ArmorClass::HeavyArmor {
                    score += 240;
                } else if u.domain == NavDomain::Air {
                    score -= 40;
                }
            }
            AiPersonality::AirDrone => {
                if u.domain == NavDomain::Air {
                    score += 260;
                } else if u.armor_class == ArmorClass::LightVehicleDrone {
                    score += 130;
                }
            }
            AiPersonality::SiegeTurtle => {
                if u.is_artillery_or_siege {
                    score += 230;
                } else if u.anti_high_air_score > 0 || u.is_ciws {
                    score += 140;
                }
            }
            AiPersonality::AmbushSwarm => {
                if u.is_stealth_unit || u.is_fast_recon {
                    score += 220;
                } else if u.armor_class == ArmorClass::InfantryUnarmored {
                    score += 170;
                }
            }
        }

        // Weather / Night modifiers
        if u.domain == NavDomain::Air {
            score = (score * self.config.weather.air_priority_bps) / BPS_SCALE;
        }
        if u.is_stealth_unit {
            score = (score * self.config.weather.stealth_ambush_bonus_bps) / BPS_SCALE;
        }
        if u.is_fast_recon || u.is_detector {
            score = (score * self.config.weather.recon_priority_bps) / BPS_SCALE;
        }

        // Early recon priority
        if scout_count == 0 && u.is_fast_recon {
            score += 280;
        }

        // Counter-Telemetry 30s adaptation!
        let mut counter_bonus: i32 = 0;
        if tel.air_high_ratio_bps() > 1_200 && u.anti_high_air_score > 0 {
            counter_bonus += 260 + (u.anti_high_air_score * 2);
        }
        if tel.air_low_ratio_bps() > 1_200 && (u.anti_low_air_score > 0 || u.is_ciws) {
            counter_bonus += 210 + u.anti_low_air_score;
        }
        if (tel.stealth_sightings > 0 || tel.stealth_pressure_bps() > 500)
            && (u.is_detector || u.is_ciws)
        {
            counter_bonus += 250;
        }
        if tel.armor_ratio_bps() > 2_500 && u.anti_armor_score > 40 {
            counter_bonus += 240 + u.anti_armor_score;
        }
        if tel.infantry_ratio_bps() > 3_000 && u.anti_infantry_score > 30 {
            counter_bonus += 200 + u.anti_infantry_score;
        }
        if (tel.garrisoned_threats > 0 || tel.garrison_pressure_bps() > 800) && u.clears_cover {
            counter_bonus += 280;
        }
        if tel.naval_ratio_bps() > 1_200
            && (u.domain == NavDomain::Naval || u.domain == NavDomain::Amphibious)
            && u.anti_armor_score > 20
        {
            counter_bonus += 220;
        }
        if u.is_engineer {
            // Only build engineer if very few exist (handled mainly by limit 1)
            counter_bonus -= 60;
        }

        score += (counter_bonus * counter_weight_bps) / BPS_SCALE;

        // Combined-arms diversity penalty so AI doesn't spam only 1 unit type
        let dup_penalty = (existing_count as i32) * 35;
        score - dup_penalty
    }

    #[allow(clippy::too_many_arguments)]
    fn run_layer3_combined_arms(
        &mut self,
        turn_id: u32,
        current_tick: u32,
        summary: &PlayerOwnedSummary,
        terrain: &TerrainGrid,
        sensors: &SensorGrid4Hz,
        ghost_map: &PerPlayerGhostMap,
        economy: &EconomyProductionSystem,
        entities: &SparseSet<EntityState>,
        airfields: &AirfieldFsmArena,
        sockets: &SocketTables,
        cmd_buf: &mut FixedAiCommandBuffer,
    ) {
        let ps = &economy.players[self.player_slot as usize];

        // 1. Forward Tunnel Hub placement if faction supports `TraitBits::TUNNEL_NETWORK`
        if self.tunnel_attempt_cooldown == 0
            && !ps.scaffolds[1].active
            && ps.credits >= 900
            && summary.has_hq
        {
            self.try_place_forward_tunnel(
                turn_id, summary, terrain, sensors, economy, entities, sockets, cmd_buf,
            );
            self.tunnel_attempt_cooldown = 160;
        }

        // 2. Engineer bridge repair or Oil Derrick capture
        self.try_command_engineers(turn_id, terrain, sensors, economy, entities, cmd_buf);

        // 3. Gather combat squads (Surface Main, Surface Flank, Scout, Air Strike, Naval)
        let mut main_ids = [0_u32; 64];
        let mut main_len: u32 = 0;
        let mut flank_ids = [0_u32; 32];
        let mut flank_len: u32 = 0;
        let mut air_ids = [0_u32; 16];
        let mut air_len: u32 = 0;
        let mut naval_ids = [0_u32; 16];
        let mut naval_len: u32 = 0;

        let slice = entities.as_slice();
        let len = slice.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let e = &slice[i as usize];
            if e.owner_slot == self.player_slot
                && e.hp_current > 0
                && e.kind == EntityKind::Unit
                && !e.is_harvester
                && !e.is_mcr_unit
                && !e.is_engineer
                && (e.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) == 0
                && e.native_weapon_count > 0
            {
                // Skip badly wounded expensive units currently retreating
                if self.config.difficulty.enables_retreat_micro()
                    && e.base_cost_credits >= 800
                    && e.hp_current * 100 < e.hp_max_effective * 35
                {
                    i += 1;
                    continue;
                }

                if e.domain == NavDomain::Air {
                    let ready = if e.altitude_band == AltitudeBand::HighAlt {
                        e.ammo_current > 0
                            && airfields
                                .aircraft_record(e.entity_id)
                                .is_some_and(|r| r.state == AircraftFlightState::ParkedReady)
                    } else {
                        true
                    };
                    if ready && air_len < 16 {
                        air_ids[air_len as usize] = e.entity_id;
                        air_len += 1;
                    }
                } else if e.domain == NavDomain::Naval {
                    if naval_len < 16 {
                        naval_ids[naval_len as usize] = e.entity_id;
                        naval_len += 1;
                    }
                } else if self.scout_entity_id == INVALID_ENTITY_ID
                    && self
                        .catalog_unit_index(e.prototype_hash_id)
                        .is_some_and(|idx| self.catalog.units[idx as usize].is_fast_recon)
                {
                    self.scout_entity_id = e.entity_id;
                } else if e.entity_id == self.scout_entity_id {
                    // Reserved as dedicated scout
                } else if e.entity_id.is_multiple_of(4) && flank_len < 32 {
                    flank_ids[flank_len as usize] = e.entity_id;
                    flank_len += 1;
                } else if main_len < 64 {
                    main_ids[main_len as usize] = e.entity_id;
                    main_len += 1;
                }
            }
            i += 1;
        }

        // Validate scout still alive
        if self.scout_entity_id != INVALID_ENTITY_ID
            && entities
                .get(self.scout_entity_id)
                .is_none_or(|e| e.hp_current <= 0)
        {
            self.scout_entity_id = INVALID_ENTITY_ID;
        }

        // 4. Send Scout toward fog frontier (resolved onto passable ground/air target)
        if self.scout_entity_id != INVALID_ENTITY_ID
            && let Some((fx, fy)) = self
                .influence
                .best_frontier_chunk_cm(summary.home_x_cm, summary.home_y_cm)
            && let Some((rfx, rfy)) = Self::resolve_unit_reachable_target_cm(
                self.scout_entity_id,
                fx,
                fy,
                terrain,
                entities,
            )
        {
            let scout_arr = [self.scout_entity_id];
            let _ = cmd_buf.push_command(
                CommandHeader {
                    turn_id,
                    player_slot: self.player_slot,
                    opcode: CommandOpcode::AttackMove,
                    target_x_cm: rfx,
                    target_y_cm: rfy,
                    ..CommandHeader::default()
                },
                &scout_arr,
            );
        }

        // 5. Base Defense priority if enemy threatens home base
        let wave_thresh = self.config.difficulty.attack_wave_threshold();
        let total_surface = main_len + flank_len;
        let mut base_defense_consumed_main = false;
        if summary.nearest_enemy_near_base_id != INVALID_ENTITY_ID
            && (main_len > 0 || flank_len > 0)
        {
            if flank_len > 0 {
                let _ = cmd_buf.push_command(
                    CommandHeader {
                        turn_id,
                        player_slot: self.player_slot,
                        opcode: CommandOpcode::AttackMove,
                        target_x_cm: summary.nearest_enemy_near_base_x,
                        target_y_cm: summary.nearest_enemy_near_base_y,
                        ..CommandHeader::default()
                    },
                    &flank_ids[0..flank_len as usize],
                );
            }
            if main_len > 0 && (flank_len == 0 || total_surface < wave_thresh * 2) {
                let _ = cmd_buf.push_command(
                    CommandHeader {
                        turn_id,
                        player_slot: self.player_slot,
                        opcode: CommandOpcode::AttackMove,
                        target_x_cm: summary.nearest_enemy_near_base_x,
                        target_y_cm: summary.nearest_enemy_near_base_y,
                        ..CommandHeader::default()
                    },
                    &main_ids[0..main_len as usize],
                );
                base_defense_consumed_main = true;
            }
        }

        // 6. Determine offensive destination (strictly visible / ghost / committed frontier, ZERO map-hack!)
        if self.committed_frontier_cidx != u16::MAX
            && ((self.committed_frontier_cidx as u32) >= 256
                || self.influence.fog_frontier[self.committed_frontier_cidx as usize] < 96
                || self
                    .influence
                    .frontier_chunk_target_cm(self.committed_frontier_cidx)
                    .is_none())
        {
            self.committed_frontier_cidx = u16::MAX;
        }
        let (probe_domain, probe_island) = if total_surface > 0 {
            let pid = if main_len > 0 {
                main_ids[0]
            } else {
                flank_ids[0]
            };
            entities
                .get(pid)
                .map(|u| {
                    let pt = terrain.world_cm_to_clamped_tile(u.pos_x_cm, u.pos_y_cm);
                    (u.domain, terrain.domain_island_id(u.domain, pt.x, pt.y))
                })
                .unwrap_or((NavDomain::Ground, 0))
        } else {
            (NavDomain::Ground, 0)
        };

        let frontier_target = if total_surface == 0 {
            None
        } else if self.committed_frontier_cidx != u16::MAX {
            self.influence
                .frontier_chunk_target_cm(self.committed_frontier_cidx)
        } else if let Some((cidx, wx, wy)) = self.influence.best_reachable_frontier_chunk_with_idx(
            summary.home_x_cm,
            summary.home_y_cm,
            terrain,
            probe_domain,
            probe_island,
        ) {
            self.committed_frontier_cidx = cidx;
            Some((wx, wy))
        } else {
            None
        };

        let offensive_target = if summary.nearest_visible_enemy_id != INVALID_ENTITY_ID {
            Some((
                summary.nearest_visible_enemy_x,
                summary.nearest_visible_enemy_y,
            ))
        } else if let Some((gx, gy)) = self.find_nearest_ghost_target(ghost_map, summary) {
            Some((gx, gy))
        } else if let Some((ax, ay)) = self
            .influence
            .best_attack_chunk_cm(summary.home_x_cm, summary.home_y_cm)
        {
            Some((ax, ay))
        } else {
            frontier_target
        };

        if !base_defense_consumed_main
            && let Some((tx, ty)) = offensive_target
            && total_surface >= wave_thresh
            && current_tick.saturating_sub(self.last_attack_wave_tick) >= 40
        {
            self.last_attack_wave_tick = current_tick;
            self.wave_counter = self.wave_counter.wrapping_add(1);

            let probe_unit_id = if main_len > 0 {
                main_ids[0]
            } else {
                flank_ids[0]
            };
            let resolved_target =
                Self::resolve_unit_reachable_target_cm(probe_unit_id, tx, ty, terrain, entities);

            if let Some((rtx, rty)) = resolved_target {
                if main_len > 0 {
                    let _ = cmd_buf.push_command(
                        CommandHeader {
                            turn_id,
                            player_slot: self.player_slot,
                            opcode: CommandOpcode::AttackMove,
                            target_x_cm: rtx,
                            target_y_cm: rty,
                            ..CommandHeader::default()
                        },
                        &main_ids[0..main_len as usize],
                    );
                }
                if flank_len > 0 {
                    let raw_flank = self
                        .influence
                        .best_flank_chunk_cm(
                            summary.home_x_cm,
                            summary.home_y_cm,
                            rtx,
                            rty,
                            (self.wave_counter & 1) == 0,
                        )
                        .unwrap_or((rtx, rty));
                    let (fx, fy) = Self::resolve_unit_reachable_target_cm(
                        flank_ids[0],
                        raw_flank.0,
                        raw_flank.1,
                        terrain,
                        entities,
                    )
                    .unwrap_or((rtx, rty));
                    let _ = cmd_buf.push_command(
                        CommandHeader {
                            turn_id,
                            player_slot: self.player_slot,
                            opcode: CommandOpcode::AttackMove,
                            target_x_cm: fx,
                            target_y_cm: fy,
                            ..CommandHeader::default()
                        },
                        &flank_ids[0..flank_len as usize],
                    );
                }
            } else if let Some((cidx, fx, fy)) =
                self.influence.best_reachable_frontier_chunk_with_idx(
                    summary.home_x_cm,
                    summary.home_y_cm,
                    terrain,
                    probe_domain,
                    probe_island,
                )
            {
                self.committed_frontier_cidx = cidx;
                if let Some((rfx, rfy)) =
                    Self::resolve_unit_reachable_target_cm(probe_unit_id, fx, fy, terrain, entities)
                    && main_len > 0
                {
                    let _ = cmd_buf.push_command(
                        CommandHeader {
                            turn_id,
                            player_slot: self.player_slot,
                            opcode: CommandOpcode::AttackMove,
                            target_x_cm: rfx,
                            target_y_cm: rfy,
                            ..CommandHeader::default()
                        },
                        &main_ids[0..main_len as usize],
                    );
                }
            } else {
                self.committed_frontier_cidx = u16::MAX;
            }
        }

        // 7. Air Strikes (`Auto-RTB` jets & Low-Alt gunships avoiding highest AA chunks)
        if air_len > 0 {
            if let Some((air_tid, ax, ay)) =
                self.pick_best_air_target(ps.team_id, sensors, entities)
            {
                let _ = cmd_buf.push_command(
                    CommandHeader {
                        turn_id,
                        player_slot: self.player_slot,
                        opcode: CommandOpcode::AttackEntity,
                        target_entity_id: air_tid,
                        target_x_cm: ax,
                        target_y_cm: ay,
                        ..CommandHeader::default()
                    },
                    &air_ids[0..air_len as usize],
                );
            } else if let Some((fx, fy)) = self
                .influence
                .best_frontier_chunk_cm(summary.home_x_cm, summary.home_y_cm)
            {
                let _ = cmd_buf.push_command(
                    CommandHeader {
                        turn_id,
                        player_slot: self.player_slot,
                        opcode: CommandOpcode::AttackMove,
                        target_x_cm: fx,
                        target_y_cm: fy,
                        ..CommandHeader::default()
                    },
                    &air_ids[0..air_len as usize],
                );
            }
        }

        // 8. Naval patrol / engagement when map has navigable water
        if naval_len > 0
            && self.influence.has_navigable_water
            && let Some((tx, ty)) = offensive_target
        {
            let _ = cmd_buf.push_command(
                CommandHeader {
                    turn_id,
                    player_slot: self.player_slot,
                    opcode: CommandOpcode::AttackMove,
                    target_x_cm: tx,
                    target_y_cm: ty,
                    ..CommandHeader::default()
                },
                &naval_ids[0..naval_len as usize],
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn try_place_forward_tunnel(
        &self,
        turn_id: u32,
        summary: &PlayerOwnedSummary,
        terrain: &TerrainGrid,
        sensors: &SensorGrid4Hz,
        economy: &EconomyProductionSystem,
        entities: &SparseSet<EntityState>,
        sockets: &SocketTables,
        cmd_buf: &mut FixedAiCommandBuffer,
    ) {
        let mut tunnel_st: Option<AiStructureEntry> = None;
        let mut i: u32 = 0;
        while i < (self.catalog.structure_count as u32) {
            if self.catalog.structures[i as usize].is_tunnel_hub {
                tunnel_st = Some(self.catalog.structures[i as usize]);
                break;
            }
            i += 1;
        }
        let Some(st) = tunnel_st else {
            return;
        };
        if summary.tunnel_hub_count >= 3 {
            return;
        }
        let ps = &economy.players[self.player_slot as usize];
        if !self.are_prereqs_met(
            &st.prereq_hashes,
            st.prereq_count,
            summary,
            ps.researched_doctrine_id,
        ) {
            return;
        }

        let map_cx = (terrain.width() as i32) * TILE_SIZE_CM / 2;
        let map_cy = (terrain.height() as i32) * TILE_SIZE_CM / 2;
        let target_x = if summary.nearest_visible_enemy_id != INVALID_ENTITY_ID {
            (summary.home_x_cm + summary.nearest_visible_enemy_x * 2) / 3
        } else {
            map_cx
        };
        let target_y = if summary.nearest_visible_enemy_id != INVALID_ENTITY_ID {
            (summary.home_y_cm + summary.nearest_visible_enemy_y * 2) / 3
        } else {
            map_cy
        };

        let center_tx = (target_x / TILE_SIZE_CM).clamp(2, (terrain.width() as i32) - 4);
        let center_ty = (target_y / TILE_SIZE_CM).clamp(2, (terrain.height() as i32) - 4);
        let home_tile = terrain.world_cm_to_clamped_tile(summary.home_x_cm, summary.home_y_cm);

        let mut dy = -8_i32;
        while dy <= 8 {
            let mut dx = -8_i32;
            while dx <= 8 {
                let tx = (center_tx + dx).clamp(1, (terrain.width() as i32) - 3) as u16;
                let ty = (center_ty + dy).clamp(1, (terrain.height() as i32) - 3) as u16;
                if (sensors.tile_mask(self.player_slot, tx, ty) & SensorMask::VISUAL) != 0
                    && terrain.are_tiles_on_same_landmass(home_tile, TileCoord::new(tx, ty))
                    && (terrain.tile_at(tx, ty).passability_mask() & PassabilityBits::GROUND) != 0
                    && (terrain.tile_at(tx + 1, ty + 1).passability_mask()
                        & PassabilityBits::GROUND)
                        != 0
                    && validate_hfs_tunnel_bore_placement(
                        self.player_slot,
                        ps.team_id,
                        tx,
                        ty,
                        st.proto_hash,
                        entities,
                        terrain,
                        sockets,
                    )
                    .is_ok()
                {
                    let _ = cmd_buf.push_command(
                        CommandHeader {
                            turn_id,
                            player_slot: self.player_slot,
                            opcode: CommandOpcode::PlaceScaffold,
                            primary_id: st.proto_hash,
                            target_x_cm: (tx as i32) * TILE_SIZE_CM,
                            target_y_cm: (ty as i32) * TILE_SIZE_CM,
                            ..CommandHeader::default()
                        },
                        &[],
                    );
                    return;
                }
                dx += 4;
            }
            dy += 4;
        }
    }

    fn try_command_engineers(
        &self,
        turn_id: u32,
        terrain: &TerrainGrid,
        sensors: &SensorGrid4Hz,
        economy: &EconomyProductionSystem,
        entities: &SparseSet<EntityState>,
        cmd_buf: &mut FixedAiCommandBuffer,
    ) {
        let ps = &economy.players[self.player_slot as usize];
        let slice = entities.as_slice();
        let mut i: u32 = 0;
        while i < (slice.len() as u32) {
            let eng = &slice[i as usize];
            if eng.owner_slot == self.player_slot && eng.hp_current > 0 && eng.is_engineer {
                // Priority 1: Repair destroyed bridge if affordable
                if ps.credits >= BRIDGE_REPAIR_COST_CREDITS {
                    let spans = terrain.bridge_spans();
                    let mut b: u32 = 0;
                    while b < 16 {
                        let sp = spans[b as usize];
                        if sp.is_configured() && !sp.is_intact() {
                            let _ = cmd_buf.push_command(
                                CommandHeader {
                                    turn_id,
                                    player_slot: self.player_slot,
                                    opcode: CommandOpcode::InteractTarget,
                                    flags: 8,
                                    primary_id: eng.entity_id,
                                    target_entity_id: sp.bridge_id as u32,
                                    ..CommandHeader::default()
                                },
                                &[],
                            );
                            return;
                        }
                        b += 1;
                    }
                }

                // Priority 2: Capture visible neutral Tech Oil Derrick
                let mut d_i: u32 = 0;
                while d_i < (slice.len() as u32) {
                    let derr = &slice[d_i as usize];
                    if derr.kind == EntityKind::NeutralTechOilDerrick
                        && derr.owner_slot == NEUTRAL_OWNER_SLOT
                        && sensors
                            .is_entity_visible_visual_or_radar(self.player_slot, derr.entity_id)
                    {
                        let dx = (derr.pos_x_cm - eng.pos_x_cm) as i64;
                        let dy = (derr.pos_y_cm - eng.pos_y_cm) as i64;
                        if dx * dx + dy * dy <= 900 * 900 {
                            let _ = cmd_buf.push_command(
                                CommandHeader {
                                    turn_id,
                                    player_slot: self.player_slot,
                                    opcode: CommandOpcode::InteractTarget,
                                    primary_id: eng.entity_id,
                                    target_entity_id: derr.entity_id,
                                    ..CommandHeader::default()
                                },
                                &[],
                            );
                        } else {
                            let eng_arr = [eng.entity_id];
                            let _ = cmd_buf.push_command(
                                CommandHeader {
                                    turn_id,
                                    player_slot: self.player_slot,
                                    opcode: CommandOpcode::Move,
                                    target_x_cm: derr.pos_x_cm,
                                    target_y_cm: derr.pos_y_cm,
                                    ..CommandHeader::default()
                                },
                                &eng_arr,
                            );
                        }
                        return;
                    }
                    d_i += 1;
                }
            }
            i += 1;
        }
    }

    fn find_nearest_ghost_target(
        &self,
        ghost_map: &PerPlayerGhostMap,
        summary: &PlayerOwnedSummary,
    ) -> Option<(i32, i32)> {
        let ghosts = ghost_map.ghosts_for_player(self.player_slot);
        let mut best_dsq = i64::MAX;
        let mut best: Option<(i32, i32)> = None;
        let mut i: u32 = 0;
        while i < (ghosts.len() as u32) {
            let g = &ghosts[i as usize];
            if g.active {
                let dx = (g.pos_x_cm - summary.home_x_cm) as i64;
                let dy = (g.pos_y_cm - summary.home_y_cm) as i64;
                let dsq = dx * dx + dy * dy;
                if dsq < best_dsq {
                    best_dsq = dsq;
                    best = Some((g.pos_x_cm, g.pos_y_cm));
                }
            }
            i += 1;
        }
        best
    }

    fn pick_best_air_target(
        &self,
        team_id: u8,
        sensors: &SensorGrid4Hz,
        entities: &SparseSet<EntityState>,
    ) -> Option<(u32, i32, i32)> {
        let slice = entities.as_slice();
        let mut best_score = i32::MIN;
        let mut best: Option<(u32, i32, i32)> = None;
        let mut i: u32 = 0;
        while i < (slice.len() as u32) {
            let e = &slice[i as usize];
            if e.hp_current > 0
                && e.owner_slot != NEUTRAL_OWNER_SLOT
                && e.owner_slot != self.player_slot
                && e.team_id != team_id
                && e.domain != NavDomain::Air
                && sensors.is_entity_visible_visual_or_radar(self.player_slot, e.entity_id)
            {
                let aa_pen = self
                    .influence
                    .aa_coverage_at_world_cm(e.pos_x_cm, e.pos_y_cm);
                let val = (e.base_cost_credits / 10)
                    + if e.is_superweapon || e.is_hq_structure {
                        120
                    } else {
                        0
                    };
                let score = val - aa_pen;
                if score > best_score {
                    best_score = score;
                    best = Some((e.entity_id, e.pos_x_cm, e.pos_y_cm));
                }
            }
            i += 1;
        }
        best
    }

    #[allow(clippy::too_many_arguments)]
    fn run_layer4_micro_and_powers(
        &mut self,
        turn_id: u32,
        summary: &PlayerOwnedSummary,
        terrain: &TerrainGrid,
        sensors: &SensorGrid4Hz,
        ghost_map: &PerPlayerGhostMap,
        economy: &EconomyProductionSystem,
        entities: &SparseSet<EntityState>,
        ballistics: &BallisticsArena384,
        balance: &BalanceMatrix,
        power_cooldown_ticks: &[u16; 6],
        cmd_buf: &mut FixedAiCommandBuffer,
    ) {
        let ps = &economy.players[self.player_slot as usize];

        // 1. Overkill Avoidance Focus-Fire Micro
        if self.config.difficulty.enables_overkill_micro() {
            self.micro_overkill_avoidant_focus_fire(
                turn_id, ps.team_id, terrain, sensors, entities, balance, cmd_buf,
            );
        }

        // 2. Retreat <35% HP expensive vehicles to War Factory repair aura / HQ
        if self.config.difficulty.enables_retreat_micro() {
            self.micro_retreat_damaged_vehicles(turn_id, summary, entities, cmd_buf);
        }

        // 3. EMCON toggling on incoming ARM & Artillery telegraph dodging
        if self.config.difficulty.enables_emcon_and_dodge() {
            self.micro_emcon_and_artillery_dodge(turn_id, entities, ballistics, cmd_buf);
        }

        // 4. Unlock & Cast 3-Tier Commander XP Powers (`UnlockGeneralPower` + `CastGeneralPower`)
        self.micro_commander_powers(
            turn_id,
            summary,
            ps,
            sensors,
            entities,
            power_cooldown_ticks,
            cmd_buf,
        );

        // 5. Launch ready Superweapon against high-value visible / ghost cluster
        if ps.superweapon_ready
            && let Some((tx, ty)) = if summary.nearest_visible_enemy_id != INVALID_ENTITY_ID {
                Some((
                    summary.nearest_visible_enemy_x,
                    summary.nearest_visible_enemy_y,
                ))
            } else {
                self.find_nearest_ghost_target(ghost_map, summary)
            }
        {
            let _ = cmd_buf.push_command(
                CommandHeader {
                    turn_id,
                    player_slot: self.player_slot,
                    opcode: CommandOpcode::LaunchSuperweapon,
                    target_x_cm: tx,
                    target_y_cm: ty,
                    ..CommandHeader::default()
                },
                &[],
            );
        }
    }

    fn resolve_unit_reachable_target_cm(
        unit_id: u32,
        tx_cm: i32,
        ty_cm: i32,
        terrain: &TerrainGrid,
        entities: &SparseSet<EntityState>,
    ) -> Option<(i32, i32)> {
        let u = entities.get(unit_id)?;
        if u.hp_current <= 0 {
            return None;
        }
        if u.domain == NavDomain::Air {
            return Some((tx_cm, ty_cm));
        }
        let mut src_tile = terrain.world_cm_to_clamped_tile(u.pos_x_cm, u.pos_y_cm);
        if terrain.domain_island_id(u.domain, src_tile.x, src_tile.y) == 0 {
            let mut snapped = None;
            let mut r: i32 = 1;
            'outer: while r <= 3 {
                let mut dy = -r;
                while dy <= r {
                    let mut dx = -r;
                    while dx <= r {
                        let nx = (src_tile.x as i32) + dx;
                        let ny = (src_tile.y as i32) + dy;
                        if terrain.in_bounds(nx, ny)
                            && terrain.domain_island_id(u.domain, nx as u16, ny as u16) != 0
                            && terrain.is_tile_passable_for(
                                nx as u16,
                                ny as u16,
                                u.domain,
                                u.clearance_tier,
                            )
                        {
                            snapped = Some(TileCoord::new(nx as u16, ny as u16));
                            break 'outer;
                        }
                        dx += 1;
                    }
                    dy += 1;
                }
                r += 1;
            }
            src_tile = snapped?;
        }
        match resolve_destination_with_radial_fallback(
            terrain,
            u.domain,
            u.clearance_tier,
            src_tile,
            tx_cm,
            ty_cm,
        ) {
            TargetTileResolution::Direct(t)
            | TargetTileResolution::SnappedRadial { tile: t, .. } => {
                Some((t.center_x_cm(), t.center_y_cm()))
            }
            TargetTileResolution::UnreachableIsolated => None,
        }
    }

    /// Selects non-doomed visible enemies in weapon range while respecting `in_flight_projected_damage`
    /// Overkill Avoidance (`0` heap allocations, `0` fog leaks).
    #[allow(clippy::too_many_arguments)]
    pub fn micro_overkill_avoidant_focus_fire(
        &self,
        turn_id: u32,
        team_id: u8,
        terrain: &TerrainGrid,
        sensors: &SensorGrid4Hz,
        entities: &SparseSet<EntityState>,
        balance: &BalanceMatrix,
        cmd_buf: &mut FixedAiCommandBuffer,
    ) {
        // Track extra damage reserved by commands issued within THIS same evaluation pass
        // so multiple AI units don't all pile onto the exact same wounded target.
        let mut local_reserved_ids = [INVALID_ENTITY_ID; 32];
        let mut local_reserved_dmg = [0_i32; 32];
        let mut local_reserved_len: u32 = 0;

        let slice = entities.as_slice();
        let len = slice.len() as u32;
        let mut i: u32 = 0;
        let mut issued: u32 = 0;

        while i < len && issued < 4 && (cmd_buf.len() as u32) < AI_MAX_COMMANDS_PER_TURN {
            let unit = &slice[i as usize];
            if unit.owner_slot != self.player_slot
                || unit.hp_current <= 0
                || unit.kind != EntityKind::Unit
                || unit.is_harvester
                || unit.native_weapon_count == 0
                || unit.stance == UnitStance::HoldFire
                || (unit.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) != 0
            {
                i += 1;
                continue;
            }

            let w = &unit.native_weapons[0];
            if !w.active || w.base_damage_hp <= 0 {
                i += 1;
                continue;
            }

            // Check if current explicit target is ALREADY doomed by in-flight projectiles
            let explicit_doomed = if unit.explicit_target_entity_id != INVALID_ENTITY_ID
                && let Some(cur_t) = entities.get(unit.explicit_target_entity_id)
            {
                let extra = Self::lookup_local_reserved(
                    &local_reserved_ids,
                    &local_reserved_dmg,
                    local_reserved_len,
                    cur_t.entity_id,
                );
                cur_t.hp_current.saturating_add(cur_t.shield_current)
                    <= cur_t.in_flight_projected_damage.saturating_add(extra)
            } else {
                false
            };

            if unit.explicit_target_entity_id != INVALID_ENTITY_ID && !explicit_doomed {
                i += 1;
                continue;
            }

            if let Some((best_tid, tx, ty, expected_dmg)) = Self::select_non_doomed_target(
                self.player_slot,
                team_id,
                unit,
                w,
                terrain,
                sensors,
                entities,
                balance,
                &local_reserved_ids,
                &local_reserved_dmg,
                local_reserved_len,
            ) && best_tid != unit.explicit_target_entity_id
            {
                let uid_arr = [unit.entity_id];
                if cmd_buf.push_command(
                    CommandHeader {
                        turn_id,
                        player_slot: self.player_slot,
                        opcode: CommandOpcode::AttackEntity,
                        target_entity_id: best_tid,
                        target_x_cm: tx,
                        target_y_cm: ty,
                        ..CommandHeader::default()
                    },
                    &uid_arr,
                ) {
                    Self::add_local_reserved(
                        &mut local_reserved_ids,
                        &mut local_reserved_dmg,
                        &mut local_reserved_len,
                        best_tid,
                        expected_dmg,
                    );
                    issued += 1;
                }
            }
            i += 1;
        }
    }

    fn lookup_local_reserved(ids: &[u32; 32], dmgs: &[i32; 32], len: u32, target_id: u32) -> i32 {
        let mut i: u32 = 0;
        while i < len {
            if ids[i as usize] == target_id {
                return dmgs[i as usize];
            }
            i += 1;
        }
        0
    }

    fn add_local_reserved(
        ids: &mut [u32; 32],
        dmgs: &mut [i32; 32],
        len: &mut u32,
        target_id: u32,
        dmg: i32,
    ) {
        let mut i: u32 = 0;
        while i < *len {
            if ids[i as usize] == target_id {
                dmgs[i as usize] = dmgs[i as usize].saturating_add(dmg);
                return;
            }
            i += 1;
        }
        if *len < 32 {
            ids[*len as usize] = target_id;
            dmgs[*len as usize] = dmg;
            *len += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn select_non_doomed_target(
        ai_slot: u8,
        ai_team: u8,
        unit: &EntityState,
        weapon: &crate::world::entity::NativeWeaponSlot,
        terrain: &TerrainGrid,
        sensors: &SensorGrid4Hz,
        entities: &SparseSet<EntityState>,
        balance: &BalanceMatrix,
        local_reserved_ids: &[u32; 32],
        local_reserved_dmg: &[i32; 32],
        local_reserved_len: u32,
    ) -> Option<(u32, i32, i32, i32)> {
        let atk_tile = terrain.world_cm_to_clamped_tile(unit.pos_x_cm, unit.pos_y_cm);
        let atk_elev = terrain.tile_at(atk_tile.x, atk_tile.y).base_elevation();

        let mut best_score = i64::MIN;
        let mut best: Option<(u32, i32, i32, i32)> = None;

        let slice = entities.as_slice();
        let len = slice.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let cand = &slice[i as usize];
            if cand.hp_current <= 0
                || cand.owner_slot == NEUTRAL_OWNER_SLOT
                || cand.owner_slot == ai_slot
                || cand.team_id == ai_team
                || (cand.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) != 0
            {
                i += 1;
                continue;
            }
            if !sensors.is_entity_visible_visual_or_radar(ai_slot, cand.entity_id) {
                i += 1;
                continue;
            }
            if !crate::combat::airfield_fsm::can_weapon_engage_entity(weapon, cand) {
                i += 1;
                continue;
            }

            let cand_tile = terrain.world_cm_to_clamped_tile(cand.pos_x_cm, cand.pos_y_cm);
            let cand_elev = terrain.tile_at(cand_tile.x, cand_tile.y).base_elevation();
            let eff_range = SensorGrid4Hz::apply_high_ground_weapon_range_cm(
                weapon.range_cm,
                atk_elev,
                cand_elev,
                unit.domain,
            );
            let dx = (cand.pos_x_cm - unit.pos_x_cm) as i64;
            let dy = (cand.pos_y_cm - unit.pos_y_cm) as i64;
            if dx * dx + dy * dy > (eff_range as i64) * (eff_range as i64) {
                i += 1;
                continue;
            }

            let extra_res = Self::lookup_local_reserved(
                local_reserved_ids,
                local_reserved_dmg,
                local_reserved_len,
                cand.entity_id,
            );
            let total_projected = cand.in_flight_projected_damage.saturating_add(extra_res);
            let surviving_hp = cand.hp_current.saturating_add(cand.shield_current);
            // Overkill Avoidance: NEVER focus-fire an enemy already doomed by incoming projectiles!
            if surviving_hp <= total_projected {
                i += 1;
                continue;
            }

            let eff_bps = balance.base_multiplier_bps(weapon.damage_type, cand.armor_class);
            let expected_dmg = (((weapon.base_damage_hp as i64) * (eff_bps as i64))
                / (BPS_SCALE as i64))
                .max(1) as i32;
            let hp_rem_after_projected = (surviving_hp - total_projected).max(1);
            // Focus-fire wounded high-value non-doomed target
            let value_bonus = (cand.base_cost_credits / 10) as i64;
            let wounded_bonus = (10_000_i64 / (hp_rem_after_projected as i64)).min(500);
            let score = (eff_bps as i64) + value_bonus + wounded_bonus;

            if score > best_score {
                best_score = score;
                best = Some((cand.entity_id, cand.pos_x_cm, cand.pos_y_cm, expected_dmg));
            }
            i += 1;
        }
        best
    }

    fn micro_retreat_damaged_vehicles(
        &self,
        turn_id: u32,
        summary: &PlayerOwnedSummary,
        entities: &SparseSet<EntityState>,
        cmd_buf: &mut FixedAiCommandBuffer,
    ) {
        let mut repair_x = summary.home_x_cm;
        let mut repair_y = summary.home_y_cm;
        let slice = entities.as_slice();
        let len = slice.len() as u32;
        let mut ri: u32 = 0;
        while ri < len {
            let s = &slice[ri as usize];
            if s.owner_slot == self.player_slot
                && s.hp_current > 0
                && s.is_completed_structure()
                && s.is_war_factory
            {
                repair_x = s.pos_x_cm;
                repair_y = s.pos_y_cm;
                break;
            }
            ri += 1;
        }

        let mut retreat_ids = [0_u32; 16];
        let mut retreat_len: u32 = 0;
        let mut i: u32 = 0;
        while i < len && retreat_len < 16 {
            let e = &slice[i as usize];
            if e.owner_slot == self.player_slot
                && e.hp_current > 0
                && e.kind == EntityKind::Unit
                && e.domain != NavDomain::Air
                && !e.is_harvester
                && !e.is_mcr_unit
                && e.base_cost_credits >= 800
                && e.stance != UnitStance::HoldPosition
                && e.hp_current * 100 < e.hp_max_effective * 35
            {
                let dx = (e.pos_x_cm - repair_x) as i64;
                let dy = (e.pos_y_cm - repair_y) as i64;
                if dx * dx + dy * dy > 900 * 900 {
                    retreat_ids[retreat_len as usize] = e.entity_id;
                    retreat_len += 1;
                }
            }
            i += 1;
        }

        if retreat_len > 0 {
            let _ = cmd_buf.push_command(
                CommandHeader {
                    turn_id,
                    player_slot: self.player_slot,
                    opcode: CommandOpcode::RetreatToRepair,
                    target_x_cm: repair_x,
                    target_y_cm: repair_y,
                    ..CommandHeader::default()
                },
                &retreat_ids[0..retreat_len as usize],
            );
        }
    }

    fn micro_emcon_and_artillery_dodge(
        &mut self,
        turn_id: u32,
        entities: &SparseSet<EntityState>,
        ballistics: &BallisticsArena384,
        cmd_buf: &mut FixedAiCommandBuffer,
    ) {
        let p_slots = ballistics.slots();
        let slice = entities.as_slice();
        let len = slice.len() as u32;

        // 1. EMCON toggle when ARM missile approaches own radar/SAM unit
        if self.emcon_cooldown_ticks == 0 {
            let mut emcon_ids = [0_u32; 8];
            let mut emcon_len: u32 = 0;

            let mut pi: u32 = 0;
            while pi < 384 {
                let p = &p_slots[pi as usize];
                if p.active
                    && (p.flags & ProjectileFlags::ANTI_RADIATION_ARM) != 0
                    && p.shooter_owner_slot != self.player_slot
                {
                    let mut ei: u32 = 0;
                    while ei < len && emcon_len < 8 {
                        let e = &slice[ei as usize];
                        if e.owner_slot == self.player_slot
                            && e.hp_current > 0
                            && e.radar_radius_cm > 0
                            && (e.status_flags & EntityStatusFlags::EMCON_ACTIVE) == 0
                        {
                            let dx = (p.pos_x_cm - e.pos_x_cm) as i64;
                            let dy = (p.pos_y_cm - e.pos_y_cm) as i64;
                            if dx * dx + dy * dy <= 1_800 * 1_800 {
                                emcon_ids[emcon_len as usize] = e.entity_id;
                                emcon_len += 1;
                            }
                        }
                        ei += 1;
                    }
                }
                pi += 1;
            }
            if emcon_len > 0 {
                let _ = cmd_buf.push_command(
                    CommandHeader {
                        turn_id,
                        player_slot: self.player_slot,
                        opcode: CommandOpcode::ToggleEmcon,
                        ..CommandHeader::default()
                    },
                    &emcon_ids[0..emcon_len as usize],
                );
                self.emcon_cooldown_ticks = 80;
            }
        }

        // 2. Dodge incoming BallisticArc artillery impacts
        let mut dodge_issued: u32 = 0;
        let mut pi: u32 = 0;
        while pi < 384 && dodge_issued < 2 {
            let p = &p_slots[pi as usize];
            if p.active
                && p.archetype == ProjectileArchetype::BallisticArc
                && p.shooter_owner_slot != self.player_slot
                && p.ttl_ticks <= 25
            {
                let danger_r = p.splash_radius_cm.max(300) + 300;
                let danger_sq = (danger_r as i64) * (danger_r as i64);
                let mut dodge_ids = [0_u32; 8];
                let mut dodge_len: u32 = 0;
                let mut ei: u32 = 0;
                while ei < len && dodge_len < 8 {
                    let e = &slice[ei as usize];
                    if e.owner_slot == self.player_slot
                        && e.hp_current > 0
                        && e.kind == EntityKind::Unit
                        && e.domain != NavDomain::Air
                        && e.base_speed_cm_per_sec >= 400
                    {
                        let dx = (e.pos_x_cm - p.goal_x_cm) as i64;
                        let dy = (e.pos_y_cm - p.goal_y_cm) as i64;
                        if dx * dx + dy * dy <= danger_sq {
                            dodge_ids[dodge_len as usize] = e.entity_id;
                            dodge_len += 1;
                        }
                    }
                    ei += 1;
                }
                if dodge_len > 0 {
                    let off_x = if (self.wave_counter & 1) == 0 {
                        900
                    } else {
                        -900
                    };
                    let off_y = 600;
                    let _ = cmd_buf.push_command(
                        CommandHeader {
                            turn_id,
                            player_slot: self.player_slot,
                            opcode: CommandOpcode::Move,
                            target_x_cm: (p.goal_x_cm + off_x).max(TILE_SIZE_CM),
                            target_y_cm: (p.goal_y_cm + off_y).max(TILE_SIZE_CM),
                            ..CommandHeader::default()
                        },
                        &dodge_ids[0..dodge_len as usize],
                    );
                    dodge_issued += 1;
                }
            }
            pi += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn micro_commander_powers(
        &self,
        turn_id: u32,
        summary: &PlayerOwnedSummary,
        ps: &crate::world::economy_production::PlayerEconomyState,
        sensors: &SensorGrid4Hz,
        entities: &SparseSet<EntityState>,
        power_cooldown_ticks: &[u16; 6],
        cmd_buf: &mut FixedAiCommandBuffer,
    ) {
        // 1. Unlock next available General Power if XP >= unlock_xp_cost
        if ps.commander_xp_points > 0 {
            let mut gi: u32 = 0;
            while gi < (self.catalog.power_count as u32) {
                let gp = self.catalog.powers[gi as usize];
                let mask_bit = 1_u16 << (gp.power_index & 0x0F);
                if (ps.unlocked_powers_mask & mask_bit) == 0
                    && ps.commander_xp_points >= gp.unlock_xp_cost
                {
                    let _ = cmd_buf.push_command(
                        CommandHeader {
                            turn_id,
                            player_slot: self.player_slot,
                            opcode: CommandOpcode::UnlockGeneralPower,
                            flags: gp.unlock_xp_cost as u16,
                            primary_id: gp.power_index as u32,
                            ..CommandHeader::default()
                        },
                        &[],
                    );
                    break;
                }
                gi += 1;
            }
        }

        // 2. Cast unlocked powers when off cooldown
        let mut gi: u32 = 0;
        while gi < (self.catalog.power_count as u32) {
            let gp = self.catalog.powers[gi as usize];
            let pidx = (gp.power_index & 0x07) as u32;
            if pidx < 6
                && (ps.unlocked_powers_mask & (1_u16 << pidx)) != 0
                && power_cooldown_ticks[pidx as usize] == 0
            {
                let target_opt: Option<(i32, i32)> = match pidx {
                    0 => self
                        .influence
                        .best_frontier_chunk_cm(summary.home_x_cm, summary.home_y_cm),
                    1 => self.find_damaged_friendly_center(entities),
                    2 | 3 => {
                        if summary.nearest_visible_enemy_id != INVALID_ENTITY_ID {
                            Some((
                                summary.nearest_visible_enemy_x,
                                summary.nearest_visible_enemy_y,
                            ))
                        } else {
                            None
                        }
                    }
                    _ => {
                        if summary.nearest_visible_enemy_id != INVALID_ENTITY_ID {
                            Some((
                                (summary.home_x_cm + summary.nearest_visible_enemy_x) / 2,
                                (summary.home_y_cm + summary.nearest_visible_enemy_y) / 2,
                            ))
                        } else {
                            let _ = sensors;
                            None
                        }
                    }
                };
                if let Some((tx, ty)) = target_opt {
                    let _ = cmd_buf.push_command(
                        CommandHeader {
                            turn_id,
                            player_slot: self.player_slot,
                            opcode: CommandOpcode::CastGeneralPower,
                            primary_id: pidx,
                            target_entity_id: self.catalog.default_airdrop_infantry_proto,
                            target_x_cm: tx,
                            target_y_cm: ty,
                            ..CommandHeader::default()
                        },
                        &[],
                    );
                    break;
                }
            }
            gi += 1;
        }
    }

    fn find_damaged_friendly_center(
        &self,
        entities: &SparseSet<EntityState>,
    ) -> Option<(i32, i32)> {
        let slice = entities.as_slice();
        let mut i: u32 = 0;
        while i < (slice.len() as u32) {
            let e = &slice[i as usize];
            if e.owner_slot == self.player_slot
                && e.hp_current > 0
                && e.hp_current * 100 < e.hp_max_effective * 70
            {
                return Some((e.pos_x_cm, e.pos_y_cm));
            }
            i += 1;
        }
        None
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u8(u8::from(self.enabled));
        h.write_u8(self.player_slot);
        if !self.enabled {
            return;
        }
        h.write_u8(self.config.difficulty as u8);
        h.write_u8(self.config.personality as u8);
        h.write_i32_le(self.config.weather.air_priority_bps);
        h.write_i32_le(self.config.weather.stealth_ambush_bonus_bps);
        h.write_i32_le(self.config.weather.recon_priority_bps);
        h.write_i32_le(self.config.weather.artillery_caution_bps);
        h.write_u32_le(self.config.sub_commander_hash);
        self.catalog.hash_into(h);
        self.influence.hash_into(h);
        self.telemetry.hash_into(h);
        h.write_u32_le(self.wave_counter);
        h.write_u32_le(self.scout_entity_id);
        h.write_u16_le(self.committed_frontier_cidx);
        h.write_u16_le(self.emcon_cooldown_ticks);
        h.write_u16_le(self.tunnel_attempt_cooldown);
        h.write_u32_le(self.last_attack_wave_tick);
        h.write_u32_le(self.commands_emitted_total);
    }
}

impl SnapshotSerialize for AiCommander4Layer {
    fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_bool(self.enabled)?;
        w.write_u8(self.player_slot)?;
        if !self.enabled {
            return Ok(());
        }
        w.write_u8(self.config.difficulty as u8)?;
        w.write_u8(self.config.personality as u8)?;
        w.write_i32_le(self.config.weather.air_priority_bps)?;
        w.write_i32_le(self.config.weather.stealth_ambush_bonus_bps)?;
        w.write_i32_le(self.config.weather.recon_priority_bps)?;
        w.write_i32_le(self.config.weather.artillery_caution_bps)?;
        w.write_u32_le(self.config.sub_commander_hash)?;
        self.catalog.write_to_snapshot(w)?;
        self.influence.write_to_snapshot(w)?;
        self.telemetry.write_to_snapshot(w)?;
        w.write_u32_le(self.wave_counter)?;
        w.write_u32_le(self.scout_entity_id)?;
        w.write_u16_le(self.committed_frontier_cidx)?;
        w.write_u16_le(self.emcon_cooldown_ticks)?;
        w.write_u16_le(self.tunnel_attempt_cooldown)?;
        w.write_u32_le(self.last_attack_wave_tick)?;
        w.write_u32_le(self.commands_emitted_total)?;
        Ok(())
    }

    fn read_from_snapshot(r: &mut SnapshotReader<'_>) -> Result<Self, SnapshotError> {
        let enabled = r.read_bool()?;
        let player_slot = r.read_u8()?;
        let mut out = Self::new(player_slot);
        if !enabled {
            return Ok(out);
        }
        let difficulty = AiDifficulty::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
        let personality = AiPersonality::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
        let weather = AiWeatherModifiers {
            air_priority_bps: r.read_i32_le()?,
            stealth_ambush_bonus_bps: r.read_i32_le()?,
            recon_priority_bps: r.read_i32_le()?,
            artillery_caution_bps: r.read_i32_le()?,
        };
        let sub_commander_hash = r.read_u32_le()?;
        out.enabled = true;
        out.config = AiPlayerConfig {
            difficulty,
            personality,
            weather,
            sub_commander_hash,
        };
        out.catalog = AiCatalog::read_from_snapshot(r)?;
        out.influence.read_from_snapshot(r)?;
        out.telemetry = CounterTelemetry30s::read_from_snapshot(r)?;
        out.wave_counter = r.read_u32_le()?;
        out.scout_entity_id = r.read_u32_le()?;
        out.committed_frontier_cidx = r.read_u16_le()?;
        out.emcon_cooldown_ticks = r.read_u16_le()?;
        out.tunnel_attempt_cooldown = r.read_u16_le()?;
        out.last_attack_wave_tick = r.read_u32_le()?;
        out.commands_emitted_total = r.read_u32_le()?;
        Ok(out)
    }
}

/// Fixed-capacity arena holding `MAX_PLAYERS = 8` AI commander slots (`0` mid-tick heap allocs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiArena {
    pub slots: [AiCommander4Layer; 8],
}

impl Default for AiArena {
    fn default() -> Self {
        Self::new()
    }
}

impl AiArena {
    pub fn new() -> Self {
        Self {
            slots: [
                AiCommander4Layer::new(0),
                AiCommander4Layer::new(1),
                AiCommander4Layer::new(2),
                AiCommander4Layer::new(3),
                AiCommander4Layer::new(4),
                AiCommander4Layer::new(5),
                AiCommander4Layer::new(6),
                AiCommander4Layer::new(7),
            ],
        }
    }

    pub fn has_any_enabled(&self) -> bool {
        let mut i: u32 = 0;
        while i < MAX_PLAYERS {
            if self.slots[i as usize].enabled {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        let any = self.has_any_enabled();
        h.write_u8(u8::from(any));
        if !any {
            return;
        }
        let mut i: u32 = 0;
        while i < MAX_PLAYERS {
            self.slots[i as usize].hash_into(h);
            i += 1;
        }
    }

    pub fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        let mut i: u32 = 0;
        while i < MAX_PLAYERS {
            self.slots[i as usize].write_to_snapshot(w)?;
            i += 1;
        }
        Ok(())
    }

    pub fn read_from_snapshot(&mut self, r: &mut SnapshotReader<'_>) -> Result<(), SnapshotError> {
        let mut i: u32 = 0;
        while i < MAX_PLAYERS {
            self.slots[i as usize] = AiCommander4Layer::read_from_snapshot(r)?;
            i += 1;
        }
        Ok(())
    }
}
