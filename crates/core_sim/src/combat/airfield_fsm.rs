use crate::data::balance_matrix::WeaponDamageType;
use crate::data::faction_registry::AltitudeBand;
use crate::data::socket_tables::{CANONICAL_SOUTH_FACING_CDEG, TacticalAirfieldSocketSpec};
use crate::math::lut_trig::{atan2_cm, cos_cdeg, normalize_cdeg, sin_cdeg};
use crate::pathfinding::tile_packed::NavDomain;
use crate::serialization::codec::DeterministicXxh64;
use crate::serialization::lz4_snapshot::{SnapshotError, SnapshotReader, SnapshotWriter};
use crate::world::entity::{EntityKind, EntityState, NativeWeaponSlot, WeaponSlotFlags};
use crate::world::sparse_set::{INVALID_ENTITY_ID, SparseSet};

pub const MAX_AIRFIELDS: u32 = 32;
pub const MAX_AIRCRAFT_RECORDS: u32 = 128;
pub const AIRFIELD_PAD_COUNT: u32 = 4;
pub const DEFAULT_REARM_TICKS: u16 = 80; // 4.0s rearm & reload cycle on pad
pub const DEFAULT_STRIKE_JET_AMMO: u8 = 2;
pub const ORPHAN_LOITER_ANGULAR_STEP_CDEG: i16 = 300; // 3.0 deg/tick smooth loiter orbit

/// `5` Operational Pad States on a `4`-Pad Tactical Airfield (`pad_0..pad_3`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum AirfieldPadState {
    #[default]
    Empty = 0,
    ParkedReady = 1,
    Rearming = 2,
    TaxiToRunway = 3,
    TakeoffRoll = 4,
    ReservedAirborne = 5,
}

impl AirfieldPadState {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Empty),
            1 => Some(Self::ParkedReady),
            2 => Some(Self::Rearming),
            3 => Some(Self::TaxiToRunway),
            4 => Some(Self::TakeoffRoll),
            5 => Some(Self::ReservedAirborne),
            _ => None,
        }
    }
}

/// Aircraft operational FSM states (`5` pad-bound `Strike Jet` states + `OrphanLoiter` + `LowAltFreeHover`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum AircraftFlightState {
    #[default]
    ParkedReady = 0,
    Rearming = 1,
    TaxiToRunway = 2,
    TakeoffRoll = 3,
    AirborneSortie = 4,
    ReturningToBase = 5,
    OrphanLoiter = 6,
    LowAltFreeHover = 7,
}

impl AircraftFlightState {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::ParkedReady),
            1 => Some(Self::Rearming),
            2 => Some(Self::TaxiToRunway),
            3 => Some(Self::TakeoffRoll),
            4 => Some(Self::AirborneSortie),
            5 => Some(Self::ReturningToBase),
            6 => Some(Self::OrphanLoiter),
            7 => Some(Self::LowAltFreeHover),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AirfieldInstanceRecord {
    pub active: bool,
    pub airfield_entity_id: u32,
    pub owner_slot: u8,
    pub team_id: u8,
    pub pad_states: [AirfieldPadState; 4],
    pub pad_aircraft_ids: [u32; 4],
    pub takeoff_stagger_remaining_ticks: u16,
}

impl AirfieldInstanceRecord {
    pub fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_bool(self.active)?;
        if !self.active {
            return Ok(());
        }
        w.write_u32_le(self.airfield_entity_id)?;
        w.write_u8(self.owner_slot)?;
        w.write_u8(self.team_id)?;
        let mut p: u32 = 0;
        while p < AIRFIELD_PAD_COUNT {
            w.write_u8(self.pad_states[p as usize] as u8)?;
            w.write_u32_le(self.pad_aircraft_ids[p as usize])?;
            p += 1;
        }
        w.write_u16_le(self.takeoff_stagger_remaining_ticks)?;
        Ok(())
    }

    pub fn read_from_snapshot(r: &mut SnapshotReader<'_>) -> Result<Self, SnapshotError> {
        let active = r.read_bool()?;
        if !active {
            return Ok(Self::default());
        }
        let airfield_entity_id = r.read_u32_le()?;
        let owner_slot = r.read_u8()?;
        let team_id = r.read_u8()?;
        let mut pad_states = [AirfieldPadState::Empty; 4];
        let mut pad_aircraft_ids = [INVALID_ENTITY_ID; 4];
        let mut p: u32 = 0;
        while p < AIRFIELD_PAD_COUNT {
            pad_states[p as usize] =
                AirfieldPadState::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
            pad_aircraft_ids[p as usize] = r.read_u32_le()?;
            p += 1;
        }
        let takeoff_stagger_remaining_ticks = r.read_u16_le()?;
        Ok(Self {
            active: true,
            airfield_entity_id,
            owner_slot,
            team_id,
            pad_states,
            pad_aircraft_ids,
            takeoff_stagger_remaining_ticks,
        })
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u8(u8::from(self.active));
        if !self.active {
            return;
        }
        h.write_u32_le(self.airfield_entity_id);
        h.write_u8(self.owner_slot);
        h.write_u8(self.team_id);
        let mut p: u32 = 0;
        while p < AIRFIELD_PAD_COUNT {
            h.write_u8(self.pad_states[p as usize] as u8);
            h.write_u32_le(self.pad_aircraft_ids[p as usize]);
            p += 1;
        }
        h.write_u16_le(self.takeoff_stagger_remaining_ticks);
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AircraftFsmRecord {
    pub active: bool,
    pub aircraft_entity_id: u32,
    pub owner_slot: u8,
    pub altitude_band: AltitudeBand,
    pub state: AircraftFlightState,
    pub home_airfield_id: u32,
    pub assigned_pad_index: u8, // 0..3 for Strike Jets; 0xFF for pad-independent Low-Alt aircraft
    pub rearm_remaining_ticks: u16,
    pub sortie_goal_x_cm: i32,
    pub sortie_goal_y_cm: i32,
    pub has_pending_sortie: bool,
    pub loiter_anchor_entity_id: u32,
    pub loiter_angle_cdeg: i16,
}

impl AircraftFsmRecord {
    pub fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_bool(self.active)?;
        if !self.active {
            return Ok(());
        }
        w.write_u32_le(self.aircraft_entity_id)?;
        w.write_u8(self.owner_slot)?;
        w.write_u8(self.altitude_band as u8)?;
        w.write_u8(self.state as u8)?;
        w.write_u32_le(self.home_airfield_id)?;
        w.write_u8(self.assigned_pad_index)?;
        w.write_u16_le(self.rearm_remaining_ticks)?;
        w.write_i32_le(self.sortie_goal_x_cm)?;
        w.write_i32_le(self.sortie_goal_y_cm)?;
        w.write_bool(self.has_pending_sortie)?;
        w.write_u32_le(self.loiter_anchor_entity_id)?;
        w.write_i16_le(self.loiter_angle_cdeg)?;
        Ok(())
    }

    pub fn read_from_snapshot(r: &mut SnapshotReader<'_>) -> Result<Self, SnapshotError> {
        let active = r.read_bool()?;
        if !active {
            return Ok(Self::default());
        }
        let aircraft_entity_id = r.read_u32_le()?;
        let owner_slot = r.read_u8()?;
        let altitude_band = match r.read_u8()? {
            0 => AltitudeBand::Surface,
            1 => AltitudeBand::LowAlt,
            2 => AltitudeBand::HighAlt,
            _ => return Err(SnapshotError::InvalidData),
        };
        let state = AircraftFlightState::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
        let home_airfield_id = r.read_u32_le()?;
        let assigned_pad_index = r.read_u8()?;
        let rearm_remaining_ticks = r.read_u16_le()?;
        let sortie_goal_x_cm = r.read_i32_le()?;
        let sortie_goal_y_cm = r.read_i32_le()?;
        let has_pending_sortie = r.read_bool()?;
        let loiter_anchor_entity_id = r.read_u32_le()?;
        let loiter_angle_cdeg = r.read_i16_le()?;
        Ok(Self {
            active: true,
            aircraft_entity_id,
            owner_slot,
            altitude_band,
            state,
            home_airfield_id,
            assigned_pad_index,
            rearm_remaining_ticks,
            sortie_goal_x_cm,
            sortie_goal_y_cm,
            has_pending_sortie,
            loiter_anchor_entity_id,
            loiter_angle_cdeg,
        })
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u8(u8::from(self.active));
        if !self.active {
            return;
        }
        h.write_u32_le(self.aircraft_entity_id);
        h.write_u8(self.owner_slot);
        h.write_u8(self.altitude_band as u8);
        h.write_u8(self.state as u8);
        h.write_u32_le(self.home_airfield_id);
        h.write_u8(self.assigned_pad_index);
        h.write_u16_le(self.rearm_remaining_ticks);
        h.write_i32_le(self.sortie_goal_x_cm);
        h.write_i32_le(self.sortie_goal_y_cm);
        h.write_u8(u8::from(self.has_pending_sortie));
        h.write_u32_le(self.loiter_anchor_entity_id);
        h.write_i16_le(self.loiter_angle_cdeg);
    }
}

