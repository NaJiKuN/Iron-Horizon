use alloc::vec;
use alloc::vec::Vec;

use wire_protocol::{CommandHeader, CommandOpcode};

use crate::data::balance_matrix::{ArmorClass, BPS_SCALE};
use crate::data::faction_registry::{
    AltitudeBand, BuildLineKind, ProductionCategory, prototype_hash_id_from_str,
};
use crate::data::socket_tables::{CANONICAL_SOUTH_FACING_CDEG, SocketTables};
use crate::pathfinding::terrain_grid::{ELEVATION_STEP_CM, TILE_SIZE_CM, TerrainGrid};
use crate::pathfinding::tile_packed::{NavDomain, PassabilityBits};
use crate::serialization::codec::DeterministicXxh64;
use crate::serialization::lz4_snapshot::{SnapshotError, SnapshotReader, SnapshotWriter};
use crate::world::entity::{
    BuildingUpgradeFlags, EntityKind, EntityState, EntityStatusFlags, FireportProxyState,
    NEUTRAL_OWNER_SLOT, NativeWeaponSlot, VeterancyRank,
};
pub use crate::world::harvester_tunnel::{
    BRIDGE_REPAIR_COST_CREDITS, BRIDGE_REPAIR_DURATION_TICKS, BridgeRepairJob,
    HarvesterAgentRecord, HarvesterPhase, LogisticsAndTunnelArena, PlayerTunnelPocket,
    RefineryDockState, SupplyNodeSlotState, TunnelHubThrottleRecord, TunnelPlacementError,
    tunnel_unit_slot_weight, validate_hfs_tunnel_bore_placement,
};
use crate::world::sparse_set::{INVALID_ENTITY_ID, SparseSet};

pub const MAX_PLAYERS: u32 = 8;
pub const MAX_REGISTERED_PROTOTYPES: u32 = 192;
pub const MAX_PRODUCER_QUEUES: u32 = 128;
pub const MAX_UNIT_QUEUE_DEPTH: u32 = 8;
pub const MAX_ACTIVE_UPGRADE_JOBS: u32 = 64;
pub const MAX_SUB_COMMANDER_DISABLED_UNITS: u32 = 8;
pub const MAX_TRACKED_EXCLUSIVE_PROTOTYPES: u32 = 32;
pub const MAX_SCENARIO_LOCKED_PROTOTYPES: u32 = 128;
pub const MAX_PRODUCED_UNITS_PER_TICK: u32 = 16;
pub const SUB_COMMANDER_CAT_INFANTRY: u32 = 0;
pub const SUB_COMMANDER_CAT_VEHICLES: u32 = 1;
pub const SUB_COMMANDER_CAT_AIR: u32 = 2;
pub const SUB_COMMANDER_CAT_NAVAL: u32 = 3;
pub const SUB_COMMANDER_CAT_STRUCTURE: u32 = 4;
pub const SUB_COMMANDER_CAT_SUPERWEAPON: u32 = 5;

pub const MCR_RECOVERY_CREDIT_THRESHOLD: i32 = 2_500;
pub const ZERO_STRUCTURES_REVEAL_TICKS: u16 = 1_800; // 90s at 20 Hz
pub const INFILTRATOR_BLACKOUT_TICKS: u16 = 350; // 17.5s power sabotage
pub const STALEMATE_QUIET_THRESHOLD_TICKS: u32 = 6_000; // 5 min at 20 Hz
pub const STALEMATE_WARNING_COUNTDOWN_TICKS: u16 = 2_400; // 2 min at 20 Hz
pub const MAX_LATE_ECON_PER_PLAYER: u8 = 3;

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum PowerGridTier {
    #[default]
    Normal = 0,
    LowPower = 1,
    TotalBlackout = 2,
}

