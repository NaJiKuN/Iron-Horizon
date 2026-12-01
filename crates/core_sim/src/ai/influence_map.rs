use crate::combat::per_player_ghost_map::PerPlayerGhostMap;
use crate::combat::sensor_grid_4hz::{SensorGrid4Hz, SensorMask};
use crate::data::faction_registry::AltitudeBand;
use crate::pathfinding::terrain_grid::{TILE_SIZE_CM, TerrainGrid};
use crate::pathfinding::tile_packed::{NavDomain, PassabilityBits, TileResourceKind};
use crate::serialization::codec::DeterministicXxh64;
use crate::serialization::lz4_snapshot::{SnapshotError, SnapshotReader, SnapshotWriter};
use crate::world::entity::{EntityKind, EntityState, EntityStatusFlags, NEUTRAL_OWNER_SLOT};
use crate::world::sparse_set::{SnapshotSerialize, SparseSet};

pub const AI_CHUNK_SIDE_TILES: u16 = 16;
pub const MAX_AI_CHUNKS_X: u16 = 16;
pub const MAX_AI_CHUNKS_Y: u16 = 16;
pub const MAX_AI_CHUNKS: u32 = 256;

/// Chunk-resolution (`16x16` tiles, max `16x16 = 256` chunks for up to `256x256` maps)
/// pure-integer tactical & economic influence heatmaps (`0` heap allocations).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AiInfluenceMap {
    pub map_width: u16,
    pub map_height: u16,
    pub chunks_x: u16,
    pub chunks_y: u16,
    pub chunk_span_x: u16,
    pub chunk_span_y: u16,
    pub last_updated_tick: u32,
    pub has_navigable_water: bool,
    pub enemy_threat_ground: [i32; 256],
    pub friendly_strength_ground: [i32; 256],
    pub economic_value: [i32; 256],
    pub aa_coverage: [i32; 256],
    pub naval_dominance: [i32; 256],
    pub fog_frontier: [u16; 256],
    pub frontier_target_xy: [u32; 256],
    pub contested_hotspots: [i32; 256],
    scratch_smooth: [i32; 256],
}

impl Default for AiInfluenceMap {
    fn default() -> Self {
        Self::new(64, 64)
    }
}

impl AiInfluenceMap {
    pub fn new(map_width: u16, map_height: u16) -> Self {
        let w = map_width.max(16);
        let h = map_height.max(16);
        let span_x = if w <= 256 {
            AI_CHUNK_SIDE_TILES
        } else {
            w.div_ceil(MAX_AI_CHUNKS_X)
        };
        let span_y = if h <= 256 {
            AI_CHUNK_SIDE_TILES
        } else {
            h.div_ceil(MAX_AI_CHUNKS_Y)
        };
        let cx = w.div_ceil(span_x).clamp(1, MAX_AI_CHUNKS_X);
        let cy = h.div_ceil(span_y).clamp(1, MAX_AI_CHUNKS_Y);
        Self {
            map_width: w,
            map_height: h,
            chunks_x: cx,
            chunks_y: cy,
            chunk_span_x: span_x,
            chunk_span_y: span_y,
            last_updated_tick: 0,
            has_navigable_water: false,
            enemy_threat_ground: [0; 256],
            friendly_strength_ground: [0; 256],
            economic_value: [0; 256],
            aa_coverage: [0; 256],
            naval_dominance: [0; 256],
            fog_frontier: [0; 256],
            frontier_target_xy: [u32::MAX; 256],
            contested_hotspots: [0; 256],
            scratch_smooth: [0; 256],
        }
    }

    pub fn sync_dimensions_from_terrain(&mut self, terrain: &TerrainGrid) {
        let w = terrain.width().max(16);
        let h = terrain.height().max(16);
        if w != self.map_width || h != self.map_height {
            *self = Self::new(w, h);
        }
        let tiles = terrain.tiles();
        let len = tiles.len() as u32;
        let mut naval_tiles: u32 = 0;
        let mut i: u32 = 0;
        while i < len {
            if (tiles[i as usize].passability_mask() & PassabilityBits::NAVAL) != 0 {
                naval_tiles += 1;
                if naval_tiles >= 16 {
                    self.has_navigable_water = true;
                    return;
                }
            }
            i += 1;
        }
        self.has_navigable_water = false;
    }

