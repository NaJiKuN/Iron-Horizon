use alloc::vec;
use alloc::vec::Vec;

use crate::math::fixed64::Fixed64;
use crate::math::lut_trig::{angle_delta_cdeg, atan2_cm, cos_cdeg, normalize_cdeg, sin_cdeg};
use crate::pathfinding::lazy_flow_field::LazyFlowFieldCache;
use crate::pathfinding::terrain_grid::{TILE_SIZE_CM, TerrainGrid};
use crate::pathfinding::tile_packed::{NavDomain, TileCoord};
use crate::serialization::codec::DeterministicXxh64;
use crate::serialization::lz4_snapshot::{SnapshotError, SnapshotReader, SnapshotWriter};

pub const MAX_RVO_AGENTS: u32 = 1024;
pub const STUCK_NUDGE_THRESHOLD_TICKS: u16 = 20;
const STUCK_NUDGE_DURATION_TICKS: u8 = 12;
const STUCK_PROGRESS_MIN_DIST_SQ_CM: i64 = 160 * 160;
const REVERSE_MAX_DIST_SQ_CM: i64 = 1200 * 1200;
const REVERSE_YAW_THRESHOLD_CDEG: i16 = 11_000;
const TRACKED_PIVOT_THRESHOLD_CDEG: i16 = 6_000;
const RVO_NEIGHBOR_CAP: u32 = 12;
const RVO_HORIZON_TICKS: i64 = 10; // 0.5s predictive collision horizon at 20 Hz

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum LocomotionMode {
    #[default]
    InfantryHolonomic = 0,
    TrackedVehicle = 1,
    WheeledSoftAckermann = 2,
    NavalSoftHydrodynamic = 3,
    HovercraftAmphibious = 4,
    AirborneCraft = 5,
}

impl LocomotionMode {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::InfantryHolonomic),
            1 => Some(Self::TrackedVehicle),
            2 => Some(Self::WheeledSoftAckermann),
            3 => Some(Self::NavalSoftHydrodynamic),
            4 => Some(Self::HovercraftAmphibious),
            5 => Some(Self::AirborneCraft),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct RvoAgentState {
    pub entity_id: u32,
    pub owner_slot: u8,
    pub domain: NavDomain,
    pub locomotion: LocomotionMode,
    pub clearance_tier: u8,
    pub rvo_mass: u8, // Canonical mass class: 1=Infantry, 2=Light/Rover, 4=MBT/Ship, 6=Apron, 8=Colossus/Capital
    pub has_move_goal: u8,
    pub is_reversing: u8,
    pub nudge_ticks_remaining: u8,
    pub nudge_sign: i8,
    pub reserved: [u8; 3],
    pub radius_cm: i32,
    pub max_speed_cm_ps: i32,
    pub cruise_alt_cm: i32,
    pub turn_rate_cdeg_pt: i16,
    pub hull_yaw_cdeg: i16,
    pub roll_cdeg: i16,
    pub stuck_ticks: u16,
    pub pos_x_cm: i32,
    pub pos_y_cm: i32,
    pub pos_z_cm: i32,
    pub vel_x_cm_ps: i32,
    pub vel_y_cm_ps: i32,
    pub sub_x_rem: i16,
    pub sub_y_rem: i16,
    pub goal_x_cm: i32,
    pub goal_y_cm: i32,
    pub goal_tile: TileCoord,
    pub stuck_anchor_x_cm: i32,
    pub stuck_anchor_y_cm: i32,
}

pub struct RvoLocomotionArena {
    map_width: u16,
    map_height: u16,
    agents: Vec<RvoAgentState>,
    stage1_vx: Vec<i32>,
    stage1_vy: Vec<i32>,
    cell_head: Vec<i32>,
    next_in_cell: Vec<i32>,
}

impl RvoLocomotionArena {
    pub fn new(map_width: u16, map_height: u16) -> Self {
        let cell_count = (map_width as u32) * (map_height as u32);
        let mut agents = vec![RvoAgentState::default(); MAX_RVO_AGENTS as usize];
        agents.clear();
        Self {
            map_width,
            map_height,
            agents,
            stage1_vx: vec![0_i32; MAX_RVO_AGENTS as usize],
            stage1_vy: vec![0_i32; MAX_RVO_AGENTS as usize],
            cell_head: vec![-1_i32; cell_count as usize],
            next_in_cell: vec![-1_i32; MAX_RVO_AGENTS as usize],
        }
    }

    pub fn agents(&self) -> &[RvoAgentState] {
        &self.agents
    }

    pub fn agent_count(&self) -> u32 {
        self.agents.len() as u32
    }