impl PowerGridTier {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Normal),
            1 => Some(Self::LowPower),
            2 => Some(Self::TotalBlackout),
            _ => None,
        }
    }

    pub const fn production_speed_bps(self) -> u32 {
        match self {
            Self::Normal => 10_000,
            Self::LowPower => 6_000,      // -40% build/production speed
            Self::TotalBlackout => 4_000, // -60% build/production speed
        }
    }

    pub const fn late_econ_yield_bps(self) -> i32 {
        match self {
            Self::Normal => 10_000,
            Self::LowPower => 5_000,      // -50% Late-Econ output
            Self::TotalBlackout => 4_000, // -60% Late-Econ output
        }
    }

    pub const fn energy_defense_rof_bps(self) -> i32 {
        match self {
            Self::Normal => 10_000,
            Self::LowPower => 5_000,  // 50% RoF
            Self::TotalBlackout => 0, // 100% disabled
        }
    }

    pub const fn radar_and_domes_online(self) -> bool {
        matches!(self, Self::Normal)
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum MatchOutcome {
    #[default]
    Ongoing = 0,
    Victory = 1,
    Defeat = 2,
    DrawNoContest = 3,
}

impl MatchOutcome {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Ongoing),
            1 => Some(Self::Victory),
            2 => Some(Self::Defeat),
            3 => Some(Self::DrawNoContest),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum MatchEndReason {
    #[default]
    None = 0,
    Elimination = 1,
    Surrender = 2,
    ScenarioObjective = 3,
    DesyncNoContest = 4,
    StalemateDraw = 5,
}

impl MatchEndReason {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::Elimination),
            2 => Some(Self::Surrender),
            3 => Some(Self::ScenarioObjective),
            4 => Some(Self::DesyncNoContest),
            5 => Some(Self::StalemateDraw),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct StructureRuntimeSpec {
    pub prototype_hash_id: u32,
    pub archetype_id: u16,
    pub armor_class: ArmorClass,
    pub build_line: BuildLineKind,
    pub footprint_w: u8,
    pub footprint_h: u8,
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
    pub is_hfs_tunnel_hub: bool,
    pub fireport_capacity: u8,
    pub native_weapon_count: u8,
    pub native_weapons: [NativeWeaponSlot; 2],
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct UnitRuntimeSpec {
    pub prototype_hash_id: u32,
    pub archetype_id: u16,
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
    pub required_sub_commander_hash: u32,
    pub producer_hashes: [u32; 2],
    pub fireport_capacity: u8,
    pub native_weapon_count: u8,
    pub native_weapons: [NativeWeaponSlot; 2],
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SubCommanderRuntimeProfile {
    pub sub_commander_hash: u32,
    pub cost_bps: i32,
    pub hp_bps: i32,
    pub damage_bps: i32,
    pub speed_bps: i32,
    pub build_time_bps: i32,
    /// `[0]=Infantry, [1]=Vehicles, [2]=Air, [3]=Naval, [4]=Structure, [5]=Superweapon`
    pub category_modifiers_bps: [i32; 6],
    pub disabled_unit_hashes: [u32; 8],
    pub disabled_unit_count: u8,
    pub exclusive_prototype_hash: u32,
}

impl Default for SubCommanderRuntimeProfile {
    fn default() -> Self {
        Self {
            sub_commander_hash: 0,
            cost_bps: BPS_SCALE,
            hp_bps: BPS_SCALE,
            damage_bps: BPS_SCALE,
            speed_bps: BPS_SCALE,
            build_time_bps: BPS_SCALE,
            category_modifiers_bps: [BPS_SCALE; 6],
            disabled_unit_hashes: [0; 8],
            disabled_unit_count: 0,
            exclusive_prototype_hash: 0,
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ScaffoldSlot {
    pub active: bool,
    pub paused: bool,
    pub entity_id: u32,
    pub prototype_hash_id: u32,
    pub total_cost_credits: i32,
    pub down_payment_credits: i32,
    pub paid_credits: i32,
    pub work_done_bps_ticks: u32,
    pub total_work_bps_ticks: u32,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct UnitQueueItem {
    pub unit_proto_hash: u32,
    pub total_cost_credits: i32,
    pub paid_credits: i32,
    pub work_done_bps_ticks: u32,
    pub total_work_bps_ticks: u32,
    pub is_mcr: bool,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ProducerQueueRecord {
    pub active: bool,
    pub paused: bool,
    pub producer_entity_id: u32,
    pub producer_proto_hash: u32,
    pub owner_slot: u8,
    pub category: ProductionCategory,
    pub has_custom_rally: bool,
    pub custom_rally_x_cm: i32,
    pub custom_rally_y_cm: i32,
    pub queue_len: u8,
    pub items: [UnitQueueItem; 8],
}

impl ProducerQueueRecord {
    pub fn total_remaining_ticks(&self) -> u32 {
        let mut total: u32 = 0;
        let mut i: u32 = 0;
        while i < (self.queue_len as u32) {
            let item = &self.items[i as usize];
            let rem_bps = item
                .total_work_bps_ticks
                .saturating_sub(item.work_done_bps_ticks);
            total = total.saturating_add(rem_bps.div_ceil(10_000));
            i += 1;
        }
        total
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct BuildingUpgradeJob {
    pub active: bool,
    pub paused: bool,
    pub target_entity_id: u32,
    pub owner_slot: u8,
    pub upgrade_flag_bit: u8,
    pub total_cost_credits: i32,
    pub paid_credits: i32,
    pub work_done_bps_ticks: u32,
    pub total_work_bps_ticks: u32,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerEconomyState {
    pub active: bool,
    pub eliminated: bool,
    pub surrendered: bool,
    pub team_id: u8,
    pub credits: i32,
    pub passive_subcredit_accum: i32, // 1/20th-credit accumulator (`20 == $1`)
    pub power_produced: i32,
    pub power_consumed: i32,
    pub power_tier: PowerGridTier,
    pub infiltrator_blackout_ticks: u16,
    pub superweapon_countdown_ticks: u16,
    pub superweapon_ready: bool,
    pub commander_xp_points: u8,
    pub commander_xp_credits_progress: i32,
    pub unlocked_powers_mask: u16,
    pub researched_doctrine_id: u32,
    pub doctrine_in_progress_id: u32,
    pub doctrine_paid_credits: i32,
    pub doctrine_total_cost: i32,
    pub doctrine_work_done_bps_ticks: u32,
    pub doctrine_total_work_bps_ticks: u32,
    pub category_rally_x_cm: [i32; 4],
    pub category_rally_y_cm: [i32; 4],
    pub scaffolds: [ScaffoldSlot; 2], // [0]=BaseAndTech, [1]=DefensesAndStrategic
    pub zero_structures_ticks: u16,
    pub global_revealed: bool,
    pub hq_proto_hash: u32,
    pub mcr_proto_hash: u32,
    pub sub_commander: SubCommanderRuntimeProfile,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct StalemateDetector {
    pub enabled: bool,
    pub quiet_ticks: u32,
    pub stalemate_warning_ticks: u16,
    pub activity_this_tick: bool,
    pub triggered_draw: bool,
}

impl StalemateDetector {
    pub const fn new(enabled: bool) -> Self {
        Self {
            enabled,
            quiet_ticks: 0,
            stalemate_warning_ticks: 0,
            activity_this_tick: false,
            triggered_draw: false,
        }
    }

    pub fn reset_on_qualifying_activity(&mut self) {
        if !self.enabled || self.triggered_draw {
            return;
        }
        self.quiet_ticks = 0;
        self.stalemate_warning_ticks = 0;
        self.activity_this_tick = true;
    }

    /// Records combat damage (`hp_or_shield_damage > 0`) and resets the Stalemate Detector
    /// **STRICTLY ONLY** when dealt by an active player (`!= NEUTRAL_OWNER_SLOT`) to an active
    /// opposing-team player's entity (`victim_owner_slot != NEUTRAL_OWNER_SLOT && attacker_team_id != victim_team_id`).
    /// Excludes `Overcharge` self-wear, self/allied splash, and neutral props/bridges/garrisons!
    pub fn record_combat_damage(
        &mut self,
        attacker_owner_slot: u8,
        attacker_team_id: u8,
        victim_owner_slot: u8,
        victim_team_id: u8,
        victim_kind: EntityKind,
        hp_or_shield_damage: i32,
    ) {
        if hp_or_shield_damage <= 0 {
            return;
        }
        if attacker_owner_slot == NEUTRAL_OWNER_SLOT || victim_owner_slot == NEUTRAL_OWNER_SLOT {
            return;
        }
        if matches!(
            victim_kind,
            EntityKind::NeutralSupplyNode
                | EntityKind::NeutralGarrison
                | EntityKind::NeutralTechOilDerrick
        ) {
            return;
        }
        if attacker_team_id == victim_team_id || attacker_owner_slot == victim_owner_slot {
            return;
        }
        self.reset_on_qualifying_activity();
    }

    pub fn step_tick(&mut self) -> bool {
        if !self.enabled || self.triggered_draw {
            self.activity_this_tick = false;
            return false;
        }
        if self.activity_this_tick {
            self.quiet_ticks = 0;
            self.stalemate_warning_ticks = 0;
            self.activity_this_tick = false;
            return false;
        }

        if self.quiet_ticks < STALEMATE_QUIET_THRESHOLD_TICKS {
            self.quiet_ticks += 1;
            if self.quiet_ticks == STALEMATE_QUIET_THRESHOLD_TICKS {
                self.stalemate_warning_ticks = STALEMATE_WARNING_COUNTDOWN_TICKS;
            }
            false
        } else if self.stalemate_warning_ticks > 1 {
            self.stalemate_warning_ticks -= 1;
            false
        } else {
            self.stalemate_warning_ticks = 0;
            self.triggered_draw = true;
            true
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EconomyCommandError {
    InactiveOrEliminatedPlayer,
    UnknownPrototypeHash(u32),
    BuildLineBusy,
    InsufficientDownPayment { required: i32, available: i32 },
    FootprintOutOfBoundsOrBlocked,
    OutsideBuildRadius,
    TunnelPlacementInvalid(TunnelPlacementError),
    CapExceeded,
    InvalidTargetEntity,
    QueueFullOrEmpty,
    DoctrineAlreadyLocked,
    InsufficientXpOrAlreadyUnlocked,
    InvalidBridgeTarget,
    PrototypeRestrictedBySubCommander(u32),
}

#[derive(Copy, Clone, Debug, Default)]
struct DrainConsumerRef {
    kind: u8, // 0=Scaffold, 1=ProducerQueue, 2=BuildingUpgrade, 3=Doctrine
    index: u16,
    want_credits: i32,
    alloc_credits: i32,
}

pub struct EconomyProductionSystem {
    pub players: [PlayerEconomyState; 8],
    pub structure_specs: Vec<StructureRuntimeSpec>,
    pub structure_spec_count: u32,
    pub unit_specs: Vec<UnitRuntimeSpec>,
    pub unit_spec_count: u32,
    pub producer_queues: Vec<ProducerQueueRecord>,
    pub producer_queue_count: u32,
    pub upgrade_jobs: [BuildingUpgradeJob; 64],
    pub logistics: LogisticsAndTunnelArena,
    pub stalemate: StalemateDetector,
    pub match_outcome_by_slot: [MatchOutcome; 8],
    pub match_end_reason: MatchEndReason,
    pub winning_team_id: u8,
    pub next_entity_id: u32,
    pub hfs_subterranean_doctrine_id: u32,
    pub vid_grid_overclock_doctrine_id: u32,
    hq_harvester_pairs: [(u32, u32); 16],
    hq_harvester_pair_count: u32,
    exclusive_prototypes: [(u32, u32); 32],
    exclusive_prototype_count: u32,
    pub disable_auto_elimination: bool,
    pub scenario_locked_prototypes: [(u8, u32); 128],
    pub scenario_locked_count: u32,
    pub produced_units_this_tick: [(u8, u32); 16],
    pub produced_units_this_tick_count: u8,
    consumer_scratch: [DrainConsumerRef; 40],
}

impl EconomyProductionSystem {
    pub fn new(enable_stalemate_detector: bool) -> Self {
        Self {
            players: [PlayerEconomyState::default(); 8],
            structure_specs: vec![
                StructureRuntimeSpec::default();
                MAX_REGISTERED_PROTOTYPES as usize
            ],
            structure_spec_count: 0,
            unit_specs: vec![UnitRuntimeSpec::default(); MAX_REGISTERED_PROTOTYPES as usize],
            unit_spec_count: 0,
            producer_queues: vec![ProducerQueueRecord::default(); MAX_PRODUCER_QUEUES as usize],
            producer_queue_count: 0,
            upgrade_jobs: [BuildingUpgradeJob::default(); 64],
            logistics: LogisticsAndTunnelArena::new(),
            stalemate: StalemateDetector::new(enable_stalemate_detector),
            match_outcome_by_slot: [MatchOutcome::Ongoing; 8],
            match_end_reason: MatchEndReason::None,
            winning_team_id: 0xFF,
            next_entity_id: 1,
            hfs_subterranean_doctrine_id: prototype_hash_id_from_str("Subterranean_Logistics"),
            vid_grid_overclock_doctrine_id: prototype_hash_id_from_str("Grid_Overclock"),
            hq_harvester_pairs: [(0, 0); 16],
            hq_harvester_pair_count: 0,
            exclusive_prototypes: [(0, 0); 32],
            exclusive_prototype_count: 0,
            disable_auto_elimination: false,
            scenario_locked_prototypes: [(0, 0); 128],
            scenario_locked_count: 0,
            produced_units_this_tick: [(0, 0); 16],
            produced_units_this_tick_count: 0,
            consumer_scratch: [DrainConsumerRef::default(); 40],
        }
    }

    pub fn clear_scenario_locks(&mut self) {
        self.scenario_locked_prototypes = [(0, 0); 128];
        self.scenario_locked_count = 0;
    }

    pub fn lock_prototype_for_slot(&mut self, slot: u8, proto_hash: u32) {
        if (slot as u32) >= MAX_PLAYERS || proto_hash == 0 {
            return;
        }
        let mut i: u32 = 0;
        while i < self.scenario_locked_count {
            let (s, h) = self.scenario_locked_prototypes[i as usize];
            if s == slot && h == proto_hash {
                return;
            }
            i += 1;
        }
        if self.scenario_locked_count < MAX_SCENARIO_LOCKED_PROTOTYPES {
            self.scenario_locked_prototypes[self.scenario_locked_count as usize] =
                (slot, proto_hash);
            self.scenario_locked_count += 1;
        }
    }

    pub fn unlock_prototype_for_slot(&mut self, slot: u8, proto_hash: u32) {
        let mut i: u32 = 0;
        while i < self.scenario_locked_count {
            let (s, h) = self.scenario_locked_prototypes[i as usize];
            if s == slot && h == proto_hash {
                let last = self.scenario_locked_count - 1;
                self.scenario_locked_prototypes[i as usize] =
                    self.scenario_locked_prototypes[last as usize];
                self.scenario_locked_prototypes[last as usize] = (0, 0);
                self.scenario_locked_count = last;
                return;
            }
            i += 1;
        }
    }

    pub fn is_prototype_locked_for_slot(&self, slot: u8, proto_hash: u32) -> bool {
        if (slot as u32) >= MAX_PLAYERS || proto_hash == 0 {
            return false;
        }
        let mut i: u32 = 0;
        while i < self.scenario_locked_count {
            let (s, h) = self.scenario_locked_prototypes[i as usize];
            if s == slot && h == proto_hash {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn register_exclusive_prototype(
        &mut self,
        unit_proto_hash: u32,
        owning_sub_commander_hash: u32,
    ) {
        if unit_proto_hash == 0 || owning_sub_commander_hash == 0 {
            return;
        }
        let mut i: u32 = 0;
        while i < self.exclusive_prototype_count {
            if self.exclusive_prototypes[i as usize].0 == unit_proto_hash {
                self.exclusive_prototypes[i as usize].1 = owning_sub_commander_hash;
                return;
            }
            i += 1;
        }
        if self.exclusive_prototype_count < MAX_TRACKED_EXCLUSIVE_PROTOTYPES {
            self.exclusive_prototypes[self.exclusive_prototype_count as usize] =
                (unit_proto_hash, owning_sub_commander_hash);
            self.exclusive_prototype_count += 1;
        }
    }

    pub fn configure_player_sub_commander_profile(
        &mut self,
        slot: u8,
        profile: SubCommanderRuntimeProfile,
    ) {
        if (slot as u32) >= MAX_PLAYERS {
            return;
        }
        if profile.exclusive_prototype_hash != 0 && profile.sub_commander_hash != 0 {
            self.register_exclusive_prototype(
                profile.exclusive_prototype_hash,
                profile.sub_commander_hash,
            );
        }
        self.players[slot as usize].sub_commander = profile;
    }

    pub fn can_player_produce_unit(&self, slot: u8, unit_proto_hash: u32) -> bool {
        if (slot as u32) >= MAX_PLAYERS {
            return false;
        }
        if self.is_prototype_locked_for_slot(slot, unit_proto_hash) {
            return false;
        }
        let sc = &self.players[slot as usize].sub_commander;
        if let Some(uspec) = self.find_unit_spec(unit_proto_hash)
            && uspec.required_sub_commander_hash != 0
            && uspec.required_sub_commander_hash != sc.sub_commander_hash
        {
            return false;
        }
        let mut e_i: u32 = 0;
        while e_i < self.exclusive_prototype_count {
            let (u_hash, req_sc_hash) = self.exclusive_prototypes[e_i as usize];
            if u_hash == unit_proto_hash && req_sc_hash != sc.sub_commander_hash {
                return false;
            }
            e_i += 1;
        }
        let disabled_len = (sc.disabled_unit_count as u32).min(MAX_SUB_COMMANDER_DISABLED_UNITS);
        let mut d_i: u32 = 0;
        while d_i < disabled_len {
            if sc.disabled_unit_hashes[d_i as usize] == unit_proto_hash {
                return false;
            }
            d_i += 1;
        }
        true
    }

    pub fn effective_unit_cost(&self, slot: u8, spec: &UnitRuntimeSpec) -> i32 {
        if spec.cost_credits <= 0 {
            return 0;
        }
        if (slot as u32) >= MAX_PLAYERS {
            return spec.cost_credits;
        }
        let sc = &self.players[slot as usize].sub_commander;
        let cat_idx = (spec.production_category as u32).min(3);
        let cat_bps = sc.category_modifiers_bps[cat_idx as usize] as i64;
        let glob_bps = sc.cost_bps as i64;
        ((((spec.cost_credits as i64) * cat_bps) / (BPS_SCALE as i64)) * glob_bps
            / (BPS_SCALE as i64))
            .max(1) as i32
    }

    pub fn effective_unit_build_ticks(&self, slot: u8, spec: &UnitRuntimeSpec) -> u32 {
        let base_ticks = spec.build_ticks.max(1) as i64;
        if (slot as u32) >= MAX_PLAYERS {
            return base_ticks as u32;
        }
        let bt_bps = self.players[slot as usize].sub_commander.build_time_bps as i64;
        ((base_ticks * bt_bps) / (BPS_SCALE as i64)).max(1) as u32
    }

    pub fn effective_unit_max_hp(&self, slot: u8, spec: &UnitRuntimeSpec) -> i32 {
        let base_hp = spec.max_hp.max(1) as i64;
        if (slot as u32) >= MAX_PLAYERS {
            return base_hp as i32;
        }
        let hp_bps = self.players[slot as usize].sub_commander.hp_bps as i64;
        ((base_hp * hp_bps) / (BPS_SCALE as i64)).max(1) as i32
    }

    pub fn effective_unit_speed(&self, slot: u8, spec: &UnitRuntimeSpec) -> i32 {
        if spec.speed_cm_per_sec <= 0 {
            return 0;
        }
        if (slot as u32) >= MAX_PLAYERS {
            return spec.speed_cm_per_sec;
        }
        let spd_bps = self.players[slot as usize].sub_commander.speed_bps as i64;
        (((spec.speed_cm_per_sec as i64) * spd_bps) / (BPS_SCALE as i64)).max(1) as i32
    }

    pub fn effective_structure_cost(&self, slot: u8, spec: &StructureRuntimeSpec) -> i32 {
        if spec.cost_credits <= 0 {
            return 0;
        }
        if (slot as u32) >= MAX_PLAYERS {
            return spec.cost_credits;
        }
        let sc = &self.players[slot as usize].sub_commander;
        let cat_bps = if spec.is_superweapon
            && sc.category_modifiers_bps[SUB_COMMANDER_CAT_SUPERWEAPON as usize] != BPS_SCALE
        {
            sc.category_modifiers_bps[SUB_COMMANDER_CAT_SUPERWEAPON as usize]
        } else {
            sc.category_modifiers_bps[SUB_COMMANDER_CAT_STRUCTURE as usize]
        } as i64;
        let glob_bps = sc.cost_bps as i64;
        ((((spec.cost_credits as i64) * cat_bps) / (BPS_SCALE as i64)) * glob_bps
            / (BPS_SCALE as i64))
            .max(1) as i32
    }

    pub fn effective_structure_build_ticks(&self, slot: u8, base_ticks: u16) -> u32 {
        let base = base_ticks.max(1) as i64;
        if (slot as u32) >= MAX_PLAYERS {
            return base as u32;
        }
        let bt_bps = self.players[slot as usize].sub_commander.build_time_bps as i64;
        ((base * bt_bps) / (BPS_SCALE as i64)).max(1) as u32
    }

    pub fn effective_structure_max_hp(&self, slot: u8, spec: &StructureRuntimeSpec) -> i32 {
        let base_hp = spec.max_hp.max(1) as i64;
        if (slot as u32) >= MAX_PLAYERS {
            return base_hp as i32;
        }
        let hp_bps = self.players[slot as usize].sub_commander.hp_bps as i64;
        ((base_hp * hp_bps) / (BPS_SCALE as i64)).max(1) as i32
    }

    pub fn register_hq_harvester_pair(&mut self, hq_proto_hash: u32, harvester_proto_hash: u32) {
        if hq_proto_hash == 0 || harvester_proto_hash == 0 {
            return;
        }
        let mut i: u32 = 0;
        while i < self.hq_harvester_pair_count {
            if self.hq_harvester_pairs[i as usize].0 == hq_proto_hash {
                self.hq_harvester_pairs[i as usize].1 = harvester_proto_hash;
                return;
            }
            i += 1;
        }
        if self.hq_harvester_pair_count < 16 {
            self.hq_harvester_pairs[self.hq_harvester_pair_count as usize] =
                (hq_proto_hash, harvester_proto_hash);
            self.hq_harvester_pair_count += 1;
        }
    }

    pub fn find_harvester_for_hq(&self, hq_proto_hash: u32) -> Option<u32> {
        let mut i: u32 = 0;
        while i < self.hq_harvester_pair_count {
            if self.hq_harvester_pairs[i as usize].0 == hq_proto_hash {
                return Some(self.hq_harvester_pairs[i as usize].1);
            }
            i += 1;
        }
        None
    }

    pub fn allocate_entity_id(&mut self) -> u32 {
        let id = self.next_entity_id;
        self.next_entity_id = self.next_entity_id.saturating_add(1);
        id
    }

    pub fn configure_player(
        &mut self,
        slot: u8,
        team_id: u8,
        starting_credits: i32,
        hq_proto_hash: u32,
        mcr_proto_hash: u32,
    ) {
        if (slot as u32) >= MAX_PLAYERS {
            return;
        }
        self.players[slot as usize] = PlayerEconomyState {
            active: true,
            eliminated: false,
            surrendered: false,
            team_id,
            credits: starting_credits,
            passive_subcredit_accum: 0,
            power_produced: 0,
            power_consumed: 0,
            power_tier: PowerGridTier::Normal,
            infiltrator_blackout_ticks: 0,
            superweapon_countdown_ticks: 0,
            superweapon_ready: false,
            commander_xp_points: 0,
            commander_xp_credits_progress: 0,
            unlocked_powers_mask: 0,
            researched_doctrine_id: 0,
            doctrine_in_progress_id: 0,
            doctrine_paid_credits: 0,
            doctrine_total_cost: 0,
            doctrine_work_done_bps_ticks: 0,
            doctrine_total_work_bps_ticks: 0,
            category_rally_x_cm: [0; 4],
            category_rally_y_cm: [0; 4],
            scaffolds: [ScaffoldSlot::default(); 2],
            zero_structures_ticks: 0,
            global_revealed: false,
            hq_proto_hash,
            mcr_proto_hash,
            sub_commander: SubCommanderRuntimeProfile::default(),
        };
    }

    pub fn register_structure_spec(&mut self, spec: StructureRuntimeSpec) {
        let mut i: u32 = 0;
        while i < self.structure_spec_count {
            if self.structure_specs[i as usize].prototype_hash_id == spec.prototype_hash_id {
                self.structure_specs[i as usize] = spec;
                return;
            }
            i += 1;
        }
        if self.structure_spec_count < MAX_REGISTERED_PROTOTYPES {
            self.structure_specs[self.structure_spec_count as usize] = spec;
            self.structure_spec_count += 1;
        }
    }

    pub fn register_unit_spec(&mut self, spec: UnitRuntimeSpec) {
        let mut i: u32 = 0;
        while i < self.unit_spec_count {
            if self.unit_specs[i as usize].prototype_hash_id == spec.prototype_hash_id {
                self.unit_specs[i as usize] = spec;
                return;
            }
            i += 1;
        }
        if self.unit_spec_count < MAX_REGISTERED_PROTOTYPES {
            self.unit_specs[self.unit_spec_count as usize] = spec;
            self.unit_spec_count += 1;
        }
    }

    pub fn find_structure_spec(&self, proto_hash: u32) -> Option<StructureRuntimeSpec> {
        let mut i: u32 = 0;
        while i < self.structure_spec_count {
            if self.structure_specs[i as usize].prototype_hash_id == proto_hash {
                return Some(self.structure_specs[i as usize]);
            }
            i += 1;
        }
        None
    }

    pub fn find_unit_spec(&self, proto_hash: u32) -> Option<UnitRuntimeSpec> {
        let mut i: u32 = 0;
        while i < self.unit_spec_count {
            if self.unit_specs[i as usize].prototype_hash_id == proto_hash {
                return Some(self.unit_specs[i as usize]);
            }
            i += 1;
        }
        None
    }

    /// Spawns a pre-completed structure (e.g. starting Command HQ or map structure) with `0` heap allocs.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_completed_structure(
        &mut self,
        owner_slot: u8,
        proto_hash: u32,
        tile_x0: u16,
        tile_y0: u16,
        current_tick: u32,
        entities: &mut SparseSet<EntityState>,
        terrain: &mut TerrainGrid,
    ) -> Option<u32> {
        let spec = self.find_structure_spec(proto_hash)?;
        let team_id = if (owner_slot as u32) < MAX_PLAYERS {
            self.players[owner_slot as usize].team_id
        } else {
            NEUTRAL_OWNER_SLOT
        };
        let eid = self.allocate_entity_id();
        let center_x_cm =
            (tile_x0 as i32) * TILE_SIZE_CM + ((spec.footprint_w as i32) * TILE_SIZE_CM) / 2;
        let center_y_cm =
            (tile_y0 as i32) * TILE_SIZE_CM + ((spec.footprint_h as i32) * TILE_SIZE_CM) / 2;
        let pos_z_cm =
            (terrain.tile_at(tile_x0, tile_y0).base_elevation() as i32) * ELEVATION_STEP_CM;

        let effective_max_hp = self.effective_structure_max_hp(owner_slot, &spec);
        let effective_cost = self.effective_structure_cost(owner_slot, &spec);
        let ent = EntityState {
            entity_id: eid,
            prototype_hash_id: spec.prototype_hash_id,
            archetype_id: spec.archetype_id,
            owner_slot,
            team_id,
            kind: EntityKind::Structure,
            domain: NavDomain::Ground,
            altitude_band: AltitudeBand::Surface,
            production_category: ProductionCategory::Vehicles,
            armor_class: spec.armor_class,
            pos_x_cm: center_x_cm,
            pos_y_cm: center_y_cm,
            pos_z_cm,
            footprint_x0: tile_x0,
            footprint_y0: tile_y0,
            footprint_w: spec.footprint_w,
            footprint_h: spec.footprint_h,
            hull_yaw_cdeg: CANONICAL_SOUTH_FACING_CDEG,
            turret_yaw_cdeg: CANONICAL_SOUTH_FACING_CDEG,
            hp_current: effective_max_hp,
            hp_max_base: effective_max_hp,
            hp_max_effective: effective_max_hp,
            shield_current: spec.max_shield,
            shield_max: spec.max_shield,
            build_progress_bps: 10_000,
            is_scaffold: false,
            squad_alive: 1,
            squad_max: 1,
            veterancy_rank: VeterancyRank::Rookie,
            base_cost_credits: effective_cost,
            sight_radius_cm: spec.sight_radius_cm,
            stealth_detect_radius_cm: spec.stealth_detect_radius_cm,
            power_output_base: spec.power_output,
            power_draw: spec.power_draw,
            build_radius_tiles: spec.build_radius_tiles,
            is_vital_hq_or_mcr: spec.is_hq,
            is_hq_structure: spec.is_hq,
            is_war_factory: spec.is_war_factory,
            is_refinery: spec.is_refinery,
            is_radar: spec.is_radar,
            is_tactical_dome: spec.is_tactical_dome,
            is_superweapon: spec.is_superweapon,
            is_late_econ: spec.is_late_econ,
            is_energy_defense: spec.is_energy_defense,
            native_weapon_count: spec.native_weapon_count,
            native_weapons: spec.native_weapons,
            fireport_proxy: FireportProxyState::with_capacity(spec.fireport_capacity),
            ..EntityState::default()
        };
        entities.insert(eid, ent).ok()?;
        terrain.set_footprint_ground_blocked(
            tile_x0,
            tile_y0,
            spec.footprint_w as u16,
            spec.footprint_h as u16,
            true,
            PassabilityBits::NONE,
            current_tick,
        );
        self.on_structure_completed(eid, owner_slot, &spec, center_x_cm, center_y_cm);
        Some(eid)
    }

    pub fn spawn_supply_node(
        &mut self,
        tile_x: u16,
        tile_y: u16,
        credits_pool: i32,
        is_rich: bool,
        entities: &mut SparseSet<EntityState>,
    ) -> Option<u32> {
        self.spawn_supply_node_with_z(tile_x, tile_y, 0, credits_pool, is_rich, entities)
    }

    pub fn spawn_supply_node_with_z(
        &mut self,
        tile_x: u16,
        tile_y: u16,
        pos_z_cm: i32,
        credits_pool: i32,
        is_rich: bool,
        entities: &mut SparseSet<EntityState>,
    ) -> Option<u32> {
        let eid = self.allocate_entity_id();
        let cx = (tile_x as i32) * TILE_SIZE_CM + TILE_SIZE_CM / 2;
        let cy = (tile_y as i32) * TILE_SIZE_CM + TILE_SIZE_CM / 2;
        let ent = EntityState {
            entity_id: eid,
            prototype_hash_id: prototype_hash_id_from_str(if is_rich {
                "neutral_ore_rich"
            } else {
                "neutral_ore_standard"
            }),
            owner_slot: NEUTRAL_OWNER_SLOT,
            team_id: NEUTRAL_OWNER_SLOT,
            kind: EntityKind::NeutralSupplyNode,
            armor_class: ArmorClass::StructureReinforced,
            pos_x_cm: cx,
            pos_y_cm: cy,
            pos_z_cm,
            footprint_x0: tile_x,
            footprint_y0: tile_y,
            footprint_w: 1,
            footprint_h: 1,
            hull_yaw_cdeg: CANONICAL_SOUTH_FACING_CDEG,
            hp_current: 50_000,
            hp_max_base: 50_000,
            hp_max_effective: 50_000,
            build_progress_bps: 10_000,
            squad_alive: 1,
            squad_max: 1,
            is_rich_supply_node: is_rich,
            remaining_supply_credits: credits_pool,
            ..EntityState::default()
        };
        entities.insert(eid, ent).ok()?;
        self.logistics.register_supply_node(eid);
        Some(eid)
    }

    pub fn spawn_unit_direct(
        &mut self,
        owner_slot: u8,
        unit_proto_hash: u32,
        pos_x_cm: i32,
        pos_y_cm: i32,
        preferred_refinery_id: u32,
        entities: &mut SparseSet<EntityState>,
    ) -> Option<u32> {
        let spec = self.find_unit_spec(unit_proto_hash)?;
        let team_id = if (owner_slot as u32) < MAX_PLAYERS {
            self.players[owner_slot as usize].team_id
        } else {
            NEUTRAL_OWNER_SLOT
        };
        let eid = self.allocate_entity_id();
        let z_cm = match spec.altitude_band {
            AltitudeBand::Surface => 0,
            AltitudeBand::LowAlt => 450,
            AltitudeBand::HighAlt => 900,
        };
        let effective_max_hp = self.effective_unit_max_hp(owner_slot, &spec);
        let effective_cost = self.effective_unit_cost(owner_slot, &spec);
        let effective_speed = self.effective_unit_speed(owner_slot, &spec);
        let ent = EntityState {
            entity_id: eid,
            prototype_hash_id: spec.prototype_hash_id,
            archetype_id: spec.archetype_id,
            owner_slot,
            team_id,
            kind: EntityKind::Unit,
            domain: spec.domain,
            altitude_band: spec.altitude_band,
            production_category: spec.production_category,
            armor_class: spec.armor_class,
            pos_x_cm,
            pos_y_cm,
            pos_z_cm: z_cm,
            hull_yaw_cdeg: CANONICAL_SOUTH_FACING_CDEG,
            turret_yaw_cdeg: CANONICAL_SOUTH_FACING_CDEG,
            hp_current: effective_max_hp,
            hp_max_base: effective_max_hp,
            hp_max_effective: effective_max_hp,
            shield_current: spec.max_shield,
            shield_max: spec.max_shield,
            build_progress_bps: 10_000,
            squad_alive: spec.squad_max.max(1),
            squad_max: spec.squad_max.max(1),
            veterancy_rank: VeterancyRank::Rookie,
            base_cost_credits: effective_cost,
            base_speed_cm_per_sec: effective_speed,
            sight_radius_cm: spec.sight_radius_cm,
            stealth_detect_radius_cm: spec.stealth_detect_radius_cm,
            rvo_mass: spec.rvo_mass.max(1),
            clearance_tier: spec.clearance_tier.max(1),
            is_vital_hq_or_mcr: spec.is_mcr,
            is_mcr_unit: spec.is_mcr,
            is_harvester: spec.is_harvester,
            is_engineer: spec.is_engineer,
            native_weapon_count: spec.native_weapon_count,
            native_weapons: spec.native_weapons,
            fireport_proxy: FireportProxyState::with_capacity(spec.fireport_capacity),
            ..EntityState::default()
        };
        entities.insert(eid, ent).ok()?;
        if spec.is_harvester {
            self.logistics.register_harvester(
                eid,
                owner_slot,
                spec.rvo_mass,
                preferred_refinery_id,
            );
        }
        Some(eid)
    }

    fn on_structure_completed(
        &mut self,
        entity_id: u32,
        owner_slot: u8,
        spec: &StructureRuntimeSpec,
        center_x_cm: i32,
        center_y_cm: i32,
    ) {
        if spec.is_refinery {
            self.logistics.register_refinery(entity_id, owner_slot);
        }
        if spec.is_hfs_tunnel_hub {
            self.logistics.register_tunnel_hub(entity_id, owner_slot);
        }
        if spec.is_superweapon && (owner_slot as u32) < MAX_PLAYERS {
            self.players[owner_slot as usize].superweapon_countdown_ticks = 4_800; // 240s at 20 Hz
            self.players[owner_slot as usize].superweapon_ready = false;
        }
        // Register producer queue if any unit lists this structure as a producer
        let mut produced_cat: Option<ProductionCategory> = None;
        let mut u_i: u32 = 0;
        while u_i < self.unit_spec_count {
            let us = &self.unit_specs[u_i as usize];
            if us.producer_hashes[0] == spec.prototype_hash_id
                || us.producer_hashes[1] == spec.prototype_hash_id
            {
                produced_cat = Some(us.production_category);
                break;
            }
            u_i += 1;
        }
        if let Some(cat) = produced_cat
            && self.producer_queue_count < MAX_PRODUCER_QUEUES
        {
            let mut exists = false;
            let mut q_i: u32 = 0;
            while q_i < self.producer_queue_count {
                if self.producer_queues[q_i as usize].producer_entity_id == entity_id {
                    self.producer_queues[q_i as usize].active = true;
                    exists = true;
                    break;
                }
                q_i += 1;
            }
            if !exists {
                self.producer_queues[self.producer_queue_count as usize] = ProducerQueueRecord {
                    active: true,
                    paused: false,
                    producer_entity_id: entity_id,
                    producer_proto_hash: spec.prototype_hash_id,
                    owner_slot,
                    category: cat,
                    has_custom_rally: false,
                    custom_rally_x_cm: center_x_cm,
                    custom_rally_y_cm: center_y_cm + 500,
                    queue_len: 0,
                    items: [UnitQueueItem::default(); 8],
                };
                self.producer_queue_count += 1;
            }
        }
    }

    /// Executes an economy / production / command-power opcode (`0` heap allocations).
    pub fn apply_command(
        &mut self,
        hdr: &CommandHeader,
        current_tick: u32,
        entities: &mut SparseSet<EntityState>,
        terrain: &mut TerrainGrid,
        sockets: &SocketTables,
    ) -> Result<(), EconomyCommandError> {
        let slot = hdr.player_slot;
        if (slot as u32) >= MAX_PLAYERS {
            return Err(EconomyCommandError::InactiveOrEliminatedPlayer);
        }
        if !self.players[slot as usize].active || self.players[slot as usize].eliminated {
            return Err(EconomyCommandError::InactiveOrEliminatedPlayer);
        }
        if self.match_outcome_by_slot[slot as usize] != MatchOutcome::Ongoing {
            return Err(EconomyCommandError::InactiveOrEliminatedPlayer);
        }

        match hdr.opcode {
            CommandOpcode::PlaceScaffold => {
                self.cmd_place_scaffold(hdr, current_tick, entities, terrain, sockets)
            }
            CommandOpcode::CancelScaffold => {
                self.cmd_cancel_scaffold(hdr, current_tick, entities, terrain)
            }
            CommandOpcode::SellStructure => {
                self.cmd_sell_structure(hdr, current_tick, entities, terrain)
            }
            CommandOpcode::EnqueueOrCancelUnit => self.cmd_enqueue_or_cancel_unit(hdr, entities),
            CommandOpcode::PauseProduction => self.cmd_pause_production(hdr),
            CommandOpcode::SetRallyPoint => self.cmd_set_rally_point(hdr),
            CommandOpcode::BuyBuildingUpgrade => self.cmd_buy_building_upgrade(hdr, entities),
            CommandOpcode::ResearchDoctrine => self.cmd_research_doctrine(hdr),
            CommandOpcode::UnlockGeneralPower => self.cmd_unlock_general_power(hdr),
            CommandOpcode::ToggleOvercharge => self.cmd_toggle_overcharge(hdr, entities),
            CommandOpcode::DeployOrPackMcr => {
                self.cmd_deploy_or_pack_mcr(hdr, current_tick, entities, terrain)
            }
            CommandOpcode::InteractTarget => {
                self.cmd_interact_target(hdr, entities, terrain, sockets)
            }
            CommandOpcode::Surrender => {
                self.players[slot as usize].surrendered = true;
                self.evaluate_elimination_and_victory(entities);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn cmd_place_scaffold(
        &mut self,
        hdr: &CommandHeader,
        current_tick: u32,
        entities: &mut SparseSet<EntityState>,
        terrain: &mut TerrainGrid,
        sockets: &SocketTables,
    ) -> Result<(), EconomyCommandError> {
        let slot = hdr.player_slot;
        let spec = self
            .find_structure_spec(hdr.primary_id)
            .ok_or(EconomyCommandError::UnknownPrototypeHash(hdr.primary_id))?;

        if self.is_prototype_locked_for_slot(slot, spec.prototype_hash_id) {
            return Err(EconomyCommandError::PrototypeRestrictedBySubCommander(
                spec.prototype_hash_id,
            ));
        }

        let line_idx = spec.build_line as u32;
        if self.players[slot as usize].scaffolds[line_idx as usize].active {
            return Err(EconomyCommandError::BuildLineBusy);
        }

        // Enforce Late-Econ Max 3 and Superweapon Limit 1
        if spec.is_late_econ || spec.is_superweapon {
            let mut late_count: u8 = 0;
            let mut sw_count: u8 = 0;
            let slice = entities.as_slice();
            let len = slice.len() as u32;
            let mut i: u32 = 0;
            while i < len {
                let e = &slice[i as usize];
                if e.owner_slot == slot && e.hp_current > 0 {
                    if e.is_late_econ {
                        late_count = late_count.saturating_add(1);
                    }
                    if e.is_superweapon {
                        sw_count = sw_count.saturating_add(1);
                    }
                }
                i += 1;
            }
            if spec.is_late_econ && late_count >= MAX_LATE_ECON_PER_PLAYER {
                return Err(EconomyCommandError::CapExceeded);
            }
            if spec.is_superweapon && sw_count >= 1 {
                return Err(EconomyCommandError::CapExceeded);
            }
        }

        let tx0_i32 = hdr.target_x_cm.div_euclid(TILE_SIZE_CM);
        let ty0_i32 = hdr.target_y_cm.div_euclid(TILE_SIZE_CM);
        if tx0_i32 < 0
            || ty0_i32 < 0
            || tx0_i32 + (spec.footprint_w as i32) > (terrain.width() as i32)
            || ty0_i32 + (spec.footprint_h as i32) > (terrain.height() as i32)
        {
            return Err(EconomyCommandError::FootprintOutOfBoundsOrBlocked);
        }
        let tx0 = tx0_i32 as u16;
        let ty0 = ty0_i32 as u16;

        // Verify footprint tiles are passable ground (or water for Naval Shipyard)
        let mut fy: u16 = 0;
        while fy < (spec.footprint_h as u16) {
            let mut fx: u16 = 0;
            while fx < (spec.footprint_w as u16) {
                let t = terrain.tile_at(tx0 + fx, ty0 + fy);
                if (t.passability_mask() & PassabilityBits::GROUND) == 0 {
                    return Err(EconomyCommandError::FootprintOutOfBoundsOrBlocked);
                }
                fx += 1;
            }
            fy += 1;
        }

        let center_x_cm =
            (tx0 as i32) * TILE_SIZE_CM + ((spec.footprint_w as i32) * TILE_SIZE_CM) / 2;
        let center_y_cm =
            (ty0 as i32) * TILE_SIZE_CM + ((spec.footprint_h as i32) * TILE_SIZE_CM) / 2;

        // Check Build Radius (`HQ = 12t`, completed `Prod/Refinery = 5t`) OR HFS forward TBM Tunnel bore rules
        let within_build_radius =
            self.is_within_player_build_radius(slot, center_x_cm, center_y_cm, entities);
        if spec.is_hfs_tunnel_hub {
            if !within_build_radius {
                validate_hfs_tunnel_bore_placement(
                    slot,
                    self.players[slot as usize].team_id,
                    tx0,
                    ty0,
                    spec.prototype_hash_id,
                    entities,
                    terrain,
                    sockets,
                )
                .map_err(EconomyCommandError::TunnelPlacementInvalid)?;
            }
        } else if !within_build_radius {
            return Err(EconomyCommandError::OutsideBuildRadius);
        }

        let effective_cost = self.effective_structure_cost(slot, &spec);
        let down_payment = if effective_cost > 0 {
            (((effective_cost as i64) * 1_500) / (BPS_SCALE as i64)).max(1) as i32
        } else {
            0
        };
        let avail = self.players[slot as usize].credits;
        if avail < down_payment {
            return Err(EconomyCommandError::InsufficientDownPayment {
                required: down_payment,
                available: avail,
            });
        }

        self.players[slot as usize].credits -= down_payment;
        let effective_max_hp = self.effective_structure_max_hp(slot, &spec);
        let initial_hp = (((effective_max_hp as i64) * 1_500) / (BPS_SCALE as i64)).max(1) as i32;
        let base_build_ticks = if spec.is_hfs_tunnel_hub && !within_build_radius {
            sockets.tunnel_node.forward_drill_ticks
        } else {
            spec.build_ticks.max(1)
        };
        let build_ticks = self.effective_structure_build_ticks(slot, base_build_ticks);

        let pos_z_cm = (terrain.tile_at(tx0, ty0).base_elevation() as i32) * ELEVATION_STEP_CM;
        let eid = self.allocate_entity_id();
        let ent = EntityState {
            entity_id: eid,
            prototype_hash_id: spec.prototype_hash_id,
            archetype_id: spec.archetype_id,
            owner_slot: slot,
            team_id: self.players[slot as usize].team_id,
            kind: EntityKind::Structure,
            domain: NavDomain::Ground,
            altitude_band: AltitudeBand::Surface,
            production_category: ProductionCategory::Vehicles,
            armor_class: spec.armor_class,
            pos_x_cm: center_x_cm,
            pos_y_cm: center_y_cm,
            pos_z_cm,
            footprint_x0: tx0,
            footprint_y0: ty0,
            footprint_w: spec.footprint_w,
            footprint_h: spec.footprint_h,
            hull_yaw_cdeg: CANONICAL_SOUTH_FACING_CDEG,
            turret_yaw_cdeg: CANONICAL_SOUTH_FACING_CDEG,
            hp_current: initial_hp,
            hp_max_base: effective_max_hp,
            hp_max_effective: effective_max_hp,
            shield_current: 0,
            shield_max: spec.max_shield,
            build_progress_bps: 1_500,
            is_scaffold: true,
            squad_alive: 1,
            squad_max: 1,
            veterancy_rank: VeterancyRank::Rookie,
            base_cost_credits: effective_cost,
            sight_radius_cm: spec.sight_radius_cm,
            stealth_detect_radius_cm: spec.stealth_detect_radius_cm,
            power_output_base: spec.power_output,
            power_draw: spec.power_draw,
            build_radius_tiles: spec.build_radius_tiles,
            is_vital_hq_or_mcr: spec.is_hq,
            is_hq_structure: spec.is_hq,
            is_war_factory: spec.is_war_factory,
            is_refinery: spec.is_refinery,
            is_radar: spec.is_radar,
            is_tactical_dome: spec.is_tactical_dome,
            is_superweapon: spec.is_superweapon, // Reveals immediately on Radar/HUD even as scaffold!
            is_late_econ: spec.is_late_econ,
            is_energy_defense: spec.is_energy_defense,
            native_weapon_count: spec.native_weapon_count,
            native_weapons: spec.native_weapons,
            fireport_proxy: FireportProxyState::with_capacity(spec.fireport_capacity),
            ..EntityState::default()
        };
        entities
            .insert(eid, ent)
            .map_err(|_| EconomyCommandError::CapExceeded)?;
        terrain.set_footprint_ground_blocked(
            tx0,
            ty0,
            spec.footprint_w as u16,
            spec.footprint_h as u16,
            true,
            PassabilityBits::NONE,
            current_tick,
        );

        self.players[slot as usize].scaffolds[line_idx as usize] = ScaffoldSlot {
            active: true,
            paused: false,
            entity_id: eid,
            prototype_hash_id: spec.prototype_hash_id,
            total_cost_credits: effective_cost,
            down_payment_credits: down_payment,
            paid_credits: down_payment,
            work_done_bps_ticks: 0,
            total_work_bps_ticks: build_ticks * 10_000,
        };
        Ok(())
    }

    pub fn is_within_player_build_radius(
        &self,
        slot: u8,
        target_x_cm: i32,
        target_y_cm: i32,
        entities: &SparseSet<EntityState>,
    ) -> bool {
        let slice = entities.as_slice();
        let count = slice.len() as u32;
        let mut i: u32 = 0;
        while i < count {
            let e = &slice[i as usize];
            if e.owner_slot == slot && e.hp_current > 0 {
                let radius_tiles: i32 = if e.is_hq_structure && e.is_completed_structure() {
                    12
                } else if e.is_completed_structure() && e.build_radius_tiles > 0 {
                    e.build_radius_tiles as i32
                } else {
                    0
                };
                if radius_tiles > 0 {
                    let r_cm = (radius_tiles * TILE_SIZE_CM) as i64;
                    let dx = (target_x_cm - e.pos_x_cm) as i64;
                    let dy = (target_y_cm - e.pos_y_cm) as i64;
                    if dx * dx + dy * dy <= r_cm * r_cm {
                        return true;
                    }
                }
            }
            i += 1;
        }
        false
    }

    fn cmd_cancel_scaffold(
        &mut self,
        hdr: &CommandHeader,
        current_tick: u32,
        entities: &mut SparseSet<EntityState>,
        terrain: &mut TerrainGrid,
    ) -> Result<(), EconomyCommandError> {
        let slot = hdr.player_slot;
        let target_eid = hdr.target_entity_id.max(hdr.primary_id);
        let mut found_line: Option<u32> = None;
        let mut l: u32 = 0;
        while l < 2 {
            let sc = &self.players[slot as usize].scaffolds[l as usize];
            if sc.active && sc.entity_id == target_eid {
                found_line = Some(l);
                break;
            }
            l += 1;
        }
        let line_idx = found_line.ok_or(EconomyCommandError::InvalidTargetEntity)?;
        let sc = self.players[slot as usize].scaffolds[line_idx as usize];
        let ent = entities
            .remove(sc.entity_id)
            .ok_or(EconomyCommandError::InvalidTargetEntity)?;

        terrain.set_footprint_ground_blocked(
            ent.footprint_x0,
            ent.footprint_y0,
            ent.footprint_w as u16,
            ent.footprint_h as u16,
            false,
            PassabilityBits::GROUND | PassabilityBits::AMPHIBIOUS,
            current_tick,
        );

        // `15%` down-payment is strictly non-refundable; streamed post-down-payment credits refund at `80% * hp_ratio`
        let streamed_paid = sc.paid_credits.saturating_sub(sc.down_payment_credits) as i64;
        let expected_scaffold_hp =
            (((ent.hp_max_effective as i64) * (ent.build_progress_bps.max(1_500) as i64)) / 10_000)
                .max(1);
        let hp_ratio_bps =
            (((ent.hp_current.max(0) as i64) * 10_000) / expected_scaffold_hp).clamp(0, 10_000);
        let refund = (((streamed_paid * 8_000) / 10_000) * hp_ratio_bps / 10_000) as i32;
        self.players[slot as usize].credits =
            self.players[slot as usize].credits.saturating_add(refund);
        self.players[slot as usize].scaffolds[line_idx as usize] = ScaffoldSlot::default();
        // NOTE: Canceling a scaffold NEVER resets the Stalemate Detector!
        Ok(())
    }

    fn cmd_sell_structure(
        &mut self,
        hdr: &CommandHeader,
        current_tick: u32,
        entities: &mut SparseSet<EntityState>,
        terrain: &mut TerrainGrid,
    ) -> Result<(), EconomyCommandError> {
        let slot = hdr.player_slot;
        let target_eid = hdr.target_entity_id.max(hdr.primary_id);
        let ent = *entities
            .get(target_eid)
            .ok_or(EconomyCommandError::InvalidTargetEntity)?;
        if ent.owner_slot != slot || !ent.is_completed_structure() {
            return Err(EconomyCommandError::InvalidTargetEntity);
        }
        entities.remove(target_eid);
        terrain.set_footprint_ground_blocked(
            ent.footprint_x0,
            ent.footprint_y0,
            ent.footprint_w as u16,
            ent.footprint_h as u16,
            false,
            PassabilityBits::GROUND | PassabilityBits::AMPHIBIOUS,
            current_tick,
        );
        if ent.is_refinery {
            self.logistics.unregister_refinery(target_eid);
        }
        let mut q: u32 = 0;
        while q < self.producer_queue_count {
            if self.producer_queues[q as usize].producer_entity_id == target_eid {
                self.producer_queues[q as usize].active = false;
                self.producer_queues[q as usize].queue_len = 0;
            }
            q += 1;
        }
        let refund = ((((ent.base_cost_credits as i64) * 5_000) / 10_000)
            * (ent.hp_current.max(0) as i64)
            / (ent.hp_max_effective.max(1) as i64)) as i32;
        self.players[slot as usize].credits =
            self.players[slot as usize].credits.saturating_add(refund);
        self.evaluate_elimination_and_victory(entities);
        Ok(())
    }

    fn cmd_enqueue_or_cancel_unit(
        &mut self,
        hdr: &CommandHeader,
        entities: &SparseSet<EntityState>,
    ) -> Result<(), EconomyCommandError> {
        let slot = hdr.player_slot;
        let is_cancel = (hdr.flags & 1) != 0;
        if is_cancel {
            let mut q_idx: Option<u32> = None;
            let mut i: u32 = 0;
            while i < self.producer_queue_count {
                let pq = &self.producer_queues[i as usize];
                if pq.active
                    && pq.owner_slot == slot
                    && (hdr.primary_id == 0 || pq.producer_entity_id == hdr.primary_id)
                    && pq.queue_len > 0
                {
                    q_idx = Some(i);
                    break;
                }
                i += 1;
            }
            let qi = q_idx.ok_or(EconomyCommandError::QueueFullOrEmpty)?;
            let pq = &mut self.producer_queues[qi as usize];
            let remove_pos = (pq.queue_len - 1) as u32;
            let refund = pq.items[remove_pos as usize].paid_credits;
            pq.items[remove_pos as usize] = UnitQueueItem::default();
            pq.queue_len -= 1;
            self.players[slot as usize].credits =
                self.players[slot as usize].credits.saturating_add(refund);
            self.evaluate_elimination_and_victory(entities);
            return Ok(());
        }

        let (unit_proto, building_id) = if self.find_unit_spec(hdr.target_entity_id).is_some() {
            (hdr.target_entity_id, hdr.primary_id)
        } else {
            (hdr.primary_id, hdr.target_entity_id)
        };
        let uspec = self
            .find_unit_spec(unit_proto)
            .ok_or(EconomyCommandError::UnknownPrototypeHash(unit_proto))?;

        if !self.can_player_produce_unit(slot, uspec.prototype_hash_id) {
            return Err(EconomyCommandError::PrototypeRestrictedBySubCommander(
                uspec.prototype_hash_id,
            ));
        }

        // Enforce Commando Hero Limit 1
        if uspec.is_commando {
            let slice = entities.as_slice();
            let mut k: u32 = 0;
            while k < (slice.len() as u32) {
                let e = &slice[k as usize];
                if e.owner_slot == slot
                    && e.hp_current > 0
                    && e.prototype_hash_id == uspec.prototype_hash_id
                {
                    return Err(EconomyCommandError::CapExceeded);
                }
                k += 1;
            }
        }

        // Auto Round-Robin (`min remaining_ticks, EntityId ASC`) unless explicit single-building override (`flags & 4 != 0`)
        let explicit_only = (hdr.flags & 4) != 0 && building_id != 0;
        let mut best_q_idx: Option<u32> = None;
        let mut best_rem_ticks: u32 = u32::MAX;
        let mut best_eid: u32 = u32::MAX;

        let mut i: u32 = 0;
        while i < self.producer_queue_count {
            let pq = &self.producer_queues[i as usize];
            if pq.active
                && pq.owner_slot == slot
                && (pq.queue_len as u32) < MAX_UNIT_QUEUE_DEPTH
                && (pq.producer_proto_hash == uspec.producer_hashes[0]
                    || (uspec.producer_hashes[1] != 0
                        && pq.producer_proto_hash == uspec.producer_hashes[1]))
                && entities
                    .get(pq.producer_entity_id)
                    .is_some_and(|e| e.is_completed_structure() && e.hp_current > 0)
            {
                if explicit_only && pq.producer_entity_id != building_id {
                    i += 1;
                    continue;
                }
                let rem = pq.total_remaining_ticks();
                if rem < best_rem_ticks
                    || (rem == best_rem_ticks && pq.producer_entity_id < best_eid)
                {
                    best_rem_ticks = rem;
                    best_eid = pq.producer_entity_id;
                    best_q_idx = Some(i);
                }
            }
            i += 1;
        }

        let chosen = best_q_idx.ok_or(EconomyCommandError::QueueFullOrEmpty)?;
        let effective_cost = self.effective_unit_cost(slot, &uspec);
        let effective_build_ticks = self.effective_unit_build_ticks(slot, &uspec);
        let pq = &mut self.producer_queues[chosen as usize];
        let pos = pq.queue_len as u32;
        pq.items[pos as usize] = UnitQueueItem {
            unit_proto_hash: uspec.prototype_hash_id,
            total_cost_credits: effective_cost,
            paid_credits: 0,
            work_done_bps_ticks: 0,
            total_work_bps_ticks: effective_build_ticks * 10_000,
            is_mcr: uspec.is_mcr,
        };
        pq.queue_len += 1;
        Ok(())
    }

    fn cmd_pause_production(&mut self, hdr: &CommandHeader) -> Result<(), EconomyCommandError> {
        let slot = hdr.player_slot;
        let explicit_pause = if (hdr.flags & 2) != 0 {
            Some((hdr.flags & 1) != 0)
        } else {
            None
        };

        // Check scaffolds first
        let mut l: u32 = 0;
        while l < 2 {
            let sc = &mut self.players[slot as usize].scaffolds[l as usize];
            if sc.active && sc.entity_id == hdr.primary_id {
                sc.paused = explicit_pause.unwrap_or(!sc.paused);
                return Ok(());
            }
            l += 1;
        }

        // Check producer queues
        let mut i: u32 = 0;
        while i < self.producer_queue_count {
            let pq = &mut self.producer_queues[i as usize];
            if pq.active && pq.owner_slot == slot && pq.producer_entity_id == hdr.primary_id {
                pq.paused = explicit_pause.unwrap_or(!pq.paused);
                return Ok(());
            }
            i += 1;
        }
        Err(EconomyCommandError::InvalidTargetEntity)
    }

    fn cmd_set_rally_point(&mut self, hdr: &CommandHeader) -> Result<(), EconomyCommandError> {
        let slot = hdr.player_slot;
        let per_building_override = (hdr.flags & 2) != 0 && hdr.primary_id != 0;
        if per_building_override {
            let mut i: u32 = 0;
            while i < self.producer_queue_count {
                let pq = &mut self.producer_queues[i as usize];
                if pq.active && pq.owner_slot == slot && pq.producer_entity_id == hdr.primary_id {
                    pq.has_custom_rally = true;
                    pq.custom_rally_x_cm = hdr.target_x_cm;
                    pq.custom_rally_y_cm = hdr.target_y_cm;
                    return Ok(());
                }
                i += 1;
            }
            return Err(EconomyCommandError::InvalidTargetEntity);
        }

        let cat_raw = if hdr.primary_id > 0 && hdr.primary_id <= 3 {
            hdr.primary_id as u8
        } else {
            (hdr.flags & 0x03) as u8
        };
        let cat = ProductionCategory::from_u8(cat_raw).unwrap_or(ProductionCategory::Vehicles);
        self.players[slot as usize].category_rally_x_cm[cat as usize] = hdr.target_x_cm;
        self.players[slot as usize].category_rally_y_cm[cat as usize] = hdr.target_y_cm;
        let mut i: u32 = 0;
        while i < self.producer_queue_count {
            let pq = &mut self.producer_queues[i as usize];
            if pq.active && pq.owner_slot == slot && pq.category == cat {
                pq.has_custom_rally = false;
            }
            i += 1;
        }
        Ok(())
    }

    fn cmd_buy_building_upgrade(
        &mut self,
        hdr: &CommandHeader,
        entities: &SparseSet<EntityState>,
    ) -> Result<(), EconomyCommandError> {
        let slot = hdr.player_slot;
        let target_id = hdr.primary_id;
        let ent = entities
            .get(target_id)
            .ok_or(EconomyCommandError::InvalidTargetEntity)?;
        if ent.owner_slot != slot || !ent.is_completed_structure() {
            return Err(EconomyCommandError::InvalidTargetEntity);
        }

        let (flag_bit, cost, ticks): (u8, i32, u16) = match hdr.flags & 0x03 {
            0 => (BuildingUpgradeFlags::PERIMETER_MINEFIELD, 400, 160),
            1 => (BuildingUpgradeFlags::FORTIFIED_MASONRY, 500, 180),
            2 => (BuildingUpgradeFlags::SENSOR_MAST_EXTENSION, 350, 140),
            _ => return Err(EconomyCommandError::InvalidTargetEntity),
        };
        if (ent.upgrade_flags & flag_bit) != 0 {
            return Err(EconomyCommandError::CapExceeded);
        }

        let mut free_slot: Option<u32> = None;
        let mut j: u32 = 0;
        while j < MAX_ACTIVE_UPGRADE_JOBS {
            if self.upgrade_jobs[j as usize].active
                && self.upgrade_jobs[j as usize].target_entity_id == target_id
                && self.upgrade_jobs[j as usize].upgrade_flag_bit == flag_bit
            {
                return Err(EconomyCommandError::CapExceeded);
            }
            if !self.upgrade_jobs[j as usize].active && free_slot.is_none() {
                free_slot = Some(j);
            }
            j += 1;
        }
        let job_idx = free_slot.ok_or(EconomyCommandError::CapExceeded)?;
        self.upgrade_jobs[job_idx as usize] = BuildingUpgradeJob {
            active: true,
            paused: false,
            target_entity_id: target_id,
            owner_slot: slot,
            upgrade_flag_bit: flag_bit,
            total_cost_credits: cost,
            paid_credits: 0,
            work_done_bps_ticks: 0,
            total_work_bps_ticks: (ticks as u32) * 10_000,
        };
        Ok(())
    }

    fn cmd_research_doctrine(&mut self, hdr: &CommandHeader) -> Result<(), EconomyCommandError> {
        let slot = hdr.player_slot;
        let p = &mut self.players[slot as usize];
        if p.researched_doctrine_id != 0 || p.doctrine_in_progress_id != 0 || hdr.primary_id == 0 {
            return Err(EconomyCommandError::DoctrineAlreadyLocked);
        }
        p.doctrine_in_progress_id = hdr.primary_id;
        p.doctrine_paid_credits = 0;
        p.doctrine_total_cost = 1_200;
        p.doctrine_work_done_bps_ticks = 0;
        p.doctrine_total_work_bps_ticks = 600 * 10_000;
        Ok(())
    }

    fn cmd_unlock_general_power(&mut self, hdr: &CommandHeader) -> Result<(), EconomyCommandError> {
        let slot = hdr.player_slot;
        let power_idx = (hdr.primary_id & 0x0F) as u8;
        let xp_cost: u8 = if hdr.flags > 0 {
            (hdr.flags & 0x0F) as u8
        } else if power_idx < 2 {
            1
        } else {
            2
        };
        let mask_bit: u16 = 1_u16 << power_idx;
        let p = &mut self.players[slot as usize];
        if (p.unlocked_powers_mask & mask_bit) != 0 || p.commander_xp_points < xp_cost {
            return Err(EconomyCommandError::InsufficientXpOrAlreadyUnlocked);
        }
        p.commander_xp_points -= xp_cost;
        p.unlocked_powers_mask |= mask_bit;
        Ok(())
    }

    fn cmd_toggle_overcharge(
        &mut self,
        hdr: &CommandHeader,
        entities: &mut SparseSet<EntityState>,
    ) -> Result<(), EconomyCommandError> {
        let slot = hdr.player_slot;
        let ent = entities
            .get_mut(hdr.primary_id)
            .ok_or(EconomyCommandError::InvalidTargetEntity)?;
        if ent.owner_slot != slot || !ent.is_completed_structure() || ent.power_output_base <= 0 {
            return Err(EconomyCommandError::InvalidTargetEntity);
        }
        let min_floor_hp = (ent.hp_max_effective + 1) / 2;
        if (ent.status_flags & EntityStatusFlags::OVERCHARGE_ACTIVE) != 0 {
            ent.status_flags &= !EntityStatusFlags::OVERCHARGE_ACTIVE;
        } else if ent.hp_current > min_floor_hp {
            ent.status_flags |= EntityStatusFlags::OVERCHARGE_ACTIVE;
        }
        Ok(())
    }

    fn cmd_deploy_or_pack_mcr(
        &mut self,
        hdr: &CommandHeader,
        current_tick: u32,
        entities: &mut SparseSet<EntityState>,
        terrain: &mut TerrainGrid,
    ) -> Result<(), EconomyCommandError> {
        let slot = hdr.player_slot;
        let ent = *entities
            .get(hdr.primary_id)
            .ok_or(EconomyCommandError::InvalidTargetEntity)?;
        if ent.owner_slot != slot || ent.hp_current <= 0 {
            return Err(EconomyCommandError::InvalidTargetEntity);
        }

        if ent.is_mcr_unit {
            let hq_hash = self.players[slot as usize].hq_proto_hash;
            let hq_spec = self
                .find_structure_spec(hq_hash)
                .ok_or(EconomyCommandError::UnknownPrototypeHash(hq_hash))?;
            let tx0_i32 = ent.pos_x_cm.div_euclid(TILE_SIZE_CM) - (hq_spec.footprint_w as i32) / 2;
            let ty0_i32 = ent.pos_y_cm.div_euclid(TILE_SIZE_CM) - (hq_spec.footprint_h as i32) / 2;
            if tx0_i32 < 0
                || ty0_i32 < 0
                || tx0_i32 + (hq_spec.footprint_w as i32) > (terrain.width() as i32)
                || ty0_i32 + (hq_spec.footprint_h as i32) > (terrain.height() as i32)
            {
                return Err(EconomyCommandError::FootprintOutOfBoundsOrBlocked);
            }
            let tx0 = tx0_i32 as u16;
            let ty0 = ty0_i32 as u16;
            let mut fy: u16 = 0;
            while fy < (hq_spec.footprint_h as u16) {
                let mut fx: u16 = 0;
                while fx < (hq_spec.footprint_w as u16) {
                    if (terrain.tile_at(tx0 + fx, ty0 + fy).passability_mask()
                        & PassabilityBits::GROUND)
                        == 0
                    {
                        return Err(EconomyCommandError::FootprintOutOfBoundsOrBlocked);
                    }
                    fx += 1;
                }
                fy += 1;
            }
            let hp_ratio_bps =
                ((ent.hp_current as i64) * 10_000) / (ent.hp_max_effective.max(1) as i64);
            entities.remove(ent.entity_id);
            let hq_eid = self
                .spawn_completed_structure(slot, hq_hash, tx0, ty0, current_tick, entities, terrain)
                .ok_or(EconomyCommandError::CapExceeded)?;
            if let Some(hq_mut) = entities.get_mut(hq_eid) {
                hq_mut.hp_current =
                    (((hq_mut.hp_max_effective as i64) * hp_ratio_bps) / 10_000).max(1) as i32;
            }
            self.players[slot as usize].zero_structures_ticks = 0;
            self.players[slot as usize].global_revealed = false;
            Ok(())
        } else if ent.is_hq_structure && ent.is_completed_structure() {
            let mcr_hash = self.players[slot as usize].mcr_proto_hash;
            let _mcr_spec = self
                .find_unit_spec(mcr_hash)
                .ok_or(EconomyCommandError::UnknownPrototypeHash(mcr_hash))?;
            let hp_ratio_bps =
                ((ent.hp_current as i64) * 10_000) / (ent.hp_max_effective.max(1) as i64);
            entities.remove(ent.entity_id);
            terrain.set_footprint_ground_blocked(
                ent.footprint_x0,
                ent.footprint_y0,
                ent.footprint_w as u16,
                ent.footprint_h as u16,
                false,
                PassabilityBits::GROUND | PassabilityBits::AMPHIBIOUS,
                current_tick,
            );
            let mcr_eid = self
                .spawn_unit_direct(
                    slot,
                    mcr_hash,
                    ent.pos_x_cm,
                    ent.pos_y_cm,
                    INVALID_ENTITY_ID,
                    entities,
                )
                .ok_or(EconomyCommandError::CapExceeded)?;
            if let Some(m_mut) = entities.get_mut(mcr_eid) {
                m_mut.hp_current =
                    (((m_mut.hp_max_effective as i64) * hp_ratio_bps) / 10_000).max(1) as i32;
            }
            Ok(())
        } else {
            Err(EconomyCommandError::InvalidTargetEntity)
        }
    }

    fn cmd_interact_target(
        &mut self,
        hdr: &CommandHeader,
        entities: &mut SparseSet<EntityState>,
        terrain: &TerrainGrid,
        sockets: &SocketTables,
    ) -> Result<(), EconomyCommandError> {
        let slot = hdr.player_slot;
        let actor = *entities
            .get(hdr.primary_id)
            .ok_or(EconomyCommandError::InvalidTargetEntity)?;
        if actor.owner_slot != slot || actor.hp_current <= 0 {
            return Err(EconomyCommandError::InvalidTargetEntity);
        }

        // Case 1: Engineer repairing destroyed bridge (`flags & 8 != 0`, `bridge_id = target_entity_id as u8`)
        if actor.is_engineer && (hdr.flags & 8) != 0 {
            let bridge_id = (hdr.target_entity_id & 0x0F) as u8;
            let span = terrain.bridge_spans()[bridge_id as usize];
            if !span.is_configured() || span.is_intact() {
                return Err(EconomyCommandError::InvalidBridgeTarget);
            }
            let avail = self.players[slot as usize].credits;
            if avail < BRIDGE_REPAIR_COST_CREDITS {
                return Err(EconomyCommandError::InsufficientDownPayment {
                    required: BRIDGE_REPAIR_COST_CREDITS,
                    available: avail,
                });
            }
            let mut free_idx: Option<u32> = None;
            let mut b: u32 = 0;
            while b < 16 {
                if !self.logistics.bridge_repairs[b as usize].active {
                    free_idx = Some(b);
                    break;
                }
                b += 1;
            }
            let idx = free_idx.ok_or(EconomyCommandError::CapExceeded)?;
            self.players[slot as usize].credits -= BRIDGE_REPAIR_COST_CREDITS;
            self.logistics.bridge_repairs[idx as usize] = BridgeRepairJob {
                active: true,
                engineer_entity_id: actor.entity_id,
                owner_slot: slot,
                bridge_id,
                remaining_ticks: BRIDGE_REPAIR_DURATION_TICKS,
            };
            return Ok(());
        }

        // Case 2: Engineer capturing neutral Tech Oil Derrick / structure
        if actor.is_engineer
            && let Some(target) = entities.get_mut(hdr.target_entity_id)
            && target.kind == EntityKind::NeutralTechOilDerrick
        {
            target.owner_slot = slot;
            target.team_id = self.players[slot as usize].team_id;
            entities.remove(actor.entity_id);
            return Ok(());
        }

        // Case 3: Entering HFS Tunnel Hub pocket
        if let Some(target_hub) = entities.get(hdr.target_entity_id)
            && target_hub.owner_slot == slot
            && target_hub.is_completed_structure()
        {
            let sub_doc = self.players[slot as usize].researched_doctrine_id
                == self.hfs_subterranean_doctrine_id;
            if self
                .logistics
                .enter_tunnel_pocket(slot, actor.entity_id, sub_doc, entities, sockets)
            {
                return Ok(());
            }
        }

        Err(EconomyCommandError::InvalidTargetEntity)
    }

    /// Advances `1` deterministic `20 Hz` economy/power/production/harvester/victory/stalemate tick
    /// with strictly **`0` heap allocations**.
    pub fn step_tick(
        &mut self,
        current_tick: u32,
        entities: &mut SparseSet<EntityState>,
        terrain: &mut TerrainGrid,
        sockets: &SocketTables,
    ) {
        self.produced_units_this_tick_count = 0;
        if self.match_end_reason != MatchEndReason::None {
            return;
        }

        // 1. Overcharge self-wear (clamped at 50% HP floor, NEVER triggers stalemate reset!) & power grid evaluation
        self.step_power_and_passive_income(current_tick, entities);

        // 2. Harvester 2-bay Refinery + 3-slot Supply Node FSM (`> 0` deposits reset Stalemate Detector!)
        let mut deposited_by_slot = [0_i32; 8];
        self.logistics
            .step_harvesters_tick(entities, terrain, sockets, &mut deposited_by_slot);
        let mut s: u32 = 0;
        while s < MAX_PLAYERS {
            let dep = deposited_by_slot[s as usize];
            if dep > 0 && self.players[s as usize].active && !self.players[s as usize].eliminated {
                self.players[s as usize].credits =
                    self.players[s as usize].credits.saturating_add(dep);
                self.stalemate.reset_on_qualifying_activity();
            }
            s += 1;
        }

        // 3. Tunnel hub throttles & Bridge repair completion
        let mut sub_doc_mask: u8 = 0;
        let mut p_i: u32 = 0;
        while p_i < MAX_PLAYERS {
            if self.players[p_i as usize].researched_doctrine_id
                == self.hfs_subterranean_doctrine_id
            {
                sub_doc_mask |= 1_u8 << p_i;
            }
            p_i += 1;
        }
        self.logistics
            .tick_tunnel_hubs_and_bridges(current_tick, sub_doc_mask, entities, terrain);

        // 4. Per-player Pay-As-You-Build scaffolds, Producer Queues, Upgrades & Doctrines (with proportional $0 starvation split)
        let mut slot: u8 = 0;
        while (slot as u32) < MAX_PLAYERS {
            if self.players[slot as usize].active && !self.players[slot as usize].eliminated {
                self.step_player_production_and_builds(slot, entities, sockets);
            }
            slot += 1;
        }

        // 5. Anti-hide 90s (1800t) zero-structure global reveal & MCR-preserving Victory/Defeat
        self.evaluate_elimination_and_victory(entities);

        // 6. Deterministic Stalemate Detector (`6,000t` quiet -> `2,400t` visible countdown -> `StalemateDraw`)
        if self.match_end_reason == MatchEndReason::None && self.stalemate.step_tick() {
            self.match_end_reason = MatchEndReason::StalemateDraw;
            let mut k: u32 = 0;
            while k < MAX_PLAYERS {
                if self.players[k as usize].active {
                    self.match_outcome_by_slot[k as usize] = MatchOutcome::DrawNoContest;
                }
                k += 1;
            }
        }
    }

    fn step_power_and_passive_income(
        &mut self,
        current_tick: u32,
        entities: &mut SparseSet<EntityState>,
    ) {
        let mut prod_sum = [0_i32; 8];
        let mut draw_sum = [0_i32; 8];
        let mut derrick_count = [0_u8; 8];
        let mut late_econ_count = [0_u8; 8];

        let slice = entities.as_mut_slice();
        let len = slice.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let e = &mut slice[i as usize];
            if e.hp_current <= 0 || (e.owner_slot as u32) >= MAX_PLAYERS {
                i += 1;
                continue;
            }
            let slot = e.owner_slot;
            if e.kind == EntityKind::NeutralTechOilDerrick {
                derrick_count[slot as usize] = derrick_count[slot as usize].saturating_add(1);
                i += 1;
                continue;
            }
            if !e.is_completed_structure() {
                i += 1;
                continue;
            }

            if e.power_output_base > 0 {
                let grid_overclock = self.players[slot as usize].researched_doctrine_id
                    == self.vid_grid_overclock_doctrine_id;
                let min_floor_hp = (e.hp_max_effective + 1) / 2;
                if (e.status_flags & EntityStatusFlags::OVERCHARGE_ACTIVE) != 0 {
                    // Self-wear every 4 ticks (or every 5 ticks with Grid_Overclock -25% wear), stopping at 50% HP floor
                    let wear_period: u32 = if grid_overclock { 5 } else { 4 };
                    if current_tick.is_multiple_of(wear_period) {
                        if e.hp_current > min_floor_hp {
                            e.hp_current -= 1;
                        }
                        if e.hp_current <= min_floor_hp {
                            e.hp_current = min_floor_hp;
                            e.status_flags &= !EntityStatusFlags::OVERCHARGE_ACTIVE;
                        }
                    }
                }
                let mut out_bps: i64 = 10_000;
                if grid_overclock {
                    out_bps += 2_000;
                }
                if (e.status_flags & EntityStatusFlags::OVERCHARGE_ACTIVE) != 0 {
                    out_bps = (out_bps * 13_500) / 10_000;
                }
                let out_pwr = (((e.power_output_base as i64) * out_bps) / 10_000) as i32;
                prod_sum[slot as usize] = prod_sum[slot as usize].saturating_add(out_pwr);
            }

            if e.power_draw > 0 {
                draw_sum[slot as usize] = draw_sum[slot as usize].saturating_add(e.power_draw);
            }
            if e.is_late_econ {
                late_econ_count[slot as usize] = late_econ_count[slot as usize].saturating_add(1);
            }
            i += 1;
        }

        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            let ps = &mut self.players[p as usize];
            if !ps.active || ps.eliminated {
                p += 1;
                continue;
            }
            if ps.infiltrator_blackout_ticks > 0 {
                ps.infiltrator_blackout_ticks -= 1;
            }
            ps.power_produced = prod_sum[p as usize];
            ps.power_consumed = draw_sum[p as usize];
            ps.power_tier = if ps.infiltrator_blackout_ticks > 0
                || (ps.power_produced == 0 && ps.power_consumed > 0)
            {
                PowerGridTier::TotalBlackout
            } else if ps.power_produced < ps.power_consumed {
                PowerGridTier::LowPower
            } else {
                PowerGridTier::Normal
            };

            // Superweapon countdown pauses on BOTH LowPower and TotalBlackout (`SPEC.md` §5)
            if ps.power_tier == PowerGridTier::Normal && ps.superweapon_countdown_ticks > 0 {
                ps.superweapon_countdown_ticks -= 1;
                if ps.superweapon_countdown_ticks == 0 {
                    ps.superweapon_ready = true;
                }
            }

            // Passive income (`20` subcredits == `$1` at `20 Hz`):
            // Tech Oil Derrick = `$20/s` = `20` subcredits/tick (`$1/tick`);
            // Late-Econ [Max 3] = `$25/s` = `25` subcredits/tick scaled by `late_econ_yield_bps`.
            let derrick_sub = (derrick_count[p as usize] as i32) * 20;
            let capped_late = late_econ_count[p as usize].min(MAX_LATE_ECON_PER_PLAYER) as i32;
            let late_sub = (capped_late * 25 * ps.power_tier.late_econ_yield_bps()) / 10_000;
            ps.passive_subcredit_accum = ps
                .passive_subcredit_accum
                .saturating_add(derrick_sub + late_sub);
            if ps.passive_subcredit_accum >= 20 {
                let gained = ps.passive_subcredit_accum / 20;
                ps.passive_subcredit_accum %= 20;
                ps.credits = ps.credits.saturating_add(gained);
                // Passive trickle NEVER resets Stalemate Detector!
            }
            p += 1;
        }

        // Stamp Bit3 (`LOW_POWER_DIM`) vs Bit4 (`TOTAL_BLACKOUT_DROOP`) onto powered structures/defenses
        let mut k: u32 = 0;
        while k < len {
            let e = &mut slice[k as usize];
            if e.hp_current > 0
                && (e.owner_slot as u32) < MAX_PLAYERS
                && e.is_completed_structure()
                && (e.is_energy_defense || e.power_draw > 0)
            {
                e.status_flags &=
                    !(EntityStatusFlags::LOW_POWER_DIM | EntityStatusFlags::TOTAL_BLACKOUT_DROOP);
                match self.players[e.owner_slot as usize].power_tier {
                    PowerGridTier::Normal => {}
                    PowerGridTier::LowPower => {
                        e.status_flags |= EntityStatusFlags::LOW_POWER_DIM;
                    }
                    PowerGridTier::TotalBlackout => {
                        e.status_flags |= EntityStatusFlags::TOTAL_BLACKOUT_DROOP;
                    }
                }
            }
            k += 1;
        }
    }

    fn step_player_production_and_builds(
        &mut self,
        slot: u8,
        entities: &mut SparseSet<EntityState>,
        sockets: &SocketTables,
    ) {
        let step_work_bps = self.players[slot as usize]
            .power_tier
            .production_speed_bps();
        let mut consumer_count: u32 = 0;
        let mut sum_want: i64 = 0;

        // Gather active unpaused scaffolds
        let mut l: u32 = 0;
        while l < 2 {
            let sc = &self.players[slot as usize].scaffolds[l as usize];
            if sc.active && !sc.paused {
                if entities.get(sc.entity_id).is_none_or(|e| e.hp_current <= 0) {
                    self.players[slot as usize].scaffolds[l as usize] = ScaffoldSlot::default();
                } else {
                    let next_work = sc
                        .work_done_bps_ticks
                        .saturating_add(step_work_bps)
                        .min(sc.total_work_bps_ticks);
                    let rem_pool = sc
                        .total_cost_credits
                        .saturating_sub(sc.down_payment_credits);
                    let target_paid = sc.down_payment_credits.saturating_add(
                        (((rem_pool as i64) * (next_work as i64))
                            / (sc.total_work_bps_ticks.max(1) as i64))
                            as i32,
                    );
                    let want = target_paid.saturating_sub(sc.paid_credits);
                    self.consumer_scratch[consumer_count as usize] = DrainConsumerRef {
                        kind: 0,
                        index: l as u16,
                        want_credits: want,
                        alloc_credits: 0,
                    };
                    sum_want += want as i64;
                    consumer_count += 1;
                }
            }
            l += 1;
        }

        // Gather active unpaused producer queues
        let mut q: u32 = 0;
        while q < self.producer_queue_count && consumer_count < 40 {
            let pq = &self.producer_queues[q as usize];
            if pq.active && !pq.paused && pq.owner_slot == slot && pq.queue_len > 0 {
                let item = &pq.items[0];
                let next_work = item
                    .work_done_bps_ticks
                    .saturating_add(step_work_bps)
                    .min(item.total_work_bps_ticks);
                let target_paid = (((item.total_cost_credits as i64) * (next_work as i64))
                    / (item.total_work_bps_ticks.max(1) as i64))
                    as i32;
                let want = target_paid.saturating_sub(item.paid_credits);
                self.consumer_scratch[consumer_count as usize] = DrainConsumerRef {
                    kind: 1,
                    index: q as u16,
                    want_credits: want,
                    alloc_credits: 0,
                };
                sum_want += want as i64;
                consumer_count += 1;
            }
            q += 1;
        }

        // Gather active unpaused building upgrades
        let mut u_i: u32 = 0;
        while u_i < MAX_ACTIVE_UPGRADE_JOBS && consumer_count < 40 {
            let uj = &self.upgrade_jobs[u_i as usize];
            if uj.active && !uj.paused && uj.owner_slot == slot {
                let next_work = uj
                    .work_done_bps_ticks
                    .saturating_add(step_work_bps)
                    .min(uj.total_work_bps_ticks);
                let target_paid = (((uj.total_cost_credits as i64) * (next_work as i64))
                    / (uj.total_work_bps_ticks.max(1) as i64))
                    as i32;
                let want = target_paid.saturating_sub(uj.paid_credits);
                self.consumer_scratch[consumer_count as usize] = DrainConsumerRef {
                    kind: 2,
                    index: u_i as u16,
                    want_credits: want,
                    alloc_credits: 0,
                };
                sum_want += want as i64;
                consumer_count += 1;
            }
            u_i += 1;
        }

        // Gather active doctrine research
        if self.players[slot as usize].doctrine_in_progress_id != 0 && consumer_count < 40 {
            let ps = &self.players[slot as usize];
            let next_work = ps
                .doctrine_work_done_bps_ticks
                .saturating_add(step_work_bps)
                .min(ps.doctrine_total_work_bps_ticks);
            let target_paid = (((ps.doctrine_total_cost as i64) * (next_work as i64))
                / (ps.doctrine_total_work_bps_ticks.max(1) as i64))
                as i32;
            let want = target_paid.saturating_sub(ps.doctrine_paid_credits);
            self.consumer_scratch[consumer_count as usize] = DrainConsumerRef {
                kind: 3,
                index: 0,
                want_credits: want,
                alloc_credits: 0,
            };
            sum_want += want as i64;
            consumer_count += 1;
        }

        if consumer_count == 0 {
            return;
        }

        let avail = self.players[slot as usize].credits.max(0) as i64;
        let full_funding = sum_want <= avail;
        if full_funding {
            self.players[slot as usize].credits -= sum_want as i32;
            let mut c: u32 = 0;
            while c < consumer_count {
                self.consumer_scratch[c as usize].alloc_credits =
                    self.consumer_scratch[c as usize].want_credits;
                c += 1;
            }
        } else if avail > 0 && sum_want > 0 {
            // Proportional starvation split across all active unpaused consumers!
            let mut distributed: i64 = 0;
            let mut c: u32 = 0;
            while c < consumer_count {
                let w = self.consumer_scratch[c as usize].want_credits as i64;
                let share = (avail * w) / sum_want;
                self.consumer_scratch[c as usize].alloc_credits = share as i32;
                distributed += share;
                c += 1;
            }
            let mut rem = avail - distributed;
            let mut r_c: u32 = 0;
            while rem > 0 && r_c < consumer_count {
                if self.consumer_scratch[r_c as usize].alloc_credits
                    < self.consumer_scratch[r_c as usize].want_credits
                {
                    self.consumer_scratch[r_c as usize].alloc_credits += 1;
                    rem -= 1;
                }
                r_c += 1;
            }
            self.players[slot as usize].credits = 0;
        }

        // Apply allocated credits & work progress to each consumer
        let mut c_idx: u32 = 0;
        while c_idx < consumer_count {
            let cref = self.consumer_scratch[c_idx as usize];
            let work_advance: u32 = if full_funding {
                step_work_bps
            } else if cref.want_credits > 0 && cref.alloc_credits > 0 {
                (((step_work_bps as u64) * (cref.alloc_credits as u64))
                    / (cref.want_credits as u64)) as u32
            } else {
                0
            };

            match cref.kind {
                0 => {
                    let l_i = cref.index;
                    let mut completed_info: Option<(u32, u32, i32, i32)> = None;
                    {
                        let sc = &mut self.players[slot as usize].scaffolds[l_i as usize];
                        sc.paid_credits += cref.alloc_credits;
                        sc.work_done_bps_ticks = sc
                            .work_done_bps_ticks
                            .saturating_add(work_advance)
                            .min(sc.total_work_bps_ticks);
                        let prog_bps: u16 = (1_500_u64
                            + ((8_500_u64 * (sc.work_done_bps_ticks as u64))
                                / (sc.total_work_bps_ticks.max(1) as u64)))
                            .min(10_000) as u16;

                        if let Some(ent) = entities.get_mut(sc.entity_id) {
                            let prev_expected = (((ent.hp_max_effective as i64)
                                * (ent.build_progress_bps as i64))
                                / 10_000)
                                .max(1);
                            let next_expected =
                                (((ent.hp_max_effective as i64) * (prog_bps as i64)) / 10_000)
                                    .max(1);
                            let delta_hp = (next_expected - prev_expected).max(0) as i32;
                            ent.hp_current =
                                (ent.hp_current.saturating_add(delta_hp)).min(ent.hp_max_effective);
                            ent.build_progress_bps = prog_bps;

                            if sc.work_done_bps_ticks >= sc.total_work_bps_ticks
                                && sc.paid_credits >= sc.total_cost_credits
                            {
                                ent.is_scaffold = false;
                                ent.build_progress_bps = 10_000;
                                ent.shield_current = ent.shield_max;
                                completed_info = Some((
                                    sc.entity_id,
                                    sc.prototype_hash_id,
                                    ent.pos_x_cm,
                                    ent.pos_y_cm,
                                ));
                            }
                        }
                    }
                    if let Some((eid, proto_hash, cx, cy)) = completed_info {
                        self.players[slot as usize].scaffolds[l_i as usize] =
                            ScaffoldSlot::default();
                        if let Some(spec) = self.find_structure_spec(proto_hash) {
                            self.on_structure_completed(eid, slot, &spec, cx, cy);
                            if spec.is_refinery
                                && let Some(harv_hash) = self.find_harvester_for_hq(
                                    self.players[slot as usize].hq_proto_hash,
                                )
                            {
                                let yaw = entities
                                    .get(eid)
                                    .map_or(CANONICAL_SOUTH_FACING_CDEG, |e| e.hull_yaw_cdeg);
                                let exit_w =
                                    sockets.refinery.bays[0].exit_cm.to_world_cm(cx, cy, 0, yaw);
                                let _ = self.spawn_unit_direct(
                                    slot,
                                    harv_hash,
                                    exit_w.x_cm,
                                    exit_w.y_cm,
                                    eid,
                                    entities,
                                );
                            }
                        }
                        self.stalemate.reset_on_qualifying_activity();
                    }
                }
                1 => {
                    let q_i = cref.index;
                    let mut finished_unit: Option<(u32, u32)> = None;
                    {
                        let pq = &mut self.producer_queues[q_i as usize];
                        if pq.queue_len > 0 {
                            let item = &mut pq.items[0];
                            item.paid_credits += cref.alloc_credits;
                            item.work_done_bps_ticks = item
                                .work_done_bps_ticks
                                .saturating_add(work_advance)
                                .min(item.total_work_bps_ticks);
                            if item.work_done_bps_ticks >= item.total_work_bps_ticks
                                && item.paid_credits >= item.total_cost_credits
                            {
                                finished_unit = Some((pq.producer_entity_id, item.unit_proto_hash));
                                let qlen = pq.queue_len as u32;
                                let mut k: u32 = 0;
                                while k + 1 < qlen {
                                    pq.items[k as usize] = pq.items[(k + 1) as usize];
                                    k += 1;
                                }
                                pq.items[(qlen - 1) as usize] = UnitQueueItem::default();
                                pq.queue_len -= 1;
                            }
                        }
                    }
                    if let Some((prod_eid, unit_proto)) = finished_unit
                        && let Some(prod_ent) = entities.get(prod_eid).copied()
                    {
                        let spawn_world = if prod_ent.is_war_factory {
                            sockets.rollouts.war_factory.exit_primary_cm.to_world_cm(
                                prod_ent.pos_x_cm,
                                prod_ent.pos_y_cm,
                                prod_ent.pos_z_cm,
                                prod_ent.hull_yaw_cdeg,
                            )
                        } else {
                            sockets.rollouts.barracks.exit_primary_cm.to_world_cm(
                                prod_ent.pos_x_cm,
                                prod_ent.pos_y_cm,
                                prod_ent.pos_z_cm,
                                prod_ent.hull_yaw_cdeg,
                            )
                        };
                        let _ = self.spawn_unit_direct(
                            slot,
                            unit_proto,
                            spawn_world.x_cm,
                            spawn_world.y_cm,
                            INVALID_ENTITY_ID,
                            entities,
                        );
                        if (self.produced_units_this_tick_count as u32)
                            < MAX_PRODUCED_UNITS_PER_TICK
                        {
                            self.produced_units_this_tick
                                [self.produced_units_this_tick_count as usize] = (slot, unit_proto);
                            self.produced_units_this_tick_count += 1;
                        }
                        self.stalemate.reset_on_qualifying_activity();
                    }
                }
                2 => {
                    let uj_i = cref.index;
                    let uj = &mut self.upgrade_jobs[uj_i as usize];
                    uj.paid_credits += cref.alloc_credits;
                    uj.work_done_bps_ticks = uj
                        .work_done_bps_ticks
                        .saturating_add(work_advance)
                        .min(uj.total_work_bps_ticks);
                    if uj.work_done_bps_ticks >= uj.total_work_bps_ticks
                        && uj.paid_credits >= uj.total_cost_credits
                    {
                        let target_id = uj.target_entity_id;
                        let flag_bit = uj.upgrade_flag_bit;
                        *uj = BuildingUpgradeJob::default();
                        if let Some(ent) = entities.get_mut(target_id) {
                            ent.upgrade_flags |= flag_bit;
                            if flag_bit == BuildingUpgradeFlags::FORTIFIED_MASONRY {
                                ent.recompute_effective_max_hp(true);
                            }
                        }
                        self.stalemate.reset_on_qualifying_activity();
                    }
                }
                3 => {
                    let ps = &mut self.players[slot as usize];
                    ps.doctrine_paid_credits += cref.alloc_credits;
                    ps.doctrine_work_done_bps_ticks = ps
                        .doctrine_work_done_bps_ticks
                        .saturating_add(work_advance)
                        .min(ps.doctrine_total_work_bps_ticks);
                    if ps.doctrine_work_done_bps_ticks >= ps.doctrine_total_work_bps_ticks
                        && ps.doctrine_paid_credits >= ps.doctrine_total_cost
                    {
                        ps.researched_doctrine_id = ps.doctrine_in_progress_id;
                        ps.doctrine_in_progress_id = 0;
                        self.stalemate.reset_on_qualifying_activity();
                    }
                }
                _ => {}
            }
            c_idx += 1;
        }
    }

    pub fn effective_rally_point_cm(
        &self,
        slot: u8,
        producer_entity_id: u32,
    ) -> Option<(i32, i32)> {
        if (slot as u32) >= MAX_PLAYERS {
            return None;
        }
        let mut i: u32 = 0;
        while i < self.producer_queue_count {
            let pq = &self.producer_queues[i as usize];
            if pq.active && pq.owner_slot == slot && pq.producer_entity_id == producer_entity_id {
                if pq.has_custom_rally {
                    return Some((pq.custom_rally_x_cm, pq.custom_rally_y_cm));
                } else {
                    let c = pq.category;
                    return Some((
                        self.players[slot as usize].category_rally_x_cm[c as usize],
                        self.players[slot as usize].category_rally_y_cm[c as usize],
                    ));
                }
            }
            i += 1;
        }
        None
    }

    pub fn evaluate_elimination_and_victory(&mut self, entities: &SparseSet<EntityState>) {
        if self.match_end_reason != MatchEndReason::None || self.disable_auto_elimination {
            return;
        }

        let mut vital_counts = [0_u16; 8];
        let mut completed_wf_counts = [0_u16; 8];
        let mut completed_struct_counts = [0_u16; 8];

        let slice = entities.as_slice();
        let len = slice.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let e = &slice[i as usize];
            if e.hp_current > 0 && (e.owner_slot as u32) < MAX_PLAYERS {
                let s = e.owner_slot;
                if e.is_vital_hq_or_mcr && (!e.is_scaffold || e.is_mcr_unit) {
                    vital_counts[s as usize] = vital_counts[s as usize].saturating_add(1);
                }
                if e.is_completed_structure() {
                    completed_struct_counts[s as usize] =
                        completed_struct_counts[s as usize].saturating_add(1);
                    if e.is_war_factory {
                        completed_wf_counts[s as usize] =
                            completed_wf_counts[s as usize].saturating_add(1);
                    }
                }
            }
            i += 1;
        }

        let mut mcr_queued = [false; 8];
        let mut q: u32 = 0;
        while q < self.producer_queue_count {
            let pq = &self.producer_queues[q as usize];
            if pq.active && (pq.owner_slot as u32) < MAX_PLAYERS {
                let mut k: u32 = 0;
                while k < (pq.queue_len as u32) {
                    if pq.items[k as usize].is_mcr {
                        mcr_queued[pq.owner_slot as usize] = true;
                        break;
                    }
                    k += 1;
                }
            }
            q += 1;
        }

        let mut active_player_count: u8 = 0;
        let mut surviving_teams_mask: u8 = 0;
        let mut any_surrender = false;

        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            let ps = &mut self.players[p as usize];
            if !ps.active {
                p += 1;
                continue;
            }
            active_player_count += 1;

            if !ps.eliminated {
                if ps.surrendered {
                    ps.eliminated = true;
                    any_surrender = true;
                    self.match_outcome_by_slot[p as usize] = MatchOutcome::Defeat;
                } else {
                    let can_rebuild_mcr = completed_wf_counts[p as usize] > 0
                        && (ps.credits >= MCR_RECOVERY_CREDIT_THRESHOLD || mcr_queued[p as usize]);
                    if vital_counts[p as usize] == 0 && !can_rebuild_mcr {
                        ps.eliminated = true;
                        self.match_outcome_by_slot[p as usize] = MatchOutcome::Defeat;
                    }
                }
            }

            if !ps.eliminated {
                if ps.team_id < 8 {
                    surviving_teams_mask |= 1_u8 << ps.team_id;
                }
                if completed_struct_counts[p as usize] == 0 {
                    if ps.zero_structures_ticks < ZERO_STRUCTURES_REVEAL_TICKS {
                        ps.zero_structures_ticks += 1;
                    }
                    if ps.zero_structures_ticks >= ZERO_STRUCTURES_REVEAL_TICKS {
                        ps.global_revealed = true;
                    }
                } else {
                    ps.zero_structures_ticks = 0;
                    ps.global_revealed = false;
                }
            }
            p += 1;
        }

        if active_player_count >= 2 && surviving_teams_mask.count_ones() <= 1 {
            if surviving_teams_mask == 0 {
                self.match_end_reason = MatchEndReason::Elimination;
                let mut k: u32 = 0;
                while k < MAX_PLAYERS {
                    if self.players[k as usize].active {
                        self.match_outcome_by_slot[k as usize] = MatchOutcome::DrawNoContest;
                    }
                    k += 1;
                }
            } else {
                let win_team = surviving_teams_mask.trailing_zeros() as u8;
                self.winning_team_id = win_team;
                self.match_end_reason = if any_surrender {
                    MatchEndReason::Surrender
                } else {
                    MatchEndReason::Elimination
                };
                let mut k: u32 = 0;
                while k < MAX_PLAYERS {
                    if self.players[k as usize].active {
                        self.match_outcome_by_slot[k as usize] =
                            if self.players[k as usize].team_id == win_team {
                                MatchOutcome::Victory
                            } else {
                                MatchOutcome::Defeat
                            };
                    }
                    k += 1;
                }
            }
        }
    }

    pub fn write_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_u32_le(self.next_entity_id)?;
        w.write_u8(self.match_end_reason as u8)?;
        w.write_u8(self.winning_team_id)?;

        // Stalemate detector
        w.write_bool(self.stalemate.enabled)?;
        w.write_u32_le(self.stalemate.quiet_ticks)?;
        w.write_u16_le(self.stalemate.stalemate_warning_ticks)?;
        w.write_bool(self.stalemate.activity_this_tick)?;
        w.write_bool(self.stalemate.triggered_draw)?;

        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            let ps = &self.players[p as usize];
            w.write_u8(self.match_outcome_by_slot[p as usize] as u8)?;
            w.write_bool(ps.active)?;
            w.write_bool(ps.eliminated)?;
            w.write_bool(ps.surrendered)?;
            w.write_u8(ps.team_id)?;
            w.write_i32_le(ps.credits)?;
            w.write_i32_le(ps.passive_subcredit_accum)?;
            w.write_i32_le(ps.power_produced)?;
            w.write_i32_le(ps.power_consumed)?;
            w.write_u8(ps.power_tier as u8)?;
            w.write_u16_le(ps.infiltrator_blackout_ticks)?;
            w.write_u16_le(ps.superweapon_countdown_ticks)?;
            w.write_bool(ps.superweapon_ready)?;
            w.write_u8(ps.commander_xp_points)?;
            w.write_i32_le(ps.commander_xp_credits_progress)?;
            w.write_u16_le(ps.unlocked_powers_mask)?;
            w.write_u32_le(ps.researched_doctrine_id)?;
            w.write_u32_le(ps.doctrine_in_progress_id)?;
            w.write_i32_le(ps.doctrine_paid_credits)?;
            w.write_i32_le(ps.doctrine_total_cost)?;
            w.write_u32_le(ps.doctrine_work_done_bps_ticks)?;
            w.write_u32_le(ps.doctrine_total_work_bps_ticks)?;
            let mut c: u32 = 0;
            while c < 4 {
                w.write_i32_le(ps.category_rally_x_cm[c as usize])?;
                w.write_i32_le(ps.category_rally_y_cm[c as usize])?;
                c += 1;
            }
            let mut l: u32 = 0;
            while l < 2 {
                let sc = &ps.scaffolds[l as usize];
                w.write_bool(sc.active)?;
                w.write_bool(sc.paused)?;
                w.write_u32_le(sc.entity_id)?;
                w.write_u32_le(sc.prototype_hash_id)?;
                w.write_i32_le(sc.total_cost_credits)?;
                w.write_i32_le(sc.down_payment_credits)?;
                w.write_i32_le(sc.paid_credits)?;
                w.write_u32_le(sc.work_done_bps_ticks)?;
                w.write_u32_le(sc.total_work_bps_ticks)?;
                l += 1;
            }
            w.write_u16_le(ps.zero_structures_ticks)?;
            w.write_bool(ps.global_revealed)?;
            w.write_u32_le(ps.hq_proto_hash)?;
            w.write_u32_le(ps.mcr_proto_hash)?;
            w.write_u32_le(ps.sub_commander.sub_commander_hash)?;
            w.write_i32_le(ps.sub_commander.cost_bps)?;
            w.write_i32_le(ps.sub_commander.hp_bps)?;
            w.write_i32_le(ps.sub_commander.damage_bps)?;
            w.write_i32_le(ps.sub_commander.speed_bps)?;
            w.write_i32_le(ps.sub_commander.build_time_bps)?;
            let mut cm: u32 = 0;
            while cm < 6 {
                w.write_i32_le(ps.sub_commander.category_modifiers_bps[cm as usize])?;
                cm += 1;
            }
            w.write_u8(ps.sub_commander.disabled_unit_count)?;
            let mut du: u32 = 0;
            while du < MAX_SUB_COMMANDER_DISABLED_UNITS {
                w.write_u32_le(ps.sub_commander.disabled_unit_hashes[du as usize])?;
                du += 1;
            }
            w.write_u32_le(ps.sub_commander.exclusive_prototype_hash)?;
            p += 1;
        }

        w.write_u32_le(self.exclusive_prototype_count)?;
        let mut ex_i: u32 = 0;
        while ex_i < self.exclusive_prototype_count {
            w.write_u32_le(self.exclusive_prototypes[ex_i as usize].0)?;
            w.write_u32_le(self.exclusive_prototypes[ex_i as usize].1)?;
            ex_i += 1;
        }

        w.write_u32_le(self.producer_queue_count)?;
        let mut q: u32 = 0;
        while q < self.producer_queue_count {
            let pq = &self.producer_queues[q as usize];
            w.write_bool(pq.active)?;
            w.write_bool(pq.paused)?;
            w.write_u32_le(pq.producer_entity_id)?;
            w.write_u32_le(pq.producer_proto_hash)?;
            w.write_u8(pq.owner_slot)?;
            w.write_u8(pq.category as u8)?;
            w.write_bool(pq.has_custom_rally)?;
            w.write_i32_le(pq.custom_rally_x_cm)?;
            w.write_i32_le(pq.custom_rally_y_cm)?;
            w.write_u8(pq.queue_len)?;
            let mut k: u32 = 0;
            while k < MAX_UNIT_QUEUE_DEPTH {
                let it = &pq.items[k as usize];
                w.write_u32_le(it.unit_proto_hash)?;
                w.write_i32_le(it.total_cost_credits)?;
                w.write_i32_le(it.paid_credits)?;
                w.write_u32_le(it.work_done_bps_ticks)?;
                w.write_u32_le(it.total_work_bps_ticks)?;
                w.write_bool(it.is_mcr)?;
                k += 1;
            }
            q += 1;
        }

        let mut u_i: u32 = 0;
        while u_i < MAX_ACTIVE_UPGRADE_JOBS {
            let uj = &self.upgrade_jobs[u_i as usize];
            w.write_bool(uj.active)?;
            w.write_bool(uj.paused)?;
            w.write_u32_le(uj.target_entity_id)?;
            w.write_u8(uj.owner_slot)?;
            w.write_u8(uj.upgrade_flag_bit)?;
            w.write_i32_le(uj.total_cost_credits)?;
            w.write_i32_le(uj.paid_credits)?;
            w.write_u32_le(uj.work_done_bps_ticks)?;
            w.write_u32_le(uj.total_work_bps_ticks)?;
            u_i += 1;
        }

        self.logistics.write_snapshot(w)?;
        w.write_bool(self.disable_auto_elimination)?;
        w.write_u32_le(self.scenario_locked_count)?;
        let mut sl: u32 = 0;
        while sl < self.scenario_locked_count {
            w.write_u8(self.scenario_locked_prototypes[sl as usize].0)?;
            w.write_u32_le(self.scenario_locked_prototypes[sl as usize].1)?;
            sl += 1;
        }
        Ok(())
    }

    pub fn read_snapshot(&mut self, r: &mut SnapshotReader<'_>) -> Result<(), SnapshotError> {
        self.next_entity_id = r.read_u32_le()?;
        self.match_end_reason =
            MatchEndReason::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
        self.winning_team_id = r.read_u8()?;

        self.stalemate = StalemateDetector {
            enabled: r.read_bool()?,
            quiet_ticks: r.read_u32_le()?,
            stalemate_warning_ticks: r.read_u16_le()?,
            activity_this_tick: r.read_bool()?,
            triggered_draw: r.read_bool()?,
        };

        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            self.match_outcome_by_slot[p as usize] =
                MatchOutcome::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
            let active = r.read_bool()?;
            let eliminated = r.read_bool()?;
            let surrendered = r.read_bool()?;
            let team_id = r.read_u8()?;
            let credits = r.read_i32_le()?;
            let passive_subcredit_accum = r.read_i32_le()?;
            let power_produced = r.read_i32_le()?;
            let power_consumed = r.read_i32_le()?;
            let power_tier =
                PowerGridTier::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
            let infiltrator_blackout_ticks = r.read_u16_le()?;
            let superweapon_countdown_ticks = r.read_u16_le()?;
            let superweapon_ready = r.read_bool()?;
            let commander_xp_points = r.read_u8()?;
            let commander_xp_credits_progress = r.read_i32_le()?;
            let unlocked_powers_mask = r.read_u16_le()?;
            let researched_doctrine_id = r.read_u32_le()?;
            let doctrine_in_progress_id = r.read_u32_le()?;
            let doctrine_paid_credits = r.read_i32_le()?;
            let doctrine_total_cost = r.read_i32_le()?;
            let doctrine_work_done_bps_ticks = r.read_u32_le()?;
            let doctrine_total_work_bps_ticks = r.read_u32_le()?;
            let mut category_rally_x_cm = [0_i32; 4];
            let mut category_rally_y_cm = [0_i32; 4];
            let mut c: u32 = 0;
            while c < 4 {
                category_rally_x_cm[c as usize] = r.read_i32_le()?;
                category_rally_y_cm[c as usize] = r.read_i32_le()?;
                c += 1;
            }
            let mut scaffolds = [ScaffoldSlot::default(); 2];
            let mut l: u32 = 0;
            while l < 2 {
                scaffolds[l as usize] = ScaffoldSlot {
                    active: r.read_bool()?,
                    paused: r.read_bool()?,
                    entity_id: r.read_u32_le()?,
                    prototype_hash_id: r.read_u32_le()?,
                    total_cost_credits: r.read_i32_le()?,
                    down_payment_credits: r.read_i32_le()?,
                    paid_credits: r.read_i32_le()?,
                    work_done_bps_ticks: r.read_u32_le()?,
                    total_work_bps_ticks: r.read_u32_le()?,
                };
                l += 1;
            }
            let zero_structures_ticks = r.read_u16_le()?;
            let global_revealed = r.read_bool()?;
            let hq_proto_hash = r.read_u32_le()?;
            let mcr_proto_hash = r.read_u32_le()?;
            let sub_commander_hash = r.read_u32_le()?;
            let cost_bps = r.read_i32_le()?;
            let hp_bps = r.read_i32_le()?;
            let damage_bps = r.read_i32_le()?;
            let speed_bps = r.read_i32_le()?;
            let build_time_bps = r.read_i32_le()?;
            let mut category_modifiers_bps = [BPS_SCALE; 6];
            let mut cm: u32 = 0;
            while cm < 6 {
                category_modifiers_bps[cm as usize] = r.read_i32_le()?;
                cm += 1;
            }
            let disabled_unit_count = r.read_u8()?;
            if (disabled_unit_count as u32) > MAX_SUB_COMMANDER_DISABLED_UNITS {
                return Err(SnapshotError::InvalidData);
            }
            let mut disabled_unit_hashes = [0_u32; 8];
            let mut du: u32 = 0;
            while du < MAX_SUB_COMMANDER_DISABLED_UNITS {
                disabled_unit_hashes[du as usize] = r.read_u32_le()?;
                du += 1;
            }
            let exclusive_prototype_hash = r.read_u32_le()?;
            let sub_commander = SubCommanderRuntimeProfile {
                sub_commander_hash,
                cost_bps,
                hp_bps,
                damage_bps,
                speed_bps,
                build_time_bps,
                category_modifiers_bps,
                disabled_unit_hashes,
                disabled_unit_count,
                exclusive_prototype_hash,
            };

            self.players[p as usize] = PlayerEconomyState {
                active,
                eliminated,
                surrendered,
                team_id,
                credits,
                passive_subcredit_accum,
                power_produced,
                power_consumed,
                power_tier,
                infiltrator_blackout_ticks,
                superweapon_countdown_ticks,
                superweapon_ready,
                commander_xp_points,
                commander_xp_credits_progress,
                unlocked_powers_mask,
                researched_doctrine_id,
                doctrine_in_progress_id,
                doctrine_paid_credits,
                doctrine_total_cost,
                doctrine_work_done_bps_ticks,
                doctrine_total_work_bps_ticks,
                category_rally_x_cm,
                category_rally_y_cm,
                scaffolds,
                zero_structures_ticks,
                global_revealed,
                hq_proto_hash,
                mcr_proto_hash,
                sub_commander,
            };
            p += 1;
        }

        let excl_count = r.read_u32_le()?;
        if excl_count > MAX_TRACKED_EXCLUSIVE_PROTOTYPES {
            return Err(SnapshotError::InvalidData);
        }
        self.exclusive_prototype_count = excl_count;
        let mut ex_i: u32 = 0;
        while ex_i < excl_count {
            self.exclusive_prototypes[ex_i as usize] = (r.read_u32_le()?, r.read_u32_le()?);
            ex_i += 1;
        }
        while ex_i < MAX_TRACKED_EXCLUSIVE_PROTOTYPES {
            self.exclusive_prototypes[ex_i as usize] = (0, 0);
            ex_i += 1;
        }

        let pq_count = r.read_u32_le()?;
        if pq_count > MAX_PRODUCER_QUEUES {
            return Err(SnapshotError::InvalidData);
        }
        self.producer_queue_count = pq_count;
        let mut q: u32 = 0;
        while q < pq_count {
            let active = r.read_bool()?;
            let paused = r.read_bool()?;
            let producer_entity_id = r.read_u32_le()?;
            let producer_proto_hash = r.read_u32_le()?;
            let owner_slot = r.read_u8()?;
            let category =
                ProductionCategory::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
            let has_custom_rally = r.read_bool()?;
            let custom_rally_x_cm = r.read_i32_le()?;
            let custom_rally_y_cm = r.read_i32_le()?;
            let queue_len = r.read_u8()?;
            if (queue_len as u32) > MAX_UNIT_QUEUE_DEPTH {
                return Err(SnapshotError::InvalidData);
            }
            let mut items = [UnitQueueItem::default(); 8];
            let mut k: u32 = 0;
            while k < MAX_UNIT_QUEUE_DEPTH {
                items[k as usize] = UnitQueueItem {
                    unit_proto_hash: r.read_u32_le()?,
                    total_cost_credits: r.read_i32_le()?,
                    paid_credits: r.read_i32_le()?,
                    work_done_bps_ticks: r.read_u32_le()?,
                    total_work_bps_ticks: r.read_u32_le()?,
                    is_mcr: r.read_bool()?,
                };
                k += 1;
            }
            self.producer_queues[q as usize] = ProducerQueueRecord {
                active,
                paused,
                producer_entity_id,
                producer_proto_hash,
                owner_slot,
                category,
                has_custom_rally,
                custom_rally_x_cm,
                custom_rally_y_cm,
                queue_len,
                items,
            };
            q += 1;
        }

        let mut u_i: u32 = 0;
        while u_i < MAX_ACTIVE_UPGRADE_JOBS {
            self.upgrade_jobs[u_i as usize] = BuildingUpgradeJob {
                active: r.read_bool()?,
                paused: r.read_bool()?,
                target_entity_id: r.read_u32_le()?,
                owner_slot: r.read_u8()?,
                upgrade_flag_bit: r.read_u8()?,
                total_cost_credits: r.read_i32_le()?,
                paid_credits: r.read_i32_le()?,
                work_done_bps_ticks: r.read_u32_le()?,
                total_work_bps_ticks: r.read_u32_le()?,
            };
            u_i += 1;
        }

        self.logistics.read_snapshot(r)?;
        self.disable_auto_elimination = r.read_bool()?;
        let locked_cnt = r.read_u32_le()?;
        if locked_cnt > MAX_SCENARIO_LOCKED_PROTOTYPES {
            return Err(SnapshotError::InvalidData);
        }
        self.scenario_locked_prototypes = [(0, 0); 128];
        self.scenario_locked_count = locked_cnt;
        let mut sl: u32 = 0;
        while sl < locked_cnt {
            let slot = r.read_u8()?;
            let hash = r.read_u32_le()?;
            self.scenario_locked_prototypes[sl as usize] = (slot, hash);
            sl += 1;
        }
        Ok(())
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u32_le(self.next_entity_id);
        h.write_u8(self.match_end_reason as u8);
        h.write_u8(self.winning_team_id);
        h.write_u8(u8::from(self.stalemate.enabled));
        h.write_u32_le(self.stalemate.quiet_ticks);
        h.write_u16_le(self.stalemate.stalemate_warning_ticks);
        h.write_u8(u8::from(self.stalemate.triggered_draw));

        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            let ps = &self.players[p as usize];
            h.write_u8(self.match_outcome_by_slot[p as usize] as u8);
            h.write_u8(u8::from(ps.active));
            h.write_u8(u8::from(ps.eliminated));
            h.write_u8(u8::from(ps.surrendered));
            h.write_i32_le(ps.credits);
            h.write_i32_le(ps.passive_subcredit_accum);
            h.write_i32_le(ps.power_produced);
            h.write_i32_le(ps.power_consumed);
            h.write_u8(ps.power_tier as u8);
            h.write_u16_le(ps.infiltrator_blackout_ticks);
            h.write_u16_le(ps.superweapon_countdown_ticks);
            h.write_u8(ps.commander_xp_points);
            h.write_u16_le(ps.unlocked_powers_mask);
            h.write_u32_le(ps.researched_doctrine_id);
            h.write_u32_le(ps.doctrine_in_progress_id);
            h.write_i32_le(ps.doctrine_paid_credits);
            h.write_u32_le(ps.doctrine_work_done_bps_ticks);
            h.write_u16_le(ps.zero_structures_ticks);
            h.write_u8(u8::from(ps.global_revealed));
            h.write_u32_le(ps.sub_commander.sub_commander_hash);
            h.write_i32_le(ps.sub_commander.cost_bps);
            h.write_i32_le(ps.sub_commander.hp_bps);
            h.write_i32_le(ps.sub_commander.damage_bps);
            h.write_i32_le(ps.sub_commander.speed_bps);
            h.write_i32_le(ps.sub_commander.build_time_bps);
            let mut cm: u32 = 0;
            while cm < 6 {
                h.write_i32_le(ps.sub_commander.category_modifiers_bps[cm as usize]);
                cm += 1;
            }
            h.write_u8(ps.sub_commander.disabled_unit_count);
            let mut du: u32 = 0;
            while du
                < (ps.sub_commander.disabled_unit_count as u32)
                    .min(MAX_SUB_COMMANDER_DISABLED_UNITS)
            {
                h.write_u32_le(ps.sub_commander.disabled_unit_hashes[du as usize]);
                du += 1;
            }
            h.write_u32_le(ps.sub_commander.exclusive_prototype_hash);
            let mut l: u32 = 0;
            while l < 2 {
                let sc = &ps.scaffolds[l as usize];
                h.write_u8(u8::from(sc.active));
                h.write_u8(u8::from(sc.paused));
                h.write_u32_le(sc.entity_id);
                h.write_i32_le(sc.paid_credits);
                h.write_u32_le(sc.work_done_bps_ticks);
                l += 1;
            }
            p += 1;
        }

        h.write_u32_le(self.exclusive_prototype_count);
        let mut ex_i: u32 = 0;
        while ex_i < self.exclusive_prototype_count {
            h.write_u32_le(self.exclusive_prototypes[ex_i as usize].0);
            h.write_u32_le(self.exclusive_prototypes[ex_i as usize].1);
            ex_i += 1;
        }

        h.write_u32_le(self.producer_queue_count);
        let mut q: u32 = 0;
        while q < self.producer_queue_count {
            let pq = &self.producer_queues[q as usize];
            h.write_u8(u8::from(pq.active));
            h.write_u8(u8::from(pq.paused));
            h.write_u32_le(pq.producer_entity_id);
            h.write_u8(pq.queue_len);
            let mut k: u32 = 0;
            while k < (pq.queue_len as u32) {
                h.write_u32_le(pq.items[k as usize].unit_proto_hash);
                h.write_i32_le(pq.items[k as usize].paid_credits);
                h.write_u32_le(pq.items[k as usize].work_done_bps_ticks);
                k += 1;
            }
            q += 1;
        }

        self.logistics.hash_into(h);
        if self.disable_auto_elimination || self.scenario_locked_count > 0 {
            h.write_u8(u8::from(self.disable_auto_elimination));
            h.write_u32_le(self.scenario_locked_count);
            let mut sl: u32 = 0;
            while sl < self.scenario_locked_count {
                h.write_u8(self.scenario_locked_prototypes[sl as usize].0);
                h.write_u32_le(self.scenario_locked_prototypes[sl as usize].1);
                sl += 1;
            }
        }
    }
}