    pub fn chunk_index(&self, cx: u16, cy: u16) -> u32 {
        (cy as u32) * (self.chunks_x as u32) + (cx as u32)
    }

    pub fn chunk_for_world_cm(&self, x_cm: i32, y_cm: i32) -> (u16, u16) {
        let tx = (x_cm.div_euclid(TILE_SIZE_CM)).clamp(0, (self.map_width as i32) - 1) as u16;
        let ty = (y_cm.div_euclid(TILE_SIZE_CM)).clamp(0, (self.map_height as i32) - 1) as u16;
        let cx = (tx / self.chunk_span_x.max(1)).min(self.chunks_x.saturating_sub(1));
        let cy = (ty / self.chunk_span_y.max(1)).min(self.chunks_y.saturating_sub(1));
        (cx, cy)
    }

    pub fn chunk_center_cm(&self, cx: u16, cy: u16) -> (i32, i32) {
        let start_x = (cx as i32) * (self.chunk_span_x as i32);
        let start_y = (cy as i32) * (self.chunk_span_y as i32);
        let end_x = (start_x + (self.chunk_span_x as i32)).min(self.map_width as i32);
        let end_y = (start_y + (self.chunk_span_y as i32)).min(self.map_height as i32);
        let mid_tx = (start_x + end_x) / 2;
        let mid_ty = (start_y + end_y) / 2;
        (
            mid_tx * TILE_SIZE_CM + TILE_SIZE_CM / 2,
            mid_ty * TILE_SIZE_CM + TILE_SIZE_CM / 2,
        )
    }

    /// Recomputes all influence heatmaps strictly using `player_slot`'s `SensorGrid4Hz` +
    /// `PerPlayerGhostMap` (`0` map-hack cheating, `0` heap allocations).
    #[allow(clippy::too_many_arguments)]
    pub fn update_from_world(
        &mut self,
        player_slot: u8,
        team_id: u8,
        current_tick: u32,
        terrain: &TerrainGrid,
        sensors: &SensorGrid4Hz,
        ghost_map: &PerPlayerGhostMap,
        entities: &SparseSet<EntityState>,
    ) {
        self.sync_dimensions_from_terrain(terrain);
        self.last_updated_tick = current_tick;

        let active_chunks = (self.chunks_x as u32) * (self.chunks_y as u32);
        let mut c: u32 = 0;
        while c < active_chunks {
            self.enemy_threat_ground[c as usize] = 0;
            self.friendly_strength_ground[c as usize] = 0;
            self.economic_value[c as usize] = 0;
            self.aa_coverage[c as usize] = 0;
            self.naval_dominance[c as usize] = 0;
            self.fog_frontier[c as usize] = 0;
            self.frontier_target_xy[c as usize] = u32::MAX;
            self.contested_hotspots[c as usize] = (self.contested_hotspots[c as usize] * 3) / 4;
            c += 1;
        }

        self.accumulate_terrain_and_fog_chunks(player_slot, terrain, sensors);
        self.accumulate_visible_entities(player_slot, team_id, sensors, entities);
        self.accumulate_ghost_structures(player_slot, ghost_map, sensors);

        Self::smooth_cardinal_layer(
            self.chunks_x,
            self.chunks_y,
            &mut self.enemy_threat_ground,
            &mut self.scratch_smooth,
        );
        Self::smooth_cardinal_layer(
            self.chunks_x,
            self.chunks_y,
            &mut self.aa_coverage,
            &mut self.scratch_smooth,
        );
    }

