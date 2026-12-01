use crate::combat::sensor_grid_4hz::{ENTITY_VIS_STEALTH_REVEALED, SensorGrid4Hz};
use crate::data::balance_matrix::ArmorClass;
use crate::data::faction_registry::AltitudeBand;
use crate::pathfinding::tile_packed::NavDomain;
use crate::serialization::codec::DeterministicXxh64;
use crate::serialization::lz4_snapshot::{SnapshotError, SnapshotReader, SnapshotWriter};
use crate::world::entity::{
    CloakMode, EntityKind, EntityState, EntityStatusFlags, NEUTRAL_OWNER_SLOT,
};
use crate::world::sparse_set::{SnapshotSerialize, SparseSet};

pub const COUNTER_WINDOW_TICKS: u32 = 600; // 30s at 20 Hz
pub const COUNTER_BUCKET_TICKS: u32 = 20; // 1s per bucket
pub const COUNTER_BUCKET_COUNT: u32 = 30; // 30 x 1s = 600 ticks

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct TelemetryBucket {
    pub valid: bool,
    pub sample_tick: u32,
    pub infantry_count: u16,
    pub light_vehicle_count: u16,
    pub heavy_armor_count: u16,
    pub air_low_alt_count: u16,
    pub air_high_alt_count: u16,
    pub naval_count: u16,
    pub stealth_sightings: u16,
    pub structure_count: u16,
    pub garrisoned_threat_count: u16,
}

impl TelemetryBucket {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u8(u8::from(self.valid));
        if !self.valid {
            return;
        }
        h.write_u32_le(self.sample_tick);
        h.write_u16_le(self.infantry_count);
        h.write_u16_le(self.light_vehicle_count);
        h.write_u16_le(self.heavy_armor_count);
        h.write_u16_le(self.air_low_alt_count);
        h.write_u16_le(self.air_high_alt_count);
        h.write_u16_le(self.naval_count);
        h.write_u16_le(self.stealth_sightings);
        h.write_u16_le(self.structure_count);
        h.write_u16_le(self.garrisoned_threat_count);
    }

    pub fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_bool(self.valid)?;
        if !self.valid {
            return Ok(());
        }
        w.write_u32_le(self.sample_tick)?;
        w.write_u16_le(self.infantry_count)?;
        w.write_u16_le(self.light_vehicle_count)?;
        w.write_u16_le(self.heavy_armor_count)?;
        w.write_u16_le(self.air_low_alt_count)?;
        w.write_u16_le(self.air_high_alt_count)?;
        w.write_u16_le(self.naval_count)?;
        w.write_u16_le(self.stealth_sightings)?;
        w.write_u16_le(self.structure_count)?;
        w.write_u16_le(self.garrisoned_threat_count)?;
        Ok(())
    }

    pub fn read_from_snapshot(r: &mut SnapshotReader<'_>) -> Result<Self, SnapshotError> {
        let valid = r.read_bool()?;
        if !valid {
            return Ok(Self::default());
        }
        Ok(Self {
            valid: true,
            sample_tick: r.read_u32_le()?,
            infantry_count: r.read_u16_le()?,
            light_vehicle_count: r.read_u16_le()?,
            heavy_armor_count: r.read_u16_le()?,
            air_low_alt_count: r.read_u16_le()?,
            air_high_alt_count: r.read_u16_le()?,
            naval_count: r.read_u16_le()?,
            stealth_sightings: r.read_u16_le()?,
            structure_count: r.read_u16_le()?,
            garrisoned_threat_count: r.read_u16_le()?,
        })
    }
}

/// Rolling `600`-tick (`30s`) counter-telemetry ring buffer (`0` heap allocations).
/// Strictly obeys `SensorGrid4Hz` visibility — hidden enemy units outside `(Visual | Radar)`
/// are NEVER recorded.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CounterTelemetry30s {
    pub buckets: [TelemetryBucket; 30],
    pub head_idx: u8,
    pub last_sample_tick: u32,
    pub total_observations: u32,
}

impl Default for CounterTelemetry30s {
    fn default() -> Self {
        Self::new()
    }
}

impl CounterTelemetry30s {
    pub const fn new() -> Self {
        Self {
            buckets: [TelemetryBucket {
                valid: false,
                sample_tick: 0,
                infantry_count: 0,
                light_vehicle_count: 0,
                heavy_armor_count: 0,
                air_low_alt_count: 0,
                air_high_alt_count: 0,
                naval_count: 0,
                stealth_sightings: 0,
                structure_count: 0,
                garrisoned_threat_count: 0,
            }; 30],
            head_idx: 0,
            last_sample_tick: 0,
            total_observations: 0,
        }
    }