    pub fn find_agent_index(&self, entity_id: u32) -> Option<u32> {
        let mut lo: u32 = 0;
        let mut hi: u32 = self.agents.len() as u32;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let mid_id = self.agents[mid as usize].entity_id;
            if mid_id == entity_id {
                return Some(mid);
            } else if mid_id < entity_id {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        None
    }

    pub fn agent_by_id(&self, entity_id: u32) -> Option<&RvoAgentState> {
        let idx = self.find_agent_index(entity_id)?;
        Some(&self.agents[idx as usize])
    }

    pub fn agent_by_id_mut(&mut self, entity_id: u32) -> Option<&mut RvoAgentState> {
        let idx = self.find_agent_index(entity_id)?;
        Some(&mut self.agents[idx as usize])
    }

    /// Removes an agent in `O(N)` while preserving `EntityId`-ascending order and `0` heap allocations.
    pub fn remove_agent(&mut self, entity_id: u32) -> bool {
        let Some(idx) = self.find_agent_index(entity_id) else {
            return false;
        };
        let len = self.agents.len() as u32;
        let mut i = idx;
        while i + 1 < len {
            self.agents[i as usize] = self.agents[(i + 1) as usize];
            i += 1;
        }
        self.agents.pop();
        true
    }

    /// Inserts or replaces an agent in `EntityId`-ascending order (up to `MAX_RVO_AGENTS`).
    pub fn spawn_or_replace(&mut self, mut agent: RvoAgentState, grid: &TerrainGrid) -> bool {
        if agent.rvo_mass == 0 {
            agent.rvo_mass = 1;
        }
        let ground_z = grid.sample_surface_z_cm(agent.pos_x_cm, agent.pos_y_cm, agent.domain);
        agent.pos_z_cm = if agent.domain == NavDomain::Air {
            ground_z.saturating_add(agent.cruise_alt_cm)
        } else {
            ground_z
        };
        agent.stuck_anchor_x_cm = agent.pos_x_cm;
        agent.stuck_anchor_y_cm = agent.pos_y_cm;

        if let Some(existing_idx) = self.find_agent_index(agent.entity_id) {
            self.agents[existing_idx as usize] = agent;
            return true;
        }
        let len = self.agents.len() as u32;
        if len >= MAX_RVO_AGENTS {
            return false;
        }
        let mut ins: u32 = len;
        let mut i: u32 = 0;
        while i < len {
            if self.agents[i as usize].entity_id > agent.entity_id {
                ins = i;
                break;
            }
            i += 1;
        }
        self.agents.push(agent);
        let mut shift = len;
        while shift > ins {
            self.agents[shift as usize] = self.agents[(shift - 1) as usize];
            shift -= 1;
        }
        self.agents[ins as usize] = agent;
        true
    }

    pub fn assign_resolved_move_goal(
        &mut self,
        agent_idx: u32,
        goal_tile: TileCoord,
        goal_x_cm: i32,
        goal_y_cm: i32,
    ) {
        if agent_idx >= (self.agents.len() as u32) {
            return;
        }
        let a = &mut self.agents[agent_idx as usize];
        a.goal_tile = goal_tile;
        a.goal_x_cm = goal_x_cm;
        a.goal_y_cm = goal_y_cm;
        a.has_move_goal = 1;
        a.stuck_ticks = 0;
        a.nudge_ticks_remaining = 0;
        a.stuck_anchor_x_cm = a.pos_x_cm;
        a.stuck_anchor_y_cm = a.pos_y_cm;
    }

    pub fn stop_agent(&mut self, agent_idx: u32) {
        if agent_idx >= (self.agents.len() as u32) {
            return;
        }
        let a = &mut self.agents[agent_idx as usize];
        a.has_move_goal = 0;
        a.is_reversing = 0;
        a.vel_x_cm_ps = 0;
        a.vel_y_cm_ps = 0;
        a.stuck_ticks = 0;
        a.nudge_ticks_remaining = 0;
    }

    /// Executes Stage 1 (Flow-Field + Static-Obstacle Projection + Mass-Weighted RVO)
    /// and Stage 2 (Non-Holonomic Chassis Kinematics + `20t` Stuck-Nudge Recovery)
    /// across all active agents with **`0` heap allocations**.
    pub fn step_all(
        &mut self,
        current_tick: u32,
        grid: &TerrainGrid,
        flow_cache: &mut LazyFlowFieldCache,
    ) {
        let count = self.agents.len() as u32;
        if count == 0 {
            return;
        }

        // Rebuild linked-cell spatial grid in reverse index order so forward cell iteration is EntityId-ascending
        self.cell_head.fill(-1);
        let mut rev = count;
        while rev > 0 {
            rev -= 1;
            let ag = &self.agents[rev as usize];
            let tc = grid.world_cm_to_clamped_tile(ag.pos_x_cm, ag.pos_y_cm);
            let cidx = grid.tile_index(tc.x, tc.y);
            self.next_in_cell[rev as usize] = self.cell_head[cidx as usize];
            self.cell_head[cidx as usize] = rev as i32;
        }

        // --- STAGE 1: Preferred Velocity + Mass-Weighted RVO + Static-Obstacle Projection ---
        let mut idx: u32 = 0;
        while idx < count {
            let ag = self.agents[idx as usize];
            let cur_tile = grid.world_cm_to_clamped_tile(ag.pos_x_cm, ag.pos_y_cm);

            let (mut pref_vx, mut pref_vy) =
                Self::compute_preferred_velocity(&ag, cur_tile, grid, flow_cache);

            // Apply 20t stuck-nudge lateral deflection when active
            if ag.nudge_ticks_remaining > 0 && (pref_vx != 0 || pref_vy != 0) {
                let base_yaw = atan2_cm(pref_vy, pref_vx);
                let nudge_yaw = normalize_cdeg((base_yaw as i32) + (ag.nudge_sign as i32) * 6_500);
                let spd = integer_hypot_i32(pref_vx, pref_vy);
                pref_vx = cos_cdeg(nudge_yaw as i32)
                    .mul(Fixed64::from_raw((spd as i64) << 32))
                    .raw
                    .wrapping_shr(32) as i32;
                pref_vy = sin_cdeg(nudge_yaw as i32)
                    .mul(Fixed64::from_raw((spd as i64) << 32))
                    .raw
                    .wrapping_shr(32) as i32;
            }

            let (rvo_vx, rvo_vy) = self.apply_mass_weighted_rvo(idx, cur_tile, pref_vx, pref_vy);
            let (proj_vx, proj_vy) =
                Self::project_against_static_obstacles(&ag, cur_tile, rvo_vx, rvo_vy, grid);

            self.stage1_vx[idx as usize] = proj_vx;
            self.stage1_vy[idx as usize] = proj_vy;
            idx += 1;
        }

        // --- STAGE 2: Non-Holonomic Chassis Kinematics & 20t Stuck-Nudge Recovery ---
        let mut k: u32 = 0;
        while k < count {
            let des_vx = self.stage1_vx[k as usize];
            let des_vy = self.stage1_vy[k as usize];
            Self::integrate_stage2_kinematics(
                &mut self.agents[k as usize],
                des_vx,
                des_vy,
                current_tick,
                grid,
            );
            k += 1;
        }
    }

    fn compute_preferred_velocity(
        ag: &RvoAgentState,
        cur_tile: TileCoord,
        grid: &TerrainGrid,
        flow_cache: &mut LazyFlowFieldCache,
    ) -> (i32, i32) {
        if ag.has_move_goal == 0 || ag.max_speed_cm_ps <= 0 {
            return (0, 0);
        }

        let dx = (ag.goal_x_cm as i64) - (ag.pos_x_cm as i64);
        let dy = (ag.goal_y_cm as i64) - (ag.pos_y_cm as i64);
        let dist_sq = dx * dx + dy * dy;
        if dist_sq <= 65 * 65 {
            return (0, 0);
        }

        let use_direct = ag.domain == NavDomain::Air
            || cur_tile == ag.goal_tile
            || (dist_sq <= (420 * 420)
                && grid.can_step_domain(
                    cur_tile.x,
                    cur_tile.y,
                    ag.goal_tile.x,
                    ag.goal_tile.y,
                    ag.domain,
                    ag.clearance_tier,
                ));

        if use_direct {
            let dist = (dist_sq as u64).isqrt() as i64;
            if dist <= 0 {
                return (0, 0);
            }
            // Smooth arrival slow-down inside last 150 cm
            let desired_spd = if dist < 150 {
                (((ag.max_speed_cm_ps as i64) * dist) / 150).max(60)
            } else {
                ag.max_speed_cm_ps as i64
            };
            let vx = ((dx * desired_spd) / dist) as i32;
            let vy = ((dy * desired_spd) / dist) as i32;
            return (vx, vy);
        }

        let Some(field) = flow_cache.get_or_build_for_source(
            grid,
            ag.domain,
            ag.clearance_tier,
            cur_tile,
            ag.goal_tile,
        ) else {
            return (0, 0);
        };

        if let Some(next_tile) = field.next_tile_from(cur_tile.x, cur_tile.y) {
            let tx_cm = if next_tile == ag.goal_tile {
                ag.goal_x_cm
            } else {
                next_tile.center_x_cm()
            };
            let ty_cm = if next_tile == ag.goal_tile {
                ag.goal_y_cm
            } else {
                next_tile.center_y_cm()
            };
            let ndx = (tx_cm as i64) - (ag.pos_x_cm as i64);
            let ndy = (ty_cm as i64) - (ag.pos_y_cm as i64);
            let ndist = ((ndx * ndx + ndy * ndy) as u64).isqrt() as i64;
            if ndist > 0 {
                let spd = ag.max_speed_cm_ps as i64;
                return (((ndx * spd) / ndist) as i32, ((ndy * spd) / ndist) as i32);
            }
        }

        let (ux, uy) = field.sample_unit_vector(cur_tile.x, cur_tile.y);
        let spd_f = Fixed64::from_raw((ag.max_speed_cm_ps as i64) << 32);
        let vx = (ux.mul(spd_f).raw >> 32) as i32;
        let vy = (uy.mul(spd_f).raw >> 32) as i32;
        (vx, vy)
    }

    fn apply_mass_weighted_rvo(
        &self,
        self_idx: u32,
        cur_tile: TileCoord,
        pref_vx: i32,
        pref_vy: i32,
    ) -> (i32, i32) {
        let me = &self.agents[self_idx as usize];
        let mut acc_dvx: i64 = 0;
        let mut acc_dvy: i64 = 0;
        let mut evaluated: u32 = 0;

        let cx = cur_tile.x as i32;
        let cy = cur_tile.y as i32;

        let mut oy: i32 = -1;
        while oy <= 1 && evaluated < RVO_NEIGHBOR_CAP {
            let ny = cy + oy;
            if ny >= 0 && ny < (self.map_height as i32) {
                let mut ox: i32 = -1;
                while ox <= 1 && evaluated < RVO_NEIGHBOR_CAP {
                    let nx = cx + ox;
                    if nx >= 0 && nx < (self.map_width as i32) {
                        let cidx = (ny as u32) * (self.map_width as u32) + (nx as u32);
                        let mut cur_node = self.cell_head[cidx as usize];
                        while cur_node >= 0 && evaluated < RVO_NEIGHBOR_CAP {
                            let other_idx = cur_node as u32;
                            cur_node = self.next_in_cell[other_idx as usize];
                            if other_idx == self_idx {
                                continue;
                            }
                            let other = &self.agents[other_idx as usize];
                            if !Self::domains_share_collision_plane(me, other) {
                                continue;
                            }

                            let rx = (me.pos_x_cm as i64) - (other.pos_x_cm as i64);
                            let ry = (me.pos_y_cm as i64) - (other.pos_y_cm as i64);
                            let combined_r = (me.radius_cm as i64) + (other.radius_cm as i64) + 30;
                            let horizon_r = combined_r + 180;
                            let dist_sq = rx * rx + ry * ry;
                            if dist_sq > horizon_r * horizon_r {
                                continue;
                            }
                            evaluated += 1;

                            let m_self = (me.rvo_mass.max(1)) as i64;
                            let m_other = (other.rvo_mass.max(1)) as i64;
                            let share_bps = (m_other * 10_000) / (m_self + m_other);

                            if dist_sq == 0 {
                                let sign: i64 = if me.entity_id < other.entity_id {
                                    1
                                } else {
                                    -1
                                };
                                let push = ((me.max_speed_cm_ps as i64) * share_bps) / 10_000;
                                acc_dvx += sign * push;
                                continue;
                            }

                            let dist = (dist_sq as u64).isqrt() as i64;
                            if dist < combined_r {
                                let pen = combined_r - dist;
                                let push_mag = ((pen * 12).min(me.max_speed_cm_ps as i64)
                                    * share_bps)
                                    / 10_000;
                                acc_dvx += (rx * push_mag) / dist;
                                acc_dvy += (ry * push_mag) / dist;
                            } else {
                                // Predictive RVO relative velocity check over 0.5s (10 ticks)
                                let rvx = (pref_vx as i64) - (other.vel_x_cm_ps as i64);
                                let rvy = (pref_vy as i64) - (other.vel_y_cm_ps as i64);
                                let closing_dot = -(rx * rvx + ry * rvy);
                                if closing_dot > 0 {
                                    let pred_x = rx + (rvx * RVO_HORIZON_TICKS) / 20;
                                    let pred_y = ry + (rvy * RVO_HORIZON_TICKS) / 20;
                                    let pred_d_sq = pred_x * pred_x + pred_y * pred_y;
                                    if pred_d_sq < combined_r * combined_r {
                                        let pred_d = (pred_d_sq as u64).isqrt().max(1) as i64;
                                        let pen = combined_r - pred_d;
                                        let steer_mag = ((pen * 8).min(me.max_speed_cm_ps as i64)
                                            * share_bps)
                                            / 10_000;
                                        // Right-hand rule tangential + radial RVO deflection
                                        let nx_u = (rx * 1024) / dist;
                                        let ny_u = (ry * 1024) / dist;
                                        let tx_u = -ny_u;
                                        let ty_u = nx_u;
                                        acc_dvx += ((nx_u + tx_u) * steer_mag) / 1448;
                                        acc_dvy += ((ny_u + ty_u) * steer_mag) / 1448;
                                    }
                                }
                            }
                        }
                    }
                    ox += 1;
                }
            }
            oy += 1;
        }

        let mut out_vx = (pref_vx as i64) + acc_dvx;
        let mut out_vy = (pref_vy as i64) + acc_dvy;
        let max_spd = me.max_speed_cm_ps.max(1) as i64;
        let spd_sq = out_vx * out_vx + out_vy * out_vy;
        if spd_sq > max_spd * max_spd {
            let spd = (spd_sq as u64).isqrt().max(1) as i64;
            out_vx = (out_vx * max_spd) / spd;
            out_vy = (out_vy * max_spd) / spd;
        }
        (out_vx as i32, out_vy as i32)
    }

    const fn domains_share_collision_plane(a: &RvoAgentState, b: &RvoAgentState) -> bool {
        let a_air = matches!(a.domain, NavDomain::Air);
        let b_air = matches!(b.domain, NavDomain::Air);
        if a_air != b_air {
            return false;
        }
        if a_air {
            let alt_diff = (a.cruise_alt_cm - b.cruise_alt_cm).abs();
            return alt_diff < 250;
        }
        true
    }

    fn project_against_static_obstacles(
        ag: &RvoAgentState,
        cur_tile: TileCoord,
        vx: i32,
        vy: i32,
        grid: &TerrainGrid,
    ) -> (i32, i32) {
        if ag.domain == NavDomain::Air || (vx == 0 && vy == 0) {
            return (vx, vy);
        }
        let lookahead_x = ag.pos_x_cm.saturating_add(vx / 10);
        let lookahead_y = ag.pos_y_cm.saturating_add(vy / 10);
        let next_t = grid.world_cm_to_clamped_tile(lookahead_x, lookahead_y);
        if next_t == cur_tile
            || grid.can_step_domain(
                cur_tile.x,
                cur_tile.y,
                next_t.x,
                next_t.y,
                ag.domain,
                ag.clearance_tier,
            )
        {
            return (vx, vy);
        }

        // Slide along passable cardinal axis when hitting cliff/shoreline/bridge railing
        let tx_only = grid.world_cm_to_clamped_tile(lookahead_x, ag.pos_y_cm);
        let x_ok = tx_only == cur_tile
            || grid.can_step_domain(
                cur_tile.x,
                cur_tile.y,
                tx_only.x,
                tx_only.y,
                ag.domain,
                ag.clearance_tier,
            );

        let ty_only = grid.world_cm_to_clamped_tile(ag.pos_x_cm, lookahead_y);
        let y_ok = ty_only == cur_tile
            || grid.can_step_domain(
                cur_tile.x,
                cur_tile.y,
                ty_only.x,
                ty_only.y,
                ag.domain,
                ag.clearance_tier,
            );

        match (x_ok, y_ok) {
            (true, false) => (vx, 0),
            (false, true) => (0, vy),
            _ => (0, 0),
        }
    }

    fn integrate_stage2_kinematics(
        ag: &mut RvoAgentState,
        des_vx: i32,
        des_vy: i32,
        current_tick: u32,
        grid: &TerrainGrid,
    ) {
        let des_spd = integer_hypot_i32(des_vx, des_vy).min(ag.max_speed_cm_ps.max(0));
        let has_thrust = des_spd > 5;
        let max_turn = ag.turn_rate_cdeg_pt.max(60);

        // Check close-goal arrival before integrating
        if ag.has_move_goal != 0 {
            let gdx = (ag.goal_x_cm as i64) - (ag.pos_x_cm as i64);
            let gdy = (ag.goal_y_cm as i64) - (ag.pos_y_cm as i64);
            if gdx * gdx + gdy * gdy <= 65 * 65 {
                ag.has_move_goal = 0;
                ag.is_reversing = 0;
                ag.vel_x_cm_ps = 0;
                ag.vel_y_cm_ps = 0;
                ag.roll_cdeg = 0;
                ag.stuck_ticks = 0;
                return;
            }
        }

        match ag.locomotion {
            LocomotionMode::InfantryHolonomic => {
                ag.is_reversing = 0;
                ag.roll_cdeg = 0;
                if has_thrust {
                    let target_yaw = atan2_cm(des_vy, des_vx);
                    let err = angle_delta_cdeg(ag.hull_yaw_cdeg, target_yaw);
                    let step_turn = err.clamp(-3600, 3600);
                    ag.hull_yaw_cdeg =
                        normalize_cdeg((ag.hull_yaw_cdeg as i32) + (step_turn as i32));
                }
                ag.vel_x_cm_ps = des_vx;
                ag.vel_y_cm_ps = des_vy;
            }
            LocomotionMode::TrackedVehicle => {
                ag.roll_cdeg = 0;
                if !has_thrust {
                    ag.is_reversing = 0;
                    ag.vel_x_cm_ps = 0;
                    ag.vel_y_cm_ps = 0;
                } else {
                    let target_yaw = atan2_cm(des_vy, des_vx);
                    let gdx = (ag.goal_x_cm as i64) - (ag.pos_x_cm as i64);
                    let gdy = (ag.goal_y_cm as i64) - (ag.pos_y_cm as i64);
                    let goal_dist_sq = gdx * gdx + gdy * gdy;
                    let fwd_err = angle_delta_cdeg(ag.hull_yaw_cdeg, target_yaw);

                    if ag.has_move_goal != 0
                        && goal_dist_sq <= REVERSE_MAX_DIST_SQ_CM
                        && fwd_err.unsigned_abs() >= (REVERSE_YAW_THRESHOLD_CDEG as u16)
                    {
                        // 55% Reverse Gear for short rear-hemisphere repositioning
                        ag.is_reversing = 1;
                        let rear_yaw = normalize_cdeg((ag.hull_yaw_cdeg as i32) + 18_000);
                        let rear_err = angle_delta_cdeg(rear_yaw, target_yaw);
                        let step_turn = rear_err.clamp(-max_turn, max_turn);
                        ag.hull_yaw_cdeg =
                            normalize_cdeg((ag.hull_yaw_cdeg as i32) + (step_turn as i32));
                        let rev_spd = (des_spd * 55) / 100;
                        let move_yaw = normalize_cdeg((ag.hull_yaw_cdeg as i32) + 18_000);
                        ag.vel_x_cm_ps = forward_vel_x(move_yaw, rev_spd);
                        ag.vel_y_cm_ps = forward_vel_y(move_yaw, rev_spd);
                    } else {
                        ag.is_reversing = 0;
                        let step_turn = fwd_err.clamp(-max_turn, max_turn);
                        ag.hull_yaw_cdeg =
                            normalize_cdeg((ag.hull_yaw_cdeg as i32) + (step_turn as i32));
                        let rem_err =
                            angle_delta_cdeg(ag.hull_yaw_cdeg, target_yaw).unsigned_abs() as i32;
                        if rem_err > (TRACKED_PIVOT_THRESHOLD_CDEG as i32) {
                            // Pivot in place until nose aligns within +/- 60 deg
                            ag.vel_x_cm_ps = 0;
                            ag.vel_y_cm_ps = 0;
                        } else {
                            let throttle = (des_spd * (6_000 - (rem_err / 2))) / 6_000;
                            ag.vel_x_cm_ps = forward_vel_x(ag.hull_yaw_cdeg, throttle);
                            ag.vel_y_cm_ps = forward_vel_y(ag.hull_yaw_cdeg, throttle);
                        }
                    }
                }
            }
            LocomotionMode::WheeledSoftAckermann => {
                ag.is_reversing = 0;
                ag.roll_cdeg = 0;
                if !has_thrust {
                    ag.vel_x_cm_ps = 0;
                    ag.vel_y_cm_ps = 0;
                } else {
                    let target_yaw = atan2_cm(des_vy, des_vx);
                    let cur_spd = integer_hypot_i32(ag.vel_x_cm_ps, ag.vel_y_cm_ps);
                    let spd_ratio_pct =
                        ((cur_spd * 100) / ag.max_speed_cm_ps.max(1)).clamp(35, 100);
                    let eff_turn = (((max_turn as i32) * spd_ratio_pct) / 100).max(45) as i16;
                    let err = angle_delta_cdeg(ag.hull_yaw_cdeg, target_yaw);
                    let step_turn = err.clamp(-eff_turn, eff_turn);
                    ag.hull_yaw_cdeg =
                        normalize_cdeg((ag.hull_yaw_cdeg as i32) + (step_turn as i32));
                    let crawl_floor = (ag.max_speed_cm_ps * 30) / 100;
                    let turn_slow = if err.unsigned_abs() > 4500 {
                        (des_spd * 65) / 100
                    } else {
                        des_spd
                    };
                    let fwd_spd = turn_slow.max(crawl_floor).min(ag.max_speed_cm_ps);
                    ag.vel_x_cm_ps = forward_vel_x(ag.hull_yaw_cdeg, fwd_spd);
                    ag.vel_y_cm_ps = forward_vel_y(ag.hull_yaw_cdeg, fwd_spd);
                }
            }
            LocomotionMode::NavalSoftHydrodynamic => {
                ag.is_reversing = 0;
                ag.roll_cdeg = 0;
                if !has_thrust {
                    ag.vel_x_cm_ps = (ag.vel_x_cm_ps * 4) / 5;
                    ag.vel_y_cm_ps = (ag.vel_y_cm_ps * 4) / 5;
                } else {
                    let target_yaw = atan2_cm(des_vy, des_vx);
                    let cur_spd = integer_hypot_i32(ag.vel_x_cm_ps, ag.vel_y_cm_ps);
                    // Guaranteed >= 35% zero-speed bow-thruster turn authority
                    let auth_pct = 35 + ((cur_spd * 65) / ag.max_speed_cm_ps.max(1)).clamp(0, 65);
                    let eff_turn = (((max_turn as i32) * auth_pct) / 100).max(30) as i16;
                    let err = angle_delta_cdeg(ag.hull_yaw_cdeg, target_yaw);
                    let step_turn = err.clamp(-eff_turn, eff_turn);
                    ag.hull_yaw_cdeg =
                        normalize_cdeg((ag.hull_yaw_cdeg as i32) + (step_turn as i32));
                    let thrust_spd = if err.unsigned_abs() > 7500 {
                        (des_spd * 30) / 100
                    } else {
                        des_spd
                    };
                    let tvx = forward_vel_x(ag.hull_yaw_cdeg, thrust_spd);
                    let tvy = forward_vel_y(ag.hull_yaw_cdeg, thrust_spd);
                    ag.vel_x_cm_ps = ((ag.vel_x_cm_ps * 7) + (tvx * 3)) / 10;
                    ag.vel_y_cm_ps = ((ag.vel_y_cm_ps * 7) + (tvy * 3)) / 10;
                }
            }
            LocomotionMode::HovercraftAmphibious => {
                ag.is_reversing = 0;
                ag.roll_cdeg = 0;
                if !has_thrust {
                    ag.vel_x_cm_ps = (ag.vel_x_cm_ps * 3) / 4;
                    ag.vel_y_cm_ps = (ag.vel_y_cm_ps * 3) / 4;
                } else {
                    let target_yaw = atan2_cm(des_vy, des_vx);
                    let err = angle_delta_cdeg(ag.hull_yaw_cdeg, target_yaw);
                    let step_turn = err.clamp(-max_turn, max_turn);
                    ag.hull_yaw_cdeg =
                        normalize_cdeg((ag.hull_yaw_cdeg as i32) + (step_turn as i32));
                    let tvx = forward_vel_x(ag.hull_yaw_cdeg, des_spd);
                    let tvy = forward_vel_y(ag.hull_yaw_cdeg, des_spd);
                    // Lateral cushion drift blend
                    ag.vel_x_cm_ps = ((ag.vel_x_cm_ps * 3) + tvx) / 4;
                    ag.vel_y_cm_ps = ((ag.vel_y_cm_ps * 3) + tvy) / 4;
                }
            }
            LocomotionMode::AirborneCraft => {
                ag.is_reversing = 0;
                if !has_thrust {
                    ag.vel_x_cm_ps = 0;
                    ag.vel_y_cm_ps = 0;
                    ag.roll_cdeg = ((ag.roll_cdeg as i32) * 3 / 4) as i16;
                } else {
                    let target_yaw = atan2_cm(des_vy, des_vx);
                    let err = angle_delta_cdeg(ag.hull_yaw_cdeg, target_yaw);
                    let step_turn = err.clamp(-max_turn, max_turn);
                    ag.hull_yaw_cdeg =
                        normalize_cdeg((ag.hull_yaw_cdeg as i32) + (step_turn as i32));
                    let target_roll = ((step_turn as i32) * 3).clamp(-3500, 3500);
                    ag.roll_cdeg = (((ag.roll_cdeg as i32) * 3 + target_roll) / 4) as i16;
                    ag.vel_x_cm_ps = forward_vel_x(ag.hull_yaw_cdeg, des_spd);
                    ag.vel_y_cm_ps = forward_vel_y(ag.hull_yaw_cdeg, des_spd);
                }
            }
        }

        // Exact 20 Hz sub-centimeter remainder integration
        let old_tile = grid.world_cm_to_clamped_tile(ag.pos_x_cm, ag.pos_y_cm);
        let num_x = ag.vel_x_cm_ps + (ag.sub_x_rem as i32);
        let num_y = ag.vel_y_cm_ps + (ag.sub_y_rem as i32);
        let dx_step = num_x / 20;
        let dy_step = num_y / 20;
        ag.sub_x_rem = (num_x % 20) as i16;
        ag.sub_y_rem = (num_y % 20) as i16;

        let max_world_x = (grid.width() as i32) * TILE_SIZE_CM - 10;
        let max_world_y = (grid.height() as i32) * TILE_SIZE_CM - 10;
        let cand_x = (ag.pos_x_cm + dx_step).clamp(10, max_world_x);
        let cand_y = (ag.pos_y_cm + dy_step).clamp(10, max_world_y);

        if ag.domain == NavDomain::Air {
            ag.pos_x_cm = cand_x;
            ag.pos_y_cm = cand_y;
        } else {
            let cand_tile = grid.world_cm_to_clamped_tile(cand_x, cand_y);
            if cand_tile == old_tile
                || grid.can_step_domain(
                    old_tile.x,
                    old_tile.y,
                    cand_tile.x,
                    cand_tile.y,
                    ag.domain,
                    ag.clearance_tier,
                )
            {
                ag.pos_x_cm = cand_x;
                ag.pos_y_cm = cand_y;
            } else {
                let tx_tile = grid.world_cm_to_clamped_tile(cand_x, ag.pos_y_cm);
                if tx_tile == old_tile
                    || grid.can_step_domain(
                        old_tile.x,
                        old_tile.y,
                        tx_tile.x,
                        tx_tile.y,
                        ag.domain,
                        ag.clearance_tier,
                    )
                {
                    ag.pos_x_cm = cand_x;
                }
                let cur_after_x = grid.world_cm_to_clamped_tile(ag.pos_x_cm, ag.pos_y_cm);
                let ty_tile = grid.world_cm_to_clamped_tile(ag.pos_x_cm, cand_y);
                if ty_tile == cur_after_x
                    || grid.can_step_domain(
                        cur_after_x.x,
                        cur_after_x.y,
                        ty_tile.x,
                        ty_tile.y,
                        ag.domain,
                        ag.clearance_tier,
                    )
                {
                    ag.pos_y_cm = cand_y;
                }
            }
        }

        let ground_z = grid.sample_surface_z_cm(ag.pos_x_cm, ag.pos_y_cm, ag.domain);
        ag.pos_z_cm = if ag.domain == NavDomain::Air {
            ground_z.saturating_add(ag.cruise_alt_cm)
        } else {
            ground_z
        };

        // 20t Stuck-Nudge Recovery FSM
        if ag.nudge_ticks_remaining > 0 {
            ag.nudge_ticks_remaining -= 1;
        }
        if ag.has_move_goal != 0 && ag.domain != NavDomain::Air {
            let adx = (ag.pos_x_cm as i64) - (ag.stuck_anchor_x_cm as i64);
            let ady = (ag.pos_y_cm as i64) - (ag.stuck_anchor_y_cm as i64);
            if adx * adx + ady * ady >= STUCK_PROGRESS_MIN_DIST_SQ_CM {
                ag.stuck_anchor_x_cm = ag.pos_x_cm;
                ag.stuck_anchor_y_cm = ag.pos_y_cm;
                ag.stuck_ticks = 0;
            } else {
                ag.stuck_ticks = ag.stuck_ticks.saturating_add(1);
                if ag.stuck_ticks >= STUCK_NUDGE_THRESHOLD_TICKS {
                    ag.stuck_ticks = 0;
                    ag.stuck_anchor_x_cm = ag.pos_x_cm;
                    ag.stuck_anchor_y_cm = ag.pos_y_cm;
                    ag.nudge_ticks_remaining = STUCK_NUDGE_DURATION_TICKS;
                    ag.nudge_sign = if ((ag.entity_id ^ current_tick) & 1) == 0 {
                        1
                    } else {
                        -1
                    };
                }
            }
        } else {
            ag.stuck_ticks = 0;
        }
    }

    pub fn hash_into(&self, hasher: &mut DeterministicXxh64) {
        let count = self.agents.len() as u32;
        hasher.write_u32_le(count);
        let mut i: u32 = 0;
        while i < count {
            let a = &self.agents[i as usize];
            hasher.write_u32_le(a.entity_id);
            hasher.write_u8(a.owner_slot);
            hasher.write_u8(a.domain as u8);
            hasher.write_u8(a.locomotion as u8);
            hasher.write_u8(a.clearance_tier);
            hasher.write_u8(a.rvo_mass);
            hasher.write_u8(a.has_move_goal);
            hasher.write_u8(a.is_reversing);
            hasher.write_u8(a.nudge_ticks_remaining);
            hasher.write_u8(a.nudge_sign as u8);
            hasher.write_i32_le(a.radius_cm);
            hasher.write_i32_le(a.max_speed_cm_ps);
            hasher.write_i32_le(a.cruise_alt_cm);
            hasher.write_i16_le(a.turn_rate_cdeg_pt);
            hasher.write_i16_le(a.hull_yaw_cdeg);
            hasher.write_i16_le(a.roll_cdeg);
            hasher.write_u16_le(a.stuck_ticks);
            hasher.write_i32_le(a.pos_x_cm);
            hasher.write_i32_le(a.pos_y_cm);
            hasher.write_i32_le(a.pos_z_cm);
            hasher.write_i32_le(a.vel_x_cm_ps);
            hasher.write_i32_le(a.vel_y_cm_ps);
            hasher.write_i16_le(a.sub_x_rem);
            hasher.write_i16_le(a.sub_y_rem);
            hasher.write_i32_le(a.goal_x_cm);
            hasher.write_i32_le(a.goal_y_cm);
            hasher.write_u16_le(a.goal_tile.x);
            hasher.write_u16_le(a.goal_tile.y);
            hasher.write_i32_le(a.stuck_anchor_x_cm);
            hasher.write_i32_le(a.stuck_anchor_y_cm);
            i += 1;
        }
    }

    pub fn write_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        let count = self.agents.len() as u32;
        w.write_u32_le(count)?;
        let mut i: u32 = 0;
        while i < count {
            let a = &self.agents[i as usize];
            w.write_u32_le(a.entity_id)?;
            w.write_u8(a.owner_slot)?;
            w.write_u8(a.domain as u8)?;
            w.write_u8(a.locomotion as u8)?;
            w.write_u8(a.clearance_tier)?;
            w.write_u8(a.rvo_mass)?;
            w.write_u8(a.has_move_goal)?;
            w.write_u8(a.is_reversing)?;
            w.write_u8(a.nudge_ticks_remaining)?;
            w.write_u8(a.nudge_sign as u8)?;
            w.write_i32_le(a.radius_cm)?;
            w.write_i32_le(a.max_speed_cm_ps)?;
            w.write_i32_le(a.cruise_alt_cm)?;
            w.write_i16_le(a.turn_rate_cdeg_pt)?;
            w.write_i16_le(a.hull_yaw_cdeg)?;
            w.write_i16_le(a.roll_cdeg)?;
            w.write_u16_le(a.stuck_ticks)?;
            w.write_i32_le(a.pos_x_cm)?;
            w.write_i32_le(a.pos_y_cm)?;
            w.write_i32_le(a.pos_z_cm)?;
            w.write_i32_le(a.vel_x_cm_ps)?;
            w.write_i32_le(a.vel_y_cm_ps)?;
            w.write_i16_le(a.sub_x_rem)?;
            w.write_i16_le(a.sub_y_rem)?;
            w.write_i32_le(a.goal_x_cm)?;
            w.write_i32_le(a.goal_y_cm)?;
            w.write_u16_le(a.goal_tile.x)?;
            w.write_u16_le(a.goal_tile.y)?;
            w.write_i32_le(a.stuck_anchor_x_cm)?;
            w.write_i32_le(a.stuck_anchor_y_cm)?;
            i += 1;
        }
        Ok(())
    }