    fn accumulate_terrain_and_fog_chunks(
        &mut self,
        player_slot: u8,
        terrain: &TerrainGrid,
        sensors: &SensorGrid4Hz,
    ) {
        let mut cy: u16 = 0;
        while cy < self.chunks_y {
            let y0 = cy * self.chunk_span_y;
            let y1 = (y0 + self.chunk_span_y).min(self.map_height);
            let mut cx: u16 = 0;
            while cx < self.chunks_x {
                let x0 = cx * self.chunk_span_x;
                let x1 = (x0 + self.chunk_span_x).min(self.map_width);
                let cidx = self.chunk_index(cx, cy);

                let mut unexp_count: u16 = 0;
                let mut vis_count: u16 = 0;
                let mut exp_count: u16 = 0;
                let mut naval_tiles: i32 = 0;
                let mut res_score: i32 = 0;
                let mut unexp_target_xy: u32 = u32::MAX;
                let mut any_passable_xy: u32 = u32::MAX;

                // Sample step-2 inside chunk for fast <100us updates on 256x256
                let mut ty = y0;
                while ty < y1 {
                    let mut tx = x0;
                    while tx < x1 {
                        let mask = sensors.tile_mask(player_slot, tx, ty);
                        let tile = terrain.tile_at(tx, ty);
                        if terrain.is_tile_passable_for(tx, ty, NavDomain::Ground, 0) {
                            let packed_xy = (tx as u32) | ((ty as u32) << 16);
                            if any_passable_xy == u32::MAX {
                                any_passable_xy = packed_xy;
                            }
                            if (mask & (SensorMask::VISUAL | SensorMask::THERMAL)) != 0 {
                                vis_count = vis_count.saturating_add(1);
                            } else if (mask & SensorMask::EXPLORED) != 0 {
                                exp_count = exp_count.saturating_add(1);
                            } else {
                                unexp_count = unexp_count.saturating_add(1);
                                if unexp_target_xy == u32::MAX {
                                    unexp_target_xy = packed_xy;
                                }
                            }
                        }

                        if (tile.passability_mask() & PassabilityBits::NAVAL) != 0 {
                            naval_tiles += 4;
                        }
                        if (mask & (SensorMask::VISUAL | SensorMask::EXPLORED)) != 0 {
                            match tile.resource_kind() {
                                TileResourceKind::StandardOre => res_score += 20,
                                TileResourceKind::RichOre => res_score += 35,
                                TileResourceKind::TechStructure => res_score += 30,
                                TileResourceKind::None => {}
                            }
                        }
                        tx = tx.saturating_add(2);
                    }
                    ty = ty.saturating_add(2);
                }

                if any_passable_xy == u32::MAX {
                    self.fog_frontier[cidx as usize] = 0;
                    self.frontier_target_xy[cidx as usize] = u32::MAX;
                } else {
                    // Only count passable ground frontier so impassable cliffs/deep water never trap scouts.
                    let frontier_base = unexp_count.saturating_mul(4).saturating_add(exp_count / 4);
                    let boundary_bonus: u16 = if unexp_count > 0 && (vis_count > 0 || exp_count > 0)
                    {
                        96
                    } else {
                        0
                    };
                    self.fog_frontier[cidx as usize] = frontier_base.saturating_add(boundary_bonus);
                    self.frontier_target_xy[cidx as usize] = if unexp_target_xy != u32::MAX {
                        unexp_target_xy
                    } else {
                        any_passable_xy
                    };
                }
                self.naval_dominance[cidx as usize] = naval_tiles;
                self.economic_value[cidx as usize] = res_score;

                cx += 1;
            }
            cy += 1;
        }
    }

