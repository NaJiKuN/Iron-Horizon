use crate::data::balance_matrix::{ArmorClass, BPS_SCALE, WeaponDamageType};
use crate::data::faction_registry::{AltitudeBand, ProductionCategory};
use crate::data::socket_tables::OffsetCm3;
use crate::pathfinding::tile_packed::NavDomain;
use crate::serialization::codec::DeterministicXxh64;
use crate::serialization::lz4_snapshot::{SnapshotError, SnapshotReader, SnapshotWriter};
use crate::world::sparse_set::{INVALID_ENTITY_ID, SnapshotSerialize};

pub const MAX_NATIVE_WEAPON_SLOTS: u32 = 2;
pub const MAX_FIREPORT_SLOTS: u32 = 6;
pub const NEUTRAL_OWNER_SLOT: u8 = 0xFF;

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum EntityKind {
    #[default]
    Unit = 0,
    Structure = 1,
    NeutralSupplyNode = 2,
    NeutralGarrison = 3,
    NeutralTechOilDerrick = 4,
    SubEntity = 5,
}

impl EntityKind {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Unit),
            1 => Some(Self::Structure),
            2 => Some(Self::NeutralSupplyNode),
            3 => Some(Self::NeutralGarrison),
            4 => Some(Self::NeutralTechOilDerrick),
            5 => Some(Self::SubEntity),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VeterancyRank {
    #[default]
    Rookie = 0,
    Veteran = 1,
    Elite = 2,
    Heroic = 3,
}

impl VeterancyRank {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Rookie),
            1 => Some(Self::Veteran),
            2 => Some(Self::Elite),
            3 => Some(Self::Heroic),
            _ => None,
        }
    }

    /// Normative `SPEC.md` §5 DPS multipliers: `+0% / +10% / +20% / +30%`.
    pub const fn dps_multiplier_bps(self) -> i32 {
        match self {
            Self::Rookie => 10_000,
            Self::Veteran => 11_000,
            Self::Elite => 12_000,
            Self::Heroic => 13_000,
        }
    }

    /// Normative `SPEC.md` §5 Max HP multipliers: `+0% / +10% / +15% / +25%`.
    pub const fn max_hp_multiplier_bps(self) -> i32 {
        match self {
            Self::Rookie => 10_000,
            Self::Veteran => 11_000,
            Self::Elite => 11_500,
            Self::Heroic => 12_500,
        }
    }

    /// Normative `SPEC.md` §5 Move Speed multipliers: `+0% / +0% / +4% / +8%`.
    pub const fn speed_multiplier_bps(self) -> i32 {
        match self {
            Self::Rookie | Self::Veteran => 10_000,
            Self::Elite => 10_400,
            Self::Heroic => 10_800,
        }
    }

    /// Out-of-combat self-repair (`2%/sec = 200 bps/sec = 10 bps/tick` at `20 Hz` for Heroic).
    pub const fn out_of_combat_regen_bps_per_sec(self) -> i32 {
        match self {
            Self::Heroic => 200,
            _ => 0,
        }
    }

    /// Evaluates rank from accumulated combat kill credit value vs unit's own `base_cost_credits` (`1.0x / 2.5x / 5.0x`).
    pub const fn from_xp_credits(xp_credits: i32, unit_cost_credits: i32) -> Self {
        if unit_cost_credits <= 0 || xp_credits <= 0 {
            return Self::Rookie;
        }
        let xp_bps = (xp_credits as i64) * 10_000;
        let cost64 = unit_cost_credits as i64;
        if xp_bps >= cost64 * 50_000 {
            Self::Heroic
        } else if xp_bps >= cost64 * 25_000 {
            Self::Elite
        } else if xp_bps >= cost64 * 10_000 {
            Self::Veteran
        } else {
            Self::Rookie
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum UnitStance {
    #[default]
    Aggressive = 0,
    Defensive = 1,
    HoldPosition = 2,
    HoldFire = 3,
}

impl UnitStance {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Aggressive),
            1 => Some(Self::Defensive),
            2 => Some(Self::HoldPosition),
            3 => Some(Self::HoldFire),
            _ => None,
        }
    }
}

/// Normative `AGENTS.md` §3 / `SPEC.md` §8.2 render & simulation status bitflags (`RenderEntityPacked.flags`).
pub struct EntityStatusFlags;

impl EntityStatusFlags {
    pub const NONE: u8 = 0;
    pub const STEALTHED: u8 = 1 << 0;
    pub const EMP_DISABLED: u8 = 1 << 1;
    pub const GARRISONED_OR_EMBARKED: u8 = 1 << 2;
    /// Bit 3: `50%` emissive dim on Low Power (`0 < produced < consumed`), NO barrel droop.
    pub const LOW_POWER_DIM: u8 = 1 << 3;
    /// Bit 4: `barrel_droop` / `-15°` powered-down frame on Total Blackout (`produced == 0` or Infiltrator sabotage).
    pub const TOTAL_BLACKOUT_DROOP: u8 = 1 << 4;
    /// Bit 5: Snap render interpolation on tunnel/transport/burrow/airdrop emergence.
    pub const DISCONTINUOUS_TELEPORT: u8 = 1 << 5;
    pub const OVERCHARGE_ACTIVE: u8 = 1 << 6;
    pub const EMCON_ACTIVE: u8 = 1 << 7;
}

/// Normative `SPEC.md` §5.3 universal per-structure Building Upgrades (`3` total).
pub struct BuildingUpgradeFlags;