/// Normative `SPEC.md` §4.3 Altitude AA Targeting Matrix:
/// - `AutoCannon_CIWS` / `Point-Defense` (`IS_CIWS`) engages **`Low-Alt` airframes** AND intercepts
///   `High-Alt` ordnance (`can_weapon_intercept_ordnance`), **NEVER `High-Alt` jet airframes**!
/// - `Flak_SAM_AA` (`SAM`, `MANPADS`, `Mobile AA`) engages **both `Low-Alt` and `High-Alt` airframes**.
pub const fn can_weapon_engage_entity(weapon: &NativeWeaponSlot, target: &EntityState) -> bool {
    if !weapon.active {
        return false;
    }
    match target.altitude_band {
        AltitudeBand::HighAlt => {
            if matches!(weapon.damage_type, WeaponDamageType::AutoCannonCiws)
                || (weapon.flags & WeaponSlotFlags::IS_CIWS) != 0
            {
                return false;
            }
            (weapon.flags & WeaponSlotFlags::CAN_TARGET_HIGH_ALT) != 0
                || matches!(weapon.damage_type, WeaponDamageType::FlakSamAa)
        }
        AltitudeBand::LowAlt => {
            (weapon.flags & WeaponSlotFlags::CAN_TARGET_LOW_ALT) != 0
                || matches!(
                    weapon.damage_type,
                    WeaponDamageType::AutoCannonCiws | WeaponDamageType::FlakSamAa
                )
        }
        AltitudeBand::Surface => {
            if (weapon.flags
                & (WeaponSlotFlags::CAN_TARGET_GROUND
                    | WeaponSlotFlags::CAN_TARGET_LOW_ALT
                    | WeaponSlotFlags::CAN_TARGET_HIGH_ALT))
                == 0
            {
                // Default surface weapon if no explicit flags were populated yet.
                !matches!(weapon.damage_type, WeaponDamageType::FlakSamAa)
            } else {
                (weapon.flags & WeaponSlotFlags::CAN_TARGET_GROUND) != 0
            }
        }
    }
}

/// `AutoCannon_CIWS` / `Point-Defense` (`WeaponSlotFlags::IS_CIWS`) intercepts incoming missiles/ordnance,
/// including `High-Alt` Strike Jet ordnance (`intercept_hp`), without targeting `High-Alt` jet hulls!
pub const fn can_weapon_intercept_ordnance(
    weapon: &NativeWeaponSlot,
    _is_high_alt_ordnance: bool,
) -> bool {
    weapon.active && (weapon.flags & WeaponSlotFlags::IS_CIWS) != 0
}

/// Pre-allocated `4`-Pad Tactical Airfield & Aircraft FSM Arena (`0` mid-tick heap allocations).
pub struct AirfieldFsmArena {
    airfields: [AirfieldInstanceRecord; 32],
    aircraft: [AircraftFsmRecord; 128],
}

impl Default for AirfieldFsmArena {
    fn default() -> Self {
        Self::new()
    }
}

impl AirfieldFsmArena {
    pub const fn new() -> Self {
        Self {
            airfields: [AirfieldInstanceRecord {
                active: false,
                airfield_entity_id: INVALID_ENTITY_ID,
                owner_slot: 0,
                team_id: 0,
                pad_states: [AirfieldPadState::Empty; 4],
                pad_aircraft_ids: [INVALID_ENTITY_ID; 4],
                takeoff_stagger_remaining_ticks: 0,
            }; 32],
            aircraft: [AircraftFsmRecord {
                active: false,
                aircraft_entity_id: INVALID_ENTITY_ID,
                owner_slot: 0,
                altitude_band: AltitudeBand::LowAlt,
                state: AircraftFlightState::LowAltFreeHover,
                home_airfield_id: INVALID_ENTITY_ID,
                assigned_pad_index: 0xFF,
                rearm_remaining_ticks: 0,
                sortie_goal_x_cm: 0,
                sortie_goal_y_cm: 0,
                has_pending_sortie: false,
                loiter_anchor_entity_id: INVALID_ENTITY_ID,
                loiter_angle_cdeg: 0,
            }; 128],
        }
    }

