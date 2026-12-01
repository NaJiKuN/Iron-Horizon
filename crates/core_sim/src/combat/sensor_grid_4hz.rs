use alloc::vec;
use alloc::vec::Vec;

use crate::data::balance_matrix::BPS_SCALE;
use crate::data::faction_registry::AltitudeBand;
use crate::pathfinding::terrain_grid::{TILE_SIZE_CM, TerrainGrid};
use crate::pathfinding::tile_packed::{NavDomain, TileCoord, TilePacked4B, TileSlopeKind};
use crate::serialization::codec::DeterministicXxh64;
use crate::serialization::lz4_snapshot::{SnapshotError, SnapshotReader, SnapshotWriter};
use crate::world::economy_production::{MAX_PLAYERS, PowerGridTier};
use crate::world::entity::{EntityKind, EntityState, EntityStatusFlags, NEUTRAL_OWNER_SLOT};
use crate::world::sparse_set::SparseSet;

pub const SENSOR_UPDATE_CADENCE_TICKS: u32 = 5; // 4 Hz at 20 Hz simulation tick rate
pub const HIGH_GROUND_SIGHT_BONUS_BPS: i32 = 11_500; // +15% sight radius from higher elevation
pub const HIGH_GROUND_WEAPON_RANGE_BONUS_BPS: i32 = 11_000; // +10% weapon range from higher elevation
pub const STEALTH_PROXIMITY_AUTO_REVEAL_CM: i32 = 750; // <= 2.5 tiles (7.5 m) enemy auto-reveal
pub const MAX_SMOKE_CLOUDS: u32 = 64;

/// Per-tile sensor bitmask stored per player (`SensorGrid4Hz`).
pub struct SensorMask;

impl SensorMask {
    pub const NONE: u8 = 0;
    pub const VISUAL: u8 = 1 << 0;
    pub const RADAR: u8 = 1 << 1;
    pub const THERMAL: u8 = 1 << 2;
    pub const EW_JAM: u8 = 1 << 3;
    pub const EXPLORED: u8 = 1 << 4;
    pub const SMOKE_OCCLUDED: u8 = 1 << 5;
    /// Shroud Projector Dome concealment aura (blocks remote `Radar` & optical sight from outside dome).
    pub const SHROUD_DOME: u8 = 1 << 6;
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SmokeCloudRecord {
    pub active: bool,
    pub center_x_cm: i32,
    pub center_y_cm: i32,
    pub radius_cm: i32,
    pub remaining_ticks: u16,
}

impl SmokeCloudRecord {
    pub fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_bool(self.active)?;
        w.write_i32_le(self.center_x_cm)?;
        w.write_i32_le(self.center_y_cm)?;
        w.write_i32_le(self.radius_cm)?;
        w.write_u16_le(self.remaining_ticks)?;
        Ok(())
    }