    fn accumulate_visible_entities(
        &mut self,
        player_slot: u8,
        team_id: u8,
        sensors: &SensorGrid4Hz,
        entities: &SparseSet<EntityState>,
    ) {
        let slice = entities.as_slice();
        let len = slice.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let e = &slice[i as usize];
            if e.hp_current <= 0
                || (e.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) != 0
            {
                i += 1;
                continue;
            }
            let (cx, cy) = self.chunk_for_world_cm(e.pos_x_cm, e.pos_y_cm);
            let cidx = self.chunk_index(cx, cy);

            if e.owner_slot == NEUTRAL_OWNER_SLOT {
                // Only add visible/explored neutral economic objects (no fog leak!)
                if sensors.is_entity_visible_visual_or_radar(player_slot, e.entity_id)
                    || e.kind == EntityKind::NeutralSupplyNode
                {
                    let tx = (e.pos_x_cm.div_euclid(TILE_SIZE_CM))
                        .clamp(0, (self.map_width as i32) - 1) as u16;
                    let ty = (e.pos_y_cm.div_euclid(TILE_SIZE_CM))
                        .clamp(0, (self.map_height as i32) - 1) as u16;
                    if (sensors.tile_mask(player_slot, tx, ty)
                        & (SensorMask::VISUAL | SensorMask::EXPLORED))
                        != 0
                    {
                        if e.kind == EntityKind::NeutralSupplyNode && e.remaining_supply_credits > 0
                        {
                            let val = if e.is_rich_supply_node { 90 } else { 55 };
                            self.economic_value[cidx as usize] =
                                self.economic_value[cidx as usize].saturating_add(val);
                        } else if e.kind == EntityKind::NeutralTechOilDerrick {
                            self.economic_value[cidx as usize] =
                                self.economic_value[cidx as usize].saturating_add(75);
                        }
                    }
                }
                i += 1;
                continue;
            }

            let is_friendly = e.owner_slot == player_slot || e.team_id == team_id;
            if is_friendly {
                let power = Self::entity_combat_weight(e);
                if e.domain == NavDomain::Naval {
                    self.naval_dominance[cidx as usize] =
                        self.naval_dominance[cidx as usize].saturating_add(power);
                } else {
                    self.friendly_strength_ground[cidx as usize] =
                        self.friendly_strength_ground[cidx as usize].saturating_add(power);
                }
                if e.hit_flash_ticks > 0 {
                    self.contested_hotspots[cidx as usize] =
                        self.contested_hotspots[cidx as usize].saturating_add(60);
                }
                i += 1;
                continue;
            }

            // Enemy entity: STRICT `SensorGrid4Hz` check (`0` map-hack cheating!)
            if !sensors.is_entity_visible_visual_or_radar(player_slot, e.entity_id) {
                i += 1;
                continue;
            }

            let threat = Self::entity_combat_weight(e);
            if e.domain == NavDomain::Naval {
                self.naval_dominance[cidx as usize] =
                    self.naval_dominance[cidx as usize].saturating_sub(threat);
            } else {
                self.enemy_threat_ground[cidx as usize] =
                    self.enemy_threat_ground[cidx as usize].saturating_add(threat);
            }

            if e.is_refinery || e.is_harvester || e.is_late_econ || e.is_hq_structure {
                self.economic_value[cidx as usize] =
                    self.economic_value[cidx as usize].saturating_add(85);
            }

            let aa_score = Self::entity_aa_weight(e);
            if aa_score > 0 {
                self.aa_coverage[cidx as usize] =
                    self.aa_coverage[cidx as usize].saturating_add(aa_score);
            }

            if e.hit_flash_ticks > 0 {
                self.contested_hotspots[cidx as usize] =
                    self.contested_hotspots[cidx as usize].saturating_add(50);
            }

            i += 1;
        }
    }

    fn accumulate_ghost_structures(
        &mut self,
        player_slot: u8,
        ghost_map: &PerPlayerGhostMap,
        sensors: &SensorGrid4Hz,
    ) {
        let ghosts = ghost_map.ghosts_for_player(player_slot);
        let len = ghosts.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let g = &ghosts[i as usize];
            if g.active {
                let tx = (g.pos_x_cm.div_euclid(TILE_SIZE_CM)).clamp(0, (self.map_width as i32) - 1)
                    as u16;
                let ty = (g.pos_y_cm.div_euclid(TILE_SIZE_CM))
                    .clamp(0, (self.map_height as i32) - 1) as u16;
                if (sensors.tile_mask(player_slot, tx, ty) & SensorMask::VISUAL) == 0 {
                    let (cx, cy) = self.chunk_for_world_cm(g.pos_x_cm, g.pos_y_cm);
                    let cidx = self.chunk_index(cx, cy);
                    self.enemy_threat_ground[cidx as usize] =
                        self.enemy_threat_ground[cidx as usize].saturating_add(35);
                    self.economic_value[cidx as usize] =
                        self.economic_value[cidx as usize].saturating_add(45);
                }
            }
            i += 1;
        }
    }

    fn entity_combat_weight(e: &EntityState) -> i32 {
        let base = if e.kind == EntityKind::Structure {
            if e.native_weapon_count > 0 {
                75
            } else if e.is_hq_structure || e.is_superweapon {
                55
            } else {
                25
            }
        } else if e.domain == NavDomain::Air {
            if e.altitude_band == AltitudeBand::HighAlt {
                60
            } else {
                50
            }
        } else {
            let cost_w = (e.base_cost_credits / 30).clamp(8, 120);
            if e.native_weapon_count > 0 {
                cost_w
            } else {
                cost_w / 4
            }
        };
        let hp_scale = ((e.hp_current.max(1) as i64) * 100) / (e.hp_max_effective.max(1) as i64);
        ((base as i64 * hp_scale.clamp(25, 100)) / 100) as i32
    }

    fn entity_aa_weight(e: &EntityState) -> i32 {
        let mut score: i32 = 0;
        let mut wi: u32 = 0;
        while wi < (e.native_weapon_count as u32) && wi < 2 {
            let w = &e.native_weapons[wi as usize];
            if w.active {
                if w.can_target_high_alt() {
                    score += 70;
                } else if w.can_target_low_alt() {
                    score += 35;
                }
            }
            wi += 1;
        }
        score
    }

    fn smooth_cardinal_layer(
        chunks_x: u16,
        chunks_y: u16,
        layer: &mut [i32; 256],
        scratch: &mut [i32; 256],
    ) {
        let total = (chunks_x as u32) * (chunks_y as u32);
        let mut i: u32 = 0;
        while i < total {
            scratch[i as usize] = layer[i as usize];
            i += 1;
        }
        let mut cy: u16 = 0;
        while cy < chunks_y {
            let mut cx: u16 = 0;
            while cx < chunks_x {
                let idx = (cy as u32) * (chunks_x as u32) + (cx as u32);
                let center = scratch[idx as usize];
                let mut nbr_sum: i32 = 0;
                if cx > 0 {
                    nbr_sum += scratch[(idx - 1) as usize];
                }
                if cx + 1 < chunks_x {
                    nbr_sum += scratch[(idx + 1) as usize];
                }
                if cy > 0 {
                    nbr_sum += scratch[(idx - (chunks_x as u32)) as usize];
                }
                if cy + 1 < chunks_y {
                    nbr_sum += scratch[(idx + (chunks_x as u32)) as usize];
                }
                layer[idx as usize] = center + (nbr_sum / 8);
                cx += 1;
            }
            cy += 1;
        }
    }

    /// Returns target `(wx_cm, wy_cm)` for a specific chunk index if it has passable frontier tiles.
    pub fn frontier_chunk_target_cm(&self, cidx: u16) -> Option<(i32, i32)> {
        if (cidx as u32) >= MAX_AI_CHUNKS {
            return None;
        }
        let packed = self.frontier_target_xy[cidx as usize];
        if packed == u32::MAX || self.fog_frontier[cidx as usize] == 0 {
            return None;
        }
        let tx = (packed & 0xFFFF) as i32;
        let ty = (packed >> 16) as i32;
        Some((
            tx * TILE_SIZE_CM + TILE_SIZE_CM / 2,
            ty * TILE_SIZE_CM + TILE_SIZE_CM / 2,
        ))
    }

    /// Selects the highest-priority unexplored / frontier chunk index & target reachable from `src_island_id`
    /// (`0` skips island filtering; `0` map-hack).
    pub fn best_reachable_frontier_chunk_with_idx(
        &self,
        home_x_cm: i32,
        home_y_cm: i32,
        terrain: &TerrainGrid,
        domain: NavDomain,
        src_island_id: u16,
    ) -> Option<(u16, i32, i32)> {
        self.best_frontier_chunk_internal(
            home_x_cm,
            home_y_cm,
            Some((terrain, domain, src_island_id)),
        )
    }

    /// Selects the highest-priority unexplored / frontier chunk index & target for outward scouting (`0` map-hack).
    pub fn best_frontier_chunk_with_idx(
        &self,
        home_x_cm: i32,
        home_y_cm: i32,
    ) -> Option<(u16, i32, i32)> {
        self.best_frontier_chunk_internal(home_x_cm, home_y_cm, None)
    }

    fn best_frontier_chunk_internal(
        &self,
        home_x_cm: i32,
        home_y_cm: i32,
        island_filter: Option<(&TerrainGrid, NavDomain, u16)>,
    ) -> Option<(u16, i32, i32)> {
        let mut best_score: i64 = 0;
        let mut best_coords: Option<(u16, i32, i32)> = None;
        let map_cx_cm = ((self.map_width as i32) * TILE_SIZE_CM) / 2;
        let map_cy_cm = ((self.map_height as i32) * TILE_SIZE_CM) / 2;
        let away_x = ((map_cx_cm - home_x_cm) / TILE_SIZE_CM) as i64;
        let away_y = ((map_cy_cm - home_y_cm) / TILE_SIZE_CM) as i64;

        let mut cy: u16 = 0;
        while cy < self.chunks_y {
            let mut cx: u16 = 0;
            while cx < self.chunks_x {
                let idx = self.chunk_index(cx, cy);
                let f = self.fog_frontier[idx as usize] as i64;
                let packed = self.frontier_target_xy[idx as usize];
                if f > 0 && packed != u32::MAX {
                    let tx = (packed & 0xFFFF) as u16;
                    let ty = (packed >> 16) as u16;
                    if let Some((terrain, domain, src_island_id)) = island_filter
                        && src_island_id != 0
                        && domain != NavDomain::Air
                        && terrain.domain_island_id(domain, tx, ty) != src_island_id
                    {
                        cx += 1;
                        continue;
                    }
                    let wx = (tx as i32) * TILE_SIZE_CM + TILE_SIZE_CM / 2;
                    let wy = (ty as i32) * TILE_SIZE_CM + TILE_SIZE_CM / 2;
                    let cdx = ((wx - map_cx_cm) / TILE_SIZE_CM) as i64;
                    let cdy = ((wy - map_cy_cm) / TILE_SIZE_CM) as i64;
                    let center_dist_tiles = ((cdx * cdx + cdy * cdy) as u64).isqrt() as i64;
                    let dx = ((wx - home_x_cm) / TILE_SIZE_CM) as i64;
                    let dy = ((wy - home_y_cm) / TILE_SIZE_CM) as i64;
                    let inward_bonus: i64 = if (dx * away_x + dy * away_y) > 0 {
                        200
                    } else {
                        -140
                    };
                    let center_bias = 220_i64.saturating_sub(center_dist_tiles * 2);
                    let score = if f >= 96 {
                        f * 4 + center_bias + inward_bonus
                    } else {
                        f * 4 + (center_bias / 2) + (inward_bonus / 2)
                    };
                    if score > best_score {
                        best_score = score;
                        best_coords = Some((idx as u16, wx, wy));
                    }
                }
                cx += 1;
            }
            cy += 1;
        }
        best_coords
    }

    /// Selects the highest-priority unexplored / frontier chunk center for scouting (`0` map-hack).
    pub fn best_frontier_chunk_cm(&self, home_x_cm: i32, home_y_cm: i32) -> Option<(i32, i32)> {
        self.best_frontier_chunk_with_idx(home_x_cm, home_y_cm)
            .map(|(_, wx, wy)| (wx, wy))
    }

    /// Selects the best visible/known offensive target chunk balancing threat & economic value.
    pub fn best_attack_chunk_cm(&self, home_x_cm: i32, home_y_cm: i32) -> Option<(i32, i32)> {
        let mut best_score: i64 = i64::MIN;
        let mut best_coords: Option<(i32, i32)> = None;
        let mut cy: u16 = 0;
        while cy < self.chunks_y {
            let mut cx: u16 = 0;
            while cx < self.chunks_x {
                let idx = self.chunk_index(cx, cy);
                let threat = self.enemy_threat_ground[idx as usize];
                let econ = self.economic_value[idx as usize];
                if threat > 0 {
                    let (wx, wy) = self.chunk_center_cm(cx, cy);
                    let dx = ((wx - home_x_cm) / TILE_SIZE_CM) as i64;
                    let dy = ((wy - home_y_cm) / TILE_SIZE_CM) as i64;
                    let dist_tiles = ((dx * dx + dy * dy) as u64).isqrt() as i64;
                    let score = (econ as i64) * 3 + (threat as i64) * 2 - dist_tiles * 2;
                    if score > best_score {
                        best_score = score;
                        best_coords = Some((wx, wy));
                    }
                }
                cx += 1;
            }
            cy += 1;
        }
        best_coords
    }

    /// Selects a lateral flank waypoint offset perpendicular to `(home -> target)` avoiding heavy frontal threat.
    pub fn best_flank_chunk_cm(
        &self,
        home_x_cm: i32,
        home_y_cm: i32,
        target_x_cm: i32,
        target_y_cm: i32,
        prefer_left: bool,
    ) -> Option<(i32, i32)> {
        let vx = (target_x_cm - home_x_cm) as i64;
        let vy = (target_y_cm - home_y_cm) as i64;
        if vx == 0 && vy == 0 {
            return None;
        }
        let mid_x = (home_x_cm as i64 + target_x_cm as i64) / 2;
        let mid_y = (home_y_cm as i64 + target_y_cm as i64) / 2;
        let perp_x = if prefer_left { -vy } else { vy } / 3;
        let perp_y = if prefer_left { vx } else { -vx } / 3;
        let flank_x = (mid_x + perp_x).clamp(
            TILE_SIZE_CM as i64,
            ((self.map_width as i64) - 2) * (TILE_SIZE_CM as i64),
        ) as i32;
        let flank_y = (mid_y + perp_y).clamp(
            TILE_SIZE_CM as i64,
            ((self.map_height as i64) - 2) * (TILE_SIZE_CM as i64),
        ) as i32;
        let (fcx, fcy) = self.chunk_for_world_cm(flank_x, flank_y);
        Some(self.chunk_center_cm(fcx, fcy))
    }

    pub fn aa_coverage_at_world_cm(&self, x_cm: i32, y_cm: i32) -> i32 {
        let (cx, cy) = self.chunk_for_world_cm(x_cm, y_cm);
        let idx = self.chunk_index(cx, cy);
        self.aa_coverage[idx as usize]
    }

    pub fn hash_into(&self, h: &mut DeterministicXxh64) {
        h.write_u16_le(self.map_width);
        h.write_u16_le(self.map_height);
        h.write_u16_le(self.chunks_x);
        h.write_u16_le(self.chunks_y);
        h.write_u32_le(self.last_updated_tick);
        h.write_u8(u8::from(self.has_navigable_water));
        let active = (self.chunks_x as u32) * (self.chunks_y as u32);
        let mut i: u32 = 0;
        while i < active && i < MAX_AI_CHUNKS {
            h.write_i32_le(self.enemy_threat_ground[i as usize]);
            h.write_i32_le(self.friendly_strength_ground[i as usize]);
            h.write_i32_le(self.economic_value[i as usize]);
            h.write_i32_le(self.aa_coverage[i as usize]);
            h.write_i32_le(self.naval_dominance[i as usize]);
            h.write_u16_le(self.fog_frontier[i as usize]);
            h.write_u32_le(self.frontier_target_xy[i as usize]);
            h.write_i32_le(self.contested_hotspots[i as usize]);
            i += 1;
        }
    }

    pub fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        w.write_u16_le(self.map_width)?;
        w.write_u16_le(self.map_height)?;
        w.write_u16_le(self.chunks_x)?;
        w.write_u16_le(self.chunks_y)?;
        w.write_u16_le(self.chunk_span_x)?;
        w.write_u16_le(self.chunk_span_y)?;
        w.write_u32_le(self.last_updated_tick)?;
        w.write_bool(self.has_navigable_water)?;
        let active = (self.chunks_x as u32) * (self.chunks_y as u32);
        let mut i: u32 = 0;
        while i < active && i < MAX_AI_CHUNKS {
            w.write_i32_le(self.enemy_threat_ground[i as usize])?;
            w.write_i32_le(self.friendly_strength_ground[i as usize])?;
            w.write_i32_le(self.economic_value[i as usize])?;
            w.write_i32_le(self.aa_coverage[i as usize])?;
            w.write_i32_le(self.naval_dominance[i as usize])?;
            w.write_u16_le(self.fog_frontier[i as usize])?;
            w.write_u32_le(self.frontier_target_xy[i as usize])?;
            w.write_i32_le(self.contested_hotspots[i as usize])?;
            i += 1;
        }
        Ok(())
    }

    pub fn read_from_snapshot(&mut self, r: &mut SnapshotReader<'_>) -> Result<(), SnapshotError> {
        self.map_width = r.read_u16_le()?;
        self.map_height = r.read_u16_le()?;
        self.chunks_x = r.read_u16_le()?;
        self.chunks_y = r.read_u16_le()?;
        self.chunk_span_x = r.read_u16_le()?;
        self.chunk_span_y = r.read_u16_le()?;
        self.last_updated_tick = r.read_u32_le()?;
        self.has_navigable_water = r.read_bool()?;
        if self.chunks_x > MAX_AI_CHUNKS_X || self.chunks_y > MAX_AI_CHUNKS_Y {
            return Err(SnapshotError::InvalidData);
        }
        self.enemy_threat_ground = [0; 256];
        self.friendly_strength_ground = [0; 256];
        self.economic_value = [0; 256];
        self.aa_coverage = [0; 256];
        self.naval_dominance = [0; 256];
        self.fog_frontier = [0; 256];
        self.frontier_target_xy = [u32::MAX; 256];
        self.contested_hotspots = [0; 256];

        let active = (self.chunks_x as u32) * (self.chunks_y as u32);
        let mut i: u32 = 0;
        while i < active && i < MAX_AI_CHUNKS {
            self.enemy_threat_ground[i as usize] = r.read_i32_le()?;
            self.friendly_strength_ground[i as usize] = r.read_i32_le()?;
            self.economic_value[i as usize] = r.read_i32_le()?;
            self.aa_coverage[i as usize] = r.read_i32_le()?;
            self.naval_dominance[i as usize] = r.read_i32_le()?;
            self.fog_frontier[i as usize] = r.read_u16_le()?;
            self.frontier_target_xy[i as usize] = r.read_u32_le()?;
            self.contested_hotspots[i as usize] = r.read_i32_le()?;
            i += 1;
        }
        Ok(())
    }
}

impl SnapshotSerialize for AiInfluenceMap {
    fn write_to_snapshot(&self, w: &mut SnapshotWriter<'_>) -> Result<(), SnapshotError> {
        AiInfluenceMap::write_to_snapshot(self, w)
    }

    fn read_from_snapshot(r: &mut SnapshotReader<'_>) -> Result<Self, SnapshotError> {
        let mut out = Self::default();
        AiInfluenceMap::read_from_snapshot(&mut out, r)?;
        Ok(out)
    }
}

trait WeaponAltHelper {
    fn can_target_low_alt(&self) -> bool;
    fn can_target_high_alt(&self) -> bool;
}

impl WeaponAltHelper for crate::world::entity::NativeWeaponSlot {
    fn can_target_low_alt(&self) -> bool {
        (self.flags & crate::world::entity::WeaponSlotFlags::CAN_TARGET_LOW_ALT) != 0
    }
    fn can_target_high_alt(&self) -> bool {
        (self.flags & crate::world::entity::WeaponSlotFlags::CAN_TARGET_HIGH_ALT) != 0
    }
}