    pub fn register_airfield(
        &mut self,
        airfield_entity_id: u32,
        owner_slot: u8,
        team_id: u8,
    ) -> bool {
        if self.find_airfield_slot(airfield_entity_id).is_some() {
            return true;
        }
        let mut i: u32 = 0;
        while i < MAX_AIRFIELDS {
            if !self.airfields[i as usize].active {
                self.airfields[i as usize] = AirfieldInstanceRecord {
                    active: true,
                    airfield_entity_id,
                    owner_slot,
                    team_id,
                    pad_states: [AirfieldPadState::Empty; 4],
                    pad_aircraft_ids: [INVALID_ENTITY_ID; 4],
                    takeoff_stagger_remaining_ticks: 0,
                };
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn airfield_record(&self, airfield_entity_id: u32) -> Option<AirfieldInstanceRecord> {
        let slot = self.find_airfield_slot(airfield_entity_id)?;
        Some(self.airfields[slot as usize])
    }

    pub fn aircraft_record(&self, aircraft_entity_id: u32) -> Option<AircraftFsmRecord> {
        let slot = self.find_aircraft_slot(aircraft_entity_id)?;
        Some(self.aircraft[slot as usize])
    }

    pub fn free_pad_count(&self, airfield_entity_id: u32) -> u8 {
        let Some(af_slot) = self.find_airfield_slot(airfield_entity_id) else {
            return 0;
        };
        let af = &self.airfields[af_slot as usize];
        let mut free: u8 = 0;
        let mut p: u32 = 0;
        while p < AIRFIELD_PAD_COUNT {
            if af.pad_states[p as usize] == AirfieldPadState::Empty
                && af.pad_aircraft_ids[p as usize] == INVALID_ENTITY_ID
            {
                free += 1;
            }
            p += 1;
        }
        free
    }

    /// Spawns/registers a newly produced aircraft:
    /// - **`Low-Alt` (`Gunships`, `Pegasus`, `Vortex`, `Korsar`)**: Launches directly to `LowAltFreeHover`
    ///   at `z = spec.low_alt_cruise_z_cm` (`450 cm`) **without occupying or reserving any of the `4` `Strike Jet` pads**!
    /// - **`High-Alt` (`Strike Jets`, `Ammo = 2`)**: Reserves the lowest-index free pad `0..3` on `airfield_entity_id`
    ///   and positions the jet at `pad.park_cm` (`ParkedReady`, `heading_cdeg = 9000` South). Returns `false` if all `4` pads are full.
    #[allow(clippy::too_many_arguments)]
    pub fn register_aircraft(
        &mut self,
        aircraft_entity_id: u32,
        airfield_entity_id: u32,
        altitude_band: AltitudeBand,
        rally_x_cm: i32,
        rally_y_cm: i32,
        spec: &TacticalAirfieldSocketSpec,
        entities: &mut SparseSet<EntityState>,
    ) -> bool {
        let Some(aircraft_snap) = entities.get(aircraft_entity_id).copied() else {
            return false;
        };
        let Some(rec_slot) = self.find_free_aircraft_slot() else {
            return false;
        };

        if altitude_band == AltitudeBand::LowAlt {
            // `SPEC.md` §4.3: Low-Alt VTOL/Gunships do NOT reserve `pad_0..pad_3`!
            if let Some(ac_mut) = entities.get_mut(aircraft_entity_id) {
                ac_mut.domain = NavDomain::Air;
                ac_mut.altitude_band = AltitudeBand::LowAlt;
                ac_mut.pos_z_cm = spec.low_alt_cruise_z_cm;
                ac_mut.hull_yaw_cdeg = CANONICAL_SOUTH_FACING_CDEG;
                ac_mut.turret_yaw_cdeg = CANONICAL_SOUTH_FACING_CDEG;
            }
            self.aircraft[rec_slot as usize] = AircraftFsmRecord {
                active: true,
                aircraft_entity_id,
                owner_slot: aircraft_snap.owner_slot,
                altitude_band: AltitudeBand::LowAlt,
                state: AircraftFlightState::LowAltFreeHover,
                home_airfield_id: INVALID_ENTITY_ID,
                assigned_pad_index: 0xFF,
                rearm_remaining_ticks: 0,
                sortie_goal_x_cm: rally_x_cm,
                sortie_goal_y_cm: rally_y_cm,
                has_pending_sortie: true,
                loiter_anchor_entity_id: INVALID_ENTITY_ID,
                loiter_angle_cdeg: 0,
            };
            return true;
        }

        // High-Alt Strike Jet -> requires a free pad `0..3` on `airfield_entity_id`.
        let Some(af_slot) = self.find_airfield_slot(airfield_entity_id) else {
            return false;
        };
        let Some(af_ent) = entities.get(airfield_entity_id).copied() else {
            return false;
        };
        let mut chosen_pad: Option<u8> = None;
        let mut p: u32 = 0;
        while p < AIRFIELD_PAD_COUNT {
            if self.airfields[af_slot as usize].pad_states[p as usize] == AirfieldPadState::Empty
                && self.airfields[af_slot as usize].pad_aircraft_ids[p as usize]
                    == INVALID_ENTITY_ID
            {
                chosen_pad = Some(p as u8);
                break;
            }
            p += 1;
        }
        let Some(pad_idx) = chosen_pad else {
            return false;
        };

        let pad_sock = spec.pads[pad_idx as usize];
        let park_world = pad_sock.park_cm.to_world_cm(
            af_ent.pos_x_cm,
            af_ent.pos_y_cm,
            af_ent.pos_z_cm,
            af_ent.hull_yaw_cdeg,
        );
        if let Some(ac_mut) = entities.get_mut(aircraft_entity_id) {
            ac_mut.domain = NavDomain::Air;
            ac_mut.altitude_band = AltitudeBand::HighAlt;
            ac_mut.pos_x_cm = park_world.x_cm;
            ac_mut.pos_y_cm = park_world.y_cm;
            ac_mut.pos_z_cm = park_world.z_cm;
            ac_mut.hull_yaw_cdeg = spec.heading_cdeg;
            ac_mut.turret_yaw_cdeg = spec.heading_cdeg;
            ac_mut.current_speed_cm_per_sec = 0;
            if ac_mut.ammo_max == 0 {
                ac_mut.ammo_max = DEFAULT_STRIKE_JET_AMMO;
            }
            ac_mut.ammo_current = ac_mut.ammo_max;
        }

        self.airfields[af_slot as usize].pad_states[pad_idx as usize] =
            AirfieldPadState::ParkedReady;
        self.airfields[af_slot as usize].pad_aircraft_ids[pad_idx as usize] = aircraft_entity_id;
        self.aircraft[rec_slot as usize] = AircraftFsmRecord {
            active: true,
            aircraft_entity_id,
            owner_slot: aircraft_snap.owner_slot,
            altitude_band: AltitudeBand::HighAlt,
            state: AircraftFlightState::ParkedReady,
            home_airfield_id: airfield_entity_id,
            assigned_pad_index: pad_idx,
            rearm_remaining_ticks: 0,
            sortie_goal_x_cm: park_world.x_cm,
            sortie_goal_y_cm: park_world.y_cm,
            has_pending_sortie: false,
            loiter_anchor_entity_id: INVALID_ENTITY_ID,
            loiter_angle_cdeg: 0,
        };
        true
    }

    /// Issues a sortie / flight order to `aircraft_entity_id`.
    /// - Parked `Strike Jets` transition `ParkedReady -> TaxiToRunway` (forward-only taxi!).
    /// - Airborne `Strike Jets` (with `ammo_current > 0`) update their sortie destination immediately.
    /// - `Low-Alt` Gunships/VTOL update their free-hover destination immediately.
    pub fn order_sortie(
        &mut self,
        aircraft_entity_id: u32,
        goal_x_cm: i32,
        goal_y_cm: i32,
    ) -> bool {
        let Some(ac_slot) = self.find_aircraft_slot(aircraft_entity_id) else {
            return false;
        };
        let mut rec = self.aircraft[ac_slot as usize];
        rec.sortie_goal_x_cm = goal_x_cm;
        rec.sortie_goal_y_cm = goal_y_cm;
        if rec.state == AircraftFlightState::ParkedReady {
            rec.has_pending_sortie = false;
            rec.state = AircraftFlightState::TaxiToRunway;
            if let Some(af_slot) = self.find_airfield_slot(rec.home_airfield_id)
                && (rec.assigned_pad_index as u32) < AIRFIELD_PAD_COUNT
            {
                self.airfields[af_slot as usize].pad_states[rec.assigned_pad_index as usize] =
                    AirfieldPadState::TaxiToRunway;
            }
        } else {
            rec.has_pending_sortie = true;
        }
        self.aircraft[ac_slot as usize] = rec;
        true
    }

    /// Steps all Airfield pads (`12t` takeoff stagger, Airfield destruction detection, `OrphanLoiter`
    /// auto-rebind or nearest-friendly-structure orbit) and Aircraft kinematics (`0` heap allocations).
    pub fn step_tick(
        &mut self,
        spec: &TacticalAirfieldSocketSpec,
        entities: &mut SparseSet<EntityState>,
    ) {
        // 1. Reconcile destroyed/sold Airfields & tick sequential takeoff stagger timers.
        let mut af_i: u32 = 0;
        while af_i < MAX_AIRFIELDS {
            if !self.airfields[af_i as usize].active {
                af_i += 1;
                continue;
            }
            let af_id = self.airfields[af_i as usize].airfield_entity_id;
            let alive_completed = entities
                .get(af_id)
                .is_some_and(|e| e.hp_current > 0 && !e.is_scaffold);
            if !alive_completed {
                self.handle_airfield_loss(af_i, entities);
                af_i += 1;
                continue;
            }
            if self.airfields[af_i as usize].takeoff_stagger_remaining_ticks > 0 {
                self.airfields[af_i as usize].takeoff_stagger_remaining_ticks -= 1;
            }
            af_i += 1;
        }

        // 2. Step every active aircraft record.
        let mut ac_i: u32 = 0;
        while ac_i < MAX_AIRCRAFT_RECORDS {
            if !self.aircraft[ac_i as usize].active {
                ac_i += 1;
                continue;
            }
            let ac_id = self.aircraft[ac_i as usize].aircraft_entity_id;
            let alive = entities.get(ac_id).is_some_and(|e| e.hp_current > 0);
            if !alive {
                self.release_aircraft_record(ac_i);
                ac_i += 1;
                continue;
            }

            match self.aircraft[ac_i as usize].state {
                AircraftFlightState::LowAltFreeHover => {
                    self.step_low_alt_aircraft(ac_i, spec, entities);
                }
                AircraftFlightState::ParkedReady => {
                    if self.aircraft[ac_i as usize].has_pending_sortie {
                        self.aircraft[ac_i as usize].has_pending_sortie = false;
                        let home_id = self.aircraft[ac_i as usize].home_airfield_id;
                        let pad_idx = self.aircraft[ac_i as usize].assigned_pad_index;
                        self.aircraft[ac_i as usize].state = AircraftFlightState::TaxiToRunway;
                        if let Some(af_slot) = self.find_airfield_slot(home_id)
                            && (pad_idx as u32) < AIRFIELD_PAD_COUNT
                        {
                            self.airfields[af_slot as usize].pad_states[pad_idx as usize] =
                                AirfieldPadState::TaxiToRunway;
                        }
                    }
                }
                AircraftFlightState::Rearming => {
                    self.step_rearming_on_pad(ac_i, entities);
                }
                AircraftFlightState::TaxiToRunway => {
                    self.step_forward_taxi(ac_i, spec, entities);
                }
                AircraftFlightState::TakeoffRoll => {
                    self.step_forward_takeoff_roll(ac_i, spec, entities);
                }
                AircraftFlightState::AirborneSortie => {
                    self.step_airborne_sortie(ac_i, spec, entities);
                }
                AircraftFlightState::ReturningToBase => {
                    self.step_returning_to_base(ac_i, spec, entities);
                }
                AircraftFlightState::OrphanLoiter => {
                    self.step_orphan_loiter(ac_i, spec, entities);
                }
            }
            ac_i += 1;
        }
    }

    fn handle_airfield_loss(&mut self, af_slot: u32, entities: &mut SparseSet<EntityState>) {
        let lost_af = self.airfields[af_slot as usize];
        self.airfields[af_slot as usize] = AirfieldInstanceRecord::default();

        let mut p: u32 = 0;
        while p < AIRFIELD_PAD_COUNT {
            let jet_id = lost_af.pad_aircraft_ids[p as usize];
            if jet_id != INVALID_ENTITY_ID
                && let Some(ac_slot) = self.find_aircraft_slot(jet_id)
            {
                let jet_state = self.aircraft[ac_slot as usize].state;
                if matches!(
                    jet_state,
                    AircraftFlightState::ParkedReady
                        | AircraftFlightState::Rearming
                        | AircraftFlightState::TaxiToRunway
                ) {
                    // Grounded jets still parked/taxiing on the destroyed Airfield roof perish with the structure!
                    if let Some(j_mut) = entities.get_mut(jet_id) {
                        j_mut.hp_current = 0;
                        j_mut.squad_alive = 0;
                    }
                    self.aircraft[ac_slot as usize] = AircraftFsmRecord::default();
                } else {
                    // Airborne / TakeoffRoll / RTB Strike Jet: try deterministic rebind to another owned Airfield,
                    // else transition cleanly into `OrphanLoiter` over nearest friendly structure!
                    self.aircraft[ac_slot as usize].home_airfield_id = INVALID_ENTITY_ID;
                    self.aircraft[ac_slot as usize].assigned_pad_index = 0xFF;
                    if !self.try_rebind_orphan_jet(ac_slot, entities) {
                        self.enter_orphan_loiter(ac_slot, entities);
                    }
                }
            }
            p += 1;
        }
    }

    fn try_rebind_orphan_jet(&mut self, ac_slot: u32, entities: &SparseSet<EntityState>) -> bool {
        let owner_slot = self.aircraft[ac_slot as usize].owner_slot;
        let jet_id = self.aircraft[ac_slot as usize].aircraft_entity_id;

        // Deterministic selection: lowest `airfield_entity_id` owned by `owner_slot` with a free pad `0..3`.
        let mut best_af: Option<(u32, u32, u8)> = None; // (airfield_entity_id ASC, af_slot, pad_idx)
        let mut af_i: u32 = 0;
        while af_i < MAX_AIRFIELDS {
            let af = &self.airfields[af_i as usize];
            if af.active
                && af.owner_slot == owner_slot
                && entities
                    .get(af.airfield_entity_id)
                    .is_some_and(|e| e.hp_current > 0 && !e.is_scaffold)
            {
                let mut p: u32 = 0;
                while p < AIRFIELD_PAD_COUNT {
                    if af.pad_states[p as usize] == AirfieldPadState::Empty
                        && af.pad_aircraft_ids[p as usize] == INVALID_ENTITY_ID
                    {
                        let better = match best_af {
                            None => true,
                            Some((best_eid, _, _)) => af.airfield_entity_id < best_eid,
                        };
                        if better {
                            best_af = Some((af.airfield_entity_id, af_i, p as u8));
                        }
                        break;
                    }
                    p += 1;
                }
            }
            af_i += 1;
        }

        let Some((af_eid, af_slot, pad_idx)) = best_af else {
            return false;
        };
        self.airfields[af_slot as usize].pad_states[pad_idx as usize] =
            AirfieldPadState::ReservedAirborne;
        self.airfields[af_slot as usize].pad_aircraft_ids[pad_idx as usize] = jet_id;
        self.aircraft[ac_slot as usize].home_airfield_id = af_eid;
        self.aircraft[ac_slot as usize].assigned_pad_index = pad_idx;
        self.aircraft[ac_slot as usize].loiter_anchor_entity_id = INVALID_ENTITY_ID;

        let out_of_ammo = entities
            .get(jet_id)
            .is_some_and(|j| j.ammo_max > 0 && j.ammo_current == 0);
        self.aircraft[ac_slot as usize].state = if out_of_ammo
            || self.aircraft[ac_slot as usize].state == AircraftFlightState::ReturningToBase
        {
            self.aircraft[ac_slot as usize].has_pending_sortie = false;
            AircraftFlightState::ReturningToBase
        } else {
            AircraftFlightState::AirborneSortie
        };
        true
    }

    fn enter_orphan_loiter(&mut self, ac_slot: u32, entities: &SparseSet<EntityState>) {
        let ac_id = self.aircraft[ac_slot as usize].aircraft_entity_id;
        let owner_slot = self.aircraft[ac_slot as usize].owner_slot;
        let (jx, jy) = entities
            .get(ac_id)
            .map(|e| (e.pos_x_cm, e.pos_y_cm))
            .unwrap_or((0, 0));
        let anchor_id = Self::find_nearest_owned_structure(owner_slot, jx, jy, entities)
            .unwrap_or(INVALID_ENTITY_ID);
        self.aircraft[ac_slot as usize].state = AircraftFlightState::OrphanLoiter;
        self.aircraft[ac_slot as usize].loiter_anchor_entity_id = anchor_id;
    }

    fn find_nearest_owned_structure(
        owner_slot: u8,
        from_x_cm: i32,
        from_y_cm: i32,
        entities: &SparseSet<EntityState>,
    ) -> Option<u32> {
        let dense = entities.as_slice();
        let count = dense.len() as u32;
        let mut best: Option<(i64, u32)> = None;
        let mut i: u32 = 0;
        while i < count {
            let e = &dense[i as usize];
            if e.hp_current > 0
                && !e.is_scaffold
                && e.owner_slot == owner_slot
                && e.kind == EntityKind::Structure
            {
                let dx = (e.pos_x_cm - from_x_cm) as i64;
                let dy = (e.pos_y_cm - from_y_cm) as i64;
                let d_sq = dx * dx + dy * dy;
                let better = match best {
                    None => true,
                    Some((best_d, best_id)) => {
                        d_sq < best_d || (d_sq == best_d && e.entity_id < best_id)
                    }
                };
                if better {
                    best = Some((d_sq, e.entity_id));
                }
            }
            i += 1;
        }
        best.map(|(_, id)| id)
    }

    fn step_low_alt_aircraft(
        &mut self,
        ac_slot: u32,
        spec: &TacticalAirfieldSocketSpec,
        entities: &mut SparseSet<EntityState>,
    ) {
        let rec = self.aircraft[ac_slot as usize];
        let Some(ac_snap) = entities.get(rec.aircraft_entity_id).copied() else {
            return;
        };
        let speed_tick = (ac_snap.effective_speed_cm_per_sec() / 20).max(0);
        if rec.has_pending_sortie && speed_tick > 0 {
            let (nx, ny, nyaw, arrived) = step_towards_xy(
                ac_snap.pos_x_cm,
                ac_snap.pos_y_cm,
                rec.sortie_goal_x_cm,
                rec.sortie_goal_y_cm,
                speed_tick,
                ac_snap.hull_yaw_cdeg,
            );
            if let Some(ac_mut) = entities.get_mut(rec.aircraft_entity_id) {
                ac_mut.pos_x_cm = nx;
                ac_mut.pos_y_cm = ny;
                ac_mut.pos_z_cm = spec.low_alt_cruise_z_cm;
                ac_mut.hull_yaw_cdeg = nyaw;
                ac_mut.current_speed_cm_per_sec = if arrived {
                    0
                } else {
                    ac_mut.effective_speed_cm_per_sec()
                };
            }
            if arrived {
                self.aircraft[ac_slot as usize].has_pending_sortie = false;
            }
        }

        // Passive `air_repair_aura_radius_cm = 900` repair over any completed friendly Airfield (`SPEC.md` §4.3)!
        let aura_sq =
            (spec.air_repair_aura_radius_cm as i64) * (spec.air_repair_aura_radius_cm as i64);
        let mut in_aura = false;
        let mut af_i: u32 = 0;
        while af_i < MAX_AIRFIELDS {
            let af = &self.airfields[af_i as usize];
            if af.active
                && af.owner_slot == rec.owner_slot
                && let Some(af_ent) = entities.get(af.airfield_entity_id)
                && af_ent.hp_current > 0
                && !af_ent.is_scaffold
            {
                let dx = (af_ent.pos_x_cm - ac_snap.pos_x_cm) as i64;
                let dy = (af_ent.pos_y_cm - ac_snap.pos_y_cm) as i64;
                if dx * dx + dy * dy <= aura_sq {
                    in_aura = true;
                    break;
                }
            }
            af_i += 1;
        }
        if in_aura
            && let Some(ac_mut) = entities.get_mut(rec.aircraft_entity_id)
            && ac_mut.hp_current < ac_mut.hp_max_effective
        {
            ac_mut.hp_current = (ac_mut.hp_current + 2).min(ac_mut.hp_max_effective);
        }
    }

    fn step_forward_taxi(
        &mut self,
        ac_slot: u32,
        spec: &TacticalAirfieldSocketSpec,
        entities: &mut SparseSet<EntityState>,
    ) {
        let rec = self.aircraft[ac_slot as usize];
        let Some(af_slot) = self.find_airfield_slot(rec.home_airfield_id) else {
            return;
        };
        let Some(af_ent) = entities.get(rec.home_airfield_id).copied() else {
            return;
        };
        let Some(ac_snap) = entities.get(rec.aircraft_entity_id).copied() else {
            return;
        };
        let pad_sock = spec.pads[rec.assigned_pad_index as usize];
        let taxi_entry_world = pad_sock.taxi_entry_cm.to_world_cm(
            af_ent.pos_x_cm,
            af_ent.pos_y_cm,
            af_ent.pos_z_cm,
            af_ent.hull_yaw_cdeg,
        );

        // Forward-only taxi speed (`30 cm/tick = 6 m/s`): on canonical South `+9000 cdeg` Airfield,
        // `taxi_entry_cm.y_cm = park_cm.y_cm + 100` -> `y` is strictly non-decreasing (`Δy >= 0`, ZERO backward reversal!).
        let taxi_step_cm: i32 = 35;
        let (mut nx, mut ny, _, arrived) = step_towards_xy(
            ac_snap.pos_x_cm,
            ac_snap.pos_y_cm,
            taxi_entry_world.x_cm,
            taxi_entry_world.y_cm,
            taxi_step_cm,
            spec.heading_cdeg,
        );
        if af_ent.hull_yaw_cdeg == CANONICAL_SOUTH_FACING_CDEG && ny < ac_snap.pos_y_cm {
            ny = ac_snap.pos_y_cm;
        }
        if arrived {
            nx = taxi_entry_world.x_cm;
            ny = taxi_entry_world.y_cm;
        }
        if let Some(ac_mut) = entities.get_mut(rec.aircraft_entity_id) {
            ac_mut.pos_x_cm = nx;
            ac_mut.pos_y_cm = ny;
            ac_mut.pos_z_cm = taxi_entry_world.z_cm;
            ac_mut.hull_yaw_cdeg = spec.heading_cdeg;
            ac_mut.current_speed_cm_per_sec = taxi_step_cm * 20;
        }

        if arrived && self.airfields[af_slot as usize].takeoff_stagger_remaining_ticks == 0 {
            self.airfields[af_slot as usize].takeoff_stagger_remaining_ticks =
                spec.sequential_takeoff_stagger_ticks;
            self.airfields[af_slot as usize].pad_states[rec.assigned_pad_index as usize] =
                AirfieldPadState::TakeoffRoll;
            self.aircraft[ac_slot as usize].state = AircraftFlightState::TakeoffRoll;
        }
    }

    fn step_forward_takeoff_roll(
        &mut self,
        ac_slot: u32,
        spec: &TacticalAirfieldSocketSpec,
        entities: &mut SparseSet<EntityState>,
    ) {
        let rec = self.aircraft[ac_slot as usize];
        let Some(af_slot) = self.find_airfield_slot(rec.home_airfield_id) else {
            return;
        };
        let Some(af_ent) = entities.get(rec.home_airfield_id).copied() else {
            return;
        };
        let Some(ac_snap) = entities.get(rec.aircraft_entity_id).copied() else {
            return;
        };
        let pad_sock = spec.pads[rec.assigned_pad_index as usize];
        let start_w = pad_sock.runway_start_cm.to_world_cm(
            af_ent.pos_x_cm,
            af_ent.pos_y_cm,
            af_ent.pos_z_cm,
            af_ent.hull_yaw_cdeg,
        );
        let end_w = pad_sock.runway_end_cm.to_world_cm(
            af_ent.pos_x_cm,
            af_ent.pos_y_cm,
            af_ent.pos_z_cm,
            af_ent.hull_yaw_cdeg,
        );

        let roll_step_cm = (ac_snap.effective_speed_cm_per_sec() / 20).max(90);
        let (nx, mut ny, _, arrived) = step_towards_xy(
            ac_snap.pos_x_cm,
            ac_snap.pos_y_cm,
            end_w.x_cm,
            end_w.y_cm,
            roll_step_cm,
            spec.heading_cdeg,
        );
        if af_ent.hull_yaw_cdeg == CANONICAL_SOUTH_FACING_CDEG && ny < ac_snap.pos_y_cm {
            ny = ac_snap.pos_y_cm;
        }

        // Interpolate Z smoothly from `runway_start.z_cm` (`40`) to `runway_end.z_cm` (`220`) along forward roll.
        let total_runway_dy = (end_w.y_cm - start_w.y_cm).abs().max(1) as i64;
        let covered_dy = (ny - start_w.y_cm).abs().min(total_runway_dy as i32) as i64;
        let nz = start_w.z_cm
            + ((((end_w.z_cm - start_w.z_cm) as i64) * covered_dy) / total_runway_dy) as i32;

        if let Some(ac_mut) = entities.get_mut(rec.aircraft_entity_id) {
            ac_mut.pos_x_cm = nx;
            ac_mut.pos_y_cm = ny;
            ac_mut.pos_z_cm = if arrived {
                spec.high_alt_cruise_z_cm
            } else {
                nz
            };
            ac_mut.hull_yaw_cdeg = spec.heading_cdeg;
            ac_mut.current_speed_cm_per_sec = roll_step_cm * 20;
        }

        if arrived {
            self.airfields[af_slot as usize].pad_states[rec.assigned_pad_index as usize] =
                AirfieldPadState::ReservedAirborne;
            self.aircraft[ac_slot as usize].state = AircraftFlightState::AirborneSortie;
        }
    }

    fn step_airborne_sortie(
        &mut self,
        ac_slot: u32,
        spec: &TacticalAirfieldSocketSpec,
        entities: &mut SparseSet<EntityState>,
    ) {
        let rec = self.aircraft[ac_slot as usize];
        let Some(ac_snap) = entities.get(rec.aircraft_entity_id).copied() else {
            return;
        };
        if ac_snap.ammo_max > 0 && ac_snap.ammo_current == 0 {
            self.aircraft[ac_slot as usize].state = AircraftFlightState::ReturningToBase;
            self.aircraft[ac_slot as usize].has_pending_sortie = false;
            return;
        }
        let speed_tick = (ac_snap.effective_speed_cm_per_sec() / 20).max(90);
        let (nx, ny, nyaw, _) = step_towards_xy(
            ac_snap.pos_x_cm,
            ac_snap.pos_y_cm,
            rec.sortie_goal_x_cm,
            rec.sortie_goal_y_cm,
            speed_tick,
            ac_snap.hull_yaw_cdeg,
        );
        if let Some(ac_mut) = entities.get_mut(rec.aircraft_entity_id) {
            ac_mut.pos_x_cm = nx;
            ac_mut.pos_y_cm = ny;
            ac_mut.pos_z_cm = spec.high_alt_cruise_z_cm;
            ac_mut.hull_yaw_cdeg = nyaw;
            ac_mut.current_speed_cm_per_sec = speed_tick * 20;
        }
    }

    fn step_returning_to_base(
        &mut self,
        ac_slot: u32,
        spec: &TacticalAirfieldSocketSpec,
        entities: &mut SparseSet<EntityState>,
    ) {
        let rec = self.aircraft[ac_slot as usize];
        let Some(af_slot) = self.find_airfield_slot(rec.home_airfield_id) else {
            if !self.try_rebind_orphan_jet(ac_slot, entities) {
                self.enter_orphan_loiter(ac_slot, entities);
            }
            return;
        };
        let Some(af_ent) = entities.get(rec.home_airfield_id).copied() else {
            return;
        };
        let Some(ac_snap) = entities.get(rec.aircraft_entity_id).copied() else {
            return;
        };
        let pad_sock = spec.pads[rec.assigned_pad_index as usize];
        let park_w = pad_sock.park_cm.to_world_cm(
            af_ent.pos_x_cm,
            af_ent.pos_y_cm,
            af_ent.pos_z_cm,
            af_ent.hull_yaw_cdeg,
        );
        let speed_tick = (ac_snap.effective_speed_cm_per_sec() / 20).max(90);
        let (nx, ny, nyaw, arrived) = step_towards_xy(
            ac_snap.pos_x_cm,
            ac_snap.pos_y_cm,
            park_w.x_cm,
            park_w.y_cm,
            speed_tick,
            ac_snap.hull_yaw_cdeg,
        );
        if let Some(ac_mut) = entities.get_mut(rec.aircraft_entity_id) {
            ac_mut.pos_x_cm = nx;
            ac_mut.pos_y_cm = ny;
            ac_mut.pos_z_cm = if arrived {
                park_w.z_cm
            } else {
                spec.high_alt_cruise_z_cm
            };
            ac_mut.hull_yaw_cdeg = if arrived { spec.heading_cdeg } else { nyaw };
            ac_mut.current_speed_cm_per_sec = if arrived { 0 } else { speed_tick * 20 };
        }
        if arrived {
            self.airfields[af_slot as usize].pad_states[rec.assigned_pad_index as usize] =
                AirfieldPadState::Rearming;
            self.aircraft[ac_slot as usize].state = AircraftFlightState::Rearming;
            self.aircraft[ac_slot as usize].rearm_remaining_ticks = DEFAULT_REARM_TICKS;
        }
    }

    fn step_rearming_on_pad(&mut self, ac_slot: u32, entities: &mut SparseSet<EntityState>) {
        let mut rec = self.aircraft[ac_slot as usize];
        if let Some(ac_mut) = entities.get_mut(rec.aircraft_entity_id)
            && ac_mut.hp_current < ac_mut.hp_max_effective
        {
            ac_mut.hp_current = (ac_mut.hp_current + 4).min(ac_mut.hp_max_effective);
        }
        if rec.rearm_remaining_ticks <= 1 {
            rec.rearm_remaining_ticks = 0;
            rec.state = AircraftFlightState::ParkedReady;
            if let Some(ac_mut) = entities.get_mut(rec.aircraft_entity_id) {
                ac_mut.ammo_current = ac_mut.ammo_max.max(DEFAULT_STRIKE_JET_AMMO);
            }
            if let Some(af_slot) = self.find_airfield_slot(rec.home_airfield_id)
                && (rec.assigned_pad_index as u32) < AIRFIELD_PAD_COUNT
            {
                self.airfields[af_slot as usize].pad_states[rec.assigned_pad_index as usize] =
                    AirfieldPadState::ParkedReady;
            }
        } else {
            rec.rearm_remaining_ticks -= 1;
        }
        self.aircraft[ac_slot as usize] = rec;
    }

    fn step_orphan_loiter(
        &mut self,
        ac_slot: u32,
        spec: &TacticalAirfieldSocketSpec,
        entities: &mut SparseSet<EntityState>,
    ) {
        // First check if a friendly Airfield pad became available -> auto-rebind immediately!
        if self.try_rebind_orphan_jet(ac_slot, entities) {
            return;
        }

        let mut rec = self.aircraft[ac_slot as usize];
        let Some(ac_snap) = entities.get(rec.aircraft_entity_id).copied() else {
            return;
        };

        // Validate or refresh nearest owned friendly structure anchor (`0` fatal fuel crash!).
        let anchor_valid = rec.loiter_anchor_entity_id != INVALID_ENTITY_ID
            && entities.get(rec.loiter_anchor_entity_id).is_some_and(|e| {
                e.hp_current > 0 && !e.is_scaffold && e.owner_slot == rec.owner_slot
            });
        if !anchor_valid {
            rec.loiter_anchor_entity_id = Self::find_nearest_owned_structure(
                rec.owner_slot,
                ac_snap.pos_x_cm,
                ac_snap.pos_y_cm,
                entities,
            )
            .unwrap_or(INVALID_ENTITY_ID);
        }

        let (center_x, center_y) = if rec.loiter_anchor_entity_id != INVALID_ENTITY_ID
            && let Some(anchor) = entities.get(rec.loiter_anchor_entity_id)
        {
            (anchor.pos_x_cm, anchor.pos_y_cm)
        } else {
            (ac_snap.pos_x_cm, ac_snap.pos_y_cm)
        };

        rec.loiter_angle_cdeg = normalize_cdeg(
            (rec.loiter_angle_cdeg as i32) + (ORPHAN_LOITER_ANGULAR_STEP_CDEG as i32),
        );
        let c = cos_cdeg(rec.loiter_angle_cdeg as i32);
        let s = sin_cdeg(rec.loiter_angle_cdeg as i32);
        let r_f64 = crate::math::fixed64::Fixed64::from_cm(spec.orphan_loiter_radius_cm);
        let orbit_x = center_x + r_f64.mul(c).to_cm_trunc() as i32;
        let orbit_y = center_y + r_f64.mul(s).to_cm_trunc() as i32;
        let speed_tick = (ac_snap.effective_speed_cm_per_sec() / 20).max(90);
        let (nx, ny, nyaw, _) = step_towards_xy(
            ac_snap.pos_x_cm,
            ac_snap.pos_y_cm,
            orbit_x,
            orbit_y,
            speed_tick,
            ac_snap.hull_yaw_cdeg,
        );
        if let Some(ac_mut) = entities.get_mut(rec.aircraft_entity_id) {
            ac_mut.pos_x_cm = nx;
            ac_mut.pos_y_cm = ny;
            ac_mut.pos_z_cm = spec.high_alt_cruise_z_cm;
            ac_mut.hull_yaw_cdeg = nyaw;
            ac_mut.current_speed_cm_per_sec = speed_tick * 20;
            // NOTE (`SPEC.md` §4.3): OrphanLoiter jets NEVER reload ammo or repair until rebound to a pad!
        }
        self.aircraft[ac_slot as usize] = rec;
    }

    fn release_aircraft_record(&mut self, ac_slot: u32) {
        let rec = self.aircraft[ac_slot as usize];
        if rec.active
            && rec.home_airfield_id != INVALID_ENTITY_ID
            && (rec.assigned_pad_index as u32) < AIRFIELD_PAD_COUNT
            && let Some(af_slot) = self.find_airfield_slot(rec.home_airfield_id)
            && self.airfields[af_slot as usize].pad_aircraft_ids[rec.assigned_pad_index as usize]
                == rec.aircraft_entity_id
        {
            self.airfields[af_slot as usize].pad_states[rec.assigned_pad_index as usize] =
                AirfieldPadState::Empty;
            self.airfields[af_slot as usize].pad_aircraft_ids[rec.assigned_pad_index as usize] =
                INVALID_ENTITY_ID;
        }
        self.aircraft[ac_slot as usize] = AircraftFsmRecord::default();
    }

    fn find_airfield_slot(&self, airfield_entity_id: u32) -> Option<u32> {
        if airfield_entity_id == INVALID_ENTITY_ID {
            return None;
        }
        let mut i: u32 = 0;
        while i < MAX_AIRFIELDS {
            if self.airfields[i as usize].active
                && self.airfields[i as usize].airfield_entity_id == airfield_entity_id
            {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn find_aircraft_slot(&self, aircraft_entity_id: u32) -> Option<u32> {
        if aircraft_entity_id == INVALID_ENTITY_ID {
            return None;
        }
        let mut i: u32 = 0;
        while i < MAX_AIRCRAFT_RECORDS {
            if self.aircraft[i as usize].active
                && self.aircraft[i as usize].aircraft_entity_id == aircraft_entity_id
            {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn find_free_aircraft_slot(&self) -> Option<u32> {
        let mut i: u32 = 0;
        while i < MAX_AIRCRAFT_RECORDS {
            if !self.aircraft[i as usize].active {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        let mut af: u32 = 0;
        while af < MAX_AIRFIELDS {
            self.airfields[af as usize].write_to_snapshot(w)?;
            af += 1;
        }
        let mut ac: u32 = 0;
        while ac < MAX_AIRCRAFT_RECORDS {
            self.aircraft[ac as usize].write_to_snapshot(w)?;
            ac += 1;
        }
        Ok(())
    }

    pub fn read_from_snapshot(&mut self, r: &mut SnapshotReader<'_>) -> Result<(), SnapshotError> {
        let mut af: u32 = 0;
        while af < MAX_AIRFIELDS {
            self.airfields[af as usize] = AirfieldInstanceRecord::read_from_snapshot(r)?;
            af += 1;
        }
        let mut ac: u32 = 0;
        while ac < MAX_AIRCRAFT_RECORDS {
            self.aircraft[ac as usize] = AircraftFsmRecord::read_from_snapshot(r)?;
            ac += 1;
        }
        Ok(())
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        let mut af: u32 = 0;
        while af < MAX_AIRFIELDS {
            self.airfields[af as usize].hash_into(h);
            af += 1;
        }
        let mut ac: u32 = 0;
        while ac < MAX_AIRCRAFT_RECORDS {
            self.aircraft[ac as usize].hash_into(h);
            ac += 1;
        }
    }
}

fn step_towards_xy(
    x_cm: i32,
    y_cm: i32,
    goal_x_cm: i32,
    goal_y_cm: i32,
    step_cm: i32,
    fallback_yaw_cdeg: i16,
) -> (i32, i32, i16, bool) {
    let dx = (goal_x_cm - x_cm) as i64;
    let dy = (goal_y_cm - y_cm) as i64;
    let dist_sq = dx * dx + dy * dy;
    let step64 = step_cm.max(1) as i64;
    if dist_sq == 0 {
        return (goal_x_cm, goal_y_cm, fallback_yaw_cdeg, true);
    }
    let yaw = atan2_cm(goal_y_cm - y_cm, goal_x_cm - x_cm);
    if dist_sq <= step64 * step64 {
        return (goal_x_cm, goal_y_cm, yaw, true);
    }
    let dist = ((dist_sq as u64).isqrt() as i64).max(1);
    let nx = x_cm + ((dx * step64) / dist) as i32;
    let ny = y_cm + ((dy * step64) / dist) as i32;
    (nx, ny, yaw, false)
}