    pub fn read_from_snapshot(r: &mut SnapshotReader<'_>) -> Result<Self, SnapshotError> {
        Ok(Self {
            active: r.read_bool()?,
            center_x_cm: r.read_i32_le()?,
            center_y_cm: r.read_i32_le()?,
            radius_cm: r.read_i32_le()?,
            remaining_ticks: r.read_u16_le()?,
        })
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u8(u8::from(self.active));
        h.write_i32_le(self.center_x_cm);
        h.write_i32_le(self.center_y_cm);
        h.write_i32_le(self.radius_cm);
        h.write_u16_le(self.remaining_ticks);
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PlayerSensorContext {
    pub active: bool,
    pub team_id: u8,
    pub power_tier: PowerGridTier,
    pub has_active_radar_provider: bool,
    pub global_revealed: bool,
}

impl Default for PlayerSensorContext {
    fn default() -> Self {
        Self {
            active: false,
            team_id: 0xFF,
            power_tier: PowerGridTier::Normal,
            has_active_radar_provider: true,
            global_revealed: false,
        }
    }
}

/// Pre-allocated `4 Hz` deterministic sensor grid (`0` mid-tick heap allocations).
pub struct SensorGrid4Hz {
    width: u16,
    height: u16,
    max_entity_id: u32,
    last_updated_tick: u32,
    player_tile_masks: [Vec<u8>; 8],
    /// Per-player entity visibility mask: bit 0 = `Visual`, bit 1 = `Radar`, bit 2 = `StealthRevealed`.
    player_entity_vis: [Vec<u8>; 8],
    structure_blocker_grid: Vec<u8>,
    smoke_clouds: [SmokeCloudRecord; 64],
}

pub const ENTITY_VIS_NONE: u8 = 0;
pub const ENTITY_VIS_VISUAL: u8 = 1 << 0;
pub const ENTITY_VIS_RADAR: u8 = 1 << 1;
pub const ENTITY_VIS_THERMAL: u8 = 1 << 2;
pub const ENTITY_VIS_STEALTH_REVEALED: u8 = 1 << 3;

impl SensorGrid4Hz {
    pub fn new(width: u16, height: u16, max_entity_id: u32) -> Self {
        let tile_count = (width as u32) * (height as u32);
        let ent_slots = max_entity_id.saturating_add(1);
        let player_tile_masks = [
            vec![0_u8; tile_count as usize],
            vec![0_u8; tile_count as usize],
            vec![0_u8; tile_count as usize],
            vec![0_u8; tile_count as usize],
            vec![0_u8; tile_count as usize],
            vec![0_u8; tile_count as usize],
            vec![0_u8; tile_count as usize],
            vec![0_u8; tile_count as usize],
        ];
        let player_entity_vis = [
            vec![0_u8; ent_slots as usize],
            vec![0_u8; ent_slots as usize],
            vec![0_u8; ent_slots as usize],
            vec![0_u8; ent_slots as usize],
            vec![0_u8; ent_slots as usize],
            vec![0_u8; ent_slots as usize],
            vec![0_u8; ent_slots as usize],
            vec![0_u8; ent_slots as usize],
        ];
        Self {
            width,
            height,
            max_entity_id,
            last_updated_tick: u32::MAX,
            player_tile_masks,
            player_entity_vis,
            structure_blocker_grid: vec![0_u8; tile_count as usize],
            smoke_clouds: [SmokeCloudRecord::default(); 64],
        }
    }

    pub const fn width(&self) -> u16 {
        self.width
    }

    pub const fn height(&self) -> u16 {
        self.height
    }

    pub const fn last_updated_tick(&self) -> u32 {
        self.last_updated_tick
    }

    pub const fn tile_index(&self, x: u16, y: u16) -> u32 {
        (y as u32) * (self.width as u32) + (x as u32)
    }

    pub fn spawn_smoke_cloud(
        &mut self,
        center_x_cm: i32,
        center_y_cm: i32,
        radius_cm: i32,
        ttl_ticks: u16,
    ) -> bool {
        if radius_cm <= 0 || ttl_ticks == 0 {
            return false;
        }
        let mut s: u32 = 0;
        let mut oldest_idx: u32 = 0;
        let mut min_ttl: u16 = u16::MAX;
        while s < MAX_SMOKE_CLOUDS {
            if !self.smoke_clouds[s as usize].active {
                self.smoke_clouds[s as usize] = SmokeCloudRecord {
                    active: true,
                    center_x_cm,
                    center_y_cm,
                    radius_cm,
                    remaining_ticks: ttl_ticks,
                };
                return true;
            }
            if self.smoke_clouds[s as usize].remaining_ticks < min_ttl {
                min_ttl = self.smoke_clouds[s as usize].remaining_ticks;
                oldest_idx = s;
            }
            s += 1;
        }
        self.smoke_clouds[oldest_idx as usize] = SmokeCloudRecord {
            active: true,
            center_x_cm,
            center_y_cm,
            radius_cm,
            remaining_ticks: ttl_ticks,
        };
        true
    }

    pub fn tick_timers_1hz_20hz(&mut self, entities: &mut SparseSet<EntityState>) {
        let mut s: u32 = 0;
        while s < MAX_SMOKE_CLOUDS {
            if self.smoke_clouds[s as usize].active {
                self.smoke_clouds[s as usize].remaining_ticks = self.smoke_clouds[s as usize]
                    .remaining_ticks
                    .saturating_sub(1);
                if self.smoke_clouds[s as usize].remaining_ticks == 0 {
                    self.smoke_clouds[s as usize].active = false;
                }
            }
            s += 1;
        }

        let dense = entities.as_mut_slice();
        let count = dense.len() as u32;
        let mut i: u32 = 0;
        while i < count {
            let ent = &mut dense[i as usize];
            if ent.stealth_fire_reveal_ticks > 0 {
                ent.stealth_fire_reveal_ticks -= 1;
            }
            if ent.satisfies_intrinsic_cloak() {
                ent.status_flags |= EntityStatusFlags::STEALTHED;
            } else {
                ent.status_flags &= !EntityStatusFlags::STEALTHED;
            }
            i += 1;
        }
    }

    /// Evaluates whether `observer_elev` grants high-ground `+15%` (`11500 bps`) sight radius over `target_elev`.
    pub const fn apply_high_ground_sight_bonus_cm(
        base_sight_cm: i32,
        observer_elev_tier: u8,
        sample_elev_tier: u8,
    ) -> i32 {
        if base_sight_cm <= 0 {
            return 0;
        }
        if observer_elev_tier > sample_elev_tier {
            (((base_sight_cm as i64) * (HIGH_GROUND_SIGHT_BONUS_BPS as i64)) / (BPS_SCALE as i64))
                as i32
        } else {
            base_sight_cm
        }
    }

    /// Evaluates whether `attacker_elev_tier > target_elev_tier` grants high-ground `+10%` (`11000 bps`) weapon range.
    pub const fn apply_high_ground_weapon_range_cm(
        base_range_cm: i32,
        attacker_elev_tier: u8,
        target_elev_tier: u8,
        attacker_domain: NavDomain,
    ) -> i32 {
        if base_range_cm <= 0 {
            return 0;
        }
        if !matches!(attacker_domain, NavDomain::Air) && attacker_elev_tier > target_elev_tier {
            (((base_range_cm as i64) * (HIGH_GROUND_WEAPON_RANGE_BONUS_BPS as i64))
                / (BPS_SCALE as i64)) as i32
        } else {
            base_range_cm
        }
    }

    /// Steps the `4 Hz` sensor grid (`every 5 ticks` at `20 Hz`, or immediately if `force_refresh` is true).
    pub fn step_tick(
        &mut self,
        current_tick: u32,
        force_refresh: bool,
        terrain: &TerrainGrid,
        entities: &mut SparseSet<EntityState>,
        player_contexts: &[PlayerSensorContext; 8],
    ) -> bool {
        self.tick_timers_1hz_20hz(entities);
        let due = force_refresh
            || self.last_updated_tick == u32::MAX
            || current_tick.is_multiple_of(SENSOR_UPDATE_CADENCE_TICKS);
        if !due {
            return false;
        }
        self.recompute_all_now(current_tick, terrain, entities.as_slice(), player_contexts);
        true
    }

    /// Full zero-allocation deterministic sensor & stealth evaluation across all active players.
    pub fn recompute_all_now(
        &mut self,
        current_tick: u32,
        terrain: &TerrainGrid,
        entities: &[EntityState],
        player_contexts: &[PlayerSensorContext; 8],
    ) {
        self.last_updated_tick = current_tick;
        let tile_count = (self.width as u32) * (self.height as u32);

        // 1. Rebuild tall-structure LoS blocker grid (`1` = completed structure footprint + elev+1).
        self.structure_blocker_grid.fill(0);
        let ent_count = entities.len() as u32;
        let mut ei: u32 = 0;
        while ei < ent_count {
            let ent = &entities[ei as usize];
            if ent.hp_current > 0
                && !ent.is_scaffold
                && matches!(
                    ent.kind,
                    EntityKind::Structure
                        | EntityKind::NeutralGarrison
                        | EntityKind::NeutralTechOilDerrick
                )
            {
                let x0 = ent.footprint_x0;
                let y0 = ent.footprint_y0;
                let fw = ent.footprint_w.max(1) as u16;
                let fh = ent.footprint_h.max(1) as u16;
                let mut dy: u16 = 0;
                while dy < fh {
                    let ty = y0.saturating_add(dy);
                    if ty < self.height {
                        let mut dx: u16 = 0;
                        while dx < fw {
                            let tx = x0.saturating_add(dx);
                            if tx < self.width {
                                let tidx = self.tile_index(tx, ty);
                                let base_e = terrain.tile_at(tx, ty).base_elevation();
                                self.structure_blocker_grid[tidx as usize] =
                                    base_e.saturating_add(1).max(1);
                            }
                            dx += 1;
                        }
                    }
                    dy += 1;
                }
            }
            ei += 1;
        }

        // 2. Clear transient bits per active player while preserving `EXPLORED`, then stamp smoke clouds.
        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            if !player_contexts[p as usize].active {
                p += 1;
                continue;
            }
            for cell in self.player_tile_masks[p as usize][..tile_count as usize].iter_mut() {
                *cell &= SensorMask::EXPLORED;
            }
            self.player_entity_vis[p as usize].fill(ENTITY_VIS_NONE);
            p += 1;
        }

        let mut s: u32 = 0;
        while s < MAX_SMOKE_CLOUDS {
            let sc = self.smoke_clouds[s as usize];
            if sc.active && sc.radius_cm > 0 {
                let min_tx = ((sc.center_x_cm - sc.radius_cm).div_euclid(TILE_SIZE_CM))
                    .clamp(0, (self.width as i32) - 1) as u16;
                let max_tx = ((sc.center_x_cm + sc.radius_cm).div_euclid(TILE_SIZE_CM))
                    .clamp(0, (self.width as i32) - 1) as u16;
                let min_ty = ((sc.center_y_cm - sc.radius_cm).div_euclid(TILE_SIZE_CM))
                    .clamp(0, (self.height as i32) - 1) as u16;
                let max_ty = ((sc.center_y_cm + sc.radius_cm).div_euclid(TILE_SIZE_CM))
                    .clamp(0, (self.height as i32) - 1) as u16;
                let r_sq = (sc.radius_cm as i64) * (sc.radius_cm as i64);
                let mut ty = min_ty;
                while ty <= max_ty {
                    let cy = (ty as i32) * TILE_SIZE_CM + (TILE_SIZE_CM / 2);
                    let dy = (cy - sc.center_y_cm) as i64;
                    let mut tx = min_tx;
                    while tx <= max_tx {
                        let cx = (tx as i32) * TILE_SIZE_CM + (TILE_SIZE_CM / 2);
                        let dx = (cx - sc.center_x_cm) as i64;
                        if dx * dx + dy * dy <= r_sq {
                            let tidx = self.tile_index(tx, ty);
                            let mut pl: u32 = 0;
                            while pl < MAX_PLAYERS {
                                self.player_tile_masks[pl as usize][tidx as usize] |=
                                    SensorMask::SMOKE_OCCLUDED;
                                pl += 1;
                            }
                        }
                        tx += 1;
                    }
                    ty += 1;
                }
            }
            s += 1;
        }

        // 3. Stamp hostile `EW_Jam` & friendly/hostile `Shroud Dome` fields before Radar/Visual sweeps.
        let mut j: u32 = 0;
        while j < ent_count {
            let ent = &entities[j as usize];
            if ent.hp_current <= 0
                || ent.emp_disabled_ticks > 0
                || ent.is_scaffold
                || ent.owner_slot == NEUTRAL_OWNER_SLOT
                || (ent.owner_slot as u32) >= MAX_PLAYERS
            {
                j += 1;
                continue;
            }
            let owner_ctx = player_contexts[ent.owner_slot as usize];
            let jam_r = ent.effective_ew_jam_radius_cm();
            if jam_r > 0 {
                // EW_Jam suppresses opposing teams' Radar in radius.
                self.stamp_circle_for_opponents(
                    owner_ctx.team_id,
                    player_contexts,
                    ent.pos_x_cm,
                    ent.pos_y_cm,
                    jam_r,
                    SensorMask::EW_JAM,
                );
            }
            if ent.is_tactical_dome && owner_ctx.power_tier == PowerGridTier::Normal {
                // Tactical Dome (e.g. Shroud Dome) powers down on LowPower & TotalBlackout.
                self.stamp_circle_for_opponents(
                    owner_ctx.team_id,
                    player_contexts,
                    ent.pos_x_cm,
                    ent.pos_y_cm,
                    1_800, // 6 tiles canonical dome radius
                    SensorMask::SHROUD_DOME,
                );
            }
            j += 1;
        }

        // 4. Stamp Visual, Radar, and Thermal coverage for every live unit & structure across allied teams.
        let mut u: u32 = 0;
        while u < ent_count {
            let obs = &entities[u as usize];
            if obs.hp_current <= 0
                || obs.owner_slot == NEUTRAL_OWNER_SLOT
                || (obs.owner_slot as u32) >= MAX_PLAYERS
                || (obs.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) != 0
            {
                u += 1;
                continue;
            }
            let obs_ctx = player_contexts[obs.owner_slot as usize];
            if !obs_ctx.active {
                u += 1;
                continue;
            }
            let obs_tile = terrain.world_cm_to_clamped_tile(obs.pos_x_cm, obs.pos_y_cm);
            let obs_elev = terrain.tile_at(obs_tile.x, obs_tile.y).base_elevation();
            let is_air_observer =
                obs.domain == NavDomain::Air || obs.altitude_band != AltitudeBand::Surface;

            let sight_cm = if obs.is_scaffold {
                600 // 2-tile scaffold local sight
            } else {
                obs.effective_sight_radius_cm()
            };
            if sight_cm > 0 {
                let obs_fp = if obs.footprint_w > 0 && obs.footprint_h > 0 {
                    (
                        obs.footprint_x0,
                        obs.footprint_y0,
                        obs.footprint_x0.saturating_add(obs.footprint_w as u16),
                        obs.footprint_y0.saturating_add(obs.footprint_h as u16),
                    )
                } else {
                    (obs_tile.x, obs_tile.y, obs_tile.x, obs_tile.y)
                };
                self.stamp_visual_los_for_team(
                    terrain,
                    obs_ctx.team_id,
                    player_contexts,
                    obs.pos_x_cm,
                    obs.pos_y_cm,
                    obs_tile,
                    obs_fp,
                    obs_elev,
                    is_air_observer,
                    sight_cm,
                );
            }

            // Radar shuts off completely on `LowPower` and `TotalBlackout` (`SPEC.md` §4.1)!
            let radar_online = obs_ctx.power_tier == PowerGridTier::Normal
                && obs_ctx.has_active_radar_provider
                && !obs.is_scaffold
                && obs.emp_disabled_ticks == 0;
            if radar_online {
                let radar_cm = obs.effective_radar_radius_cm();
                if radar_cm > 0 {
                    self.stamp_radar_for_team(
                        obs_ctx.team_id,
                        player_contexts,
                        obs.pos_x_cm,
                        obs.pos_y_cm,
                        radar_cm,
                    );
                }
            }

            let thermal_cm = obs.thermal_radius_cm;
            if thermal_cm > 0 && !obs.is_scaffold && obs.emp_disabled_ticks == 0 {
                self.stamp_thermal_for_team(
                    obs_ctx.team_id,
                    player_contexts,
                    obs.pos_x_cm,
                    obs.pos_y_cm,
                    thermal_cm,
                );
            }
            u += 1;
        }

        // 5. Evaluate per-player entity visibility (accounting for `global_revealed`, stealth rules,
        //    `<= 2.5t` [`750 cm`] proximity auto-reveal, and `8–10t` dedicated stealth detectors).
        let mut ti: u32 = 0;
        while ti < ent_count {
            let target = &entities[ti as usize];
            if target.hp_current <= 0
                || target.entity_id > self.max_entity_id
                || (target.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) != 0
            {
                ti += 1;
                continue;
            }
            let target_tile = terrain.world_cm_to_clamped_tile(target.pos_x_cm, target.pos_y_cm);
            let tidx = self.tile_index(target_tile.x, target_tile.y);
            let target_is_stealthed = target.satisfies_intrinsic_cloak();
            let target_global_revealed = if target.owner_slot != NEUTRAL_OWNER_SLOT
                && (target.owner_slot as u32) < MAX_PLAYERS
            {
                player_contexts[target.owner_slot as usize].global_revealed
            } else {
                false
            };

            let revealed_teams_mask = if target_is_stealthed && !target_global_revealed {
                self.stealthed_target_revealed_teams_mask(
                    player_contexts,
                    entities,
                    target.pos_x_cm,
                    target.pos_y_cm,
                )
            } else {
                0
            };

            let mut viewer: u32 = 0;
            while viewer < MAX_PLAYERS {
                let v_ctx = player_contexts[viewer as usize];
                if !v_ctx.active {
                    viewer += 1;
                    continue;
                }
                // Own & allied entities are always completely visible.
                if target.owner_slot != NEUTRAL_OWNER_SLOT
                    && (target.owner_slot == (viewer as u8) || target.team_id == v_ctx.team_id)
                {
                    let mut flags = ENTITY_VIS_VISUAL | ENTITY_VIS_RADAR;
                    if target_is_stealthed {
                        flags |= ENTITY_VIS_STEALTH_REVEALED;
                    }
                    self.player_entity_vis[viewer as usize][target.entity_id as usize] = flags;
                    viewer += 1;
                    continue;
                }

                if target_global_revealed {
                    // `SPEC.md` §4.5 Anti-hide: `0` completed structures for `1,800t` reveals all remaining entities globally.
                    self.player_entity_vis[viewer as usize][target.entity_id as usize] =
                        ENTITY_VIS_VISUAL | ENTITY_VIS_RADAR | ENTITY_VIS_STEALTH_REVEALED;
                    viewer += 1;
                    continue;
                }

                // Check tile mask across footprint (for structures) or center tile (for units).
                let mut combined_tile_mask = self.player_tile_masks[viewer as usize][tidx as usize];
                if matches!(
                    target.kind,
                    EntityKind::Structure
                        | EntityKind::NeutralSupplyNode
                        | EntityKind::NeutralGarrison
                        | EntityKind::NeutralTechOilDerrick
                ) {
                    let fw = target.footprint_w.max(1) as u16;
                    let fh = target.footprint_h.max(1) as u16;
                    let mut fy: u16 = 0;
                    while fy < fh {
                        let py = target.footprint_y0.saturating_add(fy);
                        if py < self.height {
                            let mut fx: u16 = 0;
                            while fx < fw {
                                let px = target.footprint_x0.saturating_add(fx);
                                if px < self.width {
                                    let f_idx = self.tile_index(px, py);
                                    combined_tile_mask |=
                                        self.player_tile_masks[viewer as usize][f_idx as usize];
                                }
                                fx += 1;
                            }
                        }
                        fy += 1;
                    }
                }

                let has_visual = (combined_tile_mask & SensorMask::VISUAL) != 0;
                let has_thermal = (combined_tile_mask & SensorMask::THERMAL) != 0;
                let has_radar = (combined_tile_mask & SensorMask::RADAR) != 0
                    && !target.radar_stealth
                    && !target_is_stealthed;

                let mut vis_bits: u8 = ENTITY_VIS_NONE;
                if target_is_stealthed {
                    let revealed = (revealed_teams_mask & (1_u8 << (v_ctx.team_id & 7))) != 0;
                    if revealed && (has_visual || has_thermal || has_radar) {
                        vis_bits |= ENTITY_VIS_VISUAL | ENTITY_VIS_STEALTH_REVEALED;
                        if has_radar {
                            vis_bits |= ENTITY_VIS_RADAR;
                        }
                    } else if revealed {
                        // Proximity `<= 2.5t` or dedicated detector in range directly spots the cloaked unit!
                        vis_bits |= ENTITY_VIS_VISUAL | ENTITY_VIS_STEALTH_REVEALED;
                    }
                } else {
                    if has_visual || has_thermal {
                        vis_bits |= ENTITY_VIS_VISUAL;
                    }
                    if has_radar {
                        vis_bits |= ENTITY_VIS_RADAR;
                    }
                }
                if has_thermal {
                    vis_bits |= ENTITY_VIS_THERMAL;
                }

                self.player_entity_vis[viewer as usize][target.entity_id as usize] = vis_bits;
                viewer += 1;
            }
            ti += 1;
        }
    }

    fn stealthed_target_revealed_teams_mask(
        &self,
        player_contexts: &[PlayerSensorContext; 8],
        entities: &[EntityState],
        target_x_cm: i32,
        target_y_cm: i32,
    ) -> u8 {
        let prox_sq =
            (STEALTH_PROXIMITY_AUTO_REVEAL_CM as i64) * (STEALTH_PROXIMITY_AUTO_REVEAL_CM as i64);
        let mut team_mask: u8 = 0;
        let count = entities.len() as u32;
        let mut i: u32 = 0;
        while i < count {
            let det = &entities[i as usize];
            if det.hp_current <= 0
                || det.is_scaffold
                || det.owner_slot == NEUTRAL_OWNER_SLOT
                || (det.owner_slot as u32) >= MAX_PLAYERS
                || (det.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) != 0
            {
                i += 1;
                continue;
            }
            let det_ctx = player_contexts[det.owner_slot as usize];
            let tbit = 1_u8 << (det_ctx.team_id & 7);
            if !det_ctx.active || (team_mask & tbit) != 0 {
                i += 1;
                continue;
            }
            let dx = (det.pos_x_cm - target_x_cm) as i64;
            let dy = (det.pos_y_cm - target_y_cm) as i64;
            let dist_sq = dx * dx + dy * dy;

            // `SPEC.md` §4.2: Any enemy unit within `<= 2.5` tiles (`750 cm`) auto-reveals cloaked units!
            if det.kind == EntityKind::Unit && dist_sq <= prox_sq {
                team_mask |= tbit;
                i += 1;
                continue;
            }

            // Dedicated detectors (`Recon/EW`, `UAV`, `Infiltrator`, `Point-Defense` turret, `Sensor_Mast_Extension`)
            // detect stealth at `8–10` tiles (`2400..3000 cm`), unless EMP-disabled or unpowered energy turret.
            if det.emp_disabled_ticks == 0
                && !(det.is_energy_defense && det_ctx.power_tier == PowerGridTier::TotalBlackout)
            {
                let det_r = det.effective_stealth_detect_radius_cm();
                if det_r > 0 {
                    let det_sq = (det_r as i64) * (det_r as i64);
                    if dist_sq <= det_sq {
                        team_mask |= tbit;
                    }
                }
            }
            i += 1;
        }
        team_mask
    }

    fn stamp_circle_for_opponents(
        &mut self,
        owner_team: u8,
        player_contexts: &[PlayerSensorContext; 8],
        cx_cm: i32,
        cy_cm: i32,
        radius_cm: i32,
        bit: u8,
    ) {
        let min_tx =
            ((cx_cm - radius_cm).div_euclid(TILE_SIZE_CM)).clamp(0, (self.width as i32) - 1) as u16;
        let max_tx =
            ((cx_cm + radius_cm).div_euclid(TILE_SIZE_CM)).clamp(0, (self.width as i32) - 1) as u16;
        let min_ty = ((cy_cm - radius_cm).div_euclid(TILE_SIZE_CM))
            .clamp(0, (self.height as i32) - 1) as u16;
        let max_ty = ((cy_cm + radius_cm).div_euclid(TILE_SIZE_CM))
            .clamp(0, (self.height as i32) - 1) as u16;
        let r_sq = (radius_cm as i64) * (radius_cm as i64);
        let mut ty = min_ty;
        while ty <= max_ty {
            let py = (ty as i32) * TILE_SIZE_CM + (TILE_SIZE_CM / 2);
            let dy = (py - cy_cm) as i64;
            let mut tx = min_tx;
            while tx <= max_tx {
                let px = (tx as i32) * TILE_SIZE_CM + (TILE_SIZE_CM / 2);
                let dx = (px - cx_cm) as i64;
                if dx * dx + dy * dy <= r_sq {
                    let tidx = self.tile_index(tx, ty);
                    let mut p: u32 = 0;
                    while p < MAX_PLAYERS {
                        if player_contexts[p as usize].active
                            && player_contexts[p as usize].team_id != owner_team
                        {
                            self.player_tile_masks[p as usize][tidx as usize] |= bit;
                        }
                        p += 1;
                    }
                }
                tx += 1;
            }
            ty += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn stamp_visual_los_for_team(
        &mut self,
        terrain: &TerrainGrid,
        team_id: u8,
        player_contexts: &[PlayerSensorContext; 8],
        cx_cm: i32,
        cy_cm: i32,
        obs_tile: TileCoord,
        obs_fp: (u16, u16, u16, u16),
        obs_elev: u8,
        is_air_observer: bool,
        base_sight_cm: i32,
    ) {
        let max_possible_cm =
            Self::apply_high_ground_sight_bonus_cm(base_sight_cm, 3, 0).max(base_sight_cm);
        let min_tx = ((cx_cm - max_possible_cm).div_euclid(TILE_SIZE_CM))
            .clamp(0, (self.width as i32) - 1) as u16;
        let max_tx = ((cx_cm + max_possible_cm).div_euclid(TILE_SIZE_CM))
            .clamp(0, (self.width as i32) - 1) as u16;
        let min_ty = ((cy_cm - max_possible_cm).div_euclid(TILE_SIZE_CM))
            .clamp(0, (self.height as i32) - 1) as u16;
        let max_ty = ((cy_cm + max_possible_cm).div_euclid(TILE_SIZE_CM))
            .clamp(0, (self.height as i32) - 1) as u16;

        let mut team_slots = [0_u8; 8];
        let mut team_slot_count: u32 = 0;
        let mut pl: u32 = 0;
        while pl < MAX_PLAYERS {
            if player_contexts[pl as usize].active
                && player_contexts[pl as usize].team_id == team_id
            {
                team_slots[team_slot_count as usize] = pl as u8;
                team_slot_count += 1;
            }
            pl += 1;
        }
        if team_slot_count == 0 {
            return;
        }
        let lead_slot = team_slots[0];
        let mut has_any_smoke = false;
        let mut sm_i: u32 = 0;
        while sm_i < MAX_SMOKE_CLOUDS {
            if self.smoke_clouds[sm_i as usize].active
                && self.smoke_clouds[sm_i as usize].radius_cm > 0
            {
                has_any_smoke = true;
                break;
            }
            sm_i += 1;
        }

        let tiles = terrain.tiles();
        let max_obs_sight_cm = if is_air_observer {
            base_sight_cm
        } else {
            Self::apply_high_ground_sight_bonus_cm(base_sight_cm, obs_elev, 0).max(base_sight_cm)
        };
        let max_obs_r_sq = (max_obs_sight_cm as i64) * (max_obs_sight_cm as i64);
        let max_w_idx = self.width - 1;

        let mut bbox_unobstructed = !has_any_smoke;
        if bbox_unobstructed && !is_air_observer {
            let w_u32 = self.width as u32;
            let mut bty = min_ty;
            'bbox_scan: while bty <= max_ty {
                let row_b = (bty as u32) * w_u32;
                let mut btx = min_tx;
                while btx <= max_tx {
                    let tidx = row_b + (btx as u32);
                    let t = tiles[tidx as usize];
                    let inside_own_fp =
                        btx >= obs_fp.0 && btx < obs_fp.2 && bty >= obs_fp.1 && bty < obs_fp.3;
                    if t.base_elevation() > obs_elev
                        || (t.slope_kind() == TileSlopeKind::Cliff
                            && t.base_elevation() >= obs_elev)
                        || (!inside_own_fp && self.structure_blocker_grid[tidx as usize] > obs_elev)
                    {
                        bbox_unobstructed = false;
                        break 'bbox_scan;
                    }
                    btx += 1;
                }
                bty += 1;
            }
        }

        let mut ty = min_ty;
        while ty <= max_ty {
            let py = (ty as i32) * TILE_SIZE_CM + (TILE_SIZE_CM / 2);
            let dy = (py - cy_cm) as i64;
            let dy_sq = dy * dy;
            if dy_sq > max_obs_r_sq {
                ty += 1;
                continue;
            }
            let dx_max = ((max_obs_r_sq - dy_sq) as u64).isqrt() as i32;
            let row_min_tx = ((((cx_cm - dx_max).div_euclid(TILE_SIZE_CM)) - 1)
                .clamp(min_tx as i32, max_w_idx as i32)) as u16;
            let row_max_tx = ((((cx_cm + dx_max).div_euclid(TILE_SIZE_CM)) + 1)
                .clamp(min_tx as i32, max_tx as i32)) as u16;
            let row_base = (ty as u32) * (self.width as u32);
            let mut tx = row_min_tx;
            while tx <= row_max_tx {
                let px = (tx as i32) * TILE_SIZE_CM + (TILE_SIZE_CM / 2);
                let dx = (px - cx_cm) as i64;
                let dist_sq = dx * dx + dy_sq;
                if dist_sq > max_obs_r_sq {
                    tx += 1;
                    continue;
                }
                let tidx = row_base + (tx as u32);
                let lead_cell = self.player_tile_masks[lead_slot as usize][tidx as usize];
                if (lead_cell & SensorMask::VISUAL) != 0
                    && (lead_cell & SensorMask::SHROUD_DOME) == 0
                {
                    tx += 1;
                    continue;
                }
                let sample_elev = tiles[tidx as usize].base_elevation();
                let eff_sight_cm = if is_air_observer || sample_elev == obs_elev {
                    base_sight_cm
                } else {
                    Self::apply_high_ground_sight_bonus_cm(base_sight_cm, obs_elev, sample_elev)
                };
                let r_sq = (eff_sight_cm as i64) * (eff_sight_cm as i64);
                if dist_sq <= r_sq
                    && (bbox_unobstructed
                        || self.has_visual_los_tile(
                            tiles,
                            obs_tile,
                            obs_fp,
                            obs_elev,
                            is_air_observer,
                            has_any_smoke,
                            TileCoord::new(tx, ty),
                        ))
                {
                    let shroud_clear =
                        (lead_cell & SensorMask::SHROUD_DOME) == 0 || dist_sq <= 810_000;
                    let add_bits = if shroud_clear {
                        SensorMask::VISUAL | SensorMask::EXPLORED
                    } else {
                        SensorMask::EXPLORED
                    };
                    let mut ti: u32 = 0;
                    while ti < team_slot_count {
                        let p_idx = team_slots[ti as usize];
                        self.player_tile_masks[p_idx as usize][tidx as usize] |= add_bits;
                        ti += 1;
                    }
                }
                tx += 1;
            }
            ty += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn has_visual_los_tile(
        &self,
        tiles: &[TilePacked4B],
        src: TileCoord,
        obs_fp: (u16, u16, u16, u16),
        src_elev: u8,
        is_air_observer: bool,
        has_any_smoke: bool,
        dst: TileCoord,
    ) -> bool {
        if src == dst {
            return true;
        }
        // Integer Bresenham raycast across tiles:
        // - Smoke clouds occlude visual sight behind (and inside, unless adjacent `<= 1` tile) the smoke cloud
        //   even for Air observers unless Thermal sees through it!
        // - Higher elevation cliffs (`tile_elev > src_elev`) and tall structures (`blocker_elev > src_elev`)
        //   occlude ground observers (`!is_air_observer`) on tiles strictly behind the obstacle!
        let mut x0 = src.x as i32;
        let mut y0 = src.y as i32;
        let x1 = dst.x as i32;
        let y1 = dst.y as i32;
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let w_u32 = self.width as u32;

        loop {
            if !(x0 == (src.x as i32) && y0 == (src.y as i32)) {
                let tx = x0 as u16;
                let ty = y0 as u16;
                let tidx = (ty as u32) * w_u32 + (tx as u32);
                let is_endpoint = x0 == x1 && y0 == y1;

                // Smoke blocks visual LoS (both into and through the cloud unless standing right on `src`).
                if has_any_smoke
                    && (self.player_tile_masks[0][tidx as usize] & SensorMask::SMOKE_OCCLUDED) != 0
                {
                    return false;
                }

                if !is_air_observer && !is_endpoint {
                    let t = tiles[tidx as usize];
                    if t.base_elevation() > src_elev
                        || (t.slope_kind() == TileSlopeKind::Cliff
                            && t.base_elevation() >= src_elev)
                    {
                        return false;
                    }
                    let inside_own_fp =
                        tx >= obs_fp.0 && tx < obs_fp.2 && ty >= obs_fp.1 && ty < obs_fp.3;
                    if !inside_own_fp && self.structure_blocker_grid[tidx as usize] > src_elev {
                        return false;
                    }
                } else if !is_air_observer && is_endpoint {
                    // Looking up onto a higher cliff plateau from below without an intermediate ramp:
                    // cliff edge tile itself is visible if adjacent (`<= 1` tile), otherwise plateau interior is occluded!
                    let t = tiles[tidx as usize];
                    let chebyshev = (x1 - (src.x as i32)).abs().max((y1 - (src.y as i32)).abs());
                    if t.base_elevation() > src_elev && chebyshev > 1 {
                        return false;
                    }
                }
            }

            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
        true
    }

    fn stamp_radar_for_team(
        &mut self,
        team_id: u8,
        player_contexts: &[PlayerSensorContext; 8],
        cx_cm: i32,
        cy_cm: i32,
        radar_cm: i32,
    ) {
        let min_tx =
            ((cx_cm - radar_cm).div_euclid(TILE_SIZE_CM)).clamp(0, (self.width as i32) - 1) as u16;
        let max_tx =
            ((cx_cm + radar_cm).div_euclid(TILE_SIZE_CM)).clamp(0, (self.width as i32) - 1) as u16;
        let min_ty =
            ((cy_cm - radar_cm).div_euclid(TILE_SIZE_CM)).clamp(0, (self.height as i32) - 1) as u16;
        let max_ty =
            ((cy_cm + radar_cm).div_euclid(TILE_SIZE_CM)).clamp(0, (self.height as i32) - 1) as u16;
        let r_sq = (radar_cm as i64) * (radar_cm as i64);
        let mut team_slots = [0_u8; 8];
        let mut team_slot_count: u32 = 0;
        let mut pl: u32 = 0;
        while pl < MAX_PLAYERS {
            if player_contexts[pl as usize].active
                && player_contexts[pl as usize].team_id == team_id
            {
                team_slots[team_slot_count as usize] = pl as u8;
                team_slot_count += 1;
            }
            pl += 1;
        }
        if team_slot_count == 0 {
            return;
        }
        let lead_slot = team_slots[0];
        let w_u32 = self.width as u32;

        let mut ty = min_ty;
        while ty <= max_ty {
            let py = (ty as i32) * TILE_SIZE_CM + (TILE_SIZE_CM / 2);
            let dy = (py - cy_cm) as i64;
            let dy_sq = dy * dy;
            if dy_sq > r_sq {
                ty += 1;
                continue;
            }
            let dx_max = ((r_sq - dy_sq) as u64).isqrt() as i32;
            let row_min_tx = ((((cx_cm - dx_max).div_euclid(TILE_SIZE_CM)) - 1)
                .clamp(min_tx as i32, max_tx as i32)) as u16;
            let row_max_tx = ((((cx_cm + dx_max).div_euclid(TILE_SIZE_CM)) + 1)
                .clamp(min_tx as i32, max_tx as i32)) as u16;
            let row_base = (ty as u32) * w_u32;
            let mut tx = row_min_tx;
            while tx <= row_max_tx {
                let px = (tx as i32) * TILE_SIZE_CM + (TILE_SIZE_CM / 2);
                let dx = (px - cx_cm) as i64;
                if dx * dx + dy_sq <= r_sq {
                    let tidx = row_base + (tx as u32);
                    let lead_cell = self.player_tile_masks[lead_slot as usize][tidx as usize];
                    // Hostile EW_Jam and Shroud Dome suppress Radar sweeps!
                    if (lead_cell
                        & (SensorMask::RADAR | SensorMask::EW_JAM | SensorMask::SHROUD_DOME))
                        == 0
                    {
                        let mut ti: u32 = 0;
                        while ti < team_slot_count {
                            let p_idx = team_slots[ti as usize];
                            self.player_tile_masks[p_idx as usize][tidx as usize] |=
                                SensorMask::RADAR;
                            ti += 1;
                        }
                    }
                }
                tx += 1;
            }
            ty += 1;
        }
    }

    fn stamp_thermal_for_team(
        &mut self,
        team_id: u8,
        player_contexts: &[PlayerSensorContext; 8],
        cx_cm: i32,
        cy_cm: i32,
        thermal_cm: i32,
    ) {
        let min_tx = ((cx_cm - thermal_cm).div_euclid(TILE_SIZE_CM))
            .clamp(0, (self.width as i32) - 1) as u16;
        let max_tx = ((cx_cm + thermal_cm).div_euclid(TILE_SIZE_CM))
            .clamp(0, (self.width as i32) - 1) as u16;
        let min_ty = ((cy_cm - thermal_cm).div_euclid(TILE_SIZE_CM))
            .clamp(0, (self.height as i32) - 1) as u16;
        let max_ty = ((cy_cm + thermal_cm).div_euclid(TILE_SIZE_CM))
            .clamp(0, (self.height as i32) - 1) as u16;
        let r_sq = (thermal_cm as i64) * (thermal_cm as i64);
        let mut team_slots = [0_u8; 8];
        let mut team_slot_count: u32 = 0;
        let mut pl: u32 = 0;
        while pl < MAX_PLAYERS {
            if player_contexts[pl as usize].active
                && player_contexts[pl as usize].team_id == team_id
            {
                team_slots[team_slot_count as usize] = pl as u8;
                team_slot_count += 1;
            }
            pl += 1;
        }
        if team_slot_count == 0 {
            return;
        }
        let lead_slot = team_slots[0];
        let w_u32 = self.width as u32;

        let mut ty = min_ty;
        while ty <= max_ty {
            let py = (ty as i32) * TILE_SIZE_CM + (TILE_SIZE_CM / 2);
            let dy = (py - cy_cm) as i64;
            let dy_sq = dy * dy;
            let row_base = (ty as u32) * w_u32;
            let mut tx = min_tx;
            while tx <= max_tx {
                let px = (tx as i32) * TILE_SIZE_CM + (TILE_SIZE_CM / 2);
                let dx = (px - cx_cm) as i64;
                if dx * dx + dy_sq <= r_sq {
                    let tidx = row_base + (tx as u32);
                    if (self.player_tile_masks[lead_slot as usize][tidx as usize]
                        & SensorMask::THERMAL)
                        == 0
                    {
                        let mut ti: u32 = 0;
                        while ti < team_slot_count {
                            let p_idx = team_slots[ti as usize];
                            // Thermal pierces Smoke!
                            self.player_tile_masks[p_idx as usize][tidx as usize] |=
                                SensorMask::THERMAL | SensorMask::EXPLORED;
                            ti += 1;
                        }
                    }
                }
                tx += 1;
            }
            ty += 1;
        }
    }

    pub fn tile_mask(&self, player_slot: u8, x: u16, y: u16) -> u8 {
        if (player_slot as u32) >= MAX_PLAYERS || x >= self.width || y >= self.height {
            return SensorMask::NONE;
        }
        let tidx = self.tile_index(x, y);
        self.player_tile_masks[player_slot as usize][tidx as usize]
    }

    /// Stamps an unobstructed `Visual + Explored + StealthReveal` circle for `team_id` (`ReconSweep` / `InfiltrateTag`).
    pub fn stamp_recon_sweep_reveal(
        &mut self,
        team_id: u8,
        player_contexts: &[PlayerSensorContext; 8],
        cx_cm: i32,
        cy_cm: i32,
        radius_cm: i32,
        entities: &[EntityState],
    ) {
        if radius_cm <= 0 {
            return;
        }
        let min_tx =
            ((cx_cm - radius_cm).div_euclid(TILE_SIZE_CM)).clamp(0, (self.width as i32) - 1) as u16;
        let max_tx =
            ((cx_cm + radius_cm).div_euclid(TILE_SIZE_CM)).clamp(0, (self.width as i32) - 1) as u16;
        let min_ty = ((cy_cm - radius_cm).div_euclid(TILE_SIZE_CM))
            .clamp(0, (self.height as i32) - 1) as u16;
        let max_ty = ((cy_cm + radius_cm).div_euclid(TILE_SIZE_CM))
            .clamp(0, (self.height as i32) - 1) as u16;
        let r_sq = (radius_cm as i64) * (radius_cm as i64);

        let mut ty = min_ty;
        while ty <= max_ty {
            let py = (ty as i32) * TILE_SIZE_CM + (TILE_SIZE_CM / 2);
            let dy = (py - cy_cm) as i64;
            let mut tx = min_tx;
            while tx <= max_tx {
                let px = (tx as i32) * TILE_SIZE_CM + (TILE_SIZE_CM / 2);
                let dx = (px - cx_cm) as i64;
                if dx * dx + dy * dy <= r_sq {
                    let tidx = self.tile_index(tx, ty);
                    let mut p: u32 = 0;
                    while p < MAX_PLAYERS {
                        if player_contexts[p as usize].active
                            && player_contexts[p as usize].team_id == team_id
                        {
                            self.player_tile_masks[p as usize][tidx as usize] |=
                                SensorMask::VISUAL | SensorMask::EXPLORED;
                        }
                        p += 1;
                    }
                }
                tx += 1;
            }
            ty += 1;
        }

        let ent_len = entities.len() as u32;
        let mut ei: u32 = 0;
        while ei < ent_len {
            let e = &entities[ei as usize];
            if e.hp_current > 0 && e.entity_id <= self.max_entity_id {
                let dx = (e.pos_x_cm - cx_cm) as i64;
                let dy = (e.pos_y_cm - cy_cm) as i64;
                if dx * dx + dy * dy <= r_sq {
                    let mut p: u32 = 0;
                    while p < MAX_PLAYERS {
                        if player_contexts[p as usize].active
                            && player_contexts[p as usize].team_id == team_id
                        {
                            self.player_entity_vis[p as usize][e.entity_id as usize] |=
                                ENTITY_VIS_VISUAL | ENTITY_VIS_STEALTH_REVEALED;
                        }
                        p += 1;
                    }
                }
            }
            ei += 1;
        }
    }

    pub fn player_tile_slice(&self, player_slot: u8) -> &[u8] {
        if (player_slot as u32) >= MAX_PLAYERS {
            return &[];
        }
        &self.player_tile_masks[player_slot as usize]
    }

    pub fn is_tile_visually_seen(&self, player_slot: u8, x: u16, y: u16) -> bool {
        (self.tile_mask(player_slot, x, y) & (SensorMask::VISUAL | SensorMask::THERMAL)) != 0
    }

    pub fn is_footprint_visually_seen(
        &self,
        player_slot: u8,
        x0: u16,
        y0: u16,
        w: u8,
        h: u8,
    ) -> bool {
        let fw = w.max(1) as u16;
        let fh = h.max(1) as u16;
        let mut dy: u16 = 0;
        while dy < fh {
            let ty = y0.saturating_add(dy);
            if ty < self.height {
                let mut dx: u16 = 0;
                while dx < fw {
                    let tx = x0.saturating_add(dx);
                    if tx < self.width && self.is_tile_visually_seen(player_slot, tx, ty) {
                        return true;
                    }
                    dx += 1;
                }
            }
            dy += 1;
        }
        false
    }

    pub fn entity_vis_flags(&self, player_slot: u8, entity_id: u32) -> u8 {
        if (player_slot as u32) >= MAX_PLAYERS || entity_id > self.max_entity_id {
            return ENTITY_VIS_NONE;
        }
        self.player_entity_vis[player_slot as usize][entity_id as usize]
    }

    pub fn is_entity_visible_visual_or_radar(&self, player_slot: u8, entity_id: u32) -> bool {
        (self.entity_vis_flags(player_slot, entity_id) & (ENTITY_VIS_VISUAL | ENTITY_VIS_RADAR))
            != 0
    }

    pub fn is_entity_visually_seen(&self, player_slot: u8, entity_id: u32) -> bool {
        (self.entity_vis_flags(player_slot, entity_id) & ENTITY_VIS_VISUAL) != 0
    }

    pub fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_u16_le(self.width)?;
        w.write_u16_le(self.height)?;
        w.write_u32_le(self.max_entity_id)?;
        w.write_u32_le(self.last_updated_tick)?;
        let tile_count = (self.width as u32) * (self.height as u32);
        let ent_slots = self.max_entity_id.saturating_add(1);
        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            w.write_bytes(&self.player_tile_masks[p as usize][0..tile_count as usize])?;
            w.write_bytes(&self.player_entity_vis[p as usize][0..ent_slots as usize])?;
            p += 1;
        }
        let mut s: u32 = 0;
        while s < MAX_SMOKE_CLOUDS {
            self.smoke_clouds[s as usize].write_to_snapshot(w)?;
            s += 1;
        }
        Ok(())
    }

    pub fn read_from_snapshot(&mut self, r: &mut SnapshotReader<'_>) -> Result<(), SnapshotError> {
        let w = r.read_u16_le()?;
        let h = r.read_u16_le()?;
        let max_eid = r.read_u32_le()?;
        if w != self.width || h != self.height || max_eid != self.max_entity_id {
            return Err(SnapshotError::InvalidData);
        }
        self.last_updated_tick = r.read_u32_le()?;
        let tile_count = (self.width as u32) * (self.height as u32);
        let ent_slots = self.max_entity_id.saturating_add(1);
        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            let tiles_bytes = r.read_exact(tile_count)?;
            self.player_tile_masks[p as usize][0..tile_count as usize].copy_from_slice(tiles_bytes);
            let vis_bytes = r.read_exact(ent_slots)?;
            self.player_entity_vis[p as usize][0..ent_slots as usize].copy_from_slice(vis_bytes);
            p += 1;
        }
        let mut s: u32 = 0;
        while s < MAX_SMOKE_CLOUDS {
            self.smoke_clouds[s as usize] = SmokeCloudRecord::read_from_snapshot(r)?;
            s += 1;
        }
        Ok(())
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u16_le(self.width);
        h.write_u16_le(self.height);
        h.write_u32_le(self.last_updated_tick);
        let tile_count = (self.width as u32) * (self.height as u32);
        let ent_slots = self.max_entity_id.saturating_add(1);
        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            h.update(&self.player_tile_masks[p as usize][0..tile_count as usize]);
            h.update(&self.player_entity_vis[p as usize][0..ent_slots as usize]);
            p += 1;
        }
        let mut s: u32 = 0;
        while s < MAX_SMOKE_CLOUDS {
            self.smoke_clouds[s as usize].hash_into(h);
            s += 1;
        }
    }
}