impl BuildingUpgradeFlags {
    pub const NONE: u8 = 0;
    /// `$400 / 160t`: Anti-vehicle/anti-commando perimeter mines (`450` AT splash once per `400t` recharge).
    pub const PERIMETER_MINEFIELD: u8 = 1 << 0;
    /// `$500 / 180t`: `+25%` (`+2500 bps`) max HP and `+15%` (`+1500 bps`) garrison DR.
    pub const FORTIFIED_MASONRY: u8 = 1 << 1;
    /// `$350 / 140t`: `+4` tiles (`+1200 cm`) vision and stealth detection radius.
    pub const SENSOR_MAST_EXTENSION: u8 = 1 << 2;
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum CloakMode {
    #[default]
    None = 0,
    /// `Infiltrator` / `Vortex` stealth gunship: remains cloaked while moving.
    MobileCloak = 1,
    /// `atc_pathfinder_squad`: cloaks strictly while stationary (`current_speed_cm_per_sec == 0`).
    StationaryOnly = 2,
    /// `Chameleon Plating` (`hfs_hyena_ambush_tank`, `hfs_eclipse_holo_tank`): cloaks at `<= 50%` max speed.
    ChameleonHalfSpeed = 3,
}

impl CloakMode {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::MobileCloak),
            2 => Some(Self::StationaryOnly),
            3 => Some(Self::ChameleonHalfSpeed),
            _ => None,
        }
    }
}

pub struct WeaponSlotFlags;

impl WeaponSlotFlags {
    pub const NONE: u8 = 0;
    pub const CAN_TARGET_GROUND: u8 = 1 << 0;
    pub const CAN_TARGET_LOW_ALT: u8 = 1 << 1;
    pub const CAN_TARGET_HIGH_ALT: u8 = 1 << 2;
    pub const CLEARS_COVER: u8 = 1 << 3;
    pub const IS_CIWS: u8 = 1 << 4;
    pub const IS_ANTI_RADIATION_ARM: u8 = 1 << 5;
    pub const IS_BALLISTIC_ARC: u8 = 1 << 6;
    pub const IS_HITSCAN: u8 = 1 << 7;
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct NativeWeaponSlot {
    pub active: bool,
    pub damage_type: WeaponDamageType,
    pub base_damage_hp: i32,
    pub base_cooldown_ticks: u16,
    pub cooldown_remaining_ticks: u16,
    pub range_cm: i32,
    pub splash_radius_cm: i32,
    pub projectile_speed_cm_per_sec: i32,
    pub intercept_hp_max: i16,
    pub emp_pulse_disable_ticks: u16,
    pub emp_slow_bps: i16,
    pub emp_slow_ticks: u16,
    pub flags: u8,
    pub muzzle_local_cm: OffsetCm3,
}

impl NativeWeaponSlot {
    pub fn tick_cooldown(&mut self, rof_scale_bps: i32) {
        if !self.active || self.cooldown_remaining_ticks == 0 || rof_scale_bps <= 0 {
            return;
        }
        // At normal 10000 bps -> decrement 1 tick; at LowPower 50% RoF (5000 bps) -> caller gates or scales cooldown on fire.
        self.cooldown_remaining_ticks = self.cooldown_remaining_ticks.saturating_sub(1);
    }

    pub fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_bool(self.active)?;
        w.write_u8(self.damage_type as u8)?;
        w.write_i32_le(self.base_damage_hp)?;
        w.write_u16_le(self.base_cooldown_ticks)?;
        w.write_u16_le(self.cooldown_remaining_ticks)?;
        w.write_i32_le(self.range_cm)?;
        w.write_i32_le(self.splash_radius_cm)?;
        w.write_i32_le(self.projectile_speed_cm_per_sec)?;
        w.write_i16_le(self.intercept_hp_max)?;
        w.write_u16_le(self.emp_pulse_disable_ticks)?;
        w.write_i16_le(self.emp_slow_bps)?;
        w.write_u16_le(self.emp_slow_ticks)?;
        w.write_u8(self.flags)?;
        w.write_i32_le(self.muzzle_local_cm.x_cm)?;
        w.write_i32_le(self.muzzle_local_cm.y_cm)?;
        w.write_i32_le(self.muzzle_local_cm.z_cm)?;
        Ok(())
    }

    pub fn read_from_snapshot(r: &mut SnapshotReader<'_>) -> Result<Self, SnapshotError> {
        let active = r.read_bool()?;
        let damage_type =
            WeaponDamageType::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
        let base_damage_hp = r.read_i32_le()?;
        let base_cooldown_ticks = r.read_u16_le()?;
        let cooldown_remaining_ticks = r.read_u16_le()?;
        let range_cm = r.read_i32_le()?;
        let splash_radius_cm = r.read_i32_le()?;
        let projectile_speed_cm_per_sec = r.read_i32_le()?;
        let intercept_hp_max = r.read_i16_le()?;
        let emp_pulse_disable_ticks = r.read_u16_le()?;
        let emp_slow_bps = r.read_i16_le()?;
        let emp_slow_ticks = r.read_u16_le()?;
        let flags = r.read_u8()?;
        let muzzle_local_cm = OffsetCm3::new(r.read_i32_le()?, r.read_i32_le()?, r.read_i32_le()?);
        Ok(Self {
            active,
            damage_type,
            base_damage_hp,
            base_cooldown_ticks,
            cooldown_remaining_ticks,
            range_cm,
            splash_radius_cm,
            projectile_speed_cm_per_sec,
            intercept_hp_max,
            emp_pulse_disable_ticks,
            emp_slow_bps,
            emp_slow_ticks,
            flags,
            muzzle_local_cm,
        })
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u8(u8::from(self.active));
        h.write_u8(self.damage_type as u8);
        h.write_i32_le(self.base_damage_hp);
        h.write_u16_le(self.base_cooldown_ticks);
        h.write_u16_le(self.cooldown_remaining_ticks);
        h.write_i32_le(self.range_cm);
        h.write_i32_le(self.splash_radius_cm);
        h.write_i32_le(self.projectile_speed_cm_per_sec);
        h.write_i16_le(self.intercept_hp_max);
        h.write_u16_le(self.emp_pulse_disable_ticks);
        h.write_i16_le(self.emp_slow_bps);
        h.write_u16_le(self.emp_slow_ticks);
        h.write_u8(self.flags);
        h.write_i32_le(self.muzzle_local_cm.x_cm);
        h.write_i32_le(self.muzzle_local_cm.y_cm);
        h.write_i32_le(self.muzzle_local_cm.z_cm);
    }
}