    pub fn expire_old_buckets(&mut self, current_tick: u32) {
        let mut i: u32 = 0;
        while i < COUNTER_BUCKET_COUNT {
            let b = &mut self.buckets[i as usize];
            if b.valid && current_tick.saturating_sub(b.sample_tick) > COUNTER_WINDOW_TICKS {
                b.clear();
            }
            i += 1;
        }
    }

    /// Samples visible enemy entities strictly via `SensorGrid4Hz` (`0` map-hack cheating).
    pub fn observe_visible_enemies(
        &mut self,
        ai_slot: u8,
        ai_team_id: u8,
        current_tick: u32,
        sensors: &SensorGrid4Hz,
        entities: &SparseSet<EntityState>,
    ) {
        self.expire_old_buckets(current_tick);

        if self.buckets[self.head_idx as usize].valid
            && current_tick.saturating_sub(self.last_sample_tick) >= COUNTER_BUCKET_TICKS
        {
            self.head_idx = ((self.head_idx as u32 + 1) % COUNTER_BUCKET_COUNT) as u8;
        }
        self.last_sample_tick = current_tick;

        let mut bucket = TelemetryBucket {
            valid: true,
            sample_tick: current_tick,
            ..TelemetryBucket::default()
        };

        let slice = entities.as_slice();
        let len = slice.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let e = &slice[i as usize];
            if e.hp_current <= 0
                || (e.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) != 0
                || e.owner_slot == NEUTRAL_OWNER_SLOT
                || e.owner_slot == ai_slot
                || e.team_id == ai_team_id
            {
                i += 1;
                continue;
            }

            // Strict `SensorGrid4Hz` check: NEVER peek unvisible enemy entities!
            if !sensors.is_entity_visible_visual_or_radar(ai_slot, e.entity_id) {
                i += 1;
                continue;
            }

            let vis_flags = sensors.entity_vis_flags(ai_slot, e.entity_id);
            if e.cloak_mode != CloakMode::None
                || (e.status_flags & EntityStatusFlags::STEALTHED) != 0
                || (vis_flags & ENTITY_VIS_STEALTH_REVEALED) != 0
            {
                bucket.stealth_sightings = bucket.stealth_sightings.saturating_add(1);
            }

            if e.kind == EntityKind::Structure {
                bucket.structure_count = bucket.structure_count.saturating_add(1);
                if e.fireport_proxy.occupied_count > 0 {
                    bucket.garrisoned_threat_count =
                        bucket.garrisoned_threat_count.saturating_add(1);
                }
            } else {
                match e.domain {
                    NavDomain::Air => match e.altitude_band {
                        AltitudeBand::HighAlt => {
                            bucket.air_high_alt_count = bucket.air_high_alt_count.saturating_add(1);
                        }
                        _ => {
                            bucket.air_low_alt_count = bucket.air_low_alt_count.saturating_add(1);
                        }
                    },
                    NavDomain::Naval => {
                        bucket.naval_count = bucket.naval_count.saturating_add(1);
                    }
                    NavDomain::Ground | NavDomain::Amphibious => match e.armor_class {
                        ArmorClass::InfantryUnarmored => {
                            bucket.infantry_count = bucket.infantry_count.saturating_add(1);
                        }
                        ArmorClass::LightVehicleDrone => {
                            bucket.light_vehicle_count =
                                bucket.light_vehicle_count.saturating_add(1);
                        }
                        ArmorClass::HeavyArmor => {
                            bucket.heavy_armor_count = bucket.heavy_armor_count.saturating_add(1);
                        }
                        _ => {
                            bucket.light_vehicle_count =
                                bucket.light_vehicle_count.saturating_add(1);
                        }
                    },
                }
            }

            i += 1;
        }

        // Only advance observation count if anything was actually seen in this bucket
        let seen_any = bucket.infantry_count > 0
            || bucket.light_vehicle_count > 0
            || bucket.heavy_armor_count > 0
            || bucket.air_low_alt_count > 0
            || bucket.air_high_alt_count > 0
            || bucket.naval_count > 0
            || bucket.stealth_sightings > 0
            || bucket.structure_count > 0;
        if seen_any {
            self.total_observations = self.total_observations.saturating_add(1);
        }

