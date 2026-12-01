use crate::combat::airfield_fsm::{can_weapon_engage_entity, can_weapon_intercept_ordnance};
use crate::combat::sensor_grid_4hz::SensorGrid4Hz;
use crate::data::balance_matrix::{
    ArmorClass, BPS_SCALE, BalanceMatrix, CoverState, ImpactArc, WeaponDamageType,
};
use crate::data::faction_registry::AltitudeBand;
use crate::math::lut_trig::{angle_delta_cdeg, atan2_cm};
use crate::pathfinding::terrain_grid::TerrainGrid;
use crate::pathfinding::tile_packed::{NavDomain, TileCoverKind, TileSlopeKind};
use crate::serialization::codec::DeterministicXxh64;
use crate::serialization::lz4_snapshot::{SnapshotError, SnapshotReader, SnapshotWriter};
use crate::world::economy_production::{MAX_PLAYERS, PowerGridTier};
use crate::world::entity::{
    BuildingUpgradeFlags, EntityKind, EntityState, EntityStatusFlags, NEUTRAL_OWNER_SLOT,
    NativeWeaponSlot, WeaponSlotFlags,
};
use crate::world::sparse_set::{INVALID_ENTITY_ID, SparseSet};

pub const MAX_ACTIVE_PROJECTILES: u32 = 384;
pub const MAX_DELAYED_HITSCAN_OVERFLOW: u32 = 256;
pub const AT_KINETIC_INFANTRY_MINI_SPLASH_CM: i32 = 150; // 1.5 m infantry mini-splash
pub const APS_INTERCEPT_RADIUS_CM: i32 = 300; // 1.0 tile terminal APS trigger window
pub const EMCON_ARM_MIN_DEFLECT_DIST_CM: i32 = 750; // > 2.5 tiles (7.5 m) EMCON ARM deflection
pub const ALLIED_ARTILLERY_SPLASH_BPS: i32 = 2_500; // 25% friendly splash on Artillery/Thermobaric
pub const SUPERWEAPON_SELF_SPLASH_BPS: i32 = 5_000; // 50% self/allied splash on SW / SelfDetonate

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProjectileArchetype {
    #[default]
    Hitscan = 0,
    DirectApOccluded = 1,
    BallisticArc = 2,
}

impl ProjectileArchetype {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Hitscan),
            1 => Some(Self::DirectApOccluded),
            2 => Some(Self::BallisticArc),
            _ => None,
        }
    }
}

pub struct ProjectileFlags;

impl ProjectileFlags {
    pub const NONE: u8 = 0;
    pub const ENTITY_LOCKED: u8 = 1 << 0;
    pub const UNGUIDED_ATTACK_GROUND: u8 = 1 << 1;
    pub const HIGH_ALT_ORDNANCE: u8 = 1 << 2;
    pub const INTERCEPTABLE_ORDNANCE: u8 = 1 << 3;
    pub const ANTI_RADIATION_ARM: u8 = 1 << 4;
    pub const SUPERWEAPON_OR_SELF_DETONATE: u8 = 1 << 5;
    pub const CLEARS_COVER: u8 = 1 << 6;
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectileSlot {
    pub active: bool,
    pub projectile_uid: u32,
    pub archetype: ProjectileArchetype,
    pub damage_type: WeaponDamageType,
    pub flags: u8,
    pub shooter_entity_id: u32,
    pub shooter_owner_slot: u8,
    pub shooter_team_id: u8,
    pub shooter_elev_tier: u8,
    pub target_entity_id: u32,
    /// Exact 1-to-1 Overkill Avoidance reservation (`Lz4Snapshot`-serialized):
    /// subtracted cleanly on ANY termination (impact, occlusion, APS, CIWS, EMCON, TTL).
    pub reserved_target_id: u32,
    pub reserved_damage: i32,
    pub origin_x_cm: i32,
    pub origin_y_cm: i32,
    pub origin_z_cm: i32,
    pub pos_x_cm: i32,
    pub pos_y_cm: i32,
    pub pos_z_cm: i32,
    pub goal_x_cm: i32,
    pub goal_y_cm: i32,
    pub goal_z_cm: i32,
    pub speed_cm_per_tick: i32,
    pub arc_apex_z_cm: i32,
    pub raw_scaled_damage_hp: i32,
    pub splash_radius_cm: i32,
    pub intercept_hp_current: i16,
    pub intercept_hp_max: i16,
    pub emp_pulse_disable_ticks: u16,
    pub emp_slow_bps: i16,
    pub emp_slow_ticks: u16,
    pub elapsed_ticks: u16,
    pub total_flight_ticks: u16,
    pub ttl_ticks: u16,
}

impl ProjectileSlot {
    pub fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_bool(self.active)?;
        if !self.active {
            return Ok(());
        }
        w.write_u32_le(self.projectile_uid)?;
        w.write_u8(self.archetype as u8)?;
        w.write_u8(self.damage_type as u8)?;
        w.write_u8(self.flags)?;
        w.write_u32_le(self.shooter_entity_id)?;
        w.write_u8(self.shooter_owner_slot)?;
        w.write_u8(self.shooter_team_id)?;
        w.write_u8(self.shooter_elev_tier)?;
        w.write_u32_le(self.target_entity_id)?;
        w.write_u32_le(self.reserved_target_id)?;
        w.write_i32_le(self.reserved_damage)?;
        w.write_i32_le(self.origin_x_cm)?;
        w.write_i32_le(self.origin_y_cm)?;
        w.write_i32_le(self.origin_z_cm)?;
        w.write_i32_le(self.pos_x_cm)?;
        w.write_i32_le(self.pos_y_cm)?;
        w.write_i32_le(self.pos_z_cm)?;
        w.write_i32_le(self.goal_x_cm)?;
        w.write_i32_le(self.goal_y_cm)?;
        w.write_i32_le(self.goal_z_cm)?;
        w.write_i32_le(self.speed_cm_per_tick)?;
        w.write_i32_le(self.arc_apex_z_cm)?;
        w.write_i32_le(self.raw_scaled_damage_hp)?;
        w.write_i32_le(self.splash_radius_cm)?;
        w.write_i16_le(self.intercept_hp_current)?;
        w.write_i16_le(self.intercept_hp_max)?;
        w.write_u16_le(self.emp_pulse_disable_ticks)?;
        w.write_i16_le(self.emp_slow_bps)?;
        w.write_u16_le(self.emp_slow_ticks)?;
        w.write_u16_le(self.elapsed_ticks)?;
        w.write_u16_le(self.total_flight_ticks)?;
        w.write_u16_le(self.ttl_ticks)?;
        Ok(())
    }

    pub fn read_from_snapshot(r: &mut SnapshotReader<'_>) -> Result<Self, SnapshotError> {
        let active = r.read_bool()?;
        if !active {
            return Ok(Self::default());
        }
        let projectile_uid = r.read_u32_le()?;
        let archetype =
            ProjectileArchetype::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
        let damage_type =
            WeaponDamageType::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
        let flags = r.read_u8()?;
        let shooter_entity_id = r.read_u32_le()?;
        let shooter_owner_slot = r.read_u8()?;
        let shooter_team_id = r.read_u8()?;
        let shooter_elev_tier = r.read_u8()?;
        let target_entity_id = r.read_u32_le()?;
        let reserved_target_id = r.read_u32_le()?;
        let reserved_damage = r.read_i32_le()?;
        let origin_x_cm = r.read_i32_le()?;
        let origin_y_cm = r.read_i32_le()?;
        let origin_z_cm = r.read_i32_le()?;
        let pos_x_cm = r.read_i32_le()?;
        let pos_y_cm = r.read_i32_le()?;
        let pos_z_cm = r.read_i32_le()?;
        let goal_x_cm = r.read_i32_le()?;
        let goal_y_cm = r.read_i32_le()?;
        let goal_z_cm = r.read_i32_le()?;
        let speed_cm_per_tick = r.read_i32_le()?;
        let arc_apex_z_cm = r.read_i32_le()?;
        let raw_scaled_damage_hp = r.read_i32_le()?;
        let splash_radius_cm = r.read_i32_le()?;
        let intercept_hp_current = r.read_i16_le()?;
        let intercept_hp_max = r.read_i16_le()?;
        let emp_pulse_disable_ticks = r.read_u16_le()?;
        let emp_slow_bps = r.read_i16_le()?;
        let emp_slow_ticks = r.read_u16_le()?;
        let elapsed_ticks = r.read_u16_le()?;
        let total_flight_ticks = r.read_u16_le()?;
        let ttl_ticks = r.read_u16_le()?;
        Ok(Self {
            active: true,
            projectile_uid,
            archetype,
            damage_type,
            flags,
            shooter_entity_id,
            shooter_owner_slot,
            shooter_team_id,
            shooter_elev_tier,
            target_entity_id,
            reserved_target_id,
            reserved_damage,
            origin_x_cm,
            origin_y_cm,
            origin_z_cm,
            pos_x_cm,
            pos_y_cm,
            pos_z_cm,
            goal_x_cm,
            goal_y_cm,
            goal_z_cm,
            speed_cm_per_tick,
            arc_apex_z_cm,
            raw_scaled_damage_hp,
            splash_radius_cm,
            intercept_hp_current,
            intercept_hp_max,
            emp_pulse_disable_ticks,
            emp_slow_bps,
            emp_slow_ticks,
            elapsed_ticks,
            total_flight_ticks,
            ttl_ticks,
        })
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u8(u8::from(self.active));
        if !self.active {
            return;
        }
        h.write_u32_le(self.projectile_uid);
        h.write_u8(self.archetype as u8);
        h.write_u8(self.damage_type as u8);
        h.write_u8(self.flags);
        h.write_u32_le(self.shooter_entity_id);
        h.write_u8(self.shooter_owner_slot);
        h.write_u8(self.shooter_team_id);
        h.write_u8(self.shooter_elev_tier);
        h.write_u32_le(self.target_entity_id);
        h.write_u32_le(self.reserved_target_id);
        h.write_i32_le(self.reserved_damage);
        h.write_i32_le(self.origin_x_cm);
        h.write_i32_le(self.origin_y_cm);
        h.write_i32_le(self.origin_z_cm);
        h.write_i32_le(self.pos_x_cm);
        h.write_i32_le(self.pos_y_cm);
        h.write_i32_le(self.pos_z_cm);
        h.write_i32_le(self.goal_x_cm);
        h.write_i32_le(self.goal_y_cm);
        h.write_i32_le(self.goal_z_cm);
        h.write_i32_le(self.speed_cm_per_tick);
        h.write_i32_le(self.arc_apex_z_cm);
        h.write_i32_le(self.raw_scaled_damage_hp);
        h.write_i32_le(self.splash_radius_cm);
        h.write_i16_le(self.intercept_hp_current);
        h.write_i16_le(self.intercept_hp_max);
        h.write_u16_le(self.emp_pulse_disable_ticks);
        h.write_i16_le(self.emp_slow_bps);
        h.write_u16_le(self.emp_slow_ticks);
        h.write_u16_le(self.elapsed_ticks);
        h.write_u16_le(self.total_flight_ticks);
        h.write_u16_le(self.ttl_ticks);
    }
}

