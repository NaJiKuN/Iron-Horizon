use alloc::vec;
use alloc::vec::Vec;

use crate::data::balance_matrix::{ArmorClass, BPS_SCALE, BalanceMatrix, WeaponDamageType};
use crate::data::faction_registry::{FactionRegistry, prototype_hash_id_from_str};
use crate::data::socket_tables::{SocketProfileKind, SocketTables};
use crate::pathfinding::terrain_grid::{TILE_SIZE_CM, TerrainGrid};
use crate::serialization::codec::DeterministicXxh64;
use crate::serialization::lz4_snapshot::{SnapshotError, SnapshotReader, SnapshotWriter};
use crate::world::economy_production::{
    EconomyProductionSystem, INFILTRATOR_BLACKOUT_TICKS, MAX_PLAYERS,
};
use crate::world::entity::{
    BuildingUpgradeFlags, CloakMode, EntityKind, EntityState, EntityStatusFlags,
    NEUTRAL_OWNER_SLOT, VeterancyRank, WeaponSlotFlags,
};
use crate::world::sparse_set::{INVALID_ENTITY_ID, SparseSet};

pub const MAX_TRAIT_PROTOTYPES: u32 = 256;
pub const MAX_HAZMAT_ZONES: u32 = 32;
pub const MAX_SUPERWEAPON_STRIKES: u32 = 8;
pub const MAX_BURROW_OPS: u32 = 32;
pub const MAX_RECON_SWEEPS: u32 = 16;
pub const MAX_SALVAGE_CRATES: u32 = 32;
pub const MAX_DRONE_BAYS: u32 = 32;
pub const MAX_HOLO_DECOYS: u32 = 32;
pub const MAX_LOITER_WARHEADS: u32 = 32;
pub const MAX_IRON_BASTION_STIMS: u32 = 16;
pub const MAX_PHASE_CLOAK_BUFFS: u32 = 16;
pub const MAX_SALVAGE_TIER_RECORDS: u32 = 128;
pub const BURROW_TELEGRAPH_TICKS: u16 = 80; // 4.0s subterranean telegraph (`SPEC.md` §5)
pub const BURROW_MAX_RANGE_CM: i32 = 5_400; // 18 tiles max subterranean burrow (`SPEC.md` §5)
pub const SWARM_MAX_INTERCEPT_COUNT: u8 = 5; // max 5/12 = 41.7% <= 45% (`SPEC.md` §5)
pub const STAGGERED_SALVO_REINFORCED_BURN_CAP_HP: i32 = 300;

/// Canonical `u64` bitflags covering all `40` composable SAGE traits (`SPEC.md` §5 / `M02c`),
/// parsed strictly from JSON `traits: [...]` with **zero faction enums or faction-name switches**.
pub struct TraitBits;

impl TraitBits {
    pub const NONE: u64 = 0;

    // Weapon / Combat Traits (0..9)
    pub const BEAM_CASCADE: u64 = 1_u64 << 0;
    pub const CHAIN_JUMP: u64 = 1_u64 << 1;
    pub const SELF_DETONATE: u64 = 1_u64 << 2;
    pub const HAZMAT_ZONE: u64 = 1_u64 << 3;
    pub const EMP_PULSE: u64 = 1_u64 << 4;
    pub const EMP_SLOW: u64 = 1_u64 << 5;
    pub const INTERCEPT_ORDNANCE: u64 = 1_u64 << 6;
    pub const TARGET_MARK: u64 = 1_u64 << 7;
    pub const AMBUSH_FIRST_STRIKE: u64 = 1_u64 << 8;
    pub const ARM_HOMING: u64 = 1_u64 << 9;

    // Unit / Structure Traits (10..24)
    pub const CLOAK_RULE: u64 = 1_u64 << 10;
    pub const TRANSPORT_FIREPORT: u64 = 1_u64 << 11;
    pub const HARVESTER_SPEC: u64 = 1_u64 << 12;
    pub const MCR_DEPLOY: u64 = 1_u64 << 13;
    pub const SALVAGE_DROP: u64 = 1_u64 << 14;
    pub const TUNNEL_NETWORK: u64 = 1_u64 << 15;
    pub const SUBTERRANEAN_BURROW: u64 = 1_u64 << 16;
    pub const RADAR_SPOOF: u64 = 1_u64 << 17;
    pub const HOLO_DECOY: u64 = 1_u64 << 18;
    pub const DRONE_BAY_SPAWNER: u64 = 1_u64 << 19;
    pub const SHIELD_AURA: u64 = 1_u64 << 20;
    pub const REACTIVE_PLATING: u64 = 1_u64 << 21;
    pub const INFILTRATE_TAG: u64 = 1_u64 << 22;