        self.buckets[self.head_idx as usize] = bucket;
    }

    pub fn sum_counts(&self) -> TelemetrySummary {
        let mut out = TelemetrySummary::default();
        let mut i: u32 = 0;
        while i < COUNTER_BUCKET_COUNT {
            let b = &self.buckets[i as usize];
            if b.valid {
                out.valid_buckets += 1;
                out.infantry += b.infantry_count as u32;
                out.light_vehicle += b.light_vehicle_count as u32;
                out.heavy_armor += b.heavy_armor_count as u32;
                out.air_low_alt += b.air_low_alt_count as u32;
                out.air_high_alt += b.air_high_alt_count as u32;
                out.naval += b.naval_count as u32;
                out.stealth_sightings += b.stealth_sightings as u32;
                out.structures += b.structure_count as u32;
                out.garrisoned_threats += b.garrisoned_threat_count as u32;
            }
            i += 1;
        }
        out
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u8(self.head_idx);
        h.write_u32_le(self.last_sample_tick);
        h.write_u32_le(self.total_observations);
        let mut i: u32 = 0;
        while i < COUNTER_BUCKET_COUNT {
            self.buckets[i as usize].hash_into(h);
            i += 1;
        }
    }
}

impl SnapshotSerialize for CounterTelemetry30s {
    fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_u8(self.head_idx)?;
        w.write_u32_le(self.last_sample_tick)?;
        w.write_u32_le(self.total_observations)?;
        let mut i: u32 = 0;
        while i < COUNTER_BUCKET_COUNT {
            self.buckets[i as usize].write_to_snapshot(w)?;
            i += 1;
        }
        Ok(())
    }

    fn read_from_snapshot(r: &mut SnapshotReader<'_>) -> Result<Self, SnapshotError> {
        let head_idx = r.read_u8()?;
        if (head_idx as u32) >= COUNTER_BUCKET_COUNT {
            return Err(SnapshotError::InvalidData);
        }
        let last_sample_tick = r.read_u32_le()?;
        let total_observations = r.read_u32_le()?;
        let mut buckets = [TelemetryBucket::default(); 30];
        let mut i: u32 = 0;
        while i < COUNTER_BUCKET_COUNT {
            buckets[i as usize] = TelemetryBucket::read_from_snapshot(r)?;
            i += 1;
        }
        Ok(Self {
            buckets,
            head_idx,
            last_sample_tick,
            total_observations,
        })
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct TelemetrySummary {
    pub valid_buckets: u32,
    pub infantry: u32,
    pub light_vehicle: u32,
    pub heavy_armor: u32,
    pub air_low_alt: u32,
    pub air_high_alt: u32,
    pub naval: u32,
    pub stealth_sightings: u32,
    pub structures: u32,
    pub garrisoned_threats: u32,
}

impl TelemetrySummary {
    pub const fn total_mobile_samples(&self) -> u32 {
        self.infantry
            + self.light_vehicle
            + self.heavy_armor
            + self.air_low_alt
            + self.air_high_alt
            + self.naval
    }

    pub const fn infantry_ratio_bps(&self) -> i32 {
        let tot = self.total_mobile_samples();
        if tot == 0 {
            return 0;
        }
        (((self.infantry as i64) * 10_000) / (tot as i64)) as i32
    }

    pub const fn armor_ratio_bps(&self) -> i32 {
        let tot = self.total_mobile_samples();
        if tot == 0 {
            return 0;
        }
        (((self.heavy_armor as i64) * 10_000) / (tot as i64)) as i32
    }

    pub const fn air_low_ratio_bps(&self) -> i32 {
        let tot = self.total_mobile_samples();
        if tot == 0 {
            return 0;
        }
        (((self.air_low_alt as i64) * 10_000) / (tot as i64)) as i32
    }

    pub const fn air_high_ratio_bps(&self) -> i32 {
        let tot = self.total_mobile_samples();
        if tot == 0 {
            return 0;
        }
        (((self.air_high_alt as i64) * 10_000) / (tot as i64)) as i32
    }

    pub const fn naval_ratio_bps(&self) -> i32 {
        let tot = self.total_mobile_samples();
        if tot == 0 {
            return 0;
        }
        (((self.naval as i64) * 10_000) / (tot as i64)) as i32
    }

    pub const fn stealth_pressure_bps(&self) -> i32 {
        let tot = self.total_mobile_samples() + self.structures;
        if tot == 0 {
            return 0;
        }
        (((self.stealth_sightings as i64) * 10_000) / (tot as i64)) as i32
    }

    pub const fn garrison_pressure_bps(&self) -> i32 {
        let tot = self.total_mobile_samples() + self.structures;
        if tot == 0 {
            return 0;
        }
        (((self.garrisoned_threats as i64) * 10_000) / (tot as i64)) as i32
    }
}