/// Overflow `Delayed-Tick Hitscan` entry used when all `384` visual projectile slots are full,
/// preserving exact arrival timing, `Overkill Avoidance` reservation, and `0` dropped damage!
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DelayedHitscanEntry {
    pub active: bool,
    pub remaining_delay_ticks: u16,
    pub damage_type: WeaponDamageType,
    pub flags: u8,
    pub shooter_entity_id: u32,
    pub shooter_owner_slot: u8,
    pub shooter_team_id: u8,
    pub origin_x_cm: i32,
    pub origin_y_cm: i32,
    pub target_entity_id: u32,
    pub reserved_target_id: u32,
    pub reserved_damage: i32,
    pub goal_x_cm: i32,
    pub goal_y_cm: i32,
    pub raw_scaled_damage_hp: i32,
    pub splash_radius_cm: i32,
    pub emp_pulse_disable_ticks: u16,
    pub emp_slow_bps: i16,
    pub emp_slow_ticks: u16,
}

impl DelayedHitscanEntry {
    pub fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_bool(self.active)?;
        if !self.active {
            return Ok(());
        }
        w.write_u16_le(self.remaining_delay_ticks)?;
        w.write_u8(self.damage_type as u8)?;
        w.write_u8(self.flags)?;
        w.write_u32_le(self.shooter_entity_id)?;
        w.write_u8(self.shooter_owner_slot)?;
        w.write_u8(self.shooter_team_id)?;
        w.write_i32_le(self.origin_x_cm)?;
        w.write_i32_le(self.origin_y_cm)?;
        w.write_u32_le(self.target_entity_id)?;
        w.write_u32_le(self.reserved_target_id)?;
        w.write_i32_le(self.reserved_damage)?;
        w.write_i32_le(self.goal_x_cm)?;
        w.write_i32_le(self.goal_y_cm)?;
        w.write_i32_le(self.raw_scaled_damage_hp)?;
        w.write_i32_le(self.splash_radius_cm)?;
        w.write_u16_le(self.emp_pulse_disable_ticks)?;
        w.write_i16_le(self.emp_slow_bps)?;
        w.write_u16_le(self.emp_slow_ticks)?;
        Ok(())
    }

    pub fn read_from_snapshot(r: &mut SnapshotReader<'_>) -> Result<Self, SnapshotError> {
        let active = r.read_bool()?;
        if !active {
            return Ok(Self::default());
        }
        let remaining_delay_ticks = r.read_u16_le()?;
        let damage_type =
            WeaponDamageType::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
        let flags = r.read_u8()?;
        let shooter_entity_id = r.read_u32_le()?;
        let shooter_owner_slot = r.read_u8()?;
        let shooter_team_id = r.read_u8()?;
        let origin_x_cm = r.read_i32_le()?;
        let origin_y_cm = r.read_i32_le()?;
        let target_entity_id = r.read_u32_le()?;
        let reserved_target_id = r.read_u32_le()?;
        let reserved_damage = r.read_i32_le()?;
        let goal_x_cm = r.read_i32_le()?;
        let goal_y_cm = r.read_i32_le()?;
        let raw_scaled_damage_hp = r.read_i32_le()?;
        let splash_radius_cm = r.read_i32_le()?;
        let emp_pulse_disable_ticks = r.read_u16_le()?;
        let emp_slow_bps = r.read_i16_le()?;
        let emp_slow_ticks = r.read_u16_le()?;
        Ok(Self {
            active: true,
            remaining_delay_ticks,
            damage_type,
            flags,
            shooter_entity_id,
            shooter_owner_slot,
            shooter_team_id,
            origin_x_cm,
            origin_y_cm,
            target_entity_id,
            reserved_target_id,
            reserved_damage,
            goal_x_cm,
            goal_y_cm,
            raw_scaled_damage_hp,
            splash_radius_cm,
            emp_pulse_disable_ticks,
            emp_slow_bps,
            emp_slow_ticks,
        })
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u8(u8::from(self.active));
        if !self.active {
            return;
        }
        h.write_u16_le(self.remaining_delay_ticks);
        h.write_u8(self.damage_type as u8);
        h.write_u8(self.flags);
        h.write_u32_le(self.shooter_entity_id);
        h.write_u8(self.shooter_owner_slot);
        h.write_u8(self.shooter_team_id);
        h.write_i32_le(self.origin_x_cm);
        h.write_i32_le(self.origin_y_cm);
        h.write_u32_le(self.target_entity_id);
        h.write_u32_le(self.reserved_target_id);
        h.write_i32_le(self.reserved_damage);
        h.write_i32_le(self.goal_x_cm);
        h.write_i32_le(self.goal_y_cm);
        h.write_i32_le(self.raw_scaled_damage_hp);
        h.write_i32_le(self.splash_radius_cm);
        h.write_u16_le(self.emp_pulse_disable_ticks);
        h.write_i16_le(self.emp_slow_bps);
        h.write_u16_le(self.emp_slow_ticks);
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct BallisticsTickReport {
    pub impacts_resolved: u32,
    pub aps_interceptions: u32,
    pub ciws_interceptions: u32,
    pub emcon_arm_deflections: u32,
    pub occlusion_misses: u32,
    pub opposing_team_combat_damage_dealt: bool,
}

#[derive(Copy, Clone, Debug)]
pub struct FireWeaponParams {
    pub shooter_id: u32,
    pub weapon_slot_index: u8,
    pub target_entity_id: u32,
    pub target_x_cm: i32,
    pub target_y_cm: i32,
    pub target_z_cm: i32,
    pub is_attack_ground: bool,
    pub is_superweapon_or_self_detonate: bool,
}

/// Pre-allocated `Max 384` active projectile pool + `256`-entry overflow `Delayed-Tick Hitscan` queue.
/// Executes with **`0` heap allocations** per tick and maintains exact `1:1` `in_flight_projected_damage`
/// accounting across all termination paths.
pub struct BallisticsArena384 {
    next_projectile_uid: u32,
    slots: [ProjectileSlot; 384],
    overflow_hitscans: [DelayedHitscanEntry; 256],
}

impl Default for BallisticsArena384 {
    fn default() -> Self {
        Self::new()
    }
}

impl BallisticsArena384 {
    pub const fn new() -> Self {
        Self {
            next_projectile_uid: 1,
            slots: [ProjectileSlot {
                active: false,
                projectile_uid: 0,
                archetype: ProjectileArchetype::Hitscan,
                damage_type: WeaponDamageType::SmallArmsMg,
                flags: 0,
                shooter_entity_id: INVALID_ENTITY_ID,
                shooter_owner_slot: 0,
                shooter_team_id: 0,
                shooter_elev_tier: 0,
                target_entity_id: INVALID_ENTITY_ID,
                reserved_target_id: INVALID_ENTITY_ID,
                reserved_damage: 0,
                origin_x_cm: 0,
                origin_y_cm: 0,
                origin_z_cm: 0,
                pos_x_cm: 0,
                pos_y_cm: 0,
                pos_z_cm: 0,
                goal_x_cm: 0,
                goal_y_cm: 0,
                goal_z_cm: 0,
                speed_cm_per_tick: 0,
                arc_apex_z_cm: 0,
                raw_scaled_damage_hp: 0,
                splash_radius_cm: 0,
                intercept_hp_current: 0,
                intercept_hp_max: 0,
                emp_pulse_disable_ticks: 0,
                emp_slow_bps: 0,
                emp_slow_ticks: 0,
                elapsed_ticks: 0,
                total_flight_ticks: 1,
                ttl_ticks: 0,
            }; 384],
            overflow_hitscans: [DelayedHitscanEntry {
                active: false,
                remaining_delay_ticks: 0,
                damage_type: WeaponDamageType::SmallArmsMg,
                flags: 0,
                shooter_entity_id: INVALID_ENTITY_ID,
                shooter_owner_slot: 0,
                shooter_team_id: 0,
                origin_x_cm: 0,
                origin_y_cm: 0,
                target_entity_id: INVALID_ENTITY_ID,
                reserved_target_id: INVALID_ENTITY_ID,
                reserved_damage: 0,
                goal_x_cm: 0,
                goal_y_cm: 0,
                raw_scaled_damage_hp: 0,
                splash_radius_cm: 0,
                emp_pulse_disable_ticks: 0,
                emp_slow_bps: 0,
                emp_slow_ticks: 0,
            }; 256],
        }
    }

    pub fn slots(&self) -> &[ProjectileSlot; 384] {
        &self.slots
    }

    pub fn active_projectile_count(&self) -> u32 {
        let mut count: u32 = 0;
        let mut i: u32 = 0;
        while i < MAX_ACTIVE_PROJECTILES {
            if self.slots[i as usize].active {
                count += 1;
            }
            i += 1;
        }
        count
    }

    pub fn active_overflow_count(&self) -> u32 {
        let mut count: u32 = 0;
        let mut i: u32 = 0;
        while i < MAX_DELAYED_HITSCAN_OVERFLOW {
            if self.overflow_hitscans[i as usize].active {
                count += 1;
            }
            i += 1;
        }
        count
    }

    /// Selects the optimal visible target for an autonomous unit/turret (`Auto-Acquire` / `AttackMove` / `Guard` / `AI`).
    ///
    /// - Enforces `(Visual | Radar)` visibility (`SensorGrid4Hz::is_entity_visible_visual_or_radar`).
    /// - Enforces Altitude AA Matrix (`can_weapon_engage_entity`: `CIWS` never targets `High-Alt` jet hulls).
    /// - Applies `+10%` high-ground weapon range bonus (`SensorGrid4Hz::apply_high_ground_weapon_range_cm`).
    /// - **Overkill Avoidance**: Deprioritizes doomed enemies (`hp_current + shield_current <= in_flight_projected_damage`)
    ///   whenever any live non-doomed valid target exists in range!
    pub fn select_autonomous_target(
        attacker: &EntityState,
        weapon: &NativeWeaponSlot,
        terrain: &TerrainGrid,
        sensors: &SensorGrid4Hz,
        balance: &BalanceMatrix,
        entities: &SparseSet<EntityState>,
    ) -> Option<u32> {
        if !weapon.active
            || attacker.hp_current <= 0
            || attacker.emp_disabled_ticks > 0
            || (attacker.owner_slot as u32) >= MAX_PLAYERS
        {
            return None;
        }
        let atk_tile = terrain.world_cm_to_clamped_tile(attacker.pos_x_cm, attacker.pos_y_cm);
        let atk_elev = terrain.tile_at(atk_tile.x, atk_tile.y).base_elevation();
        let base_range_sq = (weapon.range_cm as i64) * (weapon.range_cm as i64);
        let max_possible_range_cm = if !matches!(attacker.domain, NavDomain::Air) && atk_elev > 0 {
            SensorGrid4Hz::apply_high_ground_weapon_range_cm(
                weapon.range_cm,
                atk_elev,
                0,
                attacker.domain,
            ) as i64
        } else {
            weapon.range_cm as i64
        };
        let max_range_sq = max_possible_range_cm * max_possible_range_cm;

        let mut best_non_doomed: Option<(i32, i64, u32)> = None; // (eff_bps DESC, dist_sq ASC, eid ASC)
        let mut best_doomed: Option<(i32, i64, u32)> = None;

        let dense = entities.as_slice();
        let count = dense.len() as u32;
        let mut i: u32 = 0;
        while i < count {
            let cand = &dense[i as usize];
            if cand.hp_current <= 0
                || cand.owner_slot == NEUTRAL_OWNER_SLOT
                || cand.team_id == attacker.team_id
                || cand.owner_slot == attacker.owner_slot
                || cand.entity_id == attacker.entity_id
                || (cand.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) != 0
            {
                i += 1;
                continue;
            }
            let dx = (cand.pos_x_cm - attacker.pos_x_cm) as i64;
            let dy = (cand.pos_y_cm - attacker.pos_y_cm) as i64;
            if dx.abs() > max_possible_range_cm || dy.abs() > max_possible_range_cm {
                i += 1;
                continue;
            }
            let dist_sq = dx * dx + dy * dy;
            if dist_sq > max_range_sq {
                i += 1;
                continue;
            }
            if !can_weapon_engage_entity(weapon, cand) {
                i += 1;
                continue;
            }
            if !sensors.is_entity_visible_visual_or_radar(attacker.owner_slot, cand.entity_id) {
                i += 1;
                continue;
            }
            if dist_sq > base_range_sq {
                let cand_tile = terrain.world_cm_to_clamped_tile(cand.pos_x_cm, cand.pos_y_cm);
                let cand_elev = terrain.tile_at(cand_tile.x, cand_tile.y).base_elevation();
                let eff_range_cm = SensorGrid4Hz::apply_high_ground_weapon_range_cm(
                    weapon.range_cm,
                    atk_elev,
                    cand_elev,
                    attacker.domain,
                );
                if dist_sq > (eff_range_cm as i64) * (eff_range_cm as i64) {
                    i += 1;
                    continue;
                }
            }

            let eff_bps = balance.base_multiplier_bps(weapon.damage_type, cand.armor_class);
            let is_doomed = cand.hp_current.saturating_add(cand.shield_current)
                <= cand.in_flight_projected_damage;

            let slot_ref = if is_doomed {
                &mut best_doomed
            } else {
                &mut best_non_doomed
            };
            let replace = match *slot_ref {
                None => true,
                Some((best_bps, best_dist, best_id)) => {
                    eff_bps > best_bps
                        || (eff_bps == best_bps && dist_sq < best_dist)
                        || (eff_bps == best_bps && dist_sq == best_dist && cand.entity_id < best_id)
                }
            };
            if replace {
                *slot_ref = Some((eff_bps, dist_sq, cand.entity_id));
            }
            i += 1;
        }

        if let Some((_, _, eid)) = best_non_doomed {
            Some(eid)
        } else {
            best_doomed.map(|(_, _, eid)| eid)
        }
    }

    /// Fires a weapon slot from `params.shooter_id` (`Hitscan`, `DirectApOccluded`, or `BallisticArc`),
    /// enforcing range, power-grid state, stealth fire reveal (`60t`/`40t`), `384`-slot pooling with
    /// `Delayed-Tick Hitscan` overflow, and exact `1:1` `in_flight_projected_damage` reservation.
    #[allow(clippy::too_many_arguments)]
    pub fn fire_weapon(
        &mut self,
        params: FireWeaponParams,
        power_tiers: &[PowerGridTier; 8],
        terrain: &TerrainGrid,
        sensors: &SensorGrid4Hz,
        balance: &BalanceMatrix,
        entities: &mut SparseSet<EntityState>,
        out_report: &mut BallisticsTickReport,
    ) -> bool {
        let Some(shooter_snap) = entities.get(params.shooter_id).copied() else {
            return false;
        };
        if shooter_snap.hp_current <= 0
            || shooter_snap.is_scaffold
            || shooter_snap.emp_disabled_ticks > 0
            || (params.weapon_slot_index as u32) >= (shooter_snap.native_weapon_count as u32)
            || (params.weapon_slot_index as u32) >= 2
        {
            return false;
        }

        let owner_power = if (shooter_snap.owner_slot as u32) < MAX_PLAYERS {
            power_tiers[shooter_snap.owner_slot as usize]
        } else {
            PowerGridTier::Normal
        };
        if shooter_snap.is_energy_defense && owner_power == PowerGridTier::TotalBlackout {
            return false;
        }

        let weapon = shooter_snap.native_weapons[params.weapon_slot_index as usize];
        if !weapon.active || weapon.cooldown_remaining_ticks > 0 || weapon.base_damage_hp <= 0 {
            return false;
        }
        if shooter_snap.ammo_max > 0 && shooter_snap.ammo_current == 0 {
            return false;
        }

        let shooter_tile =
            terrain.world_cm_to_clamped_tile(shooter_snap.pos_x_cm, shooter_snap.pos_y_cm);
        let shooter_elev = terrain
            .tile_at(shooter_tile.x, shooter_tile.y)
            .base_elevation();

        let (goal_x_cm, goal_y_cm, goal_z_cm, target_elev, target_opt) = if params.is_attack_ground
        {
            let g_tile = terrain.world_cm_to_clamped_tile(params.target_x_cm, params.target_y_cm);
            let g_elev = terrain.tile_at(g_tile.x, g_tile.y).base_elevation();
            (
                params.target_x_cm,
                params.target_y_cm,
                params.target_z_cm.max((g_elev as i32) * 300),
                g_elev,
                None,
            )
        } else {
            let Some(t) = entities.get(params.target_entity_id).copied() else {
                return false;
            };
            if t.hp_current <= 0 {
                return false;
            }
            if shooter_snap.owner_slot != NEUTRAL_OWNER_SLOT
                && (t.owner_slot == shooter_snap.owner_slot
                    || (t.owner_slot != NEUTRAL_OWNER_SLOT && t.team_id == shooter_snap.team_id))
            {
                return false;
            }
            if (shooter_snap.owner_slot as u32) < MAX_PLAYERS
                && !sensors.is_entity_visible_visual_or_radar(shooter_snap.owner_slot, t.entity_id)
            {
                return false;
            }
            if !can_weapon_engage_entity(&weapon, &t) {
                return false;
            }
            let t_tile = terrain.world_cm_to_clamped_tile(t.pos_x_cm, t.pos_y_cm);
            let t_elev = terrain.tile_at(t_tile.x, t_tile.y).base_elevation();
            (t.pos_x_cm, t.pos_y_cm, t.pos_z_cm, t_elev, Some(t))
        };

        let eff_range_cm = SensorGrid4Hz::apply_high_ground_weapon_range_cm(
            weapon.range_cm,
            shooter_elev,
            target_elev,
            shooter_snap.domain,
        );
        let dx = (goal_x_cm - shooter_snap.pos_x_cm) as i64;
        let dy = (goal_y_cm - shooter_snap.pos_y_cm) as i64;
        let dist_sq = dx * dx + dy * dy;
        if dist_sq > (eff_range_cm as i64) * (eff_range_cm as i64) {
            return false;
        }

        // Apply cooldown (doubled on `LowPower` -> `50%` RoF for `is_energy_defense`!), decrement ammo,
        // orient turret toward target, and trigger `60t`/`40t` stealth fire reveal!
        let muzzle_world = weapon.muzzle_local_cm.to_world_cm(
            shooter_snap.pos_x_cm,
            shooter_snap.pos_y_cm,
            shooter_snap.pos_z_cm,
            shooter_snap.hull_yaw_cdeg,
        );
        let aim_yaw = atan2_cm(
            goal_y_cm - shooter_snap.pos_y_cm,
            goal_x_cm - shooter_snap.pos_x_cm,
        );
        let next_cd = if shooter_snap.is_energy_defense && owner_power == PowerGridTier::LowPower {
            weapon.base_cooldown_ticks.saturating_mul(2).max(1)
        } else {
            weapon.base_cooldown_ticks.max(1)
        };
        if let Some(shooter_mut) = entities.get_mut(params.shooter_id) {
            shooter_mut.native_weapons[params.weapon_slot_index as usize]
                .cooldown_remaining_ticks = next_cd;
            shooter_mut.turret_yaw_cdeg = aim_yaw;
            shooter_mut.recoil_ticks = 4;
            if shooter_mut.ammo_max > 0 && shooter_mut.ammo_current > 0 {
                shooter_mut.ammo_current -= 1;
            }
            shooter_mut.trigger_weapon_fire_stealth_reveal();
        }

        let raw_scaled_damage_hp = (((weapon.base_damage_hp as i64)
            * (shooter_snap.effective_dps_multiplier_bps() as i64))
            / (BPS_SCALE as i64))
            .max(1) as i32;

        let archetype = classify_weapon_ballistic_archetype(&weapon);
        let mut pflags = ProjectileFlags::NONE;
        if params.is_attack_ground {
            pflags |= ProjectileFlags::UNGUIDED_ATTACK_GROUND;
        } else {
            pflags |= ProjectileFlags::ENTITY_LOCKED;
        }
        if shooter_snap.altitude_band == AltitudeBand::HighAlt {
            pflags |= ProjectileFlags::HIGH_ALT_ORDNANCE | ProjectileFlags::INTERCEPTABLE_ORDNANCE;
        }
        if weapon.intercept_hp_max > 0
            || matches!(
                weapon.damage_type,
                WeaponDamageType::AtgmTopAttack
                    | WeaponDamageType::ArtilleryHeSiege
                    | WeaponDamageType::ThermobaricHazmat
            )
            || weapon.damage_type == WeaponDamageType::AtKineticAp
        {
            pflags |= ProjectileFlags::INTERCEPTABLE_ORDNANCE;
        }
        if (weapon.flags & WeaponSlotFlags::IS_ANTI_RADIATION_ARM) != 0 {
            pflags |= ProjectileFlags::ANTI_RADIATION_ARM | ProjectileFlags::INTERCEPTABLE_ORDNANCE;
        }
        if params.is_superweapon_or_self_detonate {
            pflags |= ProjectileFlags::SUPERWEAPON_OR_SELF_DETONATE;
        }
        if (weapon.flags & WeaponSlotFlags::CLEARS_COVER) != 0 {
            pflags |= ProjectileFlags::CLEARS_COVER;
        }

        let splash_cm = if weapon.splash_radius_cm > 0 {
            weapon.splash_radius_cm
        } else if weapon.damage_type == WeaponDamageType::AtKineticAp {
            AT_KINETIC_INFANTRY_MINI_SPLASH_CM
        } else {
            0
        };

        // Instantaneous Hitscan resolves immediately with `0` slot pressure!
        if archetype == ProjectileArchetype::Hitscan {
            self.resolve_impact(
                ImpactContext {
                    archetype,
                    damage_type: weapon.damage_type,
                    flags: pflags,
                    shooter_entity_id: shooter_snap.entity_id,
                    shooter_owner_slot: shooter_snap.owner_slot,
                    shooter_team_id: shooter_snap.team_id,
                    origin_x_cm: muzzle_world.x_cm,
                    origin_y_cm: muzzle_world.y_cm,
                    impact_x_cm: goal_x_cm,
                    impact_y_cm: goal_y_cm,
                    direct_target_id: if params.is_attack_ground {
                        INVALID_ENTITY_ID
                    } else {
                        params.target_entity_id
                    },
                    raw_scaled_damage_hp,
                    splash_radius_cm: splash_cm,
                    emp_pulse_disable_ticks: weapon.emp_pulse_disable_ticks,
                    emp_slow_bps: weapon.emp_slow_bps,
                    emp_slow_ticks: weapon.emp_slow_ticks,
                },
                terrain,
                balance,
                entities,
                out_report,
            );
            return true;
        }

        // Compute flight speed & arrival ticks.
        let default_speed_cm_per_sec = match archetype {
            ProjectileArchetype::DirectApOccluded => 5_400, // 54 m/s -> 270 cm/tick
            ProjectileArchetype::BallisticArc => 3_000,     // 30 m/s -> 150 cm/tick
            ProjectileArchetype::Hitscan => 20_000,
        };
        let speed_cm_per_sec = if weapon.projectile_speed_cm_per_sec > 0 {
            weapon.projectile_speed_cm_per_sec
        } else {
            default_speed_cm_per_sec
        };
        let speed_cm_per_tick = (speed_cm_per_sec / 20).max(30);
        let dist_cm = ((dist_sq as u64).isqrt() as i32).max(1);
        let flight_ticks =
            (((dist_cm + speed_cm_per_tick - 1) / speed_cm_per_tick).clamp(1, 600)) as u16;

        // Compute `1:1` Overkill Avoidance `(reserved_target_id, reserved_damage)`:
        // Omit unguided `AttackGround` and slow unguided `BallisticArc` against moving mobile units!
        let (reserved_target_id, reserved_damage) = if let Some(target_ent) = target_opt {
            let omit_for_moving_ballistic = archetype == ProjectileArchetype::BallisticArc
                && target_ent.kind == EntityKind::Unit
                && target_ent.current_speed_cm_per_sec > 0;
            if omit_for_moving_ballistic {
                (INVALID_ENTITY_ID, 0)
            } else {
                let expected = estimate_expected_impact_damage(
                    weapon.damage_type,
                    pflags,
                    raw_scaled_damage_hp,
                    muzzle_world.x_cm,
                    muzzle_world.y_cm,
                    &target_ent,
                    terrain,
                    balance,
                );
                if expected > 0 {
                    if let Some(t_mut) = entities.get_mut(target_ent.entity_id) {
                        t_mut.in_flight_projected_damage =
                            t_mut.in_flight_projected_damage.saturating_add(expected);
                    }
                    (target_ent.entity_id, expected)
                } else {
                    (INVALID_ENTITY_ID, 0)
                }
            }
        } else {
            (INVALID_ENTITY_ID, 0)
        };

        let intercept_hp: i16 = if weapon.intercept_hp_max > 0 {
            weapon.intercept_hp_max
        } else if (pflags & ProjectileFlags::HIGH_ALT_ORDNANCE) != 0 {
            90
        } else if (pflags & ProjectileFlags::INTERCEPTABLE_ORDNANCE) != 0 {
            60
        } else {
            0
        };

        // Try to allocate one of the `384` visual projectile slots; if all `384` are occupied,
        // spill into `Delayed-Tick Hitscan` overflow queue (`0` dropped damage, `1:1` reservation preserved!).
        if let Some(slot_idx) = self.find_free_projectile_slot() {
            let uid = self.next_projectile_uid;
            self.next_projectile_uid = self.next_projectile_uid.wrapping_add(1).max(1);
            let apex_z = if archetype == ProjectileArchetype::BallisticArc {
                (dist_cm / 4).clamp(250, 1_500)
            } else {
                0
            };
            self.slots[slot_idx as usize] = ProjectileSlot {
                active: true,
                projectile_uid: uid,
                archetype,
                damage_type: weapon.damage_type,
                flags: pflags,
                shooter_entity_id: shooter_snap.entity_id,
                shooter_owner_slot: shooter_snap.owner_slot,
                shooter_team_id: shooter_snap.team_id,
                shooter_elev_tier: shooter_elev,
                target_entity_id: if params.is_attack_ground {
                    INVALID_ENTITY_ID
                } else {
                    params.target_entity_id
                },
                reserved_target_id,
                reserved_damage,
                origin_x_cm: muzzle_world.x_cm,
                origin_y_cm: muzzle_world.y_cm,
                origin_z_cm: muzzle_world.z_cm,
                pos_x_cm: muzzle_world.x_cm,
                pos_y_cm: muzzle_world.y_cm,
                pos_z_cm: muzzle_world.z_cm,
                goal_x_cm,
                goal_y_cm,
                goal_z_cm,
                speed_cm_per_tick,
                arc_apex_z_cm: apex_z,
                raw_scaled_damage_hp,
                splash_radius_cm: splash_cm,
                intercept_hp_current: intercept_hp,
                intercept_hp_max: intercept_hp,
                emp_pulse_disable_ticks: weapon.emp_pulse_disable_ticks,
                emp_slow_bps: weapon.emp_slow_bps,
                emp_slow_ticks: weapon.emp_slow_ticks,
                elapsed_ticks: 0,
                total_flight_ticks: flight_ticks,
                ttl_ticks: flight_ticks.saturating_add(40),
            };
            return true;
        }

        // Pool full (`384/384` active): enqueue into `Delayed-Tick Hitscan` overflow!
        if let Some(ov_idx) = self.find_free_overflow_slot() {
            self.overflow_hitscans[ov_idx as usize] = DelayedHitscanEntry {
                active: true,
                remaining_delay_ticks: flight_ticks,
                damage_type: weapon.damage_type,
                flags: pflags,
                shooter_entity_id: shooter_snap.entity_id,
                shooter_owner_slot: shooter_snap.owner_slot,
                shooter_team_id: shooter_snap.team_id,
                origin_x_cm: muzzle_world.x_cm,
                origin_y_cm: muzzle_world.y_cm,
                target_entity_id: if params.is_attack_ground {
                    INVALID_ENTITY_ID
                } else {
                    params.target_entity_id
                },
                reserved_target_id,
                reserved_damage,
                goal_x_cm,
                goal_y_cm,
                raw_scaled_damage_hp,
                splash_radius_cm: splash_cm,
                emp_pulse_disable_ticks: weapon.emp_pulse_disable_ticks,
                emp_slow_bps: weapon.emp_slow_bps,
                emp_slow_ticks: weapon.emp_slow_ticks,
            };
            return true;
        }

        // Extreme saturation fallback (`384 + 256` full): resolve immediately and release reservation so `0` damage/reservation leaks!
        Self::release_reservation(entities, reserved_target_id, reserved_damage);
        self.resolve_impact(
            ImpactContext {
                archetype: ProjectileArchetype::Hitscan,
                damage_type: weapon.damage_type,
                flags: pflags,
                shooter_entity_id: shooter_snap.entity_id,
                shooter_owner_slot: shooter_snap.owner_slot,
                shooter_team_id: shooter_snap.team_id,
                origin_x_cm: muzzle_world.x_cm,
                origin_y_cm: muzzle_world.y_cm,
                impact_x_cm: goal_x_cm,
                impact_y_cm: goal_y_cm,
                direct_target_id: if params.is_attack_ground {
                    INVALID_ENTITY_ID
                } else {
                    params.target_entity_id
                },
                raw_scaled_damage_hp,
                splash_radius_cm: splash_cm,
                emp_pulse_disable_ticks: weapon.emp_pulse_disable_ticks,
                emp_slow_bps: weapon.emp_slow_bps,
                emp_slow_ticks: weapon.emp_slow_ticks,
            },
            terrain,
            balance,
            entities,
            out_report,
        );
        true
    }

    /// Advances entity weapon/APS/EMP cooldowns, runs deterministic `CIWS` ordnance interception,
    /// steps all `384` projectile slots (`EMCON > 2.5t` `ARM` deflection, `DirectApOccluded` terrain/structure
    /// occlusion, `APS` terminal interception, parabolic `BallisticArc` & homing kinematics), and steps
    /// the `Delayed-Tick Hitscan` overflow queue with `0` heap allocations.
    pub fn step_tick(
        &mut self,
        power_tiers: &[PowerGridTier; 8],
        terrain: &TerrainGrid,
        balance: &BalanceMatrix,
        entities: &mut SparseSet<EntityState>,
    ) -> BallisticsTickReport {
        let mut report = BallisticsTickReport::default();

        // 1. Tick per-entity weapon, APS, EMP, and Heroic out-of-combat regen timers.
        Self::tick_entity_combat_timers(power_tiers, entities);

        // 2. Run deterministic Zero-RNG `CIWS` / `Point-Defense` ordnance interception (`intercept_hp`).
        self.step_ciws_interception(power_tiers, entities, &mut report);

        // 3. Step all `384` active projectile slots.
        let mut s: u32 = 0;
        while s < MAX_ACTIVE_PROJECTILES {
            if !self.slots[s as usize].active {
                s += 1;
                continue;
            }
            self.step_single_projectile_slot(s, terrain, balance, entities, &mut report);
            s += 1;
        }

        // 4. Step overflow `Delayed-Tick Hitscan` entries.
        let mut ov: u32 = 0;
        while ov < MAX_DELAYED_HITSCAN_OVERFLOW {
            if !self.overflow_hitscans[ov as usize].active {
                ov += 1;
                continue;
            }
            let entry = self.overflow_hitscans[ov as usize];
            if entry.remaining_delay_ticks <= 1 {
                self.terminate_overflow_slot(ov, entities);
                let (imp_x, imp_y) = if entry.target_entity_id != INVALID_ENTITY_ID
                    && let Some(t) = entities.get(entry.target_entity_id)
                    && t.hp_current > 0
                {
                    (t.pos_x_cm, t.pos_y_cm)
                } else {
                    (entry.goal_x_cm, entry.goal_y_cm)
                };
                self.resolve_impact(
                    ImpactContext {
                        archetype: ProjectileArchetype::Hitscan,
                        damage_type: entry.damage_type,
                        flags: entry.flags,
                        shooter_entity_id: entry.shooter_entity_id,
                        shooter_owner_slot: entry.shooter_owner_slot,
                        shooter_team_id: entry.shooter_team_id,
                        origin_x_cm: entry.origin_x_cm,
                        origin_y_cm: entry.origin_y_cm,
                        impact_x_cm: imp_x,
                        impact_y_cm: imp_y,
                        direct_target_id: entry.target_entity_id,
                        raw_scaled_damage_hp: entry.raw_scaled_damage_hp,
                        splash_radius_cm: entry.splash_radius_cm,
                        emp_pulse_disable_ticks: entry.emp_pulse_disable_ticks,
                        emp_slow_bps: entry.emp_slow_bps,
                        emp_slow_ticks: entry.emp_slow_ticks,
                    },
                    terrain,
                    balance,
                    entities,
                    &mut report,
                );
            } else {
                self.overflow_hitscans[ov as usize].remaining_delay_ticks -= 1;
            }
            ov += 1;
        }

        report
    }

    fn tick_entity_combat_timers(
        power_tiers: &[PowerGridTier; 8],
        entities: &mut SparseSet<EntityState>,
    ) {
        let dense = entities.as_mut_slice();
        let count = dense.len() as u32;
        let mut i: u32 = 0;
        while i < count {
            let ent = &mut dense[i as usize];
            if ent.hp_current <= 0 {
                i += 1;
                continue;
            }
            if ent.aps_cooldown_remaining_ticks > 0 {
                ent.aps_cooldown_remaining_ticks -= 1;
            }
            if ent.emp_disabled_ticks > 0 {
                ent.emp_disabled_ticks -= 1;
                if ent.emp_disabled_ticks > 0 {
                    ent.status_flags |= EntityStatusFlags::EMP_DISABLED;
                } else {
                    ent.status_flags &= !EntityStatusFlags::EMP_DISABLED;
                }
            } else {
                ent.status_flags &= !EntityStatusFlags::EMP_DISABLED;
            }
            if ent.emp_grace_ticks > 0 {
                ent.emp_grace_ticks -= 1;
            }
            if ent.emp_slow_ticks > 0 {
                ent.emp_slow_ticks -= 1;
                if ent.emp_slow_ticks == 0 {
                    ent.emp_slow_bps = 0;
                }
            }
            if ent.target_mark_ticks > 0 {
                ent.target_mark_ticks -= 1;
            }
            if ent.hit_flash_ticks > 0 {
                ent.hit_flash_ticks -= 1;
            }
            if ent.recoil_ticks > 0 {
                ent.recoil_ticks -= 1;
            }
            ent.ability_cooldown_ticks[0] = ent.ability_cooldown_ticks[0].saturating_sub(1);
            ent.ability_cooldown_ticks[1] = ent.ability_cooldown_ticks[1].saturating_sub(1);
            let power_tier = if (ent.owner_slot as u32) < MAX_PLAYERS {
                power_tiers[ent.owner_slot as usize]
            } else {
                PowerGridTier::Normal
            };
            let rof_bps = if ent.is_energy_defense && power_tier == PowerGridTier::TotalBlackout {
                0
            } else {
                BPS_SCALE
            };
            ent.native_weapons[0].tick_cooldown(rof_bps);
            ent.native_weapons[1].tick_cooldown(rof_bps);
            let mut p: u32 = 0;
            while p < (ent.fireport_proxy.occupied_count as u32) {
                ent.fireport_proxy.proxy_weapons[p as usize].tick_cooldown(BPS_SCALE);
                p += 1;
            }
            ent.out_of_combat_ticks = ent.out_of_combat_ticks.saturating_add(1);
            // Heroic (`Rank 3`) out-of-combat self-repair (`2%/sec = 200 bps/sec` after `100t = 5s` OOC).
            let regen_bps_sec = ent.veterancy_rank.out_of_combat_regen_bps_per_sec();
            if regen_bps_sec > 0
                && ent.out_of_combat_ticks >= 100
                && (ent.out_of_combat_ticks as u32).is_multiple_of(20)
                && ent.hp_current < ent.hp_max_effective
            {
                let heal = (((ent.hp_max_effective as i64) * (regen_bps_sec as i64))
                    / (BPS_SCALE as i64))
                    .max(1) as i32;
                ent.hp_current = ent
                    .hp_current
                    .saturating_add(heal)
                    .min(ent.hp_max_effective);
                ent.recompute_squad_alive();
            }
            i += 1;
        }
    }

    fn step_ciws_interception(
        &mut self,
        power_tiers: &[PowerGridTier; 8],
        entities: &mut SparseSet<EntityState>,
        report: &mut BallisticsTickReport,
    ) {
        let ent_count = entities.len();
        let mut idx: u32 = 0;
        while idx < ent_count {
            let defender_id = entities.ids_slice()[idx as usize];
            let defender = entities.as_slice()[idx as usize];
            if defender.hp_current <= 0
                || defender.is_scaffold
                || defender.emp_disabled_ticks > 0
                || defender.owner_slot == NEUTRAL_OWNER_SLOT
            {
                idx += 1;
                continue;
            }
            let power_tier = if (defender.owner_slot as u32) < MAX_PLAYERS {
                power_tiers[defender.owner_slot as usize]
            } else {
                PowerGridTier::Normal
            };
            if defender.is_energy_defense && power_tier == PowerGridTier::TotalBlackout {
                idx += 1;
                continue;
            }

            let mut w_idx: u32 = 0;
            while w_idx < (defender.native_weapon_count as u32) && w_idx < 2 {
                let w = defender.native_weapons[w_idx as usize];
                let is_high_alt_check_needed = true;
                if w.active
                    && w.cooldown_remaining_ticks == 0
                    && w.base_damage_hp > 0
                    && can_weapon_intercept_ordnance(&w, is_high_alt_check_needed)
                {
                    let range_sq = (w.range_cm as i64) * (w.range_cm as i64);
                    let mut best_proj: Option<(i64, u32)> = None;
                    let mut s: u32 = 0;
                    while s < MAX_ACTIVE_PROJECTILES {
                        let p = &self.slots[s as usize];
                        if p.active
                            && (p.flags & ProjectileFlags::INTERCEPTABLE_ORDNANCE) != 0
                            && p.intercept_hp_current > 0
                            && p.shooter_team_id != defender.team_id
                        {
                            let dx = (p.pos_x_cm - defender.pos_x_cm) as i64;
                            let dy = (p.pos_y_cm - defender.pos_y_cm) as i64;
                            let d_sq = dx * dx + dy * dy;
                            if d_sq <= range_sq {
                                let better = match best_proj {
                                    None => true,
                                    Some((best_d, best_s)) => {
                                        d_sq < best_d || (d_sq == best_d && s < best_s)
                                    }
                                };
                                if better {
                                    best_proj = Some((d_sq, s));
                                }
                            }
                        }
                        s += 1;
                    }

                    if let Some((_, p_slot)) = best_proj {
                        let cd = if defender.is_energy_defense
                            && power_tier == PowerGridTier::LowPower
                        {
                            w.base_cooldown_ticks.saturating_mul(2).max(1)
                        } else {
                            w.base_cooldown_ticks.max(1)
                        };
                        if let Some(def_mut) = entities.get_mut(defender_id) {
                            def_mut.native_weapons[w_idx as usize].cooldown_remaining_ticks = cd;
                        }
                        let dmg_i16 = w.base_damage_hp.clamp(1, i16::MAX as i32) as i16;
                        self.slots[p_slot as usize].intercept_hp_current = self.slots
                            [p_slot as usize]
                            .intercept_hp_current
                            .saturating_sub(dmg_i16);
                        if self.slots[p_slot as usize].intercept_hp_current <= 0 {
                            self.terminate_projectile_slot(p_slot, entities);
                            report.ciws_interceptions += 1;
                        }
                    }
                }
                w_idx += 1;
            }
            idx += 1;
        }
    }

    fn step_single_projectile_slot(
        &mut self,
        slot_idx: u32,
        terrain: &TerrainGrid,
        balance: &BalanceMatrix,
        entities: &mut SparseSet<EntityState>,
        report: &mut BallisticsTickReport,
    ) {
        let mut p = self.slots[slot_idx as usize];
        if p.ttl_ticks == 0 {
            self.terminate_projectile_slot(slot_idx, entities);
            return;
        }
        p.ttl_ticks -= 1;

        // Homing update & `EMCON > 2.5t` (`> 750 cm`) `ARM` deflection check!
        let is_homing = (p.flags & ProjectileFlags::ENTITY_LOCKED) != 0
            && (matches!(
                p.damage_type,
                WeaponDamageType::AtgmTopAttack | WeaponDamageType::FlakSamAa
            ) || (p.flags & ProjectileFlags::ANTI_RADIATION_ARM) != 0);

        if p.target_entity_id != INVALID_ENTITY_ID {
            if let Some(live_t) = entities.get(p.target_entity_id)
                && live_t.hp_current > 0
            {
                if (p.flags & ProjectileFlags::ANTI_RADIATION_ARM) != 0
                    && (live_t.status_flags & EntityStatusFlags::EMCON_ACTIVE) != 0
                {
                    let dx = (live_t.pos_x_cm - p.pos_x_cm) as i64;
                    let dy = (live_t.pos_y_cm - p.pos_y_cm) as i64;
                    let dist_sq = dx * dx + dy * dy;
                    let min_deflect_sq = (EMCON_ARM_MIN_DEFLECT_DIST_CM as i64)
                        * (EMCON_ARM_MIN_DEFLECT_DIST_CM as i64);
                    if dist_sq > min_deflect_sq {
                        // Target shut down radar emissions at `> 2.5` tiles (`750 cm`) -> ARM loses lock & deflects cleanly!
                        self.terminate_projectile_slot(slot_idx, entities);
                        report.emcon_arm_deflections += 1;
                        return;
                    }
                }
                if is_homing {
                    p.goal_x_cm = live_t.pos_x_cm;
                    p.goal_y_cm = live_t.pos_y_cm;
                    p.goal_z_cm = live_t.pos_z_cm;
                }
            } else if is_homing {
                // Homing missile whose air/ground target already died self-terminates or impacts ground harmlessly.
                self.terminate_projectile_slot(slot_idx, entities);
                return;
            }
        }

        let prev_x = p.pos_x_cm;
        let prev_y = p.pos_y_cm;
        let dx = (p.goal_x_cm - p.pos_x_cm) as i64;
        let dy = (p.goal_y_cm - p.pos_y_cm) as i64;
        let rem_dist_sq = dx * dx + dy * dy;
        let step = p.speed_cm_per_tick.max(1) as i64;
        let arrived = if is_homing {
            rem_dist_sq <= step * step
        } else {
            rem_dist_sq <= step * step || p.elapsed_ticks + 1 >= p.total_flight_ticks
        };

        let (next_x, next_y, next_z) = if arrived {
            (p.goal_x_cm, p.goal_y_cm, p.goal_z_cm)
        } else {
            let rem_dist = ((rem_dist_sq as u64).isqrt() as i64).max(1);
            let nx = p.pos_x_cm + ((dx * step) / rem_dist) as i32;
            let ny = p.pos_y_cm + ((dy * step) / rem_dist) as i32;
            let next_elapsed = (p.elapsed_ticks + 1) as i64;
            let total_t = p.total_flight_ticks.max(1) as i64;
            let lin_z = p.origin_z_cm
                + ((((p.goal_z_cm - p.origin_z_cm) as i64) * next_elapsed.min(total_t)) / total_t)
                    as i32;
            let arc_z = if p.archetype == ProjectileArchetype::BallisticArc && total_t > 1 {
                // Integer parabola: `4 * apex * t * (T - t) / T^2` (`0` floats!).
                let clamped_t = next_elapsed.min(total_t);
                let num = 4 * (p.arc_apex_z_cm as i64) * clamped_t * (total_t - clamped_t);
                let den = (total_t * total_t).max(1);
                (num / den).max(0) as i32
            } else {
                0
            };
            (nx, ny, lin_z + arc_z)
        };

        let target_is_airborne = p.target_entity_id != INVALID_ENTITY_ID
            && entities.get(p.target_entity_id).is_some_and(|e| {
                e.domain == NavDomain::Air || e.altitude_band != AltitudeBand::Surface
            });
        let flies_above_ground_obstacles = target_is_airborne
            || (p.flags & ProjectileFlags::HIGH_ALT_ORDNANCE) != 0
            || p.damage_type == WeaponDamageType::FlakSamAa;

        // `DirectApOccluded`: check intermediate cliff & tall-structure occlusion for surface-to-surface fire!
        if p.archetype == ProjectileArchetype::DirectApOccluded
            && !flies_above_ground_obstacles
            && Self::segment_occluded_by_cliff_or_structure(
                prev_x,
                prev_y,
                next_x,
                next_y,
                p.shooter_elev_tier,
                p.shooter_entity_id,
                p.target_entity_id,
                terrain,
                entities,
            )
        {
            self.terminate_projectile_slot(slot_idx, entities);
            report.occlusion_misses += 1;
            return;
        }

        p.pos_x_cm = next_x;
        p.pos_y_cm = next_y;
        p.pos_z_cm = next_z;
        p.elapsed_ticks = p.elapsed_ticks.saturating_add(1);
        self.slots[slot_idx as usize] = p;

        // Deterministic Zero-RNG `APS` terminal interception (`<= 300 cm` of vehicle with ready APS)!
        if (p.flags & ProjectileFlags::INTERCEPTABLE_ORDNANCE) != 0
            && Self::try_trigger_terminal_aps(&p, entities)
        {
            self.terminate_projectile_slot(slot_idx, entities);
            report.aps_interceptions += 1;
            return;
        }

        if arrived {
            self.terminate_projectile_slot(slot_idx, entities);
            self.resolve_impact(
                ImpactContext {
                    archetype: p.archetype,
                    damage_type: p.damage_type,
                    flags: p.flags,
                    shooter_entity_id: p.shooter_entity_id,
                    shooter_owner_slot: p.shooter_owner_slot,
                    shooter_team_id: p.shooter_team_id,
                    origin_x_cm: p.origin_x_cm,
                    origin_y_cm: p.origin_y_cm,
                    impact_x_cm: next_x,
                    impact_y_cm: next_y,
                    direct_target_id: p.target_entity_id,
                    raw_scaled_damage_hp: p.raw_scaled_damage_hp,
                    splash_radius_cm: p.splash_radius_cm,
                    emp_pulse_disable_ticks: p.emp_pulse_disable_ticks,
                    emp_slow_bps: p.emp_slow_bps,
                    emp_slow_ticks: p.emp_slow_ticks,
                },
                terrain,
                balance,
                entities,
                report,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn segment_occluded_by_cliff_or_structure(
        x0_cm: i32,
        y0_cm: i32,
        x1_cm: i32,
        y1_cm: i32,
        shooter_elev_tier: u8,
        shooter_id: u32,
        intended_target_id: u32,
        terrain: &TerrainGrid,
        entities: &SparseSet<EntityState>,
    ) -> bool {
        let t0 = terrain.world_cm_to_clamped_tile(x0_cm, y0_cm);
        let t1 = terrain.world_cm_to_clamped_tile(x1_cm, y1_cm);
        let tile = terrain.tile_at(t1.x, t1.y);
        if tile.slope_kind() == TileSlopeKind::Cliff && tile.base_elevation() > shooter_elev_tier {
            return true;
        }
        if t1.x != t0.x || t1.y != t0.y {
            let dense = entities.as_slice();
            let count = dense.len() as u32;
            let mut i: u32 = 0;
            while i < count {
                let ent = &dense[i as usize];
                if ent.hp_current > 0
                    && !ent.is_scaffold
                    && ent.entity_id != shooter_id
                    && ent.entity_id != intended_target_id
                    && matches!(
                        ent.kind,
                        EntityKind::Structure
                            | EntityKind::NeutralGarrison
                            | EntityKind::NeutralTechOilDerrick
                    )
                {
                    let x_end = ent
                        .footprint_x0
                        .saturating_add(ent.footprint_w.max(1) as u16);
                    let y_end = ent
                        .footprint_y0
                        .saturating_add(ent.footprint_h.max(1) as u16);
                    if t1.x >= ent.footprint_x0
                        && t1.x < x_end
                        && t1.y >= ent.footprint_y0
                        && t1.y < y_end
                    {
                        return true;
                    }
                }
                i += 1;
            }
        }
        false
    }

    fn try_trigger_terminal_aps(p: &ProjectileSlot, entities: &mut SparseSet<EntityState>) -> bool {
        let aps_sq = (APS_INTERCEPT_RADIUS_CM as i64) * (APS_INTERCEPT_RADIUS_CM as i64);
        if p.target_entity_id != INVALID_ENTITY_ID
            && let Some(t) = entities.get_mut(p.target_entity_id)
            && t.hp_current > 0
            && t.emp_disabled_ticks == 0
            && t.aps_cooldown_max_ticks > 0
            && t.aps_cooldown_remaining_ticks == 0
        {
            let dx = (t.pos_x_cm - p.pos_x_cm) as i64;
            let dy = (t.pos_y_cm - p.pos_y_cm) as i64;
            if dx * dx + dy * dy <= aps_sq {
                t.aps_cooldown_remaining_ticks = t.aps_cooldown_max_ticks;
                return true;
            }
        }
        false
    }

    fn resolve_impact(
        &self,
        ctx: ImpactContext,
        terrain: &TerrainGrid,
        balance: &BalanceMatrix,
        entities: &mut SparseSet<EntityState>,
        report: &mut BallisticsTickReport,
    ) {
        report.impacts_resolved += 1;
        let is_unguided_ground = (ctx.flags & ProjectileFlags::UNGUIDED_ATTACK_GROUND) != 0;

        // 1. Direct primary target application (when entity-locked and target is within generous hit tolerance).
        let mut primary_hit_id = INVALID_ENTITY_ID;
        if !is_unguided_ground
            && ctx.direct_target_id != INVALID_ENTITY_ID
            && let Some(target_snap) = entities.get(ctx.direct_target_id).copied()
            && target_snap.hp_current > 0
        {
            let hit_tol_cm: i64 = if ctx.archetype == ProjectileArchetype::BallisticArc {
                ctx.splash_radius_cm.max(300) as i64
            } else {
                450
            };
            let dx = (target_snap.pos_x_cm - ctx.impact_x_cm) as i64;
            let dy = (target_snap.pos_y_cm - ctx.impact_y_cm) as i64;
            if ctx.archetype == ProjectileArchetype::Hitscan
                || dx * dx + dy * dy <= hit_tol_cm * hit_tol_cm
            {
                primary_hit_id = target_snap.entity_id;
                Self::apply_damage_to_victim(
                    &ctx,
                    target_snap.entity_id,
                    BPS_SCALE,
                    terrain,
                    balance,
                    entities,
                    report,
                );
            }
        }

        // 2. Splash / AoE application (includes `AttackGround` hitting stealthed units at `100%` normal damage!).
        if ctx.splash_radius_cm > 0 {
            let r_sq = (ctx.splash_radius_cm as i64) * (ctx.splash_radius_cm as i64);
            let ent_len = entities.len();
            let mut idx: u32 = 0;
            while idx < ent_len {
                let vid = entities.ids_slice()[idx as usize];
                if vid == primary_hit_id {
                    idx += 1;
                    continue;
                }
                let victim = entities.as_slice()[idx as usize];
                if victim.hp_current <= 0
                    || victim.kind == EntityKind::NeutralSupplyNode
                    || (victim.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) != 0
                    || victim.altitude_band == AltitudeBand::HighAlt
                {
                    idx += 1;
                    continue;
                }
                // `AT_Kinetic_AP` `1.5m` mini-splash applies strictly to enemy infantry!
                if ctx.damage_type == WeaponDamageType::AtKineticAp
                    && (ctx.flags & ProjectileFlags::SUPERWEAPON_OR_SELF_DETONATE) == 0
                    && victim.armor_class != ArmorClass::InfantryUnarmored
                {
                    idx += 1;
                    continue;
                }

                let dx = (victim.pos_x_cm - ctx.impact_x_cm) as i64;
                let dy = (victim.pos_y_cm - ctx.impact_y_cm) as i64;
                if dx * dx + dy * dy <= r_sq {
                    let is_allied_or_self = victim.owner_slot != NEUTRAL_OWNER_SLOT
                        && (victim.owner_slot == ctx.shooter_owner_slot
                            || victim.team_id == ctx.shooter_team_id);
                    let splash_scale_bps = if is_allied_or_self {
                        if (ctx.flags & ProjectileFlags::SUPERWEAPON_OR_SELF_DETONATE) != 0 {
                            SUPERWEAPON_SELF_SPLASH_BPS
                        } else if matches!(
                            ctx.damage_type,
                            WeaponDamageType::ArtilleryHeSiege
                                | WeaponDamageType::ThermobaricHazmat
                        ) {
                            ALLIED_ARTILLERY_SPLASH_BPS
                        } else {
                            0
                        }
                    } else {
                        // `SPEC.md` §4.2: `AttackGround` / splash hits stealthed enemy units at 100% normal damage!
                        BPS_SCALE
                    };
                    if splash_scale_bps > 0 {
                        Self::apply_damage_to_victim(
                            &ctx,
                            vid,
                            splash_scale_bps,
                            terrain,
                            balance,
                            entities,
                            report,
                        );
                    }
                }
                idx += 1;
            }
        }
    }

    fn apply_damage_to_victim(
        ctx: &ImpactContext,
        victim_id: u32,
        splash_scale_bps: i32,
        terrain: &TerrainGrid,
        balance: &BalanceMatrix,
        entities: &mut SparseSet<EntityState>,
        report: &mut BallisticsTickReport,
    ) {
        let Some(victim_snap) = entities.get(victim_id).copied() else {
            return;
        };
        if victim_snap.hp_current <= 0 || victim_snap.kind == EntityKind::NeutralSupplyNode {
            return;
        }

        let impact_arc = compute_impact_arc(
            ctx.damage_type,
            ctx.origin_x_cm,
            ctx.origin_y_cm,
            &victim_snap,
        );
        let cover_state = determine_entity_cover_state(&victim_snap, terrain);
        let extra_garrison_dr =
            if (victim_snap.upgrade_flags & BuildingUpgradeFlags::FORTIFIED_MASONRY) != 0 {
                1_500
            } else {
                0
            };
        let eff_bps = balance.compute_effective_multiplier_bps(
            ctx.damage_type,
            victim_snap.armor_class,
            impact_arc,
            cover_state,
            (ctx.flags & ProjectileFlags::CLEARS_COVER) != 0,
            extra_garrison_dr,
        );
        let scaled_raw = (((ctx.raw_scaled_damage_hp as i64) * (splash_scale_bps as i64))
            / (BPS_SCALE as i64))
            .max(1) as i32;
        let mut final_damage = BalanceMatrix::apply_multiplier_damage(scaled_raw, eff_bps);
        if victim_snap.target_mark_ticks > 0 && final_damage > 0 {
            // `TargetMark` (`SPEC.md` §5): +15% (`11500 bps`) incoming damage vulnerability.
            final_damage = (((final_damage as i64) * 11_500) / (BPS_SCALE as i64)).max(1) as i32;
        }
        if final_damage <= 0 {
            return;
        }

        let is_opposing_player_entity = victim_snap.owner_slot != NEUTRAL_OWNER_SLOT
            && ctx.shooter_owner_slot != NEUTRAL_OWNER_SLOT
            && victim_snap.owner_slot != ctx.shooter_owner_slot
            && victim_snap.team_id != ctx.shooter_team_id;

        let mut killed = false;
        let victim_cost = victim_snap.base_cost_credits;
        if let Some(v_mut) = entities.get_mut(victim_id) {
            let mut rem = final_damage;
            if v_mut.shield_current > 0 {
                let absorbed = v_mut.shield_current.min(rem);
                v_mut.shield_current -= absorbed;
                rem -= absorbed;
            }
            if rem > 0 {
                v_mut.hp_current = (v_mut.hp_current - rem).max(0);
                v_mut.recompute_squad_alive();
            }
            v_mut.out_of_combat_ticks = 0;
            v_mut.hit_flash_ticks = 3;

            if v_mut.hp_current > 0 {
                // Apply deterministic EMP pulse (`[50, 80]` ticks with `180t` grace) & EmpSlow.
                if ctx.emp_pulse_disable_ticks > 0
                    && v_mut.emp_grace_ticks == 0
                    && v_mut.armor_class != ArmorClass::InfantryUnarmored
                {
                    let clamped_emp = ctx.emp_pulse_disable_ticks.clamp(
                        balance.emp_rules_ticks.disable_min_ticks,
                        balance.emp_rules_ticks.disable_max_ticks,
                    );
                    v_mut.emp_disabled_ticks = v_mut.emp_disabled_ticks.max(clamped_emp);
                    v_mut.emp_grace_ticks = balance.emp_rules_ticks.grace_period_ticks;
                    v_mut.status_flags |= EntityStatusFlags::EMP_DISABLED;
                }
                if ctx.emp_slow_ticks > 0 && ctx.emp_slow_bps > 0 {
                    v_mut.emp_slow_ticks = v_mut.emp_slow_ticks.max(ctx.emp_slow_ticks);
                    v_mut.emp_slow_bps = v_mut.emp_slow_bps.max(ctx.emp_slow_bps);
                }
            } else {
                v_mut.in_flight_projected_damage = 0;
                killed = true;
            }
        }

        if is_opposing_player_entity {
            report.opposing_team_combat_damage_dealt = true;
            if killed
                && ctx.shooter_entity_id != INVALID_ENTITY_ID
                && let Some(shooter_mut) = entities.get_mut(ctx.shooter_entity_id)
                && shooter_mut.hp_current > 0
            {
                shooter_mut.award_combat_xp(victim_cost);
            }
        }
    }

    /// Single authoritative projectile slot termination helper: ALWAYS releases the exact stored
    /// `(reserved_target_id, reserved_damage)` (`clamped >= 0`) so `in_flight_projected_damage`
    /// never drifts across impacts, misses, `APS`/`CIWS` interceptions, `EMCON` deflections, or TTL expiry!
    fn terminate_projectile_slot(&mut self, slot_idx: u32, entities: &mut SparseSet<EntityState>) {
        let slot = self.slots[slot_idx as usize];
        if slot.active {
            Self::release_reservation(entities, slot.reserved_target_id, slot.reserved_damage);
            self.slots[slot_idx as usize] = ProjectileSlot::default();
        }
    }

    fn terminate_overflow_slot(&mut self, ov_idx: u32, entities: &mut SparseSet<EntityState>) {
        let entry = self.overflow_hitscans[ov_idx as usize];
        if entry.active {
            Self::release_reservation(entities, entry.reserved_target_id, entry.reserved_damage);
            self.overflow_hitscans[ov_idx as usize] = DelayedHitscanEntry::default();
        }
    }

    pub fn release_reservation(
        entities: &mut SparseSet<EntityState>,
        reserved_target_id: u32,
        reserved_damage: i32,
    ) {
        if reserved_target_id != INVALID_ENTITY_ID
            && reserved_damage > 0
            && let Some(target_mut) = entities.get_mut(reserved_target_id)
        {
            target_mut.in_flight_projected_damage = target_mut
                .in_flight_projected_damage
                .saturating_sub(reserved_damage)
                .max(0);
        }
    }

    fn find_free_projectile_slot(&self) -> Option<u32> {
        let mut i: u32 = 0;
        while i < MAX_ACTIVE_PROJECTILES {
            if !self.slots[i as usize].active {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn find_free_overflow_slot(&self) -> Option<u32> {
        let mut i: u32 = 0;
        while i < MAX_DELAYED_HITSCAN_OVERFLOW {
            if !self.overflow_hitscans[i as usize].active {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_u32_le(self.next_projectile_uid)?;
        let mut i: u32 = 0;
        while i < MAX_ACTIVE_PROJECTILES {
            self.slots[i as usize].write_to_snapshot(w)?;
            i += 1;
        }
        let mut ov: u32 = 0;
        while ov < MAX_DELAYED_HITSCAN_OVERFLOW {
            self.overflow_hitscans[ov as usize].write_to_snapshot(w)?;
            ov += 1;
        }
        Ok(())
    }

    pub fn read_from_snapshot(&mut self, r: &mut SnapshotReader<'_>) -> Result<(), SnapshotError> {
        self.next_projectile_uid = r.read_u32_le()?.max(1);
        let mut i: u32 = 0;
        while i < MAX_ACTIVE_PROJECTILES {
            self.slots[i as usize] = ProjectileSlot::read_from_snapshot(r)?;
            i += 1;
        }
        let mut ov: u32 = 0;
        while ov < MAX_DELAYED_HITSCAN_OVERFLOW {
            self.overflow_hitscans[ov as usize] = DelayedHitscanEntry::read_from_snapshot(r)?;
            ov += 1;
        }
        Ok(())
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u32_le(self.next_projectile_uid);
        let mut i: u32 = 0;
        while i < MAX_ACTIVE_PROJECTILES {
            self.slots[i as usize].hash_into(h);
            i += 1;
        }
        let mut ov: u32 = 0;
        while ov < MAX_DELAYED_HITSCAN_OVERFLOW {
            self.overflow_hitscans[ov as usize].hash_into(h);
            ov += 1;
        }
    }
}

struct ImpactContext {
    archetype: ProjectileArchetype,
    damage_type: WeaponDamageType,
    flags: u8,
    shooter_entity_id: u32,
    shooter_owner_slot: u8,
    shooter_team_id: u8,
    origin_x_cm: i32,
    origin_y_cm: i32,
    impact_x_cm: i32,
    impact_y_cm: i32,
    direct_target_id: u32,
    raw_scaled_damage_hp: i32,
    splash_radius_cm: i32,
    emp_pulse_disable_ticks: u16,
    emp_slow_bps: i16,
    emp_slow_ticks: u16,
}

pub fn classify_weapon_ballistic_archetype(weapon: &NativeWeaponSlot) -> ProjectileArchetype {
    if (weapon.flags & WeaponSlotFlags::IS_HITSCAN) != 0 {
        return ProjectileArchetype::Hitscan;
    }
    if (weapon.flags & WeaponSlotFlags::IS_BALLISTIC_ARC) != 0 {
        return ProjectileArchetype::BallisticArc;
    }
    match weapon.damage_type {
        WeaponDamageType::SmallArmsMg | WeaponDamageType::HelionArcEnergy => {
            if weapon.projectile_speed_cm_per_sec > 0 {
                ProjectileArchetype::DirectApOccluded
            } else {
                ProjectileArchetype::Hitscan
            }
        }
        WeaponDamageType::ArtilleryHeSiege | WeaponDamageType::ThermobaricHazmat => {
            ProjectileArchetype::BallisticArc
        }
        WeaponDamageType::AutoCannonCiws
        | WeaponDamageType::AtKineticAp
        | WeaponDamageType::AtgmTopAttack
        | WeaponDamageType::FlakSamAa => ProjectileArchetype::DirectApOccluded,
    }
}

#[allow(clippy::too_many_arguments)]
fn estimate_expected_impact_damage(
    damage_type: WeaponDamageType,
    flags: u8,
    raw_scaled_damage_hp: i32,
    origin_x_cm: i32,
    origin_y_cm: i32,
    target: &EntityState,
    terrain: &TerrainGrid,
    balance: &BalanceMatrix,
) -> i32 {
    let arc = compute_impact_arc(damage_type, origin_x_cm, origin_y_cm, target);
    let cover = determine_entity_cover_state(target, terrain);
    let extra_dr = if (target.upgrade_flags & BuildingUpgradeFlags::FORTIFIED_MASONRY) != 0 {
        1_500
    } else {
        0
    };
    let eff_bps = balance.compute_effective_multiplier_bps(
        damage_type,
        target.armor_class,
        arc,
        cover,
        (flags & ProjectileFlags::CLEARS_COVER) != 0,
        extra_dr,
    );
    BalanceMatrix::apply_multiplier_damage(raw_scaled_damage_hp, eff_bps)
}

pub fn compute_impact_arc(
    damage_type: WeaponDamageType,
    origin_x_cm: i32,
    origin_y_cm: i32,
    victim: &EntityState,
) -> ImpactArc {
    if damage_type == WeaponDamageType::AtgmTopAttack {
        return ImpactArc::TopAttack;
    }
    if !victim.armor_class.uses_directional_armor() {
        return ImpactArc::Front;
    }
    // Vector from victim center toward incoming shot origin:
    // delta <= 4500 cdeg (45°) of hull_yaw -> Front; >= 13500 cdeg (135°) -> Rear; else Side.
    let incoming_yaw = atan2_cm(origin_y_cm - victim.pos_y_cm, origin_x_cm - victim.pos_x_cm);
    let abs_delta = (angle_delta_cdeg(victim.hull_yaw_cdeg, incoming_yaw) as i32).abs();
    if abs_delta <= 4_500 {
        ImpactArc::Front
    } else if abs_delta >= 13_500 {
        ImpactArc::Rear
    } else {
        ImpactArc::Side
    }
}

pub fn determine_entity_cover_state(victim: &EntityState, terrain: &TerrainGrid) -> CoverState {
    if matches!(victim.kind, EntityKind::NeutralGarrison)
        || (victim.kind == EntityKind::Structure && victim.fireport_proxy.occupied_count > 0)
    {
        return CoverState::Garrison;
    }
    if victim.domain == crate::pathfinding::tile_packed::NavDomain::Air
        || victim.altitude_band != AltitudeBand::Surface
    {
        return CoverState::OpenGround;
    }
    let tile = terrain.world_cm_to_clamped_tile(victim.pos_x_cm, victim.pos_y_cm);
    match terrain.tile_at(tile.x, tile.y).cover_kind() {
        TileCoverKind::Rubble => CoverState::Rubble,
        TileCoverKind::Bunker | TileCoverKind::Civilian => CoverState::Garrison,
        TileCoverKind::None => CoverState::OpenGround,
    }
}