    // Superweapon / General Power / Hero / v1.1 Traits (23..38)
    pub const SWEEPING_BEAM: u64 = 1_u64 << 23;
    pub const STAGGERED_SALVO: u64 = 1_u64 << 24;
    pub const SPAWN_LOITERERS: u64 = 1_u64 << 25;
    pub const RECON_SWEEP: u64 = 1_u64 << 26;
    pub const FIELD_REPAIR_DRONES: u64 = 1_u64 << 27;
    pub const GLIDE_STRIKE: u64 = 1_u64 << 28;
    pub const CLUSTER_MINE_DROP: u64 = 1_u64 << 29;
    pub const TUNNEL_AMBUSH_POD: u64 = 1_u64 << 30;
    pub const AIRBORNE_DROP: u64 = 1_u64 << 31;
    pub const BASTION_OVERDRIVE: u64 = 1_u64 << 32;
    pub const EMP_SWARM_OVERLOAD: u64 = 1_u64 << 33;
    pub const ORBITAL_LASER_DESIGNATOR: u64 = 1_u64 << 34;
    pub const IRON_BASTION_STIM: u64 = 1_u64 << 35;
    pub const PHASE_CLOAK_SABOTAGE: u64 = 1_u64 << 36;
    pub const CYBER_OVERRIDE: u64 = 1_u64 << 37;
    pub const EMP_SHOCKWAVE: u64 = 1_u64 << 38;
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TraitValidationError {
    UnknownTraitName,
    EmpPulseOutOfBounds { ticks: u16 },
    DisallowedTunnelEntity,
    InvalidTunnelFootprint { w: u8, h: u8 },
    RegistryFull,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PrototypeTraitSpec {
    pub prototype_hash_id: u32,
    pub trait_mask: u64,
    pub cloak_mode: CloakMode,
    pub radar_stealth: bool,
    pub aps_cooldown_ticks: u16,
    pub radar_radius_cm: i32,
    pub thermal_radius_cm: i32,
    pub ew_jam_radius_cm: i32,
    pub emp_pulse_ticks: u16,
    pub fireport_capacity: u8,
    pub ability_count: u8,
    pub beam_cascade_hops: u8,
    pub beam_cascade_bps: i32,
    pub chain_jump_hops: u8,
    pub chain_jump_bps: i32,
    pub hazmat_duration_ticks: u16,
    pub drone_bay_count: u8,
    pub drone_bay_cooldown_ticks: u16,
    pub holo_decoy_count: u8,
    pub holo_decoy_ttl_ticks: u16,
    pub shield_aura_radius_cm: i32,
    pub shield_aura_splash_reduction_bps: i32,
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum SuperweaponPatternKind {
    #[default]
    SweepingBeam = 0,
    StaggeredSalvo = 1,
    SpawnLoiterers = 2,
}

impl SuperweaponPatternKind {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::SweepingBeam),
            1 => Some(Self::StaggeredSalvo),
            2 => Some(Self::SpawnLoiterers),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct HazmatZoneRecord {
    pub active: bool,
    pub owner_slot: u8,
    pub team_id: u8,
    pub cap_reinforced_300: bool,
    pub center_x_cm: i32,
    pub center_y_cm: i32,
    pub radius_cm: i32,
    pub dps_hp_per_sec: i32,
    pub remaining_ticks: u16,
    pub reinforced_dealt_hp: i32,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ActiveSuperweaponStrike {
    pub active: bool,
    pub pattern: SuperweaponPatternKind,
    pub owner_slot: u8,
    pub team_id: u8,
    pub center_x_cm: i32,
    pub center_y_cm: i32,
    pub next_wave_ticks: u16,
    pub waves_remaining: u8,
    pub strike_uid: u32,
    pub sweep_hit_count: u8,
    pub sweep_hit_ids: [u32; 32],
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DroneBayCarrierRecord {
    pub active: bool,
    pub carrier_entity_id: u32,
    pub owner_slot: u8,
    pub max_drones: u8,
    pub cooldown_remaining_ticks: u16,
    pub cooldown_max_ticks: u16,
    pub drone_ids: [u32; 2],
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct HoloDecoyRecord {
    pub active: bool,
    pub entity_id: u32,
    pub remaining_ticks: u16,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct LoiterWarheadRecord {
    pub active: bool,
    pub strike_uid: u32,
    pub entity_id: u32,
    pub owner_slot: u8,
    pub team_id: u8,
    pub target_x_cm: i32,
    pub target_y_cm: i32,
    pub fuse_ticks: u16,
    pub damage_hp: i32,
    pub emp_ticks: u16,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SwarmMitigationRecord {
    pub active: bool,
    pub strike_uid: u32,
    pub intercepted_count: u8,
    pub max_intercepts: u8,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct IronBastionStimRecord {
    pub active: bool,
    pub source_entity_id: u32,
    pub owner_slot: u8,
    pub team_id: u8,
    pub center_x_cm: i32,
    pub center_y_cm: i32,
    pub radius_cm: i32,
    pub remaining_ticks: u16,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PhaseCloakBuffRecord {
    pub active: bool,
    pub entity_id: u32,
    pub remaining_ticks: u16,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SalvageTierRecord {
    pub entity_id: u32,
    pub tier: u8,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingSuperweaponSalvoShot {
    pub owner_slot: u8,
    pub team_id: u8,
    pub target_x_cm: i32,
    pub target_y_cm: i32,
    pub damage_hp: i32,
    pub splash_radius_cm: i32,
    pub interceptable: bool,
    pub spawn_hazmat_on_impact: bool,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingLoiterSpawn {
    pub strike_uid: u32,
    pub owner_slot: u8,
    pub spawn_x_cm: i32,
    pub spawn_y_cm: i32,
    pub target_x_cm: i32,
    pub target_y_cm: i32,
    pub damage_hp: i32,
    pub emp_ticks: u16,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingDroneSpawn {
    pub bay_slot: u8,
    pub drone_slot: u8,
    pub carrier_entity_id: u32,
    pub owner_slot: u8,
    pub spawn_x_cm: i32,
    pub spawn_y_cm: i32,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct TraitStepOutputs {
    pub emerged_count: u32,
    pub emerged_entities: [u32; 16],
    pub salvo_shot_count: u32,
    pub salvo_shots: [PendingSuperweaponSalvoShot; 8],
    pub loiter_spawn_count: u32,
    pub loiter_spawns: [PendingLoiterSpawn; 16],
    pub drone_spawn_count: u32,
    pub drone_spawns: [PendingDroneSpawn; 16],
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct BurrowOperationRecord {
    pub active: bool,
    pub entity_id: u32,
    pub owner_slot: u8,
    pub dest_x_cm: i32,
    pub dest_y_cm: i32,
    pub remaining_ticks: u16,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ReconSweepRecord {
    pub active: bool,
    pub owner_slot: u8,
    pub team_id: u8,
    pub center_x_cm: i32,
    pub center_y_cm: i32,
    pub radius_cm: i32,
    pub remaining_ticks: u16,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SalvageCrateRecord {
    pub active: bool,
    pub x_cm: i32,
    pub y_cm: i32,
    pub credit_bonus: i32,
    pub remaining_ticks: u16,
}

/// Parses a single canonical trait tag (supporting optional `:param` suffixes such as
/// `"CloakRule:stationary"`, `"CloakRule:mobile"`, `"CloakRule:chameleon"`, `"EmpPulse:65"`,
/// `"ReactivePlating:200"`, `"TransportFireport:2"`) into `(TraitBits, optional_param)`.
pub fn parse_trait_tag(raw_tag: &str) -> Result<(u64, Option<&str>), TraitValidationError> {
    let (head, param) = if let Some((h, p)) = raw_tag.split_once(':') {
        (h.trim(), Some(p.trim()))
    } else {
        (raw_tag.trim(), None)
    };
    let bit = match head {
        "BeamCascade" => TraitBits::BEAM_CASCADE,
        "ChainJump" => TraitBits::CHAIN_JUMP,
        "SelfDetonate" => TraitBits::SELF_DETONATE,
        "HazmatZone" => TraitBits::HAZMAT_ZONE,
        "EmpPulse" => TraitBits::EMP_PULSE,
        "EmpSlow" => TraitBits::EMP_SLOW,
        "InterceptOrdnance" => TraitBits::INTERCEPT_ORDNANCE,
        "TargetMark" => TraitBits::TARGET_MARK,
        "AmbushFirstStrike" => TraitBits::AMBUSH_FIRST_STRIKE,
        "ArmHoming" => TraitBits::ARM_HOMING,
        "CloakStationary" => return Ok((TraitBits::CLOAK_RULE, Some("stationary"))),
        "CloakMobile" => return Ok((TraitBits::CLOAK_RULE, Some("mobile"))),
        "CloakChameleon" | "CloakCrawl50Pct" => {
            return Ok((TraitBits::CLOAK_RULE, Some("chameleon")));
        }
        "CloakRule" => TraitBits::CLOAK_RULE,
        "TransportFireport" => TraitBits::TRANSPORT_FIREPORT,
        "HarvesterSpec" => TraitBits::HARVESTER_SPEC,
        "McrDeploy" => TraitBits::MCR_DEPLOY,
        "SalvageDrop" | "Salvage" => TraitBits::SALVAGE_DROP,
        "TunnelNetwork" => TraitBits::TUNNEL_NETWORK,
        "SubterraneanBurrow" => TraitBits::SUBTERRANEAN_BURROW,
        "RadarSpoof" => TraitBits::RADAR_SPOOF,
        "HoloDecoy" => TraitBits::HOLO_DECOY,
        "DroneBaySpawner" => TraitBits::DRONE_BAY_SPAWNER,
        "ShieldAura" => TraitBits::SHIELD_AURA,
        "ReactivePlating" => TraitBits::REACTIVE_PLATING,
        "InfiltrateTag" => TraitBits::INFILTRATE_TAG,
        "SweepingBeam" => TraitBits::SWEEPING_BEAM,
        "StaggeredSalvo" => TraitBits::STAGGERED_SALVO,
        "SpawnLoiterers" => TraitBits::SPAWN_LOITERERS,
        "ReconSweep" => TraitBits::RECON_SWEEP,
        "FieldRepairDrones" => TraitBits::FIELD_REPAIR_DRONES,
        "GlideStrike" => TraitBits::GLIDE_STRIKE,
        "ClusterMineDrop" => TraitBits::CLUSTER_MINE_DROP,
        "TunnelAmbushPod" => TraitBits::TUNNEL_AMBUSH_POD,
        "AirborneDrop" => TraitBits::AIRBORNE_DROP,
        "BastionOverdrive" => TraitBits::BASTION_OVERDRIVE,
        "EmpSwarmOverload" => TraitBits::EMP_SWARM_OVERLOAD,
        "EmpShockwave" => TraitBits::EMP_SHOCKWAVE,
        "OrbitalLaserDesignator" => TraitBits::ORBITAL_LASER_DESIGNATOR,
        "IronBastionStim" => TraitBits::IRON_BASTION_STIM,
        "PhaseCloakSabotage" => TraitBits::PHASE_CLOAK_SABOTAGE,
        "CyberOverride" => TraitBits::CYBER_OVERRIDE,
        _ => return Err(TraitValidationError::UnknownTraitName),
    };
    Ok((bit, param))
}

fn parse_u16_ascii(s: &str) -> Option<u16> {
    if s.is_empty() {
        return None;
    }
    let bytes = s.as_bytes();
    let len = bytes.len() as u32;
    let mut acc: u32 = 0;
    let mut i: u32 = 0;
    while i < len {
        let b = bytes[i as usize];
        if !b.is_ascii_digit() {
            return None;
        }
        acc = acc.checked_mul(10)?.checked_add((b - b'0') as u32)?;
        if acc > (u16::MAX as u32) {
            return None;
        }
        i += 1;
    }
    Some(acc as u16)
}

fn parse_u16_pair_or_single(s: &str) -> Option<(u16, Option<u16>)> {
    if let Some((a, b)) = s.split_once(',') {
        Some((parse_u16_ascii(a.trim())?, Some(parse_u16_ascii(b.trim())?)))
    } else {
        Some((parse_u16_ascii(s.trim())?, None))
    }
}

/// Faction-agnostic composable `TraitRegistry` + pre-allocated runtime effect arenas (`0` mid-tick heap allocs).
pub struct TraitRegistry {
    specs: Vec<PrototypeTraitSpec>,
    spec_count: u32,
    pub next_sw_strike_uid: u32,
    pub hazmat_zones: [HazmatZoneRecord; 32],
    pub superweapon_strikes: [ActiveSuperweaponStrike; 8],
    pub burrow_ops: [BurrowOperationRecord; 32],
    pub recon_sweeps: [ReconSweepRecord; 16],
    pub salvage_crates: [SalvageCrateRecord; 32],
    pub production_vet_boost_ticks: [u16; 8],
    pub drone_bays: [DroneBayCarrierRecord; 32],
    pub holo_decoys: [HoloDecoyRecord; 32],
    pub loiter_warheads: [LoiterWarheadRecord; 32],
    pub swarm_mitigations: [SwarmMitigationRecord; 8],
    pub iron_bastion_stims: [IronBastionStimRecord; 16],
    pub phase_cloak_buffs: [PhaseCloakBuffRecord; 16],
    pub salvage_tiers: [SalvageTierRecord; 128],
}

impl Default for TraitRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl TraitRegistry {
    pub fn new() -> Self {
        Self {
            specs: vec![PrototypeTraitSpec::default(); MAX_TRAIT_PROTOTYPES as usize],
            spec_count: 0,
            next_sw_strike_uid: 1,
            hazmat_zones: [HazmatZoneRecord::default(); 32],
            superweapon_strikes: [ActiveSuperweaponStrike::default(); 8],
            burrow_ops: [BurrowOperationRecord::default(); 32],
            recon_sweeps: [ReconSweepRecord::default(); 16],
            salvage_crates: [SalvageCrateRecord::default(); 32],
            production_vet_boost_ticks: [0_u16; 8],
            drone_bays: [DroneBayCarrierRecord::default(); 32],
            holo_decoys: [HoloDecoyRecord::default(); 32],
            loiter_warheads: [LoiterWarheadRecord::default(); 32],
            swarm_mitigations: [SwarmMitigationRecord::default(); 8],
            iron_bastion_stims: [IronBastionStimRecord::default(); 16],
            phase_cloak_buffs: [PhaseCloakBuffRecord::default(); 16],
            salvage_tiers: [SalvageTierRecord::default(); 128],
        }
    }

    pub fn find_spec(&self, proto_hash: u32) -> Option<PrototypeTraitSpec> {
        let mut i: u32 = 0;
        while i < self.spec_count {
            if self.specs[i as usize].prototype_hash_id == proto_hash {
                return Some(self.specs[i as usize]);
            }
            i += 1;
        }
        None
    }

    pub fn trait_mask_for(&self, proto_hash: u32) -> u64 {
        self.find_spec(proto_hash).map_or(0, |s| s.trait_mask)
    }

    pub fn upsert_spec(&mut self, spec: PrototypeTraitSpec) -> Result<(), TraitValidationError> {
        let mut i: u32 = 0;
        while i < self.spec_count {
            if self.specs[i as usize].prototype_hash_id == spec.prototype_hash_id {
                self.specs[i as usize] = spec;
                return Ok(());
            }
            i += 1;
        }
        if self.spec_count >= MAX_TRAIT_PROTOTYPES {
            return Err(TraitValidationError::RegistryFull);
        }
        self.specs[self.spec_count as usize] = spec;
        self.spec_count += 1;
        Ok(())
    }

    /// Registers and validates a structure or unit prototype's JSON `traits: [...]` list against
    /// `SocketTables` (`TunnelNetwork` strictly locked to `allowed_entity_ids = ["hfs_tbm_tunnel_hub"]` `2x2`!)
    /// and `EmpPulse` (`[50, 80]` ticks).
    pub fn register_entity_traits<S: AsRef<str>>(
        &mut self,
        entity_id_str: &str,
        is_structure: bool,
        footprint_w: u8,
        footprint_h: u8,
        trait_tags: &[S],
        sockets: &SocketTables,
    ) -> Result<PrototypeTraitSpec, TraitValidationError> {
        let proto_hash = prototype_hash_id_from_str(entity_id_str);
        let mut mask: u64 = 0;
        let mut cloak_mode = CloakMode::None;
        let mut radar_stealth = false;
        let mut aps_cooldown_ticks: u16 = 0;
        let mut radar_radius_cm: i32 = 0;
        let mut thermal_radius_cm: i32 = 0;
        let mut ew_jam_radius_cm: i32 = 0;
        let mut emp_pulse_ticks: u16 = 0;
        let mut beam_cascade_hops: u8 = 0;
        let mut beam_cascade_bps: i32 = 4_500;
        let mut chain_jump_hops: u8 = 0;
        let mut chain_jump_bps: i32 = 7_500;
        let mut hazmat_duration_ticks: u16 = 0;
        let mut drone_bay_count: u8 = 0;
        let mut drone_bay_cooldown_ticks: u16 = 0;
        let mut holo_decoy_count: u8 = 0;
        let mut holo_decoy_ttl_ticks: u16 = 0;
        let mut shield_aura_radius_cm: i32 = 0;
        let mut shield_aura_splash_reduction_bps: i32 = 0;
        let mut fireport_capacity: u8 = match sockets.profile_for_entity(entity_id_str) {
            Some(
                SocketProfileKind::GarrisonFireports2x2 | SocketProfileKind::GarrisonFireports3x3,
            ) => 6,
            Some(SocketProfileKind::TunnelNetworkNode) => 4,
            Some(SocketProfileKind::TransportFireport2) => 2,
            Some(SocketProfileKind::TransportFireport1) => 1,
            _ => 0,
        };

        let tag_len = trait_tags.len() as u32;
        let mut i: u32 = 0;
        while i < tag_len {
            let raw = trait_tags[i as usize].as_ref();
            let (bit, param) = parse_trait_tag(raw)?;
            mask |= bit;
            match bit {
                TraitBits::BEAM_CASCADE => {
                    if let Some((hops, bps_opt)) = param.and_then(parse_u16_pair_or_single) {
                        beam_cascade_hops = (hops as u8).clamp(1, 6);
                        if let Some(bps) = bps_opt {
                            beam_cascade_bps = (bps as i32).clamp(1_000, 10_000);
                        }
                    } else {
                        beam_cascade_hops = 2;
                    }
                }
                TraitBits::CHAIN_JUMP => {
                    if let Some((hops, bps_opt)) = param.and_then(parse_u16_pair_or_single) {
                        chain_jump_hops = (hops as u8).clamp(1, 6);
                        if let Some(bps) = bps_opt {
                            chain_jump_bps = (bps as i32).clamp(1_000, 10_000);
                        }
                    } else {
                        chain_jump_hops = 3;
                    }
                }
                TraitBits::HAZMAT_ZONE => {
                    hazmat_duration_ticks = param.and_then(parse_u16_ascii).unwrap_or(180).max(40);
                }
                TraitBits::EMP_PULSE | TraitBits::EMP_SHOCKWAVE => {
                    let ticks = match param {
                        Some(p) => {
                            parse_u16_ascii(p).ok_or(TraitValidationError::UnknownTraitName)?
                        }
                        None => 60,
                    };
                    if !(50..=80).contains(&ticks) {
                        return Err(TraitValidationError::EmpPulseOutOfBounds { ticks });
                    }
                    emp_pulse_ticks = ticks;
                }
                TraitBits::CLOAK_RULE => match param {
                    Some("stationary") => {
                        cloak_mode = CloakMode::StationaryOnly;
                        radar_stealth = true;
                    }
                    Some("chameleon") => {
                        cloak_mode = CloakMode::ChameleonHalfSpeed;
                        radar_stealth = true;
                    }
                    Some("mobile") | None => {
                        cloak_mode = CloakMode::MobileCloak;
                        radar_stealth = true;
                    }
                    Some(_) => return Err(TraitValidationError::UnknownTraitName),
                },
                TraitBits::REACTIVE_PLATING => {
                    aps_cooldown_ticks = param.and_then(parse_u16_ascii).unwrap_or(100);
                }
                TraitBits::TRANSPORT_FIREPORT => {
                    if let Some(cap) = param.and_then(parse_u16_ascii) {
                        fireport_capacity = (cap as u8).min(6);
                    } else if fireport_capacity == 0 {
                        fireport_capacity = 2;
                    }
                }
                TraitBits::TUNNEL_NETWORK => {
                    if !is_structure || sockets.tunnel_node.allowed_entity_id != entity_id_str {
                        return Err(TraitValidationError::DisallowedTunnelEntity);
                    }
                    if footprint_w != sockets.tunnel_node.footprint_tiles[0]
                        || footprint_h != sockets.tunnel_node.footprint_tiles[1]
                    {
                        return Err(TraitValidationError::InvalidTunnelFootprint {
                            w: footprint_w,
                            h: footprint_h,
                        });
                    }
                }
                TraitBits::RADAR_SPOOF => {
                    radar_radius_cm = radar_radius_cm.max(3_600);
                    ew_jam_radius_cm = ew_jam_radius_cm.max(2_400);
                }
                TraitBits::DRONE_BAY_SPAWNER => {
                    thermal_radius_cm = thermal_radius_cm.max(2_400);
                    if let Some((cnt, cd_opt)) = param.and_then(parse_u16_pair_or_single) {
                        drone_bay_count = (cnt as u8).clamp(1, 2);
                        drone_bay_cooldown_ticks = cd_opt.unwrap_or(200).max(40);
                    } else {
                        drone_bay_count = 2;
                        drone_bay_cooldown_ticks = 200;
                    }
                }
                TraitBits::HOLO_DECOY => {
                    if let Some((cnt, ttl_opt)) = param.and_then(parse_u16_pair_or_single) {
                        holo_decoy_count = (cnt as u8).clamp(1, 2);
                        holo_decoy_ttl_ticks = ttl_opt.unwrap_or(200).max(40);
                    } else {
                        holo_decoy_count = 2;
                        holo_decoy_ttl_ticks = 200;
                    }
                }
                TraitBits::SHIELD_AURA => {
                    shield_aura_radius_cm = 900;
                    shield_aura_splash_reduction_bps = 2_500;
                }
                _ => {}
            }
            i += 1;
        }

        let active_ability_mask = mask
            & (TraitBits::SELF_DETONATE
                | TraitBits::SUBTERRANEAN_BURROW
                | TraitBits::HOLO_DECOY
                | TraitBits::INFILTRATE_TAG
                | TraitBits::BASTION_OVERDRIVE
                | TraitBits::EMP_SWARM_OVERLOAD
                | TraitBits::EMP_SHOCKWAVE
                | TraitBits::ORBITAL_LASER_DESIGNATOR
                | TraitBits::IRON_BASTION_STIM
                | TraitBits::PHASE_CLOAK_SABOTAGE
                | TraitBits::CYBER_OVERRIDE);
        let ability_count = (active_ability_mask.count_ones() as u8).min(2);

        let spec = PrototypeTraitSpec {
            prototype_hash_id: proto_hash,
            trait_mask: mask,
            cloak_mode,
            radar_stealth,
            aps_cooldown_ticks,
            radar_radius_cm,
            thermal_radius_cm,
            ew_jam_radius_cm,
            emp_pulse_ticks,
            fireport_capacity,
            ability_count,
            beam_cascade_hops,
            beam_cascade_bps,
            chain_jump_hops,
            chain_jump_bps,
            hazmat_duration_ticks,
            drone_bay_count,
            drone_bay_cooldown_ticks,
            holo_decoy_count,
            holo_decoy_ttl_ticks,
            shield_aura_radius_cm,
            shield_aura_splash_reduction_bps,
        };
        self.upsert_spec(spec)?;
        Ok(spec)
    }

    /// Populates `TraitRegistry` from an entire `FactionRegistry` (`0` faction-specific branches!).
    pub fn register_from_faction_registry(
        &mut self,
        registry: &FactionRegistry,
        sockets: &SocketTables,
    ) -> Result<(), TraitValidationError> {
        for fb in registry.factions.values() {
            for s in fb.structures.values() {
                let mut spec = self.register_entity_traits(
                    &s.id,
                    true,
                    s.footprint_tiles[0],
                    s.footprint_tiles[1],
                    &s.traits,
                    sockets,
                )?;
                if s.is_radar {
                    spec.radar_radius_cm = spec.radar_radius_cm.max(9_600);
                }
                self.upsert_spec(spec)?;
            }
            for u in fb.units.values() {
                let mut spec =
                    self.register_entity_traits(&u.id, false, 1, 1, &u.traits, sockets)?;
                let wlen = u.weapons.len() as u32;
                let mut wi: u32 = 0;
                while wi < wlen {
                    let emp = u.weapons[wi as usize].emp_pulse_disable_ticks;
                    if emp > 0 {
                        if !(50..=80).contains(&emp) {
                            return Err(TraitValidationError::EmpPulseOutOfBounds { ticks: emp });
                        }
                        spec.trait_mask |= TraitBits::EMP_PULSE;
                        spec.emp_pulse_ticks = spec.emp_pulse_ticks.max(emp);
                    }
                    wi += 1;
                }
                self.upsert_spec(spec)?;
            }
        }
        Ok(())
    }

    /// Stamps prototype trait attributes (`CloakMode`, `APS`, `Radar`/`Thermal`/`EW_Jam`, `EmpPulse`, `ArmHoming`)
    /// onto a newly spawned `EntityState`.
    pub fn apply_spawn_traits(&self, ent: &mut EntityState) {
        let Some(spec) = self.find_spec(ent.prototype_hash_id) else {
            if ent.is_radar {
                ent.radar_radius_cm = ent.radar_radius_cm.max(9_600);
            }
            return;
        };
        if spec.cloak_mode != CloakMode::None {
            ent.cloak_mode = spec.cloak_mode;
            ent.radar_stealth = spec.radar_stealth;
            if ent.satisfies_intrinsic_cloak() {
                ent.status_flags |= EntityStatusFlags::STEALTHED;
            }
        }
        if spec.aps_cooldown_ticks > 0 {
            ent.aps_cooldown_max_ticks = spec.aps_cooldown_ticks;
        }
        if spec.radar_radius_cm > 0 {
            ent.radar_radius_cm = ent.radar_radius_cm.max(spec.radar_radius_cm);
        } else if ent.is_radar {
            ent.radar_radius_cm = ent.radar_radius_cm.max(9_600);
        }
        if spec.thermal_radius_cm > 0 {
            ent.thermal_radius_cm = ent.thermal_radius_cm.max(spec.thermal_radius_cm);
        }
        if spec.ew_jam_radius_cm > 0 {
            ent.ew_jam_radius_cm = ent.ew_jam_radius_cm.max(spec.ew_jam_radius_cm);
        }
        if (spec.trait_mask & TraitBits::SHIELD_AURA) != 0 && ent.shield_max == 0 {
            ent.shield_max = 150;
            ent.shield_current = 150;
        }
        let mut wi: u32 = 0;
        while wi < (ent.native_weapon_count as u32) {
            let w = &mut ent.native_weapons[wi as usize];
            if (spec.trait_mask & TraitBits::ARM_HOMING) != 0 {
                w.flags |= WeaponSlotFlags::IS_ANTI_RADIATION_ARM;
            }
            if (spec.trait_mask & TraitBits::INTERCEPT_ORDNANCE) != 0 {
                w.flags |= WeaponSlotFlags::IS_CIWS;
            }
            if (spec.trait_mask & TraitBits::EMP_PULSE) != 0 && w.emp_pulse_disable_ticks == 0 {
                w.emp_pulse_disable_ticks = spec.emp_pulse_ticks.clamp(50, 80);
            }
            if (spec.trait_mask & TraitBits::EMP_SLOW) != 0 && w.emp_slow_ticks == 0 {
                w.emp_slow_bps = 3_500;
                w.emp_slow_ticks = 60;
            }
            wi += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_hazmat_zone(
        &mut self,
        owner_slot: u8,
        team_id: u8,
        center_x_cm: i32,
        center_y_cm: i32,
        radius_cm: i32,
        dps_hp_per_sec: i32,
        duration_ticks: u16,
        cap_reinforced_300: bool,
    ) {
        let mut best: u32 = 0;
        let mut min_ttl: u16 = u16::MAX;
        let mut i: u32 = 0;
        while i < MAX_HAZMAT_ZONES {
            if !self.hazmat_zones[i as usize].active {
                best = i;
                break;
            }
            if self.hazmat_zones[i as usize].remaining_ticks < min_ttl {
                min_ttl = self.hazmat_zones[i as usize].remaining_ticks;
                best = i;
            }
            i += 1;
        }
        self.hazmat_zones[best as usize] = HazmatZoneRecord {
            active: true,
            owner_slot,
            team_id,
            cap_reinforced_300,
            center_x_cm,
            center_y_cm,
            radius_cm,
            dps_hp_per_sec,
            remaining_ticks: duration_ticks,
            reinforced_dealt_hp: 0,
        };
    }

    pub fn spawn_recon_sweep(
        &mut self,
        owner_slot: u8,
        team_id: u8,
        center_x_cm: i32,
        center_y_cm: i32,
        radius_cm: i32,
        duration_ticks: u16,
    ) {
        let mut dst: u32 = 0;
        let mut i: u32 = 0;
        while i < MAX_RECON_SWEEPS {
            if !self.recon_sweeps[i as usize].active {
                dst = i;
                break;
            }
            i += 1;
        }
        self.recon_sweeps[dst as usize] = ReconSweepRecord {
            active: true,
            owner_slot,
            team_id,
            center_x_cm,
            center_y_cm,
            radius_cm,
            remaining_ticks: duration_ticks,
        };
    }

    /// Launches a superweapon strike (`SweepingBeam`, `StaggeredSalvo`, or `SpawnLoiterers`)
    /// determined strictly by the launcher structure's `TraitBits` (`0` faction branching!).
    pub fn launch_superweapon_by_trait(
        &mut self,
        launcher_proto_hash: u32,
        owner_slot: u8,
        team_id: u8,
        target_x_cm: i32,
        target_y_cm: i32,
    ) -> bool {
        let mask = self.trait_mask_for(launcher_proto_hash);
        let (pattern, waves, cadence) = if (mask & TraitBits::STAGGERED_SALVO) != 0 {
            (SuperweaponPatternKind::StaggeredSalvo, 3_u8, 1_u16)
        } else if (mask & TraitBits::SPAWN_LOITERERS) != 0 {
            (SuperweaponPatternKind::SpawnLoiterers, 1_u8, 1_u16)
        } else {
            (SuperweaponPatternKind::SweepingBeam, 6_u8, 1_u16)
        };
        let mut slot_idx: Option<u32> = None;
        let mut i: u32 = 0;
        while i < MAX_SUPERWEAPON_STRIKES {
            if !self.superweapon_strikes[i as usize].active {
                slot_idx = Some(i);
                break;
            }
            i += 1;
        }
        let Some(idx) = slot_idx else {
            return false;
        };
        let strike_uid = self.next_sw_strike_uid;
        self.next_sw_strike_uid = self.next_sw_strike_uid.wrapping_add(1).max(1);
        if pattern == SuperweaponPatternKind::SpawnLoiterers {
            let mut m_slot: u32 = 0;
            let mut m: u32 = 0;
            while m < (self.swarm_mitigations.len() as u32) {
                if !self.swarm_mitigations[m as usize].active {
                    m_slot = m;
                    break;
                }
                m += 1;
            }
            self.swarm_mitigations[m_slot as usize] = SwarmMitigationRecord {
                active: true,
                strike_uid,
                intercepted_count: 0,
                max_intercepts: SWARM_MAX_INTERCEPT_COUNT,
            };
        }
        self.superweapon_strikes[idx as usize] = ActiveSuperweaponStrike {
            active: true,
            pattern,
            owner_slot,
            team_id,
            center_x_cm: target_x_cm,
            center_y_cm: target_y_cm,
            next_wave_ticks: cadence,
            waves_remaining: waves,
            strike_uid,
            sweep_hit_count: 0,
            sweep_hit_ids: [INVALID_ENTITY_ID; 32],
        };
        true
    }

    pub fn register_holo_decoy(&mut self, entity_id: u32, remaining_ticks: u16) {
        let mut i: u32 = 0;
        while i < MAX_HOLO_DECOYS {
            if !self.holo_decoys[i as usize].active {
                self.holo_decoys[i as usize] = HoloDecoyRecord {
                    active: true,
                    entity_id,
                    remaining_ticks: remaining_ticks.max(1),
                };
                return;
            }
            i += 1;
        }
        self.holo_decoys[0] = HoloDecoyRecord {
            active: true,
            entity_id,
            remaining_ticks: remaining_ticks.max(1),
        };
    }

    pub fn register_loiter_warhead(&mut self, rec: LoiterWarheadRecord) {
        let mut i: u32 = 0;
        while i < MAX_LOITER_WARHEADS {
            if !self.loiter_warheads[i as usize].active {
                self.loiter_warheads[i as usize] = rec;
                return;
            }
            i += 1;
        }
        self.loiter_warheads[0] = rec;
    }

    pub fn set_drone_bay_child(&mut self, bay_slot: u8, drone_slot: u8, drone_id: u32) {
        let bi = bay_slot as u32;
        let di = drone_slot as u32;
        if bi < MAX_DRONE_BAYS && di < 2 {
            self.drone_bays[bi as usize].drone_ids[di as usize] = drone_id;
        }
    }

    pub fn is_unit_under_iron_bastion_stim(&self, ent: &EntityState) -> bool {
        if ent.hp_current <= 0 {
            return false;
        }
        let mut i: u32 = 0;
        while i < MAX_IRON_BASTION_STIMS {
            let stim = &self.iron_bastion_stims[i as usize];
            if stim.active
                && stim.remaining_ticks > 0
                && ent.owner_slot != NEUTRAL_OWNER_SLOT
                && (ent.owner_slot == stim.owner_slot || ent.team_id == stim.team_id)
                && (ent.entity_id == stim.source_entity_id
                    || ent.armor_class == ArmorClass::InfantryUnarmored)
            {
                let dx = (ent.pos_x_cm - stim.center_x_cm) as i64;
                let dy = (ent.pos_y_cm - stim.center_y_cm) as i64;
                let r_sq = (stim.radius_cm as i64) * (stim.radius_cm as i64);
                if dx * dx + dy * dy <= r_sq {
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    pub fn has_allied_shield_aura_near(
        &self,
        victim: &EntityState,
        entities: &SparseSet<EntityState>,
    ) -> bool {
        if victim.owner_slot == NEUTRAL_OWNER_SLOT {
            return false;
        }
        let dense = entities.as_slice();
        let len = dense.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let e = &dense[i as usize];
            if e.hp_current > 0
                && e.emp_disabled_ticks == 0
                && e.owner_slot != NEUTRAL_OWNER_SLOT
                && (e.owner_slot == victim.owner_slot || e.team_id == victim.team_id)
            {
                let spec_opt = self.find_spec(e.prototype_hash_id);
                if let Some(spec) = spec_opt
                    && (spec.trait_mask & TraitBits::SHIELD_AURA) != 0
                {
                    let r = spec.shield_aura_radius_cm.max(900) as i64;
                    let dx = (e.pos_x_cm - victim.pos_x_cm) as i64;
                    let dy = (e.pos_y_cm - victim.pos_y_cm) as i64;
                    if dx * dx + dy * dy <= r * r {
                        return true;
                    }
                }
            }
            i += 1;
        }
        false
    }

    pub fn salvage_tier_for(&self, entity_id: u32) -> u8 {
        let mut i: u32 = 0;
        while i < MAX_SALVAGE_TIER_RECORDS {
            let rec = &self.salvage_tiers[i as usize];
            if rec.entity_id == entity_id {
                return rec.tier;
            }
            i += 1;
        }
        0
    }

    /// Executes `CommandOpcode::UseUnitAbility (12)` for an owned unit (`0` heap allocations).
    #[allow(clippy::too_many_arguments)]
    pub fn execute_unit_ability(
        &mut self,
        actor_id: u32,
        ability_slot: u8,
        target_entity_id: u32,
        target_x_cm: i32,
        target_y_cm: i32,
        terrain: &TerrainGrid,
        balance: &BalanceMatrix,
        economy: &mut EconomyProductionSystem,
        entities: &mut SparseSet<EntityState>,
    ) -> bool {
        let Some(actor_snap) = entities.get(actor_id).copied() else {
            return false;
        };
        if actor_snap.hp_current <= 0 || actor_snap.emp_disabled_ticks > 0 {
            return false;
        }
        let ab_idx = (ability_slot.min(1)) as u32;
        if actor_snap.ability_cooldown_ticks[ab_idx as usize] > 0 {
            return false;
        }
        let Some(spec) = self.find_spec(actor_snap.prototype_hash_id) else {
            return false;
        };
        let mask = spec.trait_mask;
        if mask == 0 {
            return false;
        }

        // 1. `InfiltrateTag` / `PhaseCloakSabotage`
        if (mask & (TraitBits::INFILTRATE_TAG | TraitBits::PHASE_CLOAK_SABOTAGE)) != 0 {
            if target_entity_id != INVALID_ENTITY_ID
                && let Some(target_snap) = entities.get(target_entity_id).copied()
                && target_snap.hp_current > 0
                && target_snap.is_completed_structure()
                && target_snap.owner_slot != NEUTRAL_OWNER_SLOT
                && target_snap.team_id != actor_snap.team_id
            {
                let dx = (target_snap.pos_x_cm - actor_snap.pos_x_cm) as i64;
                let dy = (target_snap.pos_y_cm - actor_snap.pos_y_cm) as i64;
                if dx * dx + dy * dy <= 900 * 900 {
                    let victim_slot = target_snap.owner_slot;
                    let actor_slot = actor_snap.owner_slot;
                    let mut special_sabotage = true;
                    if target_snap.power_output_base > 0 && (victim_slot as u32) < MAX_PLAYERS {
                        economy.players[victim_slot as usize].infiltrator_blackout_ticks =
                            INFILTRATOR_BLACKOUT_TICKS;
                    } else if target_snap.is_refinery
                        && (victim_slot as u32) < MAX_PLAYERS
                        && (actor_slot as u32) < MAX_PLAYERS
                    {
                        let steal = ((economy.players[victim_slot as usize].credits.max(0) as i64
                            * 2_500)
                            / 10_000)
                            .min(2_000) as i32;
                        economy.players[victim_slot as usize].credits -= steal;
                        economy.players[actor_slot as usize].credits += steal;
                    } else if target_snap.is_superweapon && (victim_slot as u32) < MAX_PLAYERS {
                        economy.players[victim_slot as usize].superweapon_ready = false;
                        economy.players[victim_slot as usize].superweapon_countdown_ticks = economy
                            .players[victim_slot as usize]
                            .superweapon_countdown_ticks
                            .saturating_add(1_800)
                            .min(4_800);
                    } else if target_snap.is_war_factory && (actor_slot as u32) < MAX_PLAYERS {
                        self.production_vet_boost_ticks[actor_slot as usize] = 2_400;
                    } else {
                        special_sabotage = false;
                        if (actor_slot as u32) < MAX_PLAYERS {
                            economy.players[actor_slot as usize].commander_xp_points = economy
                                .players[actor_slot as usize]
                                .commander_xp_points
                                .saturating_add(1);
                            self.spawn_recon_sweep(
                                actor_slot,
                                actor_snap.team_id,
                                target_snap.pos_x_cm,
                                target_snap.pos_y_cm,
                                3_600,
                                400,
                            );
                        }
                    }
                    if (mask & TraitBits::PHASE_CLOAK_SABOTAGE) != 0 {
                        if !special_sabotage && let Some(t_mut) = entities.get_mut(target_entity_id)
                        {
                            t_mut.hp_current = (t_mut.hp_current - 600).max(0);
                            t_mut.hit_flash_ticks = 3;
                        }
                        if let Some(a_mut) = entities.get_mut(actor_id) {
                            a_mut.ability_cooldown_ticks[ab_idx as usize] = 240;
                        }
                    } else {
                        // Standard infiltrator is consumed upon sabotage completion.
                        let _ = entities.remove(actor_id);
                    }
                    economy.stalemate.reset_on_qualifying_activity();
                    return true;
                }
            }
            if (mask & TraitBits::PHASE_CLOAK_SABOTAGE) != 0 {
                let mut slot: u32 = 0;
                let mut found = false;
                let mut i: u32 = 0;
                while i < MAX_PHASE_CLOAK_BUFFS {
                    if self.phase_cloak_buffs[i as usize].active
                        && self.phase_cloak_buffs[i as usize].entity_id == actor_id
                    {
                        slot = i;
                        break;
                    }
                    if !found && !self.phase_cloak_buffs[i as usize].active {
                        slot = i;
                        found = true;
                    }
                    i += 1;
                }
                self.phase_cloak_buffs[slot as usize] = PhaseCloakBuffRecord {
                    active: true,
                    entity_id: actor_id,
                    remaining_ticks: 100,
                };
                if let Some(a_mut) = entities.get_mut(actor_id) {
                    a_mut.cloak_mode = CloakMode::MobileCloak;
                    a_mut.radar_stealth = true;
                    a_mut.stealth_fire_reveal_ticks = 0;
                    a_mut.status_flags |= EntityStatusFlags::STEALTHED;
                    a_mut.ability_cooldown_ticks[ab_idx as usize] = 240;
                }
                return true;
            }
        }

        // 2. `SelfDetonate` (`hfs_breacher_rover` / `hfs_hazmat_breacher_rover` / demolition charge)
        if (mask & TraitBits::SELF_DETONATE) != 0 {
            let is_hazmat = (mask & TraitBits::HAZMAT_ZONE) != 0;
            let dmg_type = if is_hazmat {
                WeaponDamageType::ThermobaricHazmat
            } else {
                WeaponDamageType::ArtilleryHeSiege
            };
            let emp_ticks = if (mask & TraitBits::EMP_PULSE) != 0 {
                spec.emp_pulse_ticks.clamp(50, 80)
            } else {
                0
            };
            let base_dmg = if is_hazmat { 720 } else { 900 };
            let dmg_bps = if (actor_snap.owner_slot as u32) < MAX_PLAYERS {
                economy.players[actor_snap.owner_slot as usize]
                    .sub_commander
                    .damage_bps
            } else {
                BPS_SCALE
            };
            let raw_dmg =
                (((base_dmg as i64) * (dmg_bps as i64)) / (BPS_SCALE as i64)).max(1) as i32;
            self.apply_radial_area_damage_ex(
                actor_snap.owner_slot,
                actor_snap.team_id,
                actor_snap.pos_x_cm,
                actor_snap.pos_y_cm,
                450,
                dmg_type,
                raw_dmg,
                emp_ticks,
                5_000,
                is_hazmat,
                None,
                terrain,
                balance,
                economy,
                entities,
            );
            if is_hazmat {
                self.spawn_hazmat_zone(
                    actor_snap.owner_slot,
                    actor_snap.team_id,
                    actor_snap.pos_x_cm,
                    actor_snap.pos_y_cm,
                    450,
                    45,
                    spec.hazmat_duration_ticks.max(180),
                    false,
                );
            }
            let _ = entities.remove(actor_id);
            return true;
        }

        // 3. `SubterraneanBurrow` (`<= 18t = 5400 cm` max range, landmass check, `80t` telegraph -> surface emergence with `Bit5`)
        if (mask & TraitBits::SUBTERRANEAN_BURROW) != 0 {
            let dest_tile = terrain.world_cm_to_clamped_tile(target_x_cm, target_y_cm);
            let src_tile =
                terrain.world_cm_to_clamped_tile(actor_snap.pos_x_cm, actor_snap.pos_y_cm);
            let dx = (dest_tile.center_x_cm() - actor_snap.pos_x_cm) as i64;
            let dy = (dest_tile.center_y_cm() - actor_snap.pos_y_cm) as i64;
            let max_r_sq = (BURROW_MAX_RANGE_CM as i64) * (BURROW_MAX_RANGE_CM as i64);
            if dx * dx + dy * dy <= max_r_sq
                && terrain.are_tiles_on_same_landmass(src_tile, dest_tile)
            {
                let mut op_slot: Option<u32> = None;
                let mut i: u32 = 0;
                while i < MAX_BURROW_OPS {
                    if !self.burrow_ops[i as usize].active {
                        op_slot = Some(i);
                        break;
                    }
                    i += 1;
                }
                if let Some(idx) = op_slot {
                    self.burrow_ops[idx as usize] = BurrowOperationRecord {
                        active: true,
                        entity_id: actor_id,
                        owner_slot: actor_snap.owner_slot,
                        dest_x_cm: dest_tile.center_x_cm(),
                        dest_y_cm: dest_tile.center_y_cm(),
                        remaining_ticks: BURROW_TELEGRAPH_TICKS,
                    };
                    if let Some(a_mut) = entities.get_mut(actor_id) {
                        a_mut.status_flags |= EntityStatusFlags::GARRISONED_OR_EMBARKED;
                        a_mut.ability_cooldown_ticks[ab_idx as usize] = 360;
                    }
                    return true;
                }
            }
        }

        // 4a. `OrbitalLaserDesignator` (`atc_cmdr_solis`: `240t` CD, pinpoint `450` `Helion_Arc_Energy` + `50t` EMP + `TargetMark`)
        if (mask & TraitBits::ORBITAL_LASER_DESIGNATOR) != 0 {
            let (strike_x, strike_y) = if target_entity_id != INVALID_ENTITY_ID
                && let Some(t_snap) = entities.get(target_entity_id).copied()
                && t_snap.hp_current > 0
                && t_snap.team_id != actor_snap.team_id
            {
                (t_snap.pos_x_cm, t_snap.pos_y_cm)
            } else {
                (target_x_cm, target_y_cm)
            };
            let dx = (strike_x - actor_snap.pos_x_cm) as i64;
            let dy = (strike_y - actor_snap.pos_y_cm) as i64;
            if dx * dx + dy * dy <= 3_000_i64 * 3_000_i64 {
                let dmg_bps = if (actor_snap.owner_slot as u32) < MAX_PLAYERS {
                    economy.players[actor_snap.owner_slot as usize]
                        .sub_commander
                        .damage_bps
                } else {
                    BPS_SCALE
                };
                let raw_dmg = (((450_i64) * (dmg_bps as i64)) / (BPS_SCALE as i64)).max(1) as i32;
                self.apply_radial_area_damage_ex(
                    actor_snap.owner_slot,
                    actor_snap.team_id,
                    strike_x,
                    strike_y,
                    150,
                    WeaponDamageType::HelionArcEnergy,
                    raw_dmg,
                    50,
                    0,
                    false,
                    None,
                    terrain,
                    balance,
                    economy,
                    entities,
                );
                if target_entity_id != INVALID_ENTITY_ID
                    && let Some(t_mut) = entities.get_mut(target_entity_id)
                    && t_mut.hp_current > 0
                    && t_mut.team_id != actor_snap.team_id
                {
                    t_mut.target_mark_ticks = 200;
                }
                if let Some(a_mut) = entities.get_mut(actor_id) {
                    a_mut.ability_cooldown_ticks[ab_idx as usize] = 240;
                }
                return true;
            }
            return false;
        }

        // 4b. `TargetMark` (`+15%` vulnerability mark on target)
        if (mask & TraitBits::TARGET_MARK) != 0
            && target_entity_id != INVALID_ENTITY_ID
            && let Some(t_mut) = entities.get_mut(target_entity_id)
            && t_mut.hp_current > 0
            && t_mut.team_id != actor_snap.team_id
        {
            t_mut.target_mark_ticks = 200;
            if let Some(a_mut) = entities.get_mut(actor_id) {
                a_mut.ability_cooldown_ticks[ab_idx as usize] = 300;
            }
            return true;
        }

        // 5a. `EmpShockwave` (`60t` radial EMP pulse around unit, `240t` CD)
        if (mask & TraitBits::EMP_SHOCKWAVE) != 0 {
            let emp_ticks = spec.emp_pulse_ticks.max(60).clamp(50, 80);
            let dmg_bps = if (actor_snap.owner_slot as u32) < MAX_PLAYERS {
                economy.players[actor_snap.owner_slot as usize]
                    .sub_commander
                    .damage_bps
            } else {
                BPS_SCALE
            };
            let raw_dmg = (((180_i64) * (dmg_bps as i64)) / (BPS_SCALE as i64)).max(1) as i32;
            self.apply_radial_area_damage_ex(
                actor_snap.owner_slot,
                actor_snap.team_id,
                actor_snap.pos_x_cm,
                actor_snap.pos_y_cm,
                600,
                WeaponDamageType::HelionArcEnergy,
                raw_dmg,
                emp_ticks,
                0,
                false,
                None,
                terrain,
                balance,
                economy,
                entities,
            );
            if let Some(a_mut) = entities.get_mut(actor_id) {
                a_mut.ability_cooldown_ticks[ab_idx as usize] = 240;
            }
            return true;
        }

        // 5b. `EmpSwarmOverload` (`[50, 80]` tick radial EMP burst)
        if (mask & TraitBits::EMP_SWARM_OVERLOAD) != 0 {
            let dmg_bps = if (actor_snap.owner_slot as u32) < MAX_PLAYERS {
                economy.players[actor_snap.owner_slot as usize]
                    .sub_commander
                    .damage_bps
            } else {
                BPS_SCALE
            };
            let raw_dmg = (((180_i64) * (dmg_bps as i64)) / (BPS_SCALE as i64)).max(1) as i32;
            self.apply_radial_area_damage(
                actor_snap.owner_slot,
                actor_snap.team_id,
                target_x_cm,
                target_y_cm,
                600,
                WeaponDamageType::HelionArcEnergy,
                raw_dmg,
                70,
                0,
                terrain,
                balance,
                economy,
                entities,
            );
            if let Some(a_mut) = entities.get_mut(actor_id) {
                a_mut.ability_cooldown_ticks[ab_idx as usize] = 400;
            }
            return true;
        }

        // 6a. `IronBastionStim` (`vid_marshal_volkov`: `240t` CD, `120t` `6t` aura granting `-3500 bps` dmg taken & `+2000 bps` RoF)
        if (mask & TraitBits::IRON_BASTION_STIM) != 0 {
            let mut slot: u32 = 0;
            let mut found = false;
            let mut i: u32 = 0;
            while i < MAX_IRON_BASTION_STIMS {
                if self.iron_bastion_stims[i as usize].active
                    && self.iron_bastion_stims[i as usize].source_entity_id == actor_id
                {
                    slot = i;
                    break;
                }
                if !found && !self.iron_bastion_stims[i as usize].active {
                    slot = i;
                    found = true;
                }
                i += 1;
            }
            self.iron_bastion_stims[slot as usize] = IronBastionStimRecord {
                active: true,
                source_entity_id: actor_id,
                owner_slot: actor_snap.owner_slot,
                team_id: actor_snap.team_id,
                center_x_cm: actor_snap.pos_x_cm,
                center_y_cm: actor_snap.pos_y_cm,
                radius_cm: 1_800,
                remaining_ticks: 120,
            };
            if let Some(a_mut) = entities.get_mut(actor_id) {
                a_mut.ability_cooldown_ticks[ab_idx as usize] = 240;
            }
            return true;
        }

        // 6b. `BastionOverdrive` (instant shield/HP bolster + cooldown reset)
        if (mask & TraitBits::BASTION_OVERDRIVE) != 0
            && let Some(a_mut) = entities.get_mut(actor_id)
        {
            let heal = (a_mut.hp_max_effective / 5).max(50);
            a_mut.hp_current = (a_mut.hp_current + heal).min(a_mut.hp_max_effective);
            a_mut.shield_current = a_mut.shield_max;
            a_mut.recompute_squad_alive();
            a_mut.ability_cooldown_ticks[ab_idx as usize] = 360;
            return true;
        }

        // 7. `CyberOverride` (`v1.1` single-target deterministic disable `75t`)
        if (mask & TraitBits::CYBER_OVERRIDE) != 0
            && target_entity_id != INVALID_ENTITY_ID
            && let Some(t_mut) = entities.get_mut(target_entity_id)
            && t_mut.hp_current > 0
            && t_mut.team_id != actor_snap.team_id
            && t_mut.armor_class != ArmorClass::InfantryUnarmored
        {
            t_mut.emp_disabled_ticks = t_mut.emp_disabled_ticks.max(75);
            t_mut.status_flags |= EntityStatusFlags::EMP_DISABLED;
            if let Some(a_mut) = entities.get_mut(actor_id) {
                a_mut.ability_cooldown_ticks[ab_idx as usize] = 400;
            }
            return true;
        }

        false
    }

    /// Disembarks all garrisoned / embarked passengers from `carrier_id` around its perimeter,
    /// stamping **`EntityStatusFlags::DISCONTINUOUS_TELEPORT` (`Bit5`)** on every emerging unit!
    pub fn disembark_all_passengers(
        carrier_id: u32,
        sockets: &SocketTables,
        entities: &mut SparseSet<EntityState>,
        out_emerged_ids: &mut [u32; 6],
    ) -> u8 {
        let Some(carrier_snap) = entities.get(carrier_id).copied() else {
            return 0;
        };
        let mut passenger_ids = [INVALID_ENTITY_ID; 6];
        let count = if let Some(c_mut) = entities.get_mut(carrier_id) {
            c_mut.fireport_proxy.evacuate_all(&mut passenger_ids)
        } else {
            0
        };
        let exit_base = sockets.rollouts.barracks.exit_primary_cm.to_world_cm(
            carrier_snap.pos_x_cm,
            carrier_snap.pos_y_cm,
            carrier_snap.pos_z_cm,
            carrier_snap.hull_yaw_cdeg,
        );
        let mut written: u8 = 0;
        let mut i: u32 = 0;
        while i < (count as u32) {
            let pid = passenger_ids[i as usize];
            if let Some(p_mut) = entities.get_mut(pid)
                && p_mut.hp_current > 0
            {
                let spread_x = ((i as i32) - 2) * 80;
                p_mut.pos_x_cm = exit_base.x_cm + spread_x;
                p_mut.pos_y_cm = exit_base.y_cm;
                p_mut.status_flags &= !EntityStatusFlags::GARRISONED_OR_EMBARKED;
                p_mut.status_flags |= EntityStatusFlags::DISCONTINUOUS_TELEPORT;
                out_emerged_ids[written as usize] = pid;
                written += 1;
            }
            i += 1;
        }
        written
    }

    /// Enters a friendly `TunnelNetwork` hub (`hfs_tbm_tunnel_hub` `2x2`) enforcing the `12`-weight
    /// (`16` with `Subterranean_Logistics`) pocket capacity (`0` heap allocations).
    pub fn enter_tunnel_hub(
        &self,
        unit_id: u32,
        hub_id: u32,
        sockets: &SocketTables,
        economy: &mut EconomyProductionSystem,
        entities: &mut SparseSet<EntityState>,
    ) -> bool {
        let Some(unit_snap) = entities.get(unit_id).copied() else {
            return false;
        };
        let Some(hub_snap) = entities.get(hub_id).copied() else {
            return false;
        };
        if unit_snap.hp_current <= 0
            || hub_snap.hp_current <= 0
            || !hub_snap.is_completed_structure()
            || unit_snap.owner_slot != hub_snap.owner_slot
        {
            return false;
        }
        if (self.trait_mask_for(hub_snap.prototype_hash_id) & TraitBits::TUNNEL_NETWORK) == 0 {
            return false;
        }
        let slot = unit_snap.owner_slot;
        let has_sub_logistics = (slot as u32) < MAX_PLAYERS
            && economy.players[slot as usize].researched_doctrine_id
                == economy.hfs_subterranean_doctrine_id;
        if !economy.logistics.enter_tunnel_pocket(
            slot,
            unit_id,
            has_sub_logistics,
            entities,
            sockets,
        ) {
            return false;
        }
        if let Some(u_mut) = entities.get_mut(unit_id) {
            u_mut.current_speed_cm_per_sec = 0;
        }
        true
    }

    /// Exits one unit from `owner_slot`'s `TunnelNetwork` pocket through `hub_id`, enforcing the
    /// `12t` (`8t` with `Subterranean_Logistics`) exit throttle and stamping
    /// **`EntityStatusFlags::DISCONTINUOUS_TELEPORT` (`Bit5`)** on the emerging unit!
    pub fn exit_tunnel_hub(
        &self,
        owner_slot: u8,
        hub_id: u32,
        sockets: &SocketTables,
        economy: &mut EconomyProductionSystem,
        entities: &mut SparseSet<EntityState>,
    ) -> Option<u32> {
        let hub_snap = *entities.get(hub_id)?;
        if hub_snap.hp_current <= 0
            || !hub_snap.is_completed_structure()
            || hub_snap.owner_slot != owner_slot
        {
            return None;
        }
        if (self.trait_mask_for(hub_snap.prototype_hash_id) & TraitBits::TUNNEL_NETWORK) == 0 {
            return None;
        }
        let has_sub_logistics = (owner_slot as u32) < MAX_PLAYERS
            && economy.players[owner_slot as usize].researched_doctrine_id
                == economy.hfs_subterranean_doctrine_id;
        let emerged_id = economy.logistics.exit_one_from_tunnel_hub(
            owner_slot,
            hub_id,
            has_sub_logistics,
            entities,
            sockets,
        )?;
        if let Some(u_mut) = entities.get_mut(emerged_id) {
            u_mut.hull_yaw_cdeg = sockets.tunnel_node.facing_cdeg;
            u_mut.turret_yaw_cdeg = sockets.tunnel_node.facing_cdeg;
        }
        Some(emerged_id)
    }

    pub fn is_loiter_warhead_intercept_capped(&self, entity_id: u32) -> bool {
        let mut lw: u32 = 0;
        while lw < MAX_LOITER_WARHEADS {
            let rec = &self.loiter_warheads[lw as usize];
            if rec.active && rec.entity_id == entity_id {
                let mut m: u32 = 0;
                while m < (self.swarm_mitigations.len() as u32) {
                    let swm = &self.swarm_mitigations[m as usize];
                    if swm.active && swm.strike_uid == rec.strike_uid {
                        return swm.intercepted_count >= swm.max_intercepts;
                    }
                    m += 1;
                }
                return false;
            }
            lw += 1;
        }
        false
    }

    pub fn notify_loiter_warhead_intercepted(&mut self, entity_id: u32) -> bool {
        let mut lw: u32 = 0;
        while lw < MAX_LOITER_WARHEADS {
            if self.loiter_warheads[lw as usize].active
                && self.loiter_warheads[lw as usize].entity_id == entity_id
            {
                let uid = self.loiter_warheads[lw as usize].strike_uid;
                let mut m: u32 = 0;
                while m < (self.swarm_mitigations.len() as u32) {
                    if self.swarm_mitigations[m as usize].active
                        && self.swarm_mitigations[m as usize].strike_uid == uid
                    {
                        if self.swarm_mitigations[m as usize].intercepted_count
                            < self.swarm_mitigations[m as usize].max_intercepts
                        {
                            self.swarm_mitigations[m as usize].intercepted_count += 1;
                            self.loiter_warheads[lw as usize] = LoiterWarheadRecord::default();
                            return true;
                        }
                        return false;
                    }
                    m += 1;
                }
            }
            lw += 1;
        }
        false
    }

    /// Steps active `HazmatZone`s, `SuperweaponStrike`s, `SubterraneanBurrow` emergences (`Bit5`),
    /// `ReconSweep`s, `ShieldAura`s, and `SalvageCrate` pickups (`0` heap allocations).
    pub fn step_tick(
        &mut self,
        current_tick: u32,
        terrain: &TerrainGrid,
        balance: &BalanceMatrix,
        economy: &mut EconomyProductionSystem,
        entities: &mut SparseSet<EntityState>,
        out_emerged_entities: &mut [u32; 16],
    ) -> u32 {
        let mut outputs = TraitStepOutputs::default();
        self.step_tick_with_outputs(
            current_tick,
            terrain,
            balance,
            economy,
            entities,
            &mut outputs,
        );
        let copy_n = outputs.emerged_count.min(16);
        let mut i: u32 = 0;
        while i < copy_n {
            out_emerged_entities[i as usize] = outputs.emerged_entities[i as usize];
            i += 1;
        }
        outputs.emerged_count
    }

    /// Extended tick driver returning spawned `StaggeredSalvo` cruise warheads, `SpawnLoiterers`
    /// swarm warheads, and `DroneBaySpawner` micro-drones (`0` heap allocations).
    pub fn step_tick_with_outputs(
        &mut self,
        current_tick: u32,
        terrain: &TerrainGrid,
        balance: &BalanceMatrix,
        economy: &mut EconomyProductionSystem,
        entities: &mut SparseSet<EntityState>,
        out: &mut TraitStepOutputs,
    ) {
        *out = TraitStepOutputs::default();

        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            self.production_vet_boost_ticks[p as usize] =
                self.production_vet_boost_ticks[p as usize].saturating_sub(1);
            p += 1;
        }

        // 0a. Step `PhaseCloakSabotage` active cloak buff (`100t`)
        let mut pc: u32 = 0;
        while pc < MAX_PHASE_CLOAK_BUFFS {
            if self.phase_cloak_buffs[pc as usize].active {
                if self.phase_cloak_buffs[pc as usize].remaining_ticks <= 1 {
                    let eid = self.phase_cloak_buffs[pc as usize].entity_id;
                    self.phase_cloak_buffs[pc as usize] = PhaseCloakBuffRecord::default();
                    let base_cloak = entities
                        .get(eid)
                        .and_then(|e| self.find_spec(e.prototype_hash_id))
                        .map_or((CloakMode::None, false), |s| {
                            (s.cloak_mode, s.radar_stealth)
                        });
                    if let Some(ent) = entities.get_mut(eid) {
                        ent.cloak_mode = base_cloak.0;
                        ent.radar_stealth = base_cloak.1;
                        if !ent.satisfies_intrinsic_cloak() {
                            ent.status_flags &= !EntityStatusFlags::STEALTHED;
                        }
                    }
                } else {
                    self.phase_cloak_buffs[pc as usize].remaining_ticks -= 1;
                }
            }
            pc += 1;
        }

        // 0b. Step `IronBastionStim` active stim auras (`120t`)
        let mut ib: u32 = 0;
        while ib < MAX_IRON_BASTION_STIMS {
            if self.iron_bastion_stims[ib as usize].active {
                if self.iron_bastion_stims[ib as usize].remaining_ticks <= 1 {
                    self.iron_bastion_stims[ib as usize] = IronBastionStimRecord::default();
                } else {
                    self.iron_bastion_stims[ib as usize].remaining_ticks -= 1;
                    let sid = self.iron_bastion_stims[ib as usize].source_entity_id;
                    if let Some(src) = entities.get(sid)
                        && src.hp_current > 0
                    {
                        self.iron_bastion_stims[ib as usize].center_x_cm = src.pos_x_cm;
                        self.iron_bastion_stims[ib as usize].center_y_cm = src.pos_y_cm;
                    }
                }
            }
            ib += 1;
        }

        // 0c. Step `HoloDecoy` TTLs (`200t`)
        let mut hd: u32 = 0;
        while hd < MAX_HOLO_DECOYS {
            if self.holo_decoys[hd as usize].active {
                if self.holo_decoys[hd as usize].remaining_ticks <= 1 {
                    let eid = self.holo_decoys[hd as usize].entity_id;
                    self.holo_decoys[hd as usize] = HoloDecoyRecord::default();
                    if let Some(ent) = entities.get_mut(eid) {
                        ent.hp_current = 0;
                        ent.recompute_squad_alive();
                    }
                } else {
                    self.holo_decoys[hd as usize].remaining_ticks -= 1;
                }
            }
            hd += 1;
        }

        // 0d. Register & step `DroneBaySpawner` carriers (pad-free `Low-Alt` `sub_pegasus_micro_drone`)
        {
            let slice = entities.as_slice();
            let len = slice.len() as u32;
            let mut ei: u32 = 0;
            while ei < len {
                let ent = &slice[ei as usize];
                if ent.hp_current > 0
                    && !ent.is_scaffold
                    && let Some(spec) = self.find_spec(ent.prototype_hash_id)
                    && (spec.trait_mask & TraitBits::DRONE_BAY_SPAWNER) != 0
                {
                    let mut already = false;
                    let mut free_idx: Option<u32> = None;
                    let mut bi: u32 = 0;
                    while bi < MAX_DRONE_BAYS {
                        if self.drone_bays[bi as usize].active {
                            if self.drone_bays[bi as usize].carrier_entity_id == ent.entity_id {
                                already = true;
                                break;
                            }
                        } else if free_idx.is_none() {
                            free_idx = Some(bi);
                        }
                        bi += 1;
                    }
                    if !already && let Some(slot) = free_idx {
                        self.drone_bays[slot as usize] = DroneBayCarrierRecord {
                            active: true,
                            carrier_entity_id: ent.entity_id,
                            owner_slot: ent.owner_slot,
                            max_drones: spec.drone_bay_count.clamp(1, 2),
                            cooldown_remaining_ticks: 0,
                            cooldown_max_ticks: spec.drone_bay_cooldown_ticks.max(40),
                            drone_ids: [INVALID_ENTITY_ID; 2],
                        };
                    }
                }
                ei += 1;
            }
        }
        let mut bi: u32 = 0;
        while bi < MAX_DRONE_BAYS {
            let mut rec = self.drone_bays[bi as usize];
            if rec.active {
                let carrier_opt = entities.get(rec.carrier_entity_id).copied();
                if let Some(carrier) = carrier_opt
                    && carrier.hp_current > 0
                {
                    if carrier.emp_disabled_ticks > 0 {
                        bi += 1;
                        continue;
                    }
                    let mut di: u32 = 0;
                    while di < (rec.max_drones as u32) {
                        let did = rec.drone_ids[di as usize];
                        if did != INVALID_ENTITY_ID
                            && !entities.get(did).is_some_and(|d| d.hp_current > 0)
                        {
                            rec.drone_ids[di as usize] = INVALID_ENTITY_ID;
                        }
                        di += 1;
                    }
                    if rec.cooldown_remaining_ticks > 0 {
                        rec.cooldown_remaining_ticks -= 1;
                    }
                    if rec.cooldown_remaining_ticks == 0 {
                        let mut spawned_any = false;
                        let mut di2: u32 = 0;
                        while di2 < (rec.max_drones as u32) {
                            if rec.drone_ids[di2 as usize] == INVALID_ENTITY_ID
                                && out.drone_spawn_count < (out.drone_spawns.len() as u32)
                            {
                                let offset_x = if di2 == 0 { -120 } else { 120 };
                                out.drone_spawns[out.drone_spawn_count as usize] =
                                    PendingDroneSpawn {
                                        bay_slot: bi as u8,
                                        drone_slot: di2 as u8,
                                        carrier_entity_id: rec.carrier_entity_id,
                                        owner_slot: rec.owner_slot,
                                        spawn_x_cm: carrier.pos_x_cm + offset_x,
                                        spawn_y_cm: carrier.pos_y_cm + 90,
                                    };
                                out.drone_spawn_count += 1;
                                spawned_any = true;
                            }
                            di2 += 1;
                        }
                        if spawned_any {
                            rec.cooldown_remaining_ticks = rec.cooldown_max_ticks;
                        }
                    }
                    self.drone_bays[bi as usize] = rec;
                } else {
                    self.drone_bays[bi as usize] = DroneBayCarrierRecord::default();
                }
            }
            bi += 1;
        }

        // 0e. Step spawned `Eclipse Tectonic Swarm` loiter warheads (enforcing `<= 5/12 = 41.7%` CIWS/EMP mitigation!)
        let mut lw: u32 = 0;
        while lw < MAX_LOITER_WARHEADS {
            let mut rec = self.loiter_warheads[lw as usize];
            if rec.active {
                let ent_snap = entities.get(rec.entity_id).copied();
                let dead_or_emp =
                    ent_snap.is_none_or(|e| e.hp_current <= 0 || e.emp_disabled_ticks > 0);
                if dead_or_emp {
                    if self.notify_loiter_warhead_intercepted(rec.entity_id) {
                        if let Some(e_mut) = entities.get_mut(rec.entity_id) {
                            e_mut.hp_current = 0;
                            e_mut.recompute_squad_alive();
                        }
                        lw += 1;
                        continue;
                    }
                    // Mitigation cap reached (`5/12`): surviving warhead cannot be further nullified!
                    if let Some(e_mut) = entities.get_mut(rec.entity_id) {
                        if e_mut.hp_current <= 0 {
                            e_mut.hp_current = 1;
                        }
                        e_mut.emp_disabled_ticks = 0;
                        e_mut.status_flags &= !EntityStatusFlags::EMP_DISABLED;
                    }
                }
                if rec.fuse_ticks <= 1 {
                    self.loiter_warheads[lw as usize] = LoiterWarheadRecord::default();
                    let strike_x = ent_snap.map_or(rec.target_x_cm, |e| e.pos_x_cm);
                    let strike_y = ent_snap.map_or(rec.target_y_cm, |e| e.pos_y_cm);
                    self.apply_radial_area_damage_ex(
                        rec.owner_slot,
                        rec.team_id,
                        strike_x,
                        strike_y,
                        900,
                        WeaponDamageType::AtgmTopAttack,
                        rec.damage_hp,
                        rec.emp_ticks,
                        5_000,
                        false,
                        None,
                        terrain,
                        balance,
                        economy,
                        entities,
                    );
                    if let Some(e_mut) = entities.get_mut(rec.entity_id) {
                        e_mut.hp_current = 0;
                        e_mut.recompute_squad_alive();
                    }
                } else {
                    rec.fuse_ticks -= 1;
                    self.loiter_warheads[lw as usize] = rec;
                }
            }
            lw += 1;
        }

        // 1. Step `SubterraneanBurrow` (`80t` telegraph -> surface emergence with `Bit5: DiscontinuousTeleport`)
        let mut b: u32 = 0;
        while b < MAX_BURROW_OPS {
            if self.burrow_ops[b as usize].active {
                if self.burrow_ops[b as usize].remaining_ticks <= 1 {
                    let op = self.burrow_ops[b as usize];
                    self.burrow_ops[b as usize] = BurrowOperationRecord::default();
                    if let Some(ent) = entities.get_mut(op.entity_id)
                        && ent.hp_current > 0
                    {
                        ent.pos_x_cm = op.dest_x_cm;
                        ent.pos_y_cm = op.dest_y_cm;
                        ent.status_flags &= !EntityStatusFlags::GARRISONED_OR_EMBARKED;
                        ent.status_flags |= EntityStatusFlags::DISCONTINUOUS_TELEPORT;
                        if out.emerged_count < 16 {
                            out.emerged_entities[out.emerged_count as usize] = op.entity_id;
                            out.emerged_count += 1;
                        }
                    }
                } else {
                    self.burrow_ops[b as usize].remaining_ticks -= 1;
                }
            }
            b += 1;
        }

        // 2. Step `ReconSweep` timers
        let mut r: u32 = 0;
        while r < MAX_RECON_SWEEPS {
            if self.recon_sweeps[r as usize].active {
                self.recon_sweeps[r as usize].remaining_ticks = self.recon_sweeps[r as usize]
                    .remaining_ticks
                    .saturating_sub(1);
                if self.recon_sweeps[r as usize].remaining_ticks == 0 {
                    self.recon_sweeps[r as usize] = ReconSweepRecord::default();
                }
            }
            r += 1;
        }

        // 3. Step active `Superweapon` strikes
        let mut sw: u32 = 0;
        while sw < MAX_SUPERWEAPON_STRIKES {
            if self.superweapon_strikes[sw as usize].active {
                if self.superweapon_strikes[sw as usize].next_wave_ticks <= 1 {
                    let mut strike = self.superweapon_strikes[sw as usize];
                    match strike.pattern {
                        SuperweaponPatternKind::SweepingBeam => {
                            let step_idx = (6_u8.saturating_sub(strike.waves_remaining)) as i32;
                            let sweep_x = strike.center_x_cm + (-750 + (step_idx * 300));
                            let mut hit_count = strike.sweep_hit_count;
                            let mut hit_ids = strike.sweep_hit_ids;
                            let dmg_bps = if (strike.owner_slot as u32) < MAX_PLAYERS {
                                economy.players[strike.owner_slot as usize]
                                    .sub_commander
                                    .damage_bps
                            } else {
                                BPS_SCALE
                            };
                            let raw_dmg = (((2_200_i64) * (dmg_bps as i64)) / (BPS_SCALE as i64))
                                .max(1) as i32;
                            self.apply_radial_area_damage_ex(
                                strike.owner_slot,
                                strike.team_id,
                                sweep_x,
                                strike.center_y_cm,
                                450,
                                WeaponDamageType::HelionArcEnergy,
                                raw_dmg,
                                70,
                                5_000,
                                false,
                                Some((&mut hit_ids, &mut hit_count)),
                                terrain,
                                balance,
                                economy,
                                entities,
                            );
                            strike.sweep_hit_count = hit_count;
                            strike.sweep_hit_ids = hit_ids;
                            self.superweapon_strikes[sw as usize] = strike;
                        }
                        SuperweaponPatternKind::StaggeredSalvo => {
                            if out.salvo_shot_count < (out.salvo_shots.len() as u32) {
                                let wave_num = 4_u8.saturating_sub(strike.waves_remaining);
                                let dmg_bps = if (strike.owner_slot as u32) < MAX_PLAYERS {
                                    economy.players[strike.owner_slot as usize]
                                        .sub_commander
                                        .damage_bps
                                } else {
                                    BPS_SCALE
                                };
                                let raw_dmg = (((550_i64) * (dmg_bps as i64)) / (BPS_SCALE as i64))
                                    .max(1) as i32;
                                out.salvo_shots[out.salvo_shot_count as usize] =
                                    PendingSuperweaponSalvoShot {
                                        owner_slot: strike.owner_slot,
                                        team_id: strike.team_id,
                                        target_x_cm: strike.center_x_cm,
                                        target_y_cm: strike.center_y_cm,
                                        damage_hp: raw_dmg,
                                        splash_radius_cm: 1_050,
                                        // Only 1st of 3 cruise missiles is CIWS-interceptable (`-33%` max)!
                                        interceptable: wave_num == 1,
                                        spawn_hazmat_on_impact: strike.waves_remaining == 1,
                                    };
                                out.salvo_shot_count += 1;
                            }
                        }
                        SuperweaponPatternKind::SpawnLoiterers => {
                            let dmg_bps = if (strike.owner_slot as u32) < MAX_PLAYERS {
                                economy.players[strike.owner_slot as usize]
                                    .sub_commander
                                    .damage_bps
                            } else {
                                BPS_SCALE
                            };
                            let raw_dmg =
                                (((175_i64) * (dmg_bps as i64)) / (BPS_SCALE as i64)).max(1) as i32;
                            let mut k: u32 = 0;
                            while k < 12
                                && out.loiter_spawn_count < (out.loiter_spawns.len() as u32)
                            {
                                let dx = (((k as i32) % 4) - 2) * 180 + 90;
                                let dy = (((k as i32) / 4) - 1) * 180;
                                out.loiter_spawns[out.loiter_spawn_count as usize] =
                                    PendingLoiterSpawn {
                                        strike_uid: strike.strike_uid,
                                        owner_slot: strike.owner_slot,
                                        spawn_x_cm: strike.center_x_cm + dx,
                                        spawn_y_cm: strike.center_y_cm + dy,
                                        target_x_cm: strike.center_x_cm + dx,
                                        target_y_cm: strike.center_y_cm + dy,
                                        damage_hp: raw_dmg,
                                        emp_ticks: if k == 11 { 80 } else { 0 },
                                    };
                                out.loiter_spawn_count += 1;
                                k += 1;
                            }
                        }
                    }
                    if strike.waves_remaining <= 1 {
                        self.superweapon_strikes[sw as usize] = ActiveSuperweaponStrike::default();
                    } else {
                        self.superweapon_strikes[sw as usize].waves_remaining -= 1;
                        self.superweapon_strikes[sw as usize].next_wave_ticks = match strike.pattern
                        {
                            SuperweaponPatternKind::StaggeredSalvo => 10,
                            SuperweaponPatternKind::SpawnLoiterers => 3,
                            SuperweaponPatternKind::SweepingBeam => 10,
                        };
                    }
                } else {
                    self.superweapon_strikes[sw as usize].next_wave_ticks -= 1;
                }
            }
            sw += 1;
        }

        // 4. Step `HazmatZone` lingering ground DoT (`1 Hz = every 20 ticks`,
        //    with `StaggeredSalvo` strictly capped `<= 300` total burn vs `Structure_Reinforced`!)
        let mut hz: u32 = 0;
        while hz < MAX_HAZMAT_ZONES {
            if self.hazmat_zones[hz as usize].active {
                let zone = self.hazmat_zones[hz as usize];
                if current_tick.is_multiple_of(20) {
                    let r_sq = (zone.radius_cm as i64) * (zone.radius_cm as i64);
                    let mut reinforced_delta: i32 = 0;
                    let dense = entities.as_mut_slice();
                    let len = dense.len() as u32;
                    let mut ei: u32 = 0;
                    while ei < len {
                        let e = &mut dense[ei as usize];
                        if e.hp_current > 0
                            && e.domain != crate::pathfinding::tile_packed::NavDomain::Air
                        {
                            let dx = (e.pos_x_cm - zone.center_x_cm) as i64;
                            let dy = (e.pos_y_cm - zone.center_y_cm) as i64;
                            if dx * dx + dy * dy <= r_sq {
                                let eff_bps = balance.base_multiplier_bps(
                                    WeaponDamageType::ThermobaricHazmat,
                                    e.armor_class,
                                );
                                let mut dmg = BalanceMatrix::apply_multiplier_damage(
                                    zone.dps_hp_per_sec,
                                    eff_bps,
                                );
                                if zone.cap_reinforced_300
                                    && e.armor_class == ArmorClass::StructureReinforced
                                {
                                    let rem_cap = STAGGERED_SALVO_REINFORCED_BURN_CAP_HP
                                        .saturating_sub(
                                            zone.reinforced_dealt_hp
                                                .saturating_add(reinforced_delta),
                                        );
                                    dmg = dmg.min(rem_cap);
                                    reinforced_delta = reinforced_delta.saturating_add(dmg);
                                }
                                if dmg > 0 {
                                    e.hp_current = (e.hp_current - dmg).max(0);
                                    e.recompute_squad_alive();
                                    e.hit_flash_ticks = 3;
                                    economy.stalemate.record_combat_damage(
                                        zone.owner_slot,
                                        zone.team_id,
                                        e.owner_slot,
                                        e.team_id,
                                        e.kind,
                                        dmg,
                                    );
                                }
                            }
                        }
                        ei += 1;
                    }
                    self.hazmat_zones[hz as usize].reinforced_dealt_hp = self.hazmat_zones
                        [hz as usize]
                        .reinforced_dealt_hp
                        .saturating_add(reinforced_delta);
                }
                self.hazmat_zones[hz as usize].remaining_ticks = self.hazmat_zones[hz as usize]
                    .remaining_ticks
                    .saturating_sub(1);
                if self.hazmat_zones[hz as usize].remaining_ticks == 0 {
                    self.hazmat_zones[hz as usize] = HazmatZoneRecord::default();
                }
            }
            hz += 1;
        }

        // 4b. Step `Perimeter_Minefield` (`BuildingUpgradeFlags::PERIMETER_MINEFIELD`)
        {
            #[derive(Copy, Clone, Default)]
            struct MineDetonation {
                structure_id: u32,
                owner_slot: u8,
                team_id: u8,
                x_cm: i32,
                y_cm: i32,
                radius_cm: i32,
            }
            let mut dets = [MineDetonation::default(); 16];
            let mut det_count: u32 = 0;
            {
                let dense = entities.as_mut_slice();
                let len = dense.len() as u32;
                let mut si: u32 = 0;
                while si < len {
                    let s = &mut dense[si as usize];
                    if s.hp_current > 0
                        && s.is_completed_structure()
                        && (s.upgrade_flags & BuildingUpgradeFlags::PERIMETER_MINEFIELD) != 0
                    {
                        s.minefield_recharge_ticks = s.minefield_recharge_ticks.saturating_sub(1);
                        if s.minefield_recharge_ticks == 0 && det_count < 16 {
                            let half_cm = ((s.footprint_w.max(s.footprint_h).max(1) as i32)
                                * TILE_SIZE_CM)
                                / 2;
                            dets[det_count as usize] = MineDetonation {
                                structure_id: s.entity_id,
                                owner_slot: s.owner_slot,
                                team_id: s.team_id,
                                x_cm: s.pos_x_cm,
                                y_cm: s.pos_y_cm,
                                radius_cm: half_cm + 450,
                            };
                            det_count += 1;
                        }
                    }
                    si += 1;
                }
            }
            let mut di: u32 = 0;
            while di < det_count {
                let d = dets[di as usize];
                let r_sq = (d.radius_cm as i64) * (d.radius_cm as i64);
                let mut hit_pos: Option<(i32, i32)> = None;
                let slice = entities.as_slice();
                let len = slice.len() as u32;
                let mut ei: u32 = 0;
                while ei < len {
                    let e = &slice[ei as usize];
                    if e.hp_current > 0
                        && e.kind == EntityKind::Unit
                        && e.domain != crate::pathfinding::tile_packed::NavDomain::Air
                        && (e.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) == 0
                        && e.owner_slot != NEUTRAL_OWNER_SLOT
                        && e.team_id != d.team_id
                    {
                        let dx = (e.pos_x_cm - d.x_cm) as i64;
                        let dy = (e.pos_y_cm - d.y_cm) as i64;
                        if dx * dx + dy * dy <= r_sq {
                            hit_pos = Some((e.pos_x_cm, e.pos_y_cm));
                            break;
                        }
                    }
                    ei += 1;
                }
                if let Some((hx, hy)) = hit_pos {
                    self.apply_radial_area_damage_ex(
                        d.owner_slot,
                        d.team_id,
                        hx,
                        hy,
                        450,
                        WeaponDamageType::AtKineticAp,
                        450,
                        0,
                        0,
                        false,
                        None,
                        terrain,
                        balance,
                        economy,
                        entities,
                    );
                    if let Some(s_mut) = entities.get_mut(d.structure_id) {
                        s_mut.minefield_recharge_ticks = 400;
                    }
                }
                di += 1;
            }
        }

        // 5. Step `ShieldAura` regeneration (`1 Hz` out-of-combat shield recharge)
        if current_tick.is_multiple_of(20) {
            let dense = entities.as_mut_slice();
            let len = dense.len() as u32;
            let mut ei: u32 = 0;
            while ei < len {
                let e = &mut dense[ei as usize];
                if e.hp_current > 0 && e.shield_max > 0 && e.out_of_combat_ticks >= 60 {
                    e.shield_current = (e.shield_current + 15).min(e.shield_max);
                }
                ei += 1;
            }
        }

        // 6. Step `SalvageCrate` pickups & TTL + GC stale `salvage_tiers` entries
        let mut st_gc: u32 = 0;
        while st_gc < MAX_SALVAGE_TIER_RECORDS {
            let eid = self.salvage_tiers[st_gc as usize].entity_id;
            if eid != 0 && !entities.get(eid).is_some_and(|e| e.hp_current > 0) {
                self.salvage_tiers[st_gc as usize] = SalvageTierRecord::default();
            }
            st_gc += 1;
        }
        let mut sc: u32 = 0;
        while sc < MAX_SALVAGE_CRATES {
            if self.salvage_crates[sc as usize].active {
                let crate_rec = self.salvage_crates[sc as usize];
                let mut collector_id = INVALID_ENTITY_ID;
                let pick_r_sq = 450_i64 * 450_i64;
                {
                    let slice = entities.as_slice();
                    let len = slice.len() as u32;
                    let mut ei: u32 = 0;
                    while ei < len {
                        let e = &slice[ei as usize];
                        if e.hp_current > 0
                            && e.kind == EntityKind::Unit
                            && e.domain != crate::pathfinding::tile_packed::NavDomain::Air
                            && (e.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) == 0
                            && (e.owner_slot as u32) < MAX_PLAYERS
                            && (self.trait_mask_for(e.prototype_hash_id) & TraitBits::SALVAGE_DROP)
                                != 0
                        {
                            let dx = (e.pos_x_cm - crate_rec.x_cm) as i64;
                            let dy = (e.pos_y_cm - crate_rec.y_cm) as i64;
                            if dx * dx + dy * dy <= pick_r_sq {
                                collector_id = e.entity_id;
                                break;
                            }
                        }
                        ei += 1;
                    }
                }
                if collector_id != INVALID_ENTITY_ID {
                    self.salvage_crates[sc as usize] = SalvageCrateRecord::default();
                    if let Some(c_mut) = entities.get_mut(collector_id) {
                        let pslot = c_mut.owner_slot as u32;
                        let has_scrap = economy.players[pslot as usize].researched_doctrine_id
                            == prototype_hash_id_from_str("Scrap_Metallurgy");
                        let cash = if has_scrap {
                            ((crate_rec.credit_bonus as i64) * 12_500 / 10_000) as i32
                        } else {
                            crate_rec.credit_bonus
                        };
                        economy.players[pslot as usize].credits += cash;
                        let max_tier: u8 = if has_scrap { 2 } else { 1 };
                        let mut tier_idx: Option<u32> = None;
                        let mut free_idx: Option<u32> = None;
                        let mut ti: u32 = 0;
                        while ti < MAX_SALVAGE_TIER_RECORDS {
                            let rec = &self.salvage_tiers[ti as usize];
                            if rec.entity_id == collector_id {
                                tier_idx = Some(ti);
                                break;
                            }
                            if free_idx.is_none() && rec.entity_id == 0 {
                                free_idx = Some(ti);
                            }
                            ti += 1;
                        }
                        let use_idx = tier_idx.or(free_idx);
                        if let Some(idx) = use_idx {
                            let cur_tier = if tier_idx.is_some() {
                                self.salvage_tiers[idx as usize].tier
                            } else {
                                0
                            };
                            if cur_tier < max_tier {
                                self.salvage_tiers[idx as usize] = SalvageTierRecord {
                                    entity_id: collector_id,
                                    tier: cur_tier + 1,
                                };
                                let hp_bump = (c_mut.hp_max_base / 10).max(20);
                                c_mut.hp_max_effective =
                                    c_mut.hp_max_effective.saturating_add(hp_bump);
                                c_mut.hp_current =
                                    (c_mut.hp_current + hp_bump).min(c_mut.hp_max_effective);
                                c_mut.recompute_squad_alive();
                            }
                        }
                    }
                    sc += 1;
                    continue;
                }
                self.salvage_crates[sc as usize].remaining_ticks = self.salvage_crates[sc as usize]
                    .remaining_ticks
                    .saturating_sub(1);
                if self.salvage_crates[sc as usize].remaining_ticks == 0 {
                    self.salvage_crates[sc as usize] = SalvageCrateRecord::default();
                }
            }
            sc += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_radial_area_damage(
        &self,
        attacker_slot: u8,
        attacker_team: u8,
        center_x_cm: i32,
        center_y_cm: i32,
        radius_cm: i32,
        damage_type: WeaponDamageType,
        raw_damage_hp: i32,
        emp_pulse_ticks: u16,
        self_splash_bps: i32,
        terrain: &TerrainGrid,
        balance: &BalanceMatrix,
        economy: &mut EconomyProductionSystem,
        entities: &mut SparseSet<EntityState>,
    ) {
        self.apply_radial_area_damage_ex(
            attacker_slot,
            attacker_team,
            center_x_cm,
            center_y_cm,
            radius_cm,
            damage_type,
            raw_damage_hp,
            emp_pulse_ticks,
            self_splash_bps,
            false,
            None,
            terrain,
            balance,
            economy,
            entities,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_radial_area_damage_ex(
        &self,
        attacker_slot: u8,
        attacker_team: u8,
        center_x_cm: i32,
        center_y_cm: i32,
        radius_cm: i32,
        damage_type: WeaponDamageType,
        raw_damage_hp: i32,
        emp_pulse_ticks: u16,
        self_splash_bps: i32,
        clears_cover: bool,
        mut hit_tracker: Option<(&mut [u32; 32], &mut u8)>,
        terrain: &TerrainGrid,
        balance: &BalanceMatrix,
        economy: &mut EconomyProductionSystem,
        entities: &mut SparseSet<EntityState>,
    ) {
        let r_sq = (radius_cm.max(1) as i64) * (radius_cm.max(1) as i64);

        // Snapshot tactical domes and shield auras before mutating `entities`.
        let mut dome_mitigated = false;
        #[derive(Copy, Clone, Default)]
        struct AuraSnapshot {
            owner_slot: u8,
            team_id: u8,
            x_cm: i32,
            y_cm: i32,
            r_sq: i64,
        }
        let mut auras = [AuraSnapshot::default(); 16];
        let mut aura_count: u32 = 0;
        {
            let slice = entities.as_slice();
            let len = slice.len() as u32;
            let mut i: u32 = 0;
            while i < len {
                let d = &slice[i as usize];
                if d.hp_current > 0 {
                    if d.is_tactical_dome
                        && d.is_completed_structure()
                        && (d.owner_slot as u32) < MAX_PLAYERS
                        && economy.players[d.owner_slot as usize]
                            .power_tier
                            .radar_and_domes_online()
                    {
                        let dx = (center_x_cm - d.pos_x_cm) as i64;
                        let dy = (center_y_cm - d.pos_y_cm) as i64;
                        if dx * dx + dy * dy
                            <= (12 * TILE_SIZE_CM as i64) * (12 * TILE_SIZE_CM as i64)
                        {
                            dome_mitigated = true;
                        }
                    }
                    if d.emp_disabled_ticks == 0
                        && d.owner_slot != NEUTRAL_OWNER_SLOT
                        && aura_count < 16
                        && let Some(spec) = self.find_spec(d.prototype_hash_id)
                        && (spec.trait_mask & TraitBits::SHIELD_AURA) != 0
                    {
                        let ar = spec.shield_aura_radius_cm.max(900) as i64;
                        auras[aura_count as usize] = AuraSnapshot {
                            owner_slot: d.owner_slot,
                            team_id: d.team_id,
                            x_cm: d.pos_x_cm,
                            y_cm: d.pos_y_cm,
                            r_sq: ar * ar,
                        };
                        aura_count += 1;
                    }
                }
                i += 1;
            }
        }

        let dense = entities.as_mut_slice();
        let len = dense.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let e = &mut dense[i as usize];
            if e.hp_current <= 0
                || (e.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) != 0
            {
                i += 1;
                continue;
            }
            if let Some((ref ids, ref count)) = hit_tracker {
                let mut already_hit = false;
                let mut k: u32 = 0;
                while k < (**count as u32).min(32) {
                    if ids[k as usize] == e.entity_id {
                        already_hit = true;
                        break;
                    }
                    k += 1;
                }
                if already_hit {
                    i += 1;
                    continue;
                }
            }
            let dx = (e.pos_x_cm - center_x_cm) as i64;
            let dy = (e.pos_y_cm - center_y_cm) as i64;
            if dx * dx + dy * dy > r_sq {
                i += 1;
                continue;
            }
            let is_friendly = e.owner_slot != NEUTRAL_OWNER_SLOT
                && (e.owner_slot == attacker_slot || e.team_id == attacker_team);
            if is_friendly && self_splash_bps <= 0 {
                i += 1;
                continue;
            }
            let mut scale_bps: i64 = if is_friendly {
                self_splash_bps as i64
            } else {
                BPS_SCALE as i64
            };
            if dome_mitigated && !is_friendly {
                scale_bps = (scale_bps * 6_000) / (BPS_SCALE as i64);
            }
            if !is_friendly && aura_count > 0 && e.owner_slot != NEUTRAL_OWNER_SLOT {
                let mut ai: u32 = 0;
                while ai < aura_count {
                    let au = auras[ai as usize];
                    if e.owner_slot == au.owner_slot || e.team_id == au.team_id {
                        let adx = (e.pos_x_cm - au.x_cm) as i64;
                        let ady = (e.pos_y_cm - au.y_cm) as i64;
                        if adx * adx + ady * ady <= au.r_sq {
                            scale_bps = (scale_bps * 7_500) / (BPS_SCALE as i64);
                            break;
                        }
                    }
                    ai += 1;
                }
            }
            if !is_friendly && self.is_unit_under_iron_bastion_stim(e) {
                scale_bps = (scale_bps * 6_500) / (BPS_SCALE as i64);
            }
            let cover_state = if clears_cover {
                crate::combat::ballistics_384::determine_entity_cover_state(e, terrain)
            } else {
                crate::data::balance_matrix::CoverState::OpenGround
            };
            let eff_bps = if clears_cover {
                balance.compute_effective_multiplier_bps(
                    damage_type,
                    e.armor_class,
                    crate::data::balance_matrix::ImpactArc::Front,
                    cover_state,
                    true,
                    0,
                )
            } else {
                balance.base_multiplier_bps(damage_type, e.armor_class)
            };
            let scaled_raw =
                (((raw_damage_hp as i64) * scale_bps) / (BPS_SCALE as i64)).max(1) as i32;
            let mut final_dmg = BalanceMatrix::apply_multiplier_damage(scaled_raw, eff_bps);
            if e.target_mark_ticks > 0 {
                final_dmg = (((final_dmg as i64) * 11_500) / (BPS_SCALE as i64)).max(1) as i32;
            }
            let mut rem = final_dmg;
            if e.shield_current > 0 {
                let abs = e.shield_current.min(rem);
                e.shield_current -= abs;
                rem -= abs;
            }
            if rem > 0 {
                e.hp_current = (e.hp_current - rem).max(0);
                e.recompute_squad_alive();
            }
            e.out_of_combat_ticks = 0;
            e.hit_flash_ticks = 3;
            if let Some((ref mut ids, ref mut count)) = hit_tracker
                && (**count as u32) < 32
            {
                ids[**count as usize] = e.entity_id;
                **count += 1;
            }
            if e.hp_current > 0
                && emp_pulse_ticks > 0
                && e.emp_grace_ticks == 0
                && e.armor_class != ArmorClass::InfantryUnarmored
            {
                let clamped_emp = emp_pulse_ticks.clamp(50, 80);
                e.emp_disabled_ticks = e.emp_disabled_ticks.max(clamped_emp);
                e.emp_grace_ticks = balance.emp_rules_ticks.grace_period_ticks;
                e.status_flags |= EntityStatusFlags::EMP_DISABLED;
            }
            economy.stalemate.record_combat_damage(
                attacker_slot,
                attacker_team,
                e.owner_slot,
                e.team_id,
                e.kind,
                final_dmg,
            );
            i += 1;
        }
    }

    pub fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_u32_le(self.next_sw_strike_uid)?;
        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            w.write_u16_le(self.production_vet_boost_ticks[p as usize])?;
            p += 1;
        }
        let mut hz: u32 = 0;
        while hz < MAX_HAZMAT_ZONES {
            let z = &self.hazmat_zones[hz as usize];
            w.write_bool(z.active)?;
            if z.active {
                w.write_u8(z.owner_slot)?;
                w.write_u8(z.team_id)?;
                w.write_bool(z.cap_reinforced_300)?;
                w.write_i32_le(z.center_x_cm)?;
                w.write_i32_le(z.center_y_cm)?;
                w.write_i32_le(z.radius_cm)?;
                w.write_i32_le(z.dps_hp_per_sec)?;
                w.write_u16_le(z.remaining_ticks)?;
                w.write_i32_le(z.reinforced_dealt_hp)?;
            }
            hz += 1;
        }
        let mut sw: u32 = 0;
        while sw < MAX_SUPERWEAPON_STRIKES {
            let s = &self.superweapon_strikes[sw as usize];
            w.write_bool(s.active)?;
            if s.active {
                w.write_u8(s.pattern as u8)?;
                w.write_u8(s.owner_slot)?;
                w.write_u8(s.team_id)?;
                w.write_i32_le(s.center_x_cm)?;
                w.write_i32_le(s.center_y_cm)?;
                w.write_u16_le(s.next_wave_ticks)?;
                w.write_u8(s.waves_remaining)?;
                w.write_u32_le(s.strike_uid)?;
                w.write_u8(s.sweep_hit_count)?;
                let mut k: u32 = 0;
                while k < (s.sweep_hit_count as u32).min(32) {
                    w.write_u32_le(s.sweep_hit_ids[k as usize])?;
                    k += 1;
                }
            }
            sw += 1;
        }
        let mut b: u32 = 0;
        while b < MAX_BURROW_OPS {
            let op = &self.burrow_ops[b as usize];
            w.write_bool(op.active)?;
            if op.active {
                w.write_u32_le(op.entity_id)?;
                w.write_u8(op.owner_slot)?;
                w.write_i32_le(op.dest_x_cm)?;
                w.write_i32_le(op.dest_y_cm)?;
                w.write_u16_le(op.remaining_ticks)?;
            }
            b += 1;
        }
        let mut r: u32 = 0;
        while r < MAX_RECON_SWEEPS {
            let rs = &self.recon_sweeps[r as usize];
            w.write_bool(rs.active)?;
            if rs.active {
                w.write_u8(rs.owner_slot)?;
                w.write_u8(rs.team_id)?;
                w.write_i32_le(rs.center_x_cm)?;
                w.write_i32_le(rs.center_y_cm)?;
                w.write_i32_le(rs.radius_cm)?;
                w.write_u16_le(rs.remaining_ticks)?;
            }
            r += 1;
        }
        let mut sc: u32 = 0;
        while sc < MAX_SALVAGE_CRATES {
            let c = &self.salvage_crates[sc as usize];
            w.write_bool(c.active)?;
            if c.active {
                w.write_i32_le(c.x_cm)?;
                w.write_i32_le(c.y_cm)?;
                w.write_i32_le(c.credit_bonus)?;
                w.write_u16_le(c.remaining_ticks)?;
            }
            sc += 1;
        }
        let mut db: u32 = 0;
        while db < MAX_DRONE_BAYS {
            let rec = &self.drone_bays[db as usize];
            w.write_bool(rec.active)?;
            if rec.active {
                w.write_u32_le(rec.carrier_entity_id)?;
                w.write_u8(rec.owner_slot)?;
                w.write_u8(rec.max_drones)?;
                w.write_u16_le(rec.cooldown_remaining_ticks)?;
                w.write_u16_le(rec.cooldown_max_ticks)?;
                w.write_u32_le(rec.drone_ids[0])?;
                w.write_u32_le(rec.drone_ids[1])?;
            }
            db += 1;
        }
        let mut hd: u32 = 0;
        while hd < MAX_HOLO_DECOYS {
            let rec = &self.holo_decoys[hd as usize];
            w.write_bool(rec.active)?;
            if rec.active {
                w.write_u32_le(rec.entity_id)?;
                w.write_u16_le(rec.remaining_ticks)?;
            }
            hd += 1;
        }
        let mut lw: u32 = 0;
        while lw < MAX_LOITER_WARHEADS {
            let rec = &self.loiter_warheads[lw as usize];
            w.write_bool(rec.active)?;
            if rec.active {
                w.write_u32_le(rec.strike_uid)?;
                w.write_u32_le(rec.entity_id)?;
                w.write_u8(rec.owner_slot)?;
                w.write_u8(rec.team_id)?;
                w.write_i32_le(rec.target_x_cm)?;
                w.write_i32_le(rec.target_y_cm)?;
                w.write_u16_le(rec.fuse_ticks)?;
                w.write_i32_le(rec.damage_hp)?;
                w.write_u16_le(rec.emp_ticks)?;
            }
            lw += 1;
        }
        let mut m: u32 = 0;
        while m < (self.swarm_mitigations.len() as u32) {
            let rec = &self.swarm_mitigations[m as usize];
            w.write_bool(rec.active)?;
            if rec.active {
                w.write_u32_le(rec.strike_uid)?;
                w.write_u8(rec.intercepted_count)?;
                w.write_u8(rec.max_intercepts)?;
            }
            m += 1;
        }
        let mut ib: u32 = 0;
        while ib < MAX_IRON_BASTION_STIMS {
            let rec = &self.iron_bastion_stims[ib as usize];
            w.write_bool(rec.active)?;
            if rec.active {
                w.write_u32_le(rec.source_entity_id)?;
                w.write_u8(rec.owner_slot)?;
                w.write_u8(rec.team_id)?;
                w.write_i32_le(rec.center_x_cm)?;
                w.write_i32_le(rec.center_y_cm)?;
                w.write_i32_le(rec.radius_cm)?;
                w.write_u16_le(rec.remaining_ticks)?;
            }
            ib += 1;
        }
        let mut pc: u32 = 0;
        while pc < MAX_PHASE_CLOAK_BUFFS {
            let rec = &self.phase_cloak_buffs[pc as usize];
            w.write_bool(rec.active)?;
            if rec.active {
                w.write_u32_le(rec.entity_id)?;
                w.write_u16_le(rec.remaining_ticks)?;
            }
            pc += 1;
        }
        let mut st: u32 = 0;
        while st < MAX_SALVAGE_TIER_RECORDS {
            let rec = &self.salvage_tiers[st as usize];
            w.write_u32_le(rec.entity_id)?;
            w.write_u8(rec.tier)?;
            st += 1;
        }
        Ok(())
    }

    pub fn read_from_snapshot(&mut self, r: &mut SnapshotReader<'_>) -> Result<(), SnapshotError> {
        self.next_sw_strike_uid = r.read_u32_le()?;
        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            self.production_vet_boost_ticks[p as usize] = r.read_u16_le()?;
            p += 1;
        }
        let mut hz: u32 = 0;
        while hz < MAX_HAZMAT_ZONES {
            let active = r.read_bool()?;
            self.hazmat_zones[hz as usize] = if active {
                HazmatZoneRecord {
                    active: true,
                    owner_slot: r.read_u8()?,
                    team_id: r.read_u8()?,
                    cap_reinforced_300: r.read_bool()?,
                    center_x_cm: r.read_i32_le()?,
                    center_y_cm: r.read_i32_le()?,
                    radius_cm: r.read_i32_le()?,
                    dps_hp_per_sec: r.read_i32_le()?,
                    remaining_ticks: r.read_u16_le()?,
                    reinforced_dealt_hp: r.read_i32_le()?,
                }
            } else {
                HazmatZoneRecord::default()
            };
            hz += 1;
        }
        let mut sw: u32 = 0;
        while sw < MAX_SUPERWEAPON_STRIKES {
            let active = r.read_bool()?;
            self.superweapon_strikes[sw as usize] = if active {
                let pattern = SuperweaponPatternKind::from_u8(r.read_u8()?)
                    .ok_or(SnapshotError::InvalidData)?;
                let owner_slot = r.read_u8()?;
                let team_id = r.read_u8()?;
                let center_x_cm = r.read_i32_le()?;
                let center_y_cm = r.read_i32_le()?;
                let next_wave_ticks = r.read_u16_le()?;
                let waves_remaining = r.read_u8()?;
                let strike_uid = r.read_u32_le()?;
                let sweep_hit_count = r.read_u8()?.min(32);
                let mut sweep_hit_ids = [INVALID_ENTITY_ID; 32];
                let mut k: u32 = 0;
                while k < (sweep_hit_count as u32) {
                    sweep_hit_ids[k as usize] = r.read_u32_le()?;
                    k += 1;
                }
                ActiveSuperweaponStrike {
                    active: true,
                    pattern,
                    owner_slot,
                    team_id,
                    center_x_cm,
                    center_y_cm,
                    next_wave_ticks,
                    waves_remaining,
                    strike_uid,
                    sweep_hit_count,
                    sweep_hit_ids,
                }
            } else {
                ActiveSuperweaponStrike::default()
            };
            sw += 1;
        }
        let mut b: u32 = 0;
        while b < MAX_BURROW_OPS {
            let active = r.read_bool()?;
            self.burrow_ops[b as usize] = if active {
                BurrowOperationRecord {
                    active: true,
                    entity_id: r.read_u32_le()?,
                    owner_slot: r.read_u8()?,
                    dest_x_cm: r.read_i32_le()?,
                    dest_y_cm: r.read_i32_le()?,
                    remaining_ticks: r.read_u16_le()?,
                }
            } else {
                BurrowOperationRecord::default()
            };
            b += 1;
        }
        let mut rs: u32 = 0;
        while rs < MAX_RECON_SWEEPS {
            let active = r.read_bool()?;
            self.recon_sweeps[rs as usize] = if active {
                ReconSweepRecord {
                    active: true,
                    owner_slot: r.read_u8()?,
                    team_id: r.read_u8()?,
                    center_x_cm: r.read_i32_le()?,
                    center_y_cm: r.read_i32_le()?,
                    radius_cm: r.read_i32_le()?,
                    remaining_ticks: r.read_u16_le()?,
                }
            } else {
                ReconSweepRecord::default()
            };
            rs += 1;
        }
        let mut sc: u32 = 0;
        while sc < MAX_SALVAGE_CRATES {
            let active = r.read_bool()?;
            self.salvage_crates[sc as usize] = if active {
                SalvageCrateRecord {
                    active: true,
                    x_cm: r.read_i32_le()?,
                    y_cm: r.read_i32_le()?,
                    credit_bonus: r.read_i32_le()?,
                    remaining_ticks: r.read_u16_le()?,
                }
            } else {
                SalvageCrateRecord::default()
            };
            sc += 1;
        }
        let mut db: u32 = 0;
        while db < MAX_DRONE_BAYS {
            let active = r.read_bool()?;
            self.drone_bays[db as usize] = if active {
                DroneBayCarrierRecord {
                    active: true,
                    carrier_entity_id: r.read_u32_le()?,
                    owner_slot: r.read_u8()?,
                    max_drones: r.read_u8()?,
                    cooldown_remaining_ticks: r.read_u16_le()?,
                    cooldown_max_ticks: r.read_u16_le()?,
                    drone_ids: [r.read_u32_le()?, r.read_u32_le()?],
                }
            } else {
                DroneBayCarrierRecord::default()
            };
            db += 1;
        }
        let mut hd: u32 = 0;
        while hd < MAX_HOLO_DECOYS {
            let active = r.read_bool()?;
            self.holo_decoys[hd as usize] = if active {
                HoloDecoyRecord {
                    active: true,
                    entity_id: r.read_u32_le()?,
                    remaining_ticks: r.read_u16_le()?,
                }
            } else {
                HoloDecoyRecord::default()
            };
            hd += 1;
        }
        let mut lw: u32 = 0;
        while lw < MAX_LOITER_WARHEADS {
            let active = r.read_bool()?;
            self.loiter_warheads[lw as usize] = if active {
                LoiterWarheadRecord {
                    active: true,
                    strike_uid: r.read_u32_le()?,
                    entity_id: r.read_u32_le()?,
                    owner_slot: r.read_u8()?,
                    team_id: r.read_u8()?,
                    target_x_cm: r.read_i32_le()?,
                    target_y_cm: r.read_i32_le()?,
                    fuse_ticks: r.read_u16_le()?,
                    damage_hp: r.read_i32_le()?,
                    emp_ticks: r.read_u16_le()?,
                }
            } else {
                LoiterWarheadRecord::default()
            };
            lw += 1;
        }
        let mut m: u32 = 0;
        while m < (self.swarm_mitigations.len() as u32) {
            let active = r.read_bool()?;
            self.swarm_mitigations[m as usize] = if active {
                SwarmMitigationRecord {
                    active: true,
                    strike_uid: r.read_u32_le()?,
                    intercepted_count: r.read_u8()?,
                    max_intercepts: r.read_u8()?,
                }
            } else {
                SwarmMitigationRecord::default()
            };
            m += 1;
        }
        let mut ib: u32 = 0;
        while ib < MAX_IRON_BASTION_STIMS {
            let active = r.read_bool()?;
            self.iron_bastion_stims[ib as usize] = if active {
                IronBastionStimRecord {
                    active: true,
                    source_entity_id: r.read_u32_le()?,
                    owner_slot: r.read_u8()?,
                    team_id: r.read_u8()?,
                    center_x_cm: r.read_i32_le()?,
                    center_y_cm: r.read_i32_le()?,
                    radius_cm: r.read_i32_le()?,
                    remaining_ticks: r.read_u16_le()?,
                }
            } else {
                IronBastionStimRecord::default()
            };
            ib += 1;
        }
        let mut pc: u32 = 0;
        while pc < MAX_PHASE_CLOAK_BUFFS {
            let active = r.read_bool()?;
            self.phase_cloak_buffs[pc as usize] = if active {
                PhaseCloakBuffRecord {
                    active: true,
                    entity_id: r.read_u32_le()?,
                    remaining_ticks: r.read_u16_le()?,
                }
            } else {
                PhaseCloakBuffRecord::default()
            };
            pc += 1;
        }
        let mut st: u32 = 0;
        while st < MAX_SALVAGE_TIER_RECORDS {
            self.salvage_tiers[st as usize] = SalvageTierRecord {
                entity_id: r.read_u32_le()?,
                tier: r.read_u8()?,
            };
            st += 1;
        }
        Ok(())
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u32_le(self.next_sw_strike_uid);
        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            h.write_u16_le(self.production_vet_boost_ticks[p as usize]);
            p += 1;
        }
        let mut hz: u32 = 0;
        while hz < MAX_HAZMAT_ZONES {
            let z = &self.hazmat_zones[hz as usize];
            h.write_u8(u8::from(z.active));
            if z.active {
                h.write_u8(z.owner_slot);
                h.write_i32_le(z.center_x_cm);
                h.write_i32_le(z.center_y_cm);
                h.write_u16_le(z.remaining_ticks);
                h.write_i32_le(z.reinforced_dealt_hp);
            }
            hz += 1;
        }
        let mut sw: u32 = 0;
        while sw < MAX_SUPERWEAPON_STRIKES {
            let s = &self.superweapon_strikes[sw as usize];
            h.write_u8(u8::from(s.active));
            if s.active {
                h.write_u8(s.pattern as u8);
                h.write_u8(s.owner_slot);
                h.write_i32_le(s.center_x_cm);
                h.write_i32_le(s.center_y_cm);
                h.write_u16_le(s.next_wave_ticks);
                h.write_u8(s.waves_remaining);
                h.write_u32_le(s.strike_uid);
                h.write_u8(s.sweep_hit_count);
            }
            sw += 1;
        }
        let mut b: u32 = 0;
        while b < MAX_BURROW_OPS {
            let op = &self.burrow_ops[b as usize];
            h.write_u8(u8::from(op.active));
            if op.active {
                h.write_u32_le(op.entity_id);
                h.write_i32_le(op.dest_x_cm);
                h.write_i32_le(op.dest_y_cm);
                h.write_u16_le(op.remaining_ticks);
            }
            b += 1;
        }
        let mut rs: u32 = 0;
        while rs < MAX_RECON_SWEEPS {
            let rec = &self.recon_sweeps[rs as usize];
            h.write_u8(u8::from(rec.active));
            if rec.active {
                h.write_u8(rec.owner_slot);
                h.write_i32_le(rec.center_x_cm);
                h.write_i32_le(rec.center_y_cm);
                h.write_u16_le(rec.remaining_ticks);
            }
            rs += 1;
        }
        let mut sc: u32 = 0;
        while sc < MAX_SALVAGE_CRATES {
            let c = &self.salvage_crates[sc as usize];
            h.write_u8(u8::from(c.active));
            if c.active {
                h.write_i32_le(c.x_cm);
                h.write_i32_le(c.y_cm);
                h.write_u16_le(c.remaining_ticks);
            }
            sc += 1;
        }
        let mut db: u32 = 0;
        while db < MAX_DRONE_BAYS {
            let rec = &self.drone_bays[db as usize];
            h.write_u8(u8::from(rec.active));
            if rec.active {
                h.write_u32_le(rec.carrier_entity_id);
                h.write_u16_le(rec.cooldown_remaining_ticks);
                h.write_u32_le(rec.drone_ids[0]);
                h.write_u32_le(rec.drone_ids[1]);
            }
            db += 1;
        }
        let mut hd: u32 = 0;
        while hd < MAX_HOLO_DECOYS {
            let rec = &self.holo_decoys[hd as usize];
            h.write_u8(u8::from(rec.active));
            if rec.active {
                h.write_u32_le(rec.entity_id);
                h.write_u16_le(rec.remaining_ticks);
            }
            hd += 1;
        }
        let mut lw: u32 = 0;
        while lw < MAX_LOITER_WARHEADS {
            let rec = &self.loiter_warheads[lw as usize];
            h.write_u8(u8::from(rec.active));
            if rec.active {
                h.write_u32_le(rec.strike_uid);
                h.write_u32_le(rec.entity_id);
                h.write_u16_le(rec.fuse_ticks);
            }
            lw += 1;
        }
        let mut m: u32 = 0;
        while m < (self.swarm_mitigations.len() as u32) {
            let rec = &self.swarm_mitigations[m as usize];
            h.write_u8(u8::from(rec.active));
            if rec.active {
                h.write_u32_le(rec.strike_uid);
                h.write_u8(rec.intercepted_count);
            }
            m += 1;
        }
        let mut ib: u32 = 0;
        while ib < MAX_IRON_BASTION_STIMS {
            let rec = &self.iron_bastion_stims[ib as usize];
            h.write_u8(u8::from(rec.active));
            if rec.active {
                h.write_u32_le(rec.source_entity_id);
                h.write_u16_le(rec.remaining_ticks);
            }
            ib += 1;
        }
        let mut pc: u32 = 0;
        while pc < MAX_PHASE_CLOAK_BUFFS {
            let rec = &self.phase_cloak_buffs[pc as usize];
            h.write_u8(u8::from(rec.active));
            if rec.active {
                h.write_u32_le(rec.entity_id);
                h.write_u16_le(rec.remaining_ticks);
            }
            pc += 1;
        }
        let mut st: u32 = 0;
        while st < MAX_SALVAGE_TIER_RECORDS {
            let rec = &self.salvage_tiers[st as usize];
            if rec.entity_id != 0 {
                h.write_u32_le(rec.entity_id);
                h.write_u8(rec.tier);
            }
            st += 1;
        }
    }
}

/// Grants `+1` Veteran rank (`Rookie -> Veteran`) to newly produced units while an infiltrator's
/// `2400t` War Factory / Production sabotage bonus is active for `owner_slot`.
pub fn apply_production_veterancy_boost_if_active(
    ent: &mut EntityState,
    boost_ticks_remaining: u16,
) {
    if boost_ticks_remaining > 0 && ent.veterancy_rank == VeterancyRank::Rookie {
        ent.veterancy_rank = VeterancyRank::Veteran;
        ent.recompute_effective_max_hp(true);
    }
}