/// Fixed-capacity `Fireport Proxy` supporting up to `6` garrisoned / embarked infantry weapons
/// (`6` for `2x2`/`3x3` Bunkers & Civilian Buildings, `4` for `hfs_tbm_tunnel_hub`, `2` for IFVs, `1` for Hovercraft).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct FireportProxyState {
    pub max_ports: u8,
    pub occupied_count: u8,
    pub passenger_ids: [u32; 6],
    pub proxy_weapons: [NativeWeaponSlot; 6],
}

impl FireportProxyState {
    pub fn with_capacity(max_ports: u8) -> Self {
        Self {
            max_ports: max_ports.min(MAX_FIREPORT_SLOTS as u8),
            occupied_count: 0,
            passenger_ids: [INVALID_ENTITY_ID; 6],
            proxy_weapons: [NativeWeaponSlot::default(); 6],
        }
    }

    pub fn try_embark(
        &mut self,
        passenger_id: u32,
        mut weapon: NativeWeaponSlot,
        port_offset_cm: OffsetCm3,
    ) -> bool {
        if passenger_id == INVALID_ENTITY_ID || self.occupied_count >= self.max_ports {
            return false;
        }
        let slot = self.occupied_count as u32;
        weapon.active = true;
        weapon.muzzle_local_cm = port_offset_cm;
        self.passenger_ids[slot as usize] = passenger_id;
        self.proxy_weapons[slot as usize] = weapon;
        self.occupied_count += 1;
        true
    }

    pub fn evacuate_all(&mut self, out_passengers: &mut [u32; 6]) -> u8 {
        let count = self.occupied_count;
        let mut i: u32 = 0;
        while i < (count as u32) {
            out_passengers[i as usize] = self.passenger_ids[i as usize];
            self.passenger_ids[i as usize] = INVALID_ENTITY_ID;
            self.proxy_weapons[i as usize] = NativeWeaponSlot::default();
            i += 1;
        }
        self.occupied_count = 0;
        count
    }