    pub fn read_snapshot(&mut self, r: &mut SnapshotReader<'_>) -> Result<(), SnapshotError> {
        let count = r.read_u32_le()?;
        if count > MAX_RVO_AGENTS {
            return Err(SnapshotError::InvalidData);
        }
        self.agents.clear();
        let mut prev_id: u32 = 0;
        let mut i: u32 = 0;
        while i < count {
            let entity_id = r.read_u32_le()?;
            if i > 0 && entity_id <= prev_id {
                return Err(SnapshotError::InvalidData);
            }
            prev_id = entity_id;
            let owner_slot = r.read_u8()?;
            let domain = NavDomain::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
            let locomotion =
                LocomotionMode::from_u8(r.read_u8()?).ok_or(SnapshotError::InvalidData)?;
            let clearance_tier = r.read_u8()?;
            let rvo_mass = r.read_u8()?;
            let has_move_goal = r.read_u8()?;
            let is_reversing = r.read_u8()?;
            let nudge_ticks_remaining = r.read_u8()?;
            let nudge_sign = r.read_u8()? as i8;
            let radius_cm = r.read_i32_le()?;
            let max_speed_cm_ps = r.read_i32_le()?;
            let cruise_alt_cm = r.read_i32_le()?;
            let turn_rate_cdeg_pt = r.read_i16_le()?;
            let hull_yaw_cdeg = r.read_i16_le()?;
            let roll_cdeg = r.read_i16_le()?;
            let stuck_ticks = r.read_u16_le()?;
            let pos_x_cm = r.read_i32_le()?;
            let pos_y_cm = r.read_i32_le()?;
            let pos_z_cm = r.read_i32_le()?;
            let vel_x_cm_ps = r.read_i32_le()?;
            let vel_y_cm_ps = r.read_i32_le()?;
            let sub_x_rem = r.read_i16_le()?;
            let sub_y_rem = r.read_i16_le()?;
            let goal_x_cm = r.read_i32_le()?;
            let goal_y_cm = r.read_i32_le()?;
            let goal_tx = r.read_u16_le()?;
            let goal_ty = r.read_u16_le()?;
            let stuck_anchor_x_cm = r.read_i32_le()?;
            let stuck_anchor_y_cm = r.read_i32_le()?;

            self.agents.push(RvoAgentState {
                entity_id,
                owner_slot,
                domain,
                locomotion,
                clearance_tier,
                rvo_mass,
                has_move_goal,
                is_reversing,
                nudge_ticks_remaining,
                nudge_sign,
                reserved: [0; 3],
                radius_cm,
                max_speed_cm_ps,
                cruise_alt_cm,
                turn_rate_cdeg_pt,
                hull_yaw_cdeg,
                roll_cdeg,
                stuck_ticks,
                pos_x_cm,
                pos_y_cm,
                pos_z_cm,
                vel_x_cm_ps,
                vel_y_cm_ps,
                sub_x_rem,
                sub_y_rem,
                goal_x_cm,
                goal_y_cm,
                goal_tile: TileCoord::new(goal_tx, goal_ty),
                stuck_anchor_x_cm,
                stuck_anchor_y_cm,
            });
            i += 1;
        }
        Ok(())
    }
}

fn integer_hypot_i32(vx: i32, vy: i32) -> i32 {
    let sq = ((vx as i64) * (vx as i64) + (vy as i64) * (vy as i64)) as u64;
    sq.isqrt() as i32
}

fn forward_vel_x(yaw_cdeg: i16, speed_cm_ps: i32) -> i32 {
    let s = Fixed64::from_raw((speed_cm_ps as i64) << 32);
    (cos_cdeg(yaw_cdeg as i32).mul(s).raw >> 32) as i32
}

fn forward_vel_y(yaw_cdeg: i16, speed_cm_ps: i32) -> i32 {
    let s = Fixed64::from_raw((speed_cm_ps as i64) << 32);
    (sin_cdeg(yaw_cdeg as i32).mul(s).raw >> 32) as i32
}
