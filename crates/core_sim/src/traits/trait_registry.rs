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
    CloakMode, EntityState, EntityStatusFlags, NEUTRAL_OWNER_SLOT, VeterancyRank, WeaponSlotFlags,
};
use crate::world::sparse_set::{INVALID_ENTITY_ID, SparseSet};

pub const MAX_TRAIT_PROTOTYPES: u32 = 256;
pub const MAX_HAZMAT_ZONES: u32 = 32;
pub const MAX_SUPERWEAPON_STRIKES: u32 = 8;
pub const MAX_BURROW_OPS: u32 = 32;
pub const MAX_RECON_SWEEPS: u32 = 16;
pub const MAX_SALVAGE_CRATES: u32 = 32;
pub const BURROW_TELEGRAPH_TICKS: u16 = 80; // 4.0s subterranean telegraph (`SPEC.md` §5)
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
        "SalvageDrop" => TraitBits::SALVAGE_DROP,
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

/// Faction-agnostic composable `TraitRegistry` + pre-allocated runtime effect arenas (`0` mid-tick heap allocs).
pub struct TraitRegistry {
    specs: Vec<PrototypeTraitSpec>,
    spec_count: u32,
    pub hazmat_zones: [HazmatZoneRecord; 32],
    pub superweapon_strikes: [ActiveSuperweaponStrike; 8],
    pub burrow_ops: [BurrowOperationRecord; 32],
    pub recon_sweeps: [ReconSweepRecord; 16],
    pub salvage_crates: [SalvageCrateRecord; 32],
    pub production_vet_boost_ticks: [u16; 8],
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
            hazmat_zones: [HazmatZoneRecord::default(); 32],
            superweapon_strikes: [ActiveSuperweaponStrike::default(); 8],
            burrow_ops: [BurrowOperationRecord::default(); 32],
            recon_sweeps: [ReconSweepRecord::default(); 16],
            salvage_crates: [SalvageCrateRecord::default(); 32],
            production_vet_boost_ticks: [0_u16; 8],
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
                TraitBits::EMP_PULSE => {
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
                    aps_cooldown_ticks = param.and_then(parse_u16_ascii).unwrap_or(200);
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
                    ew_jam_radius_cm = ew_jam_radius_cm.max(1_800);
                }
                TraitBits::DRONE_BAY_SPAWNER => {
                    thermal_radius_cm = thermal_radius_cm.max(2_400);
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
            (SuperweaponPatternKind::StaggeredSalvo, 3_u8, 10_u16)
        } else if (mask & TraitBits::SPAWN_LOITERERS) != 0 {
            (SuperweaponPatternKind::SpawnLoiterers, 12_u8, 3_u16)
        } else {
            (SuperweaponPatternKind::SweepingBeam, 1_u8, 1_u16)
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
        self.superweapon_strikes[idx as usize] = ActiveSuperweaponStrike {
            active: true,
            pattern,
            owner_slot,
            team_id,
            center_x_cm: target_x_cm,
            center_y_cm: target_y_cm,
            next_wave_ticks: cadence,
            waves_remaining: waves,
        };
        true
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
        let mask = self.trait_mask_for(actor_snap.prototype_hash_id);
        if mask == 0 {
            return false;
        }

        // 1. `InfiltrateTag` (`5` deterministic sabotage actions on enemy completed structures)
        if (mask & (TraitBits::INFILTRATE_TAG | TraitBits::PHASE_CLOAK_SABOTAGE)) != 0
            && target_entity_id != INVALID_ENTITY_ID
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
                } else if (actor_slot as u32) < MAX_PLAYERS {
                    economy.players[actor_slot as usize].commander_xp_points = economy.players
                        [actor_slot as usize]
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
                if (mask & TraitBits::PHASE_CLOAK_SABOTAGE) != 0 {
                    if let Some(a_mut) = entities.get_mut(actor_id) {
                        a_mut.ability_cooldown_ticks[ab_idx as usize] = 400;
                    }
                } else {
                    // Standard infiltrator is consumed upon sabotage completion.
                    let _ = entities.remove(actor_id);
                }
                economy.stalemate.reset_on_qualifying_activity();
                return true;
            }
        }

        // 2. `SelfDetonate` (`hfs_scarab_sapper_drone` / sapper demolition charge)
        if (mask & TraitBits::SELF_DETONATE) != 0 {
            self.apply_radial_area_damage(
                actor_snap.owner_slot,
                actor_snap.team_id,
                actor_snap.pos_x_cm,
                actor_snap.pos_y_cm,
                450,
                WeaponDamageType::ArtilleryHeSiege,
                900,
                0,
                5_000,
                terrain,
                balance,
                economy,
                entities,
            );
            let _ = entities.remove(actor_id);
            return true;
        }

        // 3. `SubterraneanBurrow` (`80t` subterranean telegraph -> surface emergence with `Bit5: DiscontinuousTeleport`)
        if (mask & TraitBits::SUBTERRANEAN_BURROW) != 0 {
            let dest_tile = terrain.world_cm_to_clamped_tile(target_x_cm, target_y_cm);
            let src_tile =
                terrain.world_cm_to_clamped_tile(actor_snap.pos_x_cm, actor_snap.pos_y_cm);
            if terrain.are_tiles_on_same_landmass(src_tile, dest_tile) {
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

        // 4. `OrbitalLaserDesignator` / `TargetMark` (`+15%` vulnerability mark on target)
        if (mask & (TraitBits::ORBITAL_LASER_DESIGNATOR | TraitBits::TARGET_MARK)) != 0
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

        // 5. `EmpSwarmOverload` (`[50, 80]` tick radial EMP burst)
        if (mask & TraitBits::EMP_SWARM_OVERLOAD) != 0 {
            self.apply_radial_area_damage(
                actor_snap.owner_slot,
                actor_snap.team_id,
                target_x_cm,
                target_y_cm,
                600,
                WeaponDamageType::HelionArcEnergy,
                180,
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

        // 6. `BastionOverdrive` / `IronBastionStim` (instant shield/HP bolster + cooldown reset)
        if (mask & (TraitBits::BASTION_OVERDRIVE | TraitBits::IRON_BASTION_STIM)) != 0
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
        let mut emerged_count: u32 = 0;

        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            self.production_vet_boost_ticks[p as usize] =
                self.production_vet_boost_ticks[p as usize].saturating_sub(1);
            p += 1;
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
                        if emerged_count < 16 {
                            out_emerged_entities[emerged_count as usize] = op.entity_id;
                            emerged_count += 1;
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
                    let strike = self.superweapon_strikes[sw as usize];
                    match strike.pattern {
                        SuperweaponPatternKind::SweepingBeam => {
                            self.apply_radial_area_damage(
                                strike.owner_slot,
                                strike.team_id,
                                strike.center_x_cm,
                                strike.center_y_cm,
                                900,
                                WeaponDamageType::HelionArcEnergy,
                                2_200,
                                70,
                                5_000,
                                terrain,
                                balance,
                                economy,
                                entities,
                            );
                        }
                        SuperweaponPatternKind::StaggeredSalvo => {
                            self.apply_radial_area_damage(
                                strike.owner_slot,
                                strike.team_id,
                                strike.center_x_cm,
                                strike.center_y_cm,
                                1_050,
                                WeaponDamageType::ArtilleryHeSiege,
                                550,
                                0,
                                5_000,
                                terrain,
                                balance,
                                economy,
                                entities,
                            );
                            if strike.waves_remaining == 1 {
                                self.spawn_hazmat_zone(
                                    strike.owner_slot,
                                    strike.team_id,
                                    strike.center_x_cm,
                                    strike.center_y_cm,
                                    1_050,
                                    60,
                                    240,
                                    true,
                                );
                            }
                        }
                        SuperweaponPatternKind::SpawnLoiterers => {
                            self.apply_radial_area_damage(
                                strike.owner_slot,
                                strike.team_id,
                                strike.center_x_cm,
                                strike.center_y_cm,
                                900,
                                WeaponDamageType::AtgmTopAttack,
                                175,
                                if strike.waves_remaining == 1 { 80 } else { 0 },
                                5_000,
                                terrain,
                                balance,
                                economy,
                                entities,
                            );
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
                            SuperweaponPatternKind::SweepingBeam => 1,
                        };
                    }
                } else {
                    self.superweapon_strikes[sw as usize].next_wave_ticks -= 1;
                }
            }
            sw += 1;
        }

        // 4. Step `HazmatZone` lingering ground DoT (`1 Hz = every 20 ticks` for crisp integer damage,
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

        // 5. Step `ShieldAura` regeneration (`1 Hz` out-of-combat shield recharge) & `SalvageCrate` TTL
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

        let mut sc: u32 = 0;
        while sc < MAX_SALVAGE_CRATES {
            if self.salvage_crates[sc as usize].active {
                self.salvage_crates[sc as usize].remaining_ticks = self.salvage_crates[sc as usize]
                    .remaining_ticks
                    .saturating_sub(1);
                if self.salvage_crates[sc as usize].remaining_ticks == 0 {
                    self.salvage_crates[sc as usize] = SalvageCrateRecord::default();
                }
            }
            sc += 1;
        }

        emerged_count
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
        let r_sq = (radius_cm.max(1) as i64) * (radius_cm.max(1) as i64);

        // Check whether any active enemy `is_tactical_dome` shields the strike area (`-40%` = `6000 bps` damage under dome)
        let mut dome_mitigated = false;
        {
            let slice = entities.as_slice();
            let len = slice.len() as u32;
            let mut i: u32 = 0;
            while i < len {
                let d = &slice[i as usize];
                if d.hp_current > 0
                    && d.is_tactical_dome
                    && d.is_completed_structure()
                    && (d.owner_slot as u32) < MAX_PLAYERS
                    && economy.players[d.owner_slot as usize]
                        .power_tier
                        .radar_and_domes_online()
                {
                    let dx = (center_x_cm - d.pos_x_cm) as i64;
                    let dy = (center_y_cm - d.pos_y_cm) as i64;
                    if dx * dx + dy * dy <= (12 * TILE_SIZE_CM as i64) * (12 * TILE_SIZE_CM as i64)
                    {
                        dome_mitigated = true;
                        break;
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
            let _ = terrain;
            let mut scale_bps: i64 = if is_friendly {
                self_splash_bps as i64
            } else {
                BPS_SCALE as i64
            };
            if dome_mitigated && !is_friendly {
                scale_bps = (scale_bps * 6_000) / (BPS_SCALE as i64);
            }
            let eff_bps = balance.base_multiplier_bps(damage_type, e.armor_class);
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
        Ok(())
    }

    pub fn read_from_snapshot(&mut self, r: &mut SnapshotReader<'_>) -> Result<(), SnapshotError> {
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
                ActiveSuperweaponStrike {
                    active: true,
                    pattern: SuperweaponPatternKind::from_u8(r.read_u8()?)
                        .ok_or(SnapshotError::InvalidData)?,
                    owner_slot: r.read_u8()?,
                    team_id: r.read_u8()?,
                    center_x_cm: r.read_i32_le()?,
                    center_y_cm: r.read_i32_le()?,
                    next_wave_ticks: r.read_u16_le()?,
                    waves_remaining: r.read_u8()?,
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
        Ok(())
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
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