    pub fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_u8(self.max_ports)?;
        w.write_u8(self.occupied_count)?;
        let mut i: u32 = 0;
        while i < MAX_FIREPORT_SLOTS {
            w.write_u32_le(self.passenger_ids[i as usize])?;
            self.proxy_weapons[i as usize].write_to_snapshot(w)?;
            i += 1;
        }
        Ok(())
    }

    pub fn read_from_snapshot(r: &mut SnapshotReader<'_>) -> Result<Self, SnapshotError> {
        let max_ports = r.read_u8()?;
        let occupied_count = r.read_u8()?;
        if max_ports > (MAX_FIREPORT_SLOTS as u8) || occupied_count > max_ports {
            return Err(SnapshotError::InvalidData);
        }
        let mut passenger_ids = [INVALID_ENTITY_ID; 6];
        let mut proxy_weapons = [NativeWeaponSlot::default(); 6];
        let mut i: u32 = 0;
        while i < MAX_FIREPORT_SLOTS {
            passenger_ids[i as usize] = r.read_u32_le()?;
            proxy_weapons[i as usize] = NativeWeaponSlot::read_from_snapshot(r)?;
            i += 1;
        }
        Ok(Self {
            max_ports,
            occupied_count,
            passenger_ids,
            proxy_weapons,
        })
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u8(self.max_ports);
        h.write_u8(self.occupied_count);
        let mut i: u32 = 0;
        while i < MAX_FIREPORT_SLOTS {
            h.write_u32_le(self.passenger_ids[i as usize]);
            self.proxy_weapons[i as usize].hash_into(h);
            i += 1;
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct EntityState {
    pub entity_id: u32,
    pub prototype_hash_id: u32,
    pub archetype_id: u16,
    pub owner_slot: u8,
    pub team_id: u8,
    pub kind: EntityKind,
    pub domain: NavDomain,
    pub altitude_band: AltitudeBand,
    pub production_category: ProductionCategory,
    pub armor_class: ArmorClass,
    pub stance: UnitStance,
    pub status_flags: u8,
    pub upgrade_flags: u8,

    // Spatial Z-up cm & centidegree orientation
    pub pos_x_cm: i32,
    pub pos_y_cm: i32,
    pub pos_z_cm: i32,
    pub footprint_x0: u16,
    pub footprint_y0: u16,
    pub footprint_w: u8,
    pub footprint_h: u8,
    pub hull_yaw_cdeg: i16,
    pub turret_yaw_cdeg: i16,
    pub pitch_cdeg: i16,
    pub roll_cdeg: i16,

    // Health, Shields, Construction, Squad & Veterancy
    pub hp_current: i32,
    pub hp_max_base: i32,
    pub hp_max_effective: i32,
    pub shield_current: i32,
    pub shield_max: i32,
    pub in_flight_projected_damage: i32,
    pub build_progress_bps: u16,
    pub is_scaffold: bool,
    pub squad_alive: u8,
    pub squad_max: u8,
    pub veterancy_rank: VeterancyRank,
    pub veterancy_xp_credits: i32,
    pub base_cost_credits: i32,

    // Sensors, Stealth, Power, APS, Ammo & Role markers
    pub base_speed_cm_per_sec: i32,
    pub current_speed_cm_per_sec: i32,
    pub sight_radius_cm: i32,
    pub radar_radius_cm: i32,
    pub thermal_radius_cm: i32,
    pub ew_jam_radius_cm: i32,
    pub stealth_detect_radius_cm: i32,
    pub cloak_mode: CloakMode,
    pub radar_stealth: bool,
    pub has_ghost_frequency_doctrine: bool,
    pub stealth_fire_reveal_ticks: u16,
    pub aps_cooldown_max_ticks: u16,
    pub aps_cooldown_remaining_ticks: u16,
    pub ammo_current: u8,
    pub ammo_max: u8,
    pub explicit_target_entity_id: u32,
    pub ghost_target_entity_id: u32,
    pub ghost_target_x_cm: i32,
    pub ghost_target_y_cm: i32,
    pub power_output_base: i32,
    pub power_draw: i32,
    pub build_radius_tiles: u8,
    pub rvo_mass: u8,
    pub clearance_tier: u8,
    pub emp_disabled_ticks: u16,
    pub emp_grace_ticks: u16,
    pub emp_slow_ticks: u16,
    pub emp_slow_bps: i16,
    pub minefield_recharge_ticks: u16,
    pub out_of_combat_ticks: u16,
    pub target_mark_ticks: u16,
    pub hit_flash_ticks: u8,
    pub recoil_ticks: u8,
    pub ability_cooldown_ticks: [u16; 2],
    pub attack_ground_active: bool,
    pub attack_ground_x_cm: i32,
    pub attack_ground_y_cm: i32,
    pub beam_cascade_stacks: u8,
    pub beam_cascade_target_id: u32,

    pub is_vital_hq_or_mcr: bool,
    pub is_hq_structure: bool,
    pub is_mcr_unit: bool,
    pub is_war_factory: bool,
    pub is_refinery: bool,
    pub is_harvester: bool,
    pub is_engineer: bool,
    pub is_radar: bool,
    pub is_tactical_dome: bool,
    pub is_superweapon: bool,
    pub is_late_econ: bool,
    pub is_energy_defense: bool,
    pub is_rich_supply_node: bool,
    pub remaining_supply_credits: i32,

    // Weapons: <= 2 native weapons + Fireport Proxy
    pub native_weapon_count: u8,
    pub native_weapons: [NativeWeaponSlot; 2],
    pub fireport_proxy: FireportProxyState,
}

impl EntityState {
    pub const fn is_completed_structure(&self) -> bool {
        matches!(self.kind, EntityKind::Structure)
            && !self.is_scaffold
            && self.build_progress_bps >= 10_000
    }

    /// Recomputes `hp_max_effective` from `hp_max_base`, `veterancy_rank`, and `Fortified_Masonry` (`+25%`),
    /// scaling `hp_current` proportionally or clamping safely.
    pub fn recompute_effective_max_hp(&mut self, preserve_ratio: bool) {
        let old_max = self.hp_max_effective.max(1);
        let mut mult_bps: i64 = self.veterancy_rank.max_hp_multiplier_bps() as i64;
        if (self.upgrade_flags & BuildingUpgradeFlags::FORTIFIED_MASONRY) != 0 {
            mult_bps += 2_500;
        }
        let new_max = (((self.hp_max_base.max(1) as i64) * mult_bps) / (BPS_SCALE as i64))
            .max(1)
            .min(i32::MAX as i64) as i32;
        self.hp_max_effective = new_max;
        if preserve_ratio {
            self.hp_current = (((self.hp_current as i64) * (new_max as i64)) / (old_max as i64))
                .clamp(1, new_max as i64) as i32;
        } else if self.hp_current > new_max {
            self.hp_current = new_max;
        }
        self.recompute_squad_alive();
    }

    /// Updates `squad_alive` (`1..=squad_max` while `hp_current > 0`, `0` when dead) from HP fraction.
    pub fn recompute_squad_alive(&mut self) {
        if self.hp_current <= 0 {
            self.squad_alive = 0;
            return;
        }
        let max_models = self.squad_max.max(1);
        if max_models == 1 {
            self.squad_alive = 1;
            return;
        }
        let max_hp = self.hp_max_effective.max(1) as i64;
        let alive = (((self.hp_current as i64) * (max_models as i64) + (max_hp - 1)) / max_hp)
            .clamp(1, max_models as i64) as u8;
        self.squad_alive = alive;
    }

    /// Awards combat kill XP (`victim_cost_credits`) and promotes veterancy (`Rookie -> Veteran -> Elite -> Heroic`).
    pub fn award_combat_xp(&mut self, victim_cost_credits: i32) -> bool {
        if victim_cost_credits <= 0 || self.kind != EntityKind::Unit {
            return false;
        }
        self.veterancy_xp_credits = self
            .veterancy_xp_credits
            .saturating_add(victim_cost_credits);
        let next_rank =
            VeterancyRank::from_xp_credits(self.veterancy_xp_credits, self.base_cost_credits);
        if next_rank > self.veterancy_rank {
            self.veterancy_rank = next_rank;
            self.recompute_effective_max_hp(true);
            true
        } else {
            false
        }
    }

    /// `SPEC.md` §5.3: `Sensor_Mast_Extension` grants `+3t` (`+900 cm`) sight/radar radius & `Detect(8t)` (`2400 cm`).
    pub const fn effective_sight_radius_cm(&self) -> i32 {
        if (self.upgrade_flags & BuildingUpgradeFlags::SENSOR_MAST_EXTENSION) != 0 {
            self.sight_radius_cm.saturating_add(900)
        } else {
            self.sight_radius_cm
        }
    }

    pub const fn effective_radar_radius_cm(&self) -> i32 {
        if (self.status_flags & EntityStatusFlags::EMCON_ACTIVE) != 0 {
            return 0;
        }
        if (self.upgrade_flags & BuildingUpgradeFlags::SENSOR_MAST_EXTENSION) != 0 {
            self.radar_radius_cm.saturating_add(900)
        } else {
            self.radar_radius_cm
        }
    }

    pub const fn effective_stealth_detect_radius_cm(&self) -> i32 {
        let base = if (self.upgrade_flags & BuildingUpgradeFlags::SENSOR_MAST_EXTENSION) != 0 {
            if self.stealth_detect_radius_cm < 2_400 {
                2_400
            } else {
                self.stealth_detect_radius_cm.saturating_add(900)
            }
        } else {
            self.stealth_detect_radius_cm
        };
        if self.has_ghost_frequency_doctrine && base > 0 {
            base.saturating_add(600)
        } else {
            base
        }
    }

    pub const fn effective_ew_jam_radius_cm(&self) -> i32 {
        if (self.status_flags & EntityStatusFlags::EMCON_ACTIVE) != 0 {
            return 0;
        }
        if self.has_ghost_frequency_doctrine && self.ew_jam_radius_cm > 0 {
            self.ew_jam_radius_cm.saturating_add(600)
        } else {
            self.ew_jam_radius_cm
        }
    }

    /// `SPEC.md` §4.2: Attacking breaks cloak for `60t` (`3.0s`) — reduced to `40t` (`2.0s`) with `Ghost_Frequency`.
    pub fn trigger_weapon_fire_stealth_reveal(&mut self) {
        let reveal_ticks: u16 = if self.has_ghost_frequency_doctrine {
            40
        } else {
            60
        };
        if self.stealth_fire_reveal_ticks < reveal_ticks {
            self.stealth_fire_reveal_ticks = reveal_ticks;
        }
        self.status_flags &= !EntityStatusFlags::STEALTHED;
    }

    /// Evaluates whether this entity currently satisfies its intrinsic cloak conditions
    /// (before enemy proximity `<= 750 cm` or dedicated detector reveal checks).
    pub fn satisfies_intrinsic_cloak(&self) -> bool {
        if self.hp_current <= 0
            || self.emp_disabled_ticks > 0
            || self.stealth_fire_reveal_ticks > 0
            || self.is_scaffold
        {
            return false;
        }
        match self.cloak_mode {
            CloakMode::None => false,
            CloakMode::MobileCloak => true,
            CloakMode::StationaryOnly => self.current_speed_cm_per_sec <= 0,
            CloakMode::ChameleonHalfSpeed => {
                let max_spd = self.effective_speed_cm_per_sec();
                self.current_speed_cm_per_sec <= 0
                    || (self.current_speed_cm_per_sec as i64) * 2 <= (max_spd as i64)
            }
        }
    }

    pub fn effective_dps_multiplier_bps(&self) -> i32 {
        self.veterancy_rank.dps_multiplier_bps()
    }

    pub fn effective_speed_cm_per_sec(&self) -> i32 {
        let rank_bps = self.veterancy_rank.speed_multiplier_bps() as i64;
        let slow_bps: i64 = if self.emp_slow_ticks > 0 {
            (BPS_SCALE - (self.emp_slow_bps as i32)).max(2_000) as i64
        } else {
            BPS_SCALE as i64
        };
        if self.emp_disabled_ticks > 0 {
            return 0;
        }
        let scaled = (((self.base_speed_cm_per_sec as i64) * rank_bps) / (BPS_SCALE as i64)
            * slow_bps)
            / (BPS_SCALE as i64);
        scaled.max(0) as i32
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u32_le(self.entity_id);
        h.write_u32_le(self.prototype_hash_id);
        h.write_u16_le(self.archetype_id);
        h.write_u8(self.owner_slot);
        h.write_u8(self.team_id);
        h.write_u8(self.kind as u8);
        h.write_u8(self.domain as u8);
        h.write_u8(self.altitude_band as u8);
        h.write_u8(self.production_category as u8);
        h.write_u8(self.armor_class as u8);
        h.write_u8(self.stance as u8);
        h.write_u8(self.status_flags);
        h.write_u8(self.upgrade_flags);

        h.write_i32_le(self.pos_x_cm);
        h.write_i32_le(self.pos_y_cm);
        h.write_i32_le(self.pos_z_cm);
        h.write_u16_le(self.footprint_x0);
        h.write_u16_le(self.footprint_y0);
        h.write_u8(self.footprint_w);
        h.write_u8(self.footprint_h);
        h.write_i16_le(self.hull_yaw_cdeg);
        h.write_i16_le(self.turret_yaw_cdeg);
        h.write_i16_le(self.pitch_cdeg);
        h.write_i16_le(self.roll_cdeg);

        h.write_i32_le(self.hp_current);
        h.write_i32_le(self.hp_max_base);
        h.write_i32_le(self.hp_max_effective);
        h.write_i32_le(self.shield_current);
        h.write_i32_le(self.shield_max);
        h.write_i32_le(self.in_flight_projected_damage);
        h.write_u16_le(self.build_progress_bps);
        h.write_u8(u8::from(self.is_scaffold));
        h.write_u8(self.squad_alive);
        h.write_u8(self.squad_max);
        h.write_u8(self.veterancy_rank as u8);
        h.write_i32_le(self.veterancy_xp_credits);
        h.write_i32_le(self.base_cost_credits);

        h.write_i32_le(self.base_speed_cm_per_sec);
        h.write_i32_le(self.current_speed_cm_per_sec);
        h.write_i32_le(self.sight_radius_cm);
        h.write_i32_le(self.radar_radius_cm);
        h.write_i32_le(self.thermal_radius_cm);
        h.write_i32_le(self.ew_jam_radius_cm);
        h.write_i32_le(self.stealth_detect_radius_cm);
        h.write_u8(self.cloak_mode as u8);
        h.write_u8(u8::from(self.radar_stealth));
        h.write_u8(u8::from(self.has_ghost_frequency_doctrine));
        h.write_u16_le(self.stealth_fire_reveal_ticks);
        h.write_u16_le(self.aps_cooldown_max_ticks);
        h.write_u16_le(self.aps_cooldown_remaining_ticks);
        h.write_u8(self.ammo_current);
        h.write_u8(self.ammo_max);
        h.write_u32_le(self.explicit_target_entity_id);
        h.write_u32_le(self.ghost_target_entity_id);
        h.write_i32_le(self.ghost_target_x_cm);
        h.write_i32_le(self.ghost_target_y_cm);
        h.write_i32_le(self.power_output_base);
        h.write_i32_le(self.power_draw);
        h.write_u8(self.build_radius_tiles);
        h.write_u8(self.rvo_mass);
        h.write_u8(self.clearance_tier);
        h.write_u16_le(self.emp_disabled_ticks);
        h.write_u16_le(self.emp_grace_ticks);
        h.write_u16_le(self.emp_slow_ticks);
        h.write_i16_le(self.emp_slow_bps);
        h.write_u16_le(self.minefield_recharge_ticks);
        h.write_u16_le(self.out_of_combat_ticks);
        h.write_u16_le(self.target_mark_ticks);
        h.write_u8(self.hit_flash_ticks);
        h.write_u8(self.recoil_ticks);
        h.write_u16_le(self.ability_cooldown_ticks[0]);
        h.write_u16_le(self.ability_cooldown_ticks[1]);
        h.write_u8(u8::from(self.attack_ground_active));
        h.write_i32_le(self.attack_ground_x_cm);
        h.write_i32_le(self.attack_ground_y_cm);
        h.write_u8(self.beam_cascade_stacks);
        h.write_u32_le(self.beam_cascade_target_id);

        h.write_u8(u8::from(self.is_vital_hq_or_mcr));
        h.write_u8(u8::from(self.is_hq_structure));
        h.write_u8(u8::from(self.is_mcr_unit));
        h.write_u8(u8::from(self.is_war_factory));
        h.write_u8(u8::from(self.is_refinery));
        h.write_u8(u8::from(self.is_harvester));
        h.write_u8(u8::from(self.is_engineer));
        h.write_u8(u8::from(self.is_radar));
        h.write_u8(u8::from(self.is_tactical_dome));
        h.write_u8(u8::from(self.is_superweapon));
        h.write_u8(u8::from(self.is_late_econ));
        h.write_u8(u8::from(self.is_energy_defense));
        h.write_u8(u8::from(self.is_rich_supply_node));
        h.write_i32_le(self.remaining_supply_credits);

        h.write_u8(self.native_weapon_count);
        self.native_weapons[0].hash_into(h);
        self.native_weapons[1].hash_into(h);
        self.fireport_proxy.hash_into(h);
    }
}

impl SnapshotSerialize for EntityState {
    fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_u32_le(self.entity_id)?;
        w.write_u32_le(self.prototype_hash_id)?;
        w.write_u16_le(self.archetype_id)?;
        w.write_u8(self.owner_slot)?;
        w.write_u8(self.team_id)?;
        w.write_u8(self.kind as u8)?;
        w.write_u8(self.domain as u8)?;
        w.write_u8(self.altitude_band as u8)?;
        w.write_u8(self.production_category as u8)?;
        w.write_u8(self.armor_class as u8)?;
        w.write_u8(self.stance as u8)?;
        w.write_u8(self.status_flags)?;
        w.write_u8(self.upgrade_flags)?;

        w.write_i32_le(self.pos_x_cm)?;
        w.write_i32_le(self.pos_y_cm)?;
        w.write_i32_le(self.pos_z_cm)?;
        w.write_u16_le(self.footprint_x0)?;
        w.write_u16_le(self.footprint_y0)?;
        w.write_u8(self.footprint_w)?;
        w.write_u8(self.footprint_h)?;
        w.write_i16_le(self.hull_yaw_cdeg)?;
        w.write_i16_le(self.turret_yaw_cdeg)?;
        w.write_i16_le(self.pitch_cdeg)?;
        w.write_i16_le(self.roll_cdeg)?;

        w.write_i32_le(self.hp_current)?;
        w.write_i32_le(self.hp_max_base)?;
        w.write_i32_le(self.hp_max_effective)?;
        w.write_i32_le(self.shield_current)?;
        w.write_i32_le(self.shield_max)?;
        w.write_i32_le(self.in_flight_projected_damage)?;
        w.write_u16_le(self.build_progress_bps)?;
        w.write_bool(self.is_scaffold)?;
        w.write_u8(self.squad_alive)?;
        w.write_u8(self.squad_max)?;
        w.write_u8(self.veterancy_rank as u8)?;
        w.write_i32_le(self.veterancy_xp_credits)?;
        w.write_i32_le(self.base_cost_credits)?;

        w.write_i32_le(self.base_speed_cm_per_sec)?;
        w.write_i32_le(self.current_speed_cm_per_sec)?;
        w.write_i32_le(self.sight_radius_cm)?;
        w.write_i32_le(self.radar_radius_cm)?;
        w.write_i32_le(self.thermal_radius_cm)?;
        w.write_i32_le(self.ew_jam_radius_cm)?;
        w.write_i32_le(self.stealth_detect_radius_cm)?;
        w.write_u8(self.cloak_mode as u8)?;
        w.write_bool(self.radar_stealth)?;
        w.write_bool(self.has_ghost_frequency_doctrine)?;
        w.write_u16_le(self.stealth_fire_reveal_ticks)?;
        w.write_u16_le(self.aps_cooldown_max_ticks)?;
        w.write_u16_le(self.aps_cooldown_remaining_ticks)?;
        w.write_u8(self.ammo_current)?;
        w.write_u8(self.ammo_max)?;
        w.write_u32_le(self.explicit_target_entity_id)?;
        w.write_u32_le(self.ghost_target_entity_id)?;
        w.write_i32_le(self.ghost_target_x_cm)?;
        w.write_i32_le(self.ghost_target_y_cm)?;
        w.write_i32_le(self.power_output_base)?;
        w.write_i32_le(self.power_draw)?;
        w.write_u8(self.build_radius_tiles)?;
        w.write_u8(self.rvo_mass)?;
        w.write_u8(self.clearance_tier)?;
        w.write_u16_le(self.emp_disabled_ticks)?;
        w.write_u16_le(self.emp_grace_ticks)?;
        w.write_u16_le(self.emp_slow_ticks)?;
        w.write_i16_le(self.emp_slow_bps)?;
        w.write_u16_le(self.minefield_recharge_ticks)?;
        w.write_u16_le(self.out_of_combat_ticks)?;
        w.write_u16_le(self.target_mark_ticks)?;
        w.write_u8(self.hit_flash_ticks)?;
        w.write_u8(self.recoil_ticks)?;
        w.write_u16_le(self.ability_cooldown_ticks[0])?;
        w.write_u16_le(self.ability_cooldown_ticks[1])?;
        w.write_bool(self.attack_ground_active)?;
        w.write_i32_le(self.attack_ground_x_cm)?;
        w.write_i32_le(self.attack_ground_y_cm)?;
        w.write_u8(self.beam_cascade_stacks)?;
        w.write_u32_le(self.beam_cascade_target_id)?;

        w.write_bool(self.is_vital_hq_or_mcr)?;
        w.write_bool(self.is_hq_structure)?;
        w.write_bool(self.is_mcr_unit)?;
        w.write_bool(self.is_war_factory)?;
        w.write_bool(self.is_refinery)?;
        w.write_bool(self.is_harvester)?;
        w.write_bool(self.is_engineer)?;
        w.write_bool(self.is_radar)?;
        w.write_bool(self.is_tactical_dome)?;
        w.write_bool(self.is_superweapon)?;
        w.write_bool(self.is_late_econ)?;
        w.write_bool(self.is_energy_defense)?;
        w.write_bool(self.is_rich_supply_node)?;
        w.write_i32_le(self.remaining_supply_credits)?;

        w.write_u8(self.native_weapon_count)?;
        self.native_weapons[0].write_to_snapshot(w)?;
        self.native_weapons[1].write_to_snapshot(w)?;
        self.fireport_proxy.write_to_snapshot(w)?;
        Ok(())
    }

    fn read_from_snapshot(r: &mut SnapshotReader<'_>) -> Result<Self, SnapshotError> {
        let entity_id = r.read_u32_le()?;
        let prototype_hash_id = r.read_u32_le()?;
        let archetype_id = r.read_u16_le()?;
        let owner_slot = r.read_u8()?;
        let team_id = r.read_u8()?;
        let kind = EntityKind::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
        let domain = match r.read_u8()? {
            0 => NavDomain::Ground,
            1 => NavDomain::Naval,
            2 => NavDomain::Amphibious,
            3 => NavDomain::Air,
            _ => return Err(SnapshotError::InvalidData),
        };
        let altitude_band = match r.read_u8()? {
            0 => AltitudeBand::Surface,
            1 => AltitudeBand::LowAlt,
            2 => AltitudeBand::HighAlt,
            _ => return Err(SnapshotError::InvalidData),
        };
        let production_category =
            ProductionCategory::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
        let armor_class = ArmorClass::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
        let stance = UnitStance::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
        let status_flags = r.read_u8()?;
        let upgrade_flags = r.read_u8()?;

        let pos_x_cm = r.read_i32_le()?;
        let pos_y_cm = r.read_i32_le()?;
        let pos_z_cm = r.read_i32_le()?;
        let footprint_x0 = r.read_u16_le()?;
        let footprint_y0 = r.read_u16_le()?;
        let footprint_w = r.read_u8()?;
        let footprint_h = r.read_u8()?;
        let hull_yaw_cdeg = r.read_i16_le()?;
        let turret_yaw_cdeg = r.read_i16_le()?;
        let pitch_cdeg = r.read_i16_le()?;
        let roll_cdeg = r.read_i16_le()?;

        let hp_current = r.read_i32_le()?;
        let hp_max_base = r.read_i32_le()?;
        let hp_max_effective = r.read_i32_le()?;
        let shield_current = r.read_i32_le()?;
        let shield_max = r.read_i32_le()?;
        let in_flight_projected_damage = r.read_i32_le()?;
        let build_progress_bps = r.read_u16_le()?;
        let is_scaffold = r.read_bool()?;
        let squad_alive = r.read_u8()?;
        let squad_max = r.read_u8()?;
        let veterancy_rank =
            VeterancyRank::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
        let veterancy_xp_credits = r.read_i32_le()?;
        let base_cost_credits = r.read_i32_le()?;

        let base_speed_cm_per_sec = r.read_i32_le()?;
        let current_speed_cm_per_sec = r.read_i32_le()?;
        let sight_radius_cm = r.read_i32_le()?;
        let radar_radius_cm = r.read_i32_le()?;
        let thermal_radius_cm = r.read_i32_le()?;
        let ew_jam_radius_cm = r.read_i32_le()?;
        let stealth_detect_radius_cm = r.read_i32_le()?;
        let cloak_mode = CloakMode::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
        let radar_stealth = r.read_bool()?;
        let has_ghost_frequency_doctrine = r.read_bool()?;
        let stealth_fire_reveal_ticks = r.read_u16_le()?;
        let aps_cooldown_max_ticks = r.read_u16_le()?;
        let aps_cooldown_remaining_ticks = r.read_u16_le()?;
        let ammo_current = r.read_u8()?;
        let ammo_max = r.read_u8()?;
        let explicit_target_entity_id = r.read_u32_le()?;
        let ghost_target_entity_id = r.read_u32_le()?;
        let ghost_target_x_cm = r.read_i32_le()?;
        let ghost_target_y_cm = r.read_i32_le()?;
        let power_output_base = r.read_i32_le()?;
        let power_draw = r.read_i32_le()?;
        let build_radius_tiles = r.read_u8()?;
        let rvo_mass = r.read_u8()?;
        let clearance_tier = r.read_u8()?;
        let emp_disabled_ticks = r.read_u16_le()?;
        let emp_grace_ticks = r.read_u16_le()?;
        let emp_slow_ticks = r.read_u16_le()?;
        let emp_slow_bps = r.read_i16_le()?;
        let minefield_recharge_ticks = r.read_u16_le()?;
        let out_of_combat_ticks = r.read_u16_le()?;
        let target_mark_ticks = r.read_u16_le()?;
        let hit_flash_ticks = r.read_u8()?;
        let recoil_ticks = r.read_u8()?;
        let ability_cd0 = r.read_u16_le()?;
        let ability_cd1 = r.read_u16_le()?;
        let attack_ground_active = r.read_bool()?;
        let attack_ground_x_cm = r.read_i32_le()?;
        let attack_ground_y_cm = r.read_i32_le()?;
        let beam_cascade_stacks = r.read_u8()?;
        let beam_cascade_target_id = r.read_u32_le()?;

        let is_vital_hq_or_mcr = r.read_bool()?;
        let is_hq_structure = r.read_bool()?;
        let is_mcr_unit = r.read_bool()?;
        let is_war_factory = r.read_bool()?;
        let is_refinery = r.read_bool()?;
        let is_harvester = r.read_bool()?;
        let is_engineer = r.read_bool()?;
        let is_radar = r.read_bool()?;
        let is_tactical_dome = r.read_bool()?;
        let is_superweapon = r.read_bool()?;
        let is_late_econ = r.read_bool()?;
        let is_energy_defense = r.read_bool()?;
        let is_rich_supply_node = r.read_bool()?;
        let remaining_supply_credits = r.read_i32_le()?;

        let native_weapon_count = r.read_u8()?;
        if (native_weapon_count as u32) > MAX_NATIVE_WEAPON_SLOTS {
            return Err(SnapshotError::InvalidData);
        }
        let w0 = NativeWeaponSlot::read_from_snapshot(r)?;
        let w1 = NativeWeaponSlot::read_from_snapshot(r)?;
        let fireport_proxy = FireportProxyState::read_from_snapshot(r)?;

        Ok(Self {
            entity_id,
            prototype_hash_id,
            archetype_id,
            owner_slot,
            team_id,
            kind,
            domain,
            altitude_band,
            production_category,
            armor_class,
            stance,
            status_flags,
            upgrade_flags,
            pos_x_cm,
            pos_y_cm,
            pos_z_cm,
            footprint_x0,
            footprint_y0,
            footprint_w,
            footprint_h,
            hull_yaw_cdeg,
            turret_yaw_cdeg,
            pitch_cdeg,
            roll_cdeg,
            hp_current,
            hp_max_base,
            hp_max_effective,
            shield_current,
            shield_max,
            in_flight_projected_damage,
            build_progress_bps,
            is_scaffold,
            squad_alive,
            squad_max,
            veterancy_rank,
            veterancy_xp_credits,
            base_cost_credits,
            base_speed_cm_per_sec,
            current_speed_cm_per_sec,
            sight_radius_cm,
            radar_radius_cm,
            thermal_radius_cm,
            ew_jam_radius_cm,
            stealth_detect_radius_cm,
            cloak_mode,
            radar_stealth,
            has_ghost_frequency_doctrine,
            stealth_fire_reveal_ticks,
            aps_cooldown_max_ticks,
            aps_cooldown_remaining_ticks,
            ammo_current,
            ammo_max,
            explicit_target_entity_id,
            ghost_target_entity_id,
            ghost_target_x_cm,
            ghost_target_y_cm,
            power_output_base,
            power_draw,
            build_radius_tiles,
            rvo_mass,
            clearance_tier,
            emp_disabled_ticks,
            emp_grace_ticks,
            emp_slow_ticks,
            emp_slow_bps,
            minefield_recharge_ticks,
            out_of_combat_ticks,
            target_mark_ticks,
            hit_flash_ticks,
            recoil_ticks,
            ability_cooldown_ticks: [ability_cd0, ability_cd1],
            attack_ground_active,
            attack_ground_x_cm,
            attack_ground_y_cm,
            beam_cascade_stacks,
            beam_cascade_target_id,
            is_vital_hq_or_mcr,
            is_hq_structure,
            is_mcr_unit,
            is_war_factory,
            is_refinery,
            is_harvester,
            is_engineer,
            is_radar,
            is_tactical_dome,
            is_superweapon,
            is_late_econ,
            is_energy_defense,
            is_rich_supply_node,
            remaining_supply_credits,
            native_weapon_count,
            native_weapons: [w0, w1],
            fireport_proxy,
        })
    }
}
