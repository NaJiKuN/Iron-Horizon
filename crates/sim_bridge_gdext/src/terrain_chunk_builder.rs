use core_sim::{
    BridgeAxis, BridgeSpanRecord, CHUNK_SIDE_TILES, CardinalDir, DamBreachState, ELEVATION_STEP_CM,
    PassabilityBits, SimulationWorld, TILE_SIZE_CM, TileCoverKind, TilePacked4B, TileResourceKind,
    TileSlopeKind,
};
use godot::classes::mesh::{ArrayType, PrimitiveType};
use godot::classes::{ArrayMesh, Material, MeshInstance3D, Node3D};
use godot::prelude::*;

use crate::coords_and_picking::SQRT_6_DIV_3;

pub const TILE_WORLD_M: f32 = (TILE_SIZE_CM as f32) * 0.01; // 3.0m
pub const ELEVATION_TIER_GODOT_Y_M: f32 = (ELEVATION_STEP_CM as f32) * 0.01 * SQRT_6_DIV_3; // ~2.44949m = exact 24px!
/// Number of `16x16` sim chunks grouped per axis into one rendered `MeshInstance3D` (`2x2` = `32x32` tiles = `96m x 96m`),
/// cutting max strategic-zoom terrain/water draw calls by ~4x while keeping `16x16` dirty-chunk granularity.
pub const VISUAL_CHUNK_GROUP_SIDE: u16 = 2;

/// Pure-Rust deterministic 3D geometry buffers for one `16x16` terrain chunk (`SPEC.md` §3.2).
#[derive(Clone, Debug, Default)]
pub struct BuiltChunkGeometry {
    pub chunk_x: u16,
    pub chunk_y: u16,
    pub terrain_positions: Vec<Vector3>,
    pub terrain_normals: Vec<Vector3>,
    pub terrain_uvs: Vec<Vector2>,
    /// `RGBA`: `R = biome_id_norm (0..7)/7`, `G = feature_tag (0=base, 0.25=ramp, 0.5=rubble, 0.75=ore, 1.0=bridge)`,
    /// `B = intact_or_variant`, `A = vertex_ao`.
    pub terrain_colors: Vec<Color>,
    pub terrain_indices: Vec<i32>,

    pub water_positions: Vec<Vector3>,
    pub water_normals: Vec<Vector3>,
    pub water_uvs: Vec<Vector2>,
    /// `RGBA`: `R = depth_class (0.5=shallow, 1.0=deep/flood)`, `G = flood_wave_norm`, `B = foam`, `A = alpha`.
    pub water_colors: Vec<Color>,
    pub water_indices: Vec<i32>,
}

#[inline]
pub fn tier_to_godot_y_m(tier: u8) -> f32 {
    (tier.min(3) as f32) * ELEVATION_TIER_GODOT_Y_M
}

fn tile_corner_heights_m(tile: TilePacked4B) -> [f32; 4] {
    // Corners in (X_east, Z_south): [NW(0,0), NE(1,0), SW(0,1), SE(1,1)]
    let base_y = tier_to_godot_y_m(tile.base_elevation());
    if tile.slope_kind() != TileSlopeKind::Ramp {
        return [base_y; 4];
    }
    let top_y = tier_to_godot_y_m((tile.base_elevation() + 1).min(3));
    match tile.ramp_climb_dir() {
        CardinalDir::North => [top_y, top_y, base_y, base_y], // climbs toward -Y (North)
        CardinalDir::East => [base_y, top_y, base_y, top_y],  // climbs toward +X (East)
        CardinalDir::South => [base_y, base_y, top_y, top_y], // climbs toward +Y (South)
        CardinalDir::West => [top_y, base_y, top_y, base_y],  // climbs toward -X (West)
    }
}

#[allow(clippy::too_many_arguments)]
fn push_quad(
    positions: &mut Vec<Vector3>,
    normals: &mut Vec<Vector3>,
    uvs: &mut Vec<Vector2>,
    colors: &mut Vec<Color>,
    indices: &mut Vec<i32>,
    v: [Vector3; 4], // [NW, NE, SW, SE]
    uv: [Vector2; 4],
    col: [Color; 4],
) {
    let base = positions.len() as i32;
    let e1 = v[2] - v[0];
    let e2 = v[1] - v[0];
    let n = e1.cross(e2).normalized_or_zero();
    let normal = if n.length_squared() > 0.01 {
        n
    } else {
        Vector3::new(0.0, 1.0, 0.0)
    };

    for i in 0..4 {
        positions.push(v[i]);
        normals.push(normal);
        uvs.push(uv[i]);
        colors.push(col[i]);
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base + 1, base + 3, base + 2]);
}

/// Builds deterministic low-poly 3D terrain, stepped cliffs, oriented ramps, dual-layer bridges,
/// and rising Flood Basin water geometry for chunk `(chunk_x, chunk_y)` directly from `TilePacked4B`.
pub fn build_chunk_geometry_pure(
    tiles: &[TilePacked4B],
    map_width: u16,
    map_height: u16,
    bridges: &[BridgeSpanRecord],
    dams: &[DamBreachState],
    chunk_x: u16,
    chunk_y: u16,
) -> BuiltChunkGeometry {
    let mut out = BuiltChunkGeometry {
        chunk_x,
        chunk_y,
        ..Default::default()
    };

    let side = CHUNK_SIDE_TILES;
    let start_tx = chunk_x.saturating_mul(side);
    let start_ty = chunk_y.saturating_mul(side);
    let end_tx = (start_tx + side).min(map_width);
    let end_ty = (start_ty + side).min(map_height);

    let any_dam_breached = dams.iter().any(|d| d.is_breached != 0);

    let tile_at = |tx: i32, ty: i32| -> Option<TilePacked4B> {
        if tx < 0 || ty < 0 || tx >= (map_width as i32) || ty >= (map_height as i32) {
            return None;
        }
        let idx = (ty as usize) * (map_width as usize) + (tx as usize);
        tiles.get(idx).copied()
    };

    for ty in start_ty..end_ty {
        for tx in start_tx..end_tx {
            let Some(tile) = tile_at(tx as i32, ty as i32) else {
                continue;
            };
            let x0 = (tx as f32) * TILE_WORLD_M;
            let x1 = x0 + TILE_WORLD_M;
            let z0 = (ty as f32) * TILE_WORLD_M;
            let z1 = z0 + TILE_WORLD_M;

            let corners_y = tile_corner_heights_m(tile);
            let biome_norm = (tile.biome_splat() as f32) / 7.0;
            let feature_g = match (tile.slope_kind(), tile.cover_kind(), tile.resource_kind()) {
                (TileSlopeKind::Ramp, _, _) => 0.25,
                (_, TileCoverKind::Rubble, _) => 0.50,
                (_, _, TileResourceKind::StandardOre) => 0.72,
                (_, _, TileResourceKind::RichOre) => 0.85,
                _ => 0.0,
            };
            let var_b = (tile.orient_or_var_bits() as f32) / 7.0;
            let top_col = Color::from_rgba(biome_norm, feature_g, var_b, 1.0);

            let uv_tile = [
                Vector2::new(tx as f32, ty as f32),
                Vector2::new((tx + 1) as f32, ty as f32),
                Vector2::new(tx as f32, (ty + 1) as f32),
                Vector2::new((tx + 1) as f32, (ty + 1) as f32),
            ];

            // 1. Base terrain / seabed / ramp top quad
            push_quad(
                &mut out.terrain_positions,
                &mut out.terrain_normals,
                &mut out.terrain_uvs,
                &mut out.terrain_colors,
                &mut out.terrain_indices,
                [
                    Vector3::new(x0, corners_y[0], z0),
                    Vector3::new(x1, corners_y[1], z0),
                    Vector3::new(x0, corners_y[2], z1),
                    Vector3::new(x1, corners_y[3], z1),
                ],
                uv_tile,
                [top_col; 4],
            );

            // 2. Stepped vertical cliff skirts along all 4 cardinal borders where this tile rises above neighbor
            let cliff_col_top = Color::from_rgba(biome_norm, 0.12, var_b, 0.82);
            let cliff_col_bot = Color::from_rgba(biome_norm, 0.12, var_b, 0.52);

            // South edge (+Z)
            if let Some(south) = tile_at(tx as i32, (ty as i32) + 1) {
                let s_corners = tile_corner_heights_m(south);
                if corners_y[2] > s_corners[0] + 0.01 || corners_y[3] > s_corners[1] + 0.01 {
                    push_quad(
                        &mut out.terrain_positions,
                        &mut out.terrain_normals,
                        &mut out.terrain_uvs,
                        &mut out.terrain_colors,
                        &mut out.terrain_indices,
                        [
                            Vector3::new(x0, corners_y[2], z1),
                            Vector3::new(x1, corners_y[3], z1),
                            Vector3::new(x0, s_corners[0], z1),
                            Vector3::new(x1, s_corners[1], z1),
                        ],
                        [
                            Vector2::new(0.0, 0.0),
                            Vector2::new(1.0, 0.0),
                            Vector2::new(0.0, 1.0),
                            Vector2::new(1.0, 1.0),
                        ],
                        [cliff_col_top, cliff_col_top, cliff_col_bot, cliff_col_bot],
                    );
                }
            }
            // East edge (+X)
            if let Some(east) = tile_at((tx as i32) + 1, ty as i32) {
                let e_corners = tile_corner_heights_m(east);
                if corners_y[1] > e_corners[0] + 0.01 || corners_y[3] > e_corners[2] + 0.01 {
                    push_quad(
                        &mut out.terrain_positions,
                        &mut out.terrain_normals,
                        &mut out.terrain_uvs,
                        &mut out.terrain_colors,
                        &mut out.terrain_indices,
                        [
                            Vector3::new(x1, corners_y[3], z1),
                            Vector3::new(x1, corners_y[1], z0),
                            Vector3::new(x1, e_corners[2], z1),
                            Vector3::new(x1, e_corners[0], z0),
                        ],
                        [
                            Vector2::new(0.0, 0.0),
                            Vector2::new(1.0, 0.0),
                            Vector2::new(0.0, 1.0),
                            Vector2::new(1.0, 1.0),
                        ],
                        [cliff_col_top, cliff_col_top, cliff_col_bot, cliff_col_bot],
                    );
                }
            }
            // North edge (-Z)
            if let Some(north) = tile_at(tx as i32, (ty as i32) - 1) {
                let n_corners = tile_corner_heights_m(north);
                if corners_y[0] > n_corners[2] + 0.01 || corners_y[1] > n_corners[3] + 0.01 {
                    push_quad(
                        &mut out.terrain_positions,
                        &mut out.terrain_normals,
                        &mut out.terrain_uvs,
                        &mut out.terrain_colors,
                        &mut out.terrain_indices,
                        [
                            Vector3::new(x1, corners_y[1], z0),
                            Vector3::new(x0, corners_y[0], z0),
                            Vector3::new(x1, n_corners[3], z0),
                            Vector3::new(x0, n_corners[2], z0),
                        ],
                        [
                            Vector2::new(0.0, 0.0),
                            Vector2::new(1.0, 0.0),
                            Vector2::new(0.0, 1.0),
                            Vector2::new(1.0, 1.0),
                        ],
                        [cliff_col_top, cliff_col_top, cliff_col_bot, cliff_col_bot],
                    );
                }
            }
            // West edge (-X)
            if let Some(west) = tile_at((tx as i32) - 1, ty as i32) {
                let w_corners = tile_corner_heights_m(west);
                if corners_y[0] > w_corners[1] + 0.01 || corners_y[2] > w_corners[3] + 0.01 {
                    push_quad(
                        &mut out.terrain_positions,
                        &mut out.terrain_normals,
                        &mut out.terrain_uvs,
                        &mut out.terrain_colors,
                        &mut out.terrain_indices,
                        [
                            Vector3::new(x0, corners_y[0], z0),
                            Vector3::new(x0, corners_y[2], z1),
                            Vector3::new(x0, w_corners[1], z0),
                            Vector3::new(x0, w_corners[3], z1),
                        ],
                        [
                            Vector2::new(0.0, 0.0),
                            Vector2::new(1.0, 0.0),
                            Vector2::new(0.0, 1.0),
                            Vector2::new(1.0, 1.0),
                        ],
                        [cliff_col_top, cliff_col_top, cliff_col_bot, cliff_col_bot],
                    );
                }
            }

            // 3. Dual-layer Bridge Deck geometry (`BridgeSpanRecord[16]`)
            if tile.has_bridge() {
                let bridge_id = tile.bridge_or_struct_id() as usize;
                let bridge_rec = bridges.get(bridge_id).copied();
                let intact = bridge_rec
                    .filter(|b| b.is_configured())
                    .map(|b| b.is_intact())
                    .unwrap_or_else(|| tile.is_intact());
                let deck_tier = bridge_rec
                    .filter(|b| b.is_configured())
                    .map(|b| b.deck_elevation)
                    .unwrap_or_else(|| tile.deck_elevation_or_clearance_hint().max(1));
                let axis = bridge_rec
                    .filter(|b| b.is_configured())
                    .map(|b| b.axis())
                    .unwrap_or_else(|| tile.bridge_axis());

                let deck_y = tier_to_godot_y_m(deck_tier);
                if intact {
                    let bridge_col = Color::from_rgba(biome_norm, 1.0, 1.0, 0.96);
                    push_quad(
                        &mut out.terrain_positions,
                        &mut out.terrain_normals,
                        &mut out.terrain_uvs,
                        &mut out.terrain_colors,
                        &mut out.terrain_indices,
                        [
                            Vector3::new(x0, deck_y, z0),
                            Vector3::new(x1, deck_y, z0),
                            Vector3::new(x0, deck_y, z1),
                            Vector3::new(x1, deck_y, z1),
                        ],
                        uv_tile,
                        [bridge_col; 4],
                    );
                } else {
                    // Destroyed bridge abutment stub (30% broken span at edges so naval ships pass cleanly underneath)
                    let broken_col = Color::from_rgba(biome_norm, 1.0, 0.0, 0.65);
                    let stub = TILE_WORLD_M * 0.25;
                    let (sx0, sx1, sz0, sz1) = match axis {
                        BridgeAxis::NorthSouth => (x0, x1, z0, z0 + stub),
                        BridgeAxis::EastWest => (x0, x0 + stub, z0, z1),
                    };
                    push_quad(
                        &mut out.terrain_positions,
                        &mut out.terrain_normals,
                        &mut out.terrain_uvs,
                        &mut out.terrain_colors,
                        &mut out.terrain_indices,
                        [
                            Vector3::new(sx0, deck_y - 0.15, sz0),
                            Vector3::new(sx1, deck_y - 0.15, sz0),
                            Vector3::new(sx0, deck_y - 0.15, sz1),
                            Vector3::new(sx1, deck_y - 0.15, sz1),
                        ],
                        uv_tile,
                        [broken_col; 4],
                    );
                }
            }

            // 4. Naval / Shallow Amphibious / Dynamic Dam Flood Basin Water Surface
            let pass = tile.passability_mask();
            let is_naval = (pass & PassabilityBits::NAVAL) != 0;
            let is_shallow_water =
                (pass & PassabilityBits::AMPHIBIOUS) != 0 && (pass & PassabilityBits::GROUND) == 0;
            let is_active_flood = tile.is_flooded()
                || (tile.is_flood_basin()
                    && any_dam_breached
                    && tile.visual_wave_step_clamped() > 0);

            if is_naval || is_shallow_water || is_active_flood {
                let wave_step = tile.visual_wave_step_clamped();
                let water_y = if is_active_flood {
                    let rise = (wave_step as f32 / 15.0).clamp(0.15, 1.0) * 0.68;
                    tier_to_godot_y_m(tile.base_elevation()) + rise
                } else {
                    tier_to_godot_y_m(tile.base_elevation()) + 0.38
                };
                let depth_r = if is_naval || is_active_flood {
                    1.0
                } else {
                    0.5
                };
                let wave_g = if is_active_flood {
                    0.5 + 0.5 * ((wave_step as f32) / 15.0)
                } else {
                    0.0
                };
                let foam_b = if is_active_flood || is_shallow_water {
                    0.85
                } else {
                    0.20
                };
                let water_col = Color::from_rgba(depth_r, wave_g, foam_b, 0.86);

                push_quad(
                    &mut out.water_positions,
                    &mut out.water_normals,
                    &mut out.water_uvs,
                    &mut out.water_colors,
                    &mut out.water_indices,
                    [
                        Vector3::new(x0, water_y, z0),
                        Vector3::new(x1, water_y, z0),
                        Vector3::new(x0, water_y, z1),
                        Vector3::new(x1, water_y, z1),
                    ],
                    uv_tile,
                    [water_col; 4],
                );
            }
        }
    }

    out
}

/// Batches up to `VISUAL_CHUNK_GROUP_SIDE x VISUAL_CHUNK_GROUP_SIDE` (`2x2` = `32x32` tiles) sim chunks
/// into one combined `BuiltChunkGeometry` with shifted vertex indices.
#[allow(clippy::too_many_arguments)]
pub fn build_visual_chunk_group_geometry(
    tiles: &[TilePacked4B],
    map_width: u16,
    map_height: u16,
    bridges: &[BridgeSpanRecord],
    dams: &[DamBreachState],
    sim_chunks_x: u16,
    sim_chunks_y: u16,
    vis_x: u16,
    vis_y: u16,
) -> BuiltChunkGeometry {
    let mut combined = BuiltChunkGeometry {
        chunk_x: vis_x,
        chunk_y: vis_y,
        ..Default::default()
    };
    let start_cx = vis_x.saturating_mul(VISUAL_CHUNK_GROUP_SIDE);
    let start_cy = vis_y.saturating_mul(VISUAL_CHUNK_GROUP_SIDE);
    let end_cx = (start_cx + VISUAL_CHUNK_GROUP_SIDE).min(sim_chunks_x);
    let end_cy = (start_cy + VISUAL_CHUNK_GROUP_SIDE).min(sim_chunks_y);

    for cy in start_cy..end_cy {
        for cx in start_cx..end_cx {
            let sub =
                build_chunk_geometry_pure(tiles, map_width, map_height, bridges, dams, cx, cy);
            if !sub.terrain_positions.is_empty() {
                let base = combined.terrain_positions.len() as i32;
                combined
                    .terrain_positions
                    .extend_from_slice(&sub.terrain_positions);
                combined
                    .terrain_normals
                    .extend_from_slice(&sub.terrain_normals);
                combined.terrain_uvs.extend_from_slice(&sub.terrain_uvs);
                combined
                    .terrain_colors
                    .extend_from_slice(&sub.terrain_colors);
                combined
                    .terrain_indices
                    .extend(sub.terrain_indices.iter().map(|&idx| base + idx));
            }
            if !sub.water_positions.is_empty() {
                let base = combined.water_positions.len() as i32;
                combined
                    .water_positions
                    .extend_from_slice(&sub.water_positions);
                combined.water_normals.extend_from_slice(&sub.water_normals);
                combined.water_uvs.extend_from_slice(&sub.water_uvs);
                combined.water_colors.extend_from_slice(&sub.water_colors);
                combined
                    .water_indices
                    .extend(sub.water_indices.iter().map(|&idx| base + idx));
            }
        }
    }
    combined
}

fn upload_surface_to_array_mesh(
    positions: &[Vector3],
    normals: &[Vector3],
    uvs: &[Vector2],
    colors: &[Color],
    indices: &[i32],
) -> Option<Gd<ArrayMesh>> {
    if positions.is_empty() || indices.is_empty() {
        return None;
    }
    let mut mesh = ArrayMesh::new_gd();
    let p_arr = PackedVector3Array::from(positions);
    let n_arr = PackedVector3Array::from(normals);
    let uv_arr = PackedVector2Array::from(uvs);
    let c_arr = PackedColorArray::from(colors);
    let idx_arr = PackedInt32Array::from(indices);

    let mut arrays = VarArray::new();
    arrays.resize(
        ArrayType::MAX.ord() as usize,
        &godot::builtin::Variant::nil(),
    );
    arrays.set(ArrayType::VERTEX.ord() as usize, &p_arr.to_variant());
    arrays.set(ArrayType::NORMAL.ord() as usize, &n_arr.to_variant());
    arrays.set(ArrayType::TEX_UV.ord() as usize, &uv_arr.to_variant());
    arrays.set(ArrayType::COLOR.ord() as usize, &c_arr.to_variant());
    arrays.set(ArrayType::INDEX.ord() as usize, &idx_arr.to_variant());

    mesh.add_surface_from_arrays(PrimitiveType::TRIANGLES, &arrays);
    Some(mesh)
}

struct ChunkSceneNodes {
    chunk_x: u16,
    chunk_y: u16,
    terrain_node: Gd<MeshInstance3D>,
    water_node: Gd<MeshInstance3D>,
}

/// Manages `32x32`-tile visual chunk `MeshInstance3D` nodes (`2x2` `16x16` sim chunks each)
/// and incremental dirty-chunk rebuilds via `copy_dirty_chunks`.
pub struct TerrainChunkManager {
    chunks_x: u16,
    chunks_y: u16,
    vis_chunks_x: u16,
    vis_chunks_y: u16,
    last_synced_tick: u32,
    dirty_scratch: Vec<u32>,
    vis_dirty_flags: Vec<bool>,
    chunks: Vec<ChunkSceneNodes>,
    terrain_material: Option<Gd<Material>>,
    water_material: Option<Gd<Material>>,
}

impl TerrainChunkManager {
    pub fn new() -> Self {
        Self {
            chunks_x: 0,
            chunks_y: 0,
            vis_chunks_x: 0,
            vis_chunks_y: 0,
            last_synced_tick: 0,
            dirty_scratch: vec![0_u32; 512],
            vis_dirty_flags: Vec::new(),
            chunks: Vec::new(),
            terrain_material: None,
            water_material: None,
        }
    }

    pub fn set_materials(
        &mut self,
        terrain_mat: Option<Gd<Material>>,
        water_mat: Option<Gd<Material>>,
    ) {
        self.terrain_material = terrain_mat;
        self.water_material = water_mat;
        for c in &mut self.chunks {
            if let Some(tm) = &self.terrain_material {
                c.terrain_node.set_material_override(tm);
            }
            if let Some(wm) = &self.water_material {
                c.water_node.set_material_override(wm);
            }
        }
    }

    pub fn initialize_all_chunks(&mut self, world: &dyn SimulationWorld, mut parent: Gd<Node3D>) {
        self.teardown_chunks_only();

        let map_w = world.map_width();
        let map_h = world.map_height();
        let side = CHUNK_SIDE_TILES;
        self.chunks_x = map_w.div_ceil(side);
        self.chunks_y = map_h.div_ceil(side);
        self.vis_chunks_x = self.chunks_x.div_ceil(VISUAL_CHUNK_GROUP_SIDE);
        self.vis_chunks_y = self.chunks_y.div_ceil(VISUAL_CHUNK_GROUP_SIDE);

        let total_sim = (self.chunks_x as usize) * (self.chunks_y as usize);
        if self.dirty_scratch.len() < total_sim {
            self.dirty_scratch.resize(total_sim, 0);
        }
        let total_vis = (self.vis_chunks_x as usize) * (self.vis_chunks_y as usize);
        self.vis_dirty_flags.resize(total_vis, false);
        self.vis_dirty_flags.fill(false);

        let tiles = world.terrain_tiles();
        let bridges = world.bridge_spans();
        let dams = world.dam_breach_states();

        for vy in 0..self.vis_chunks_y {
            for vx in 0..self.vis_chunks_x {
                let mut t_node = MeshInstance3D::new_alloc();
                t_node.set_name(&format!("terrain_vis_chunk_{vx}_{vy}"));
                if let Some(tm) = &self.terrain_material {
                    t_node.set_material_override(tm);
                }

                let mut w_node = MeshInstance3D::new_alloc();
                w_node.set_name(&format!("water_vis_chunk_{vx}_{vy}"));
                if let Some(wm) = &self.water_material {
                    w_node.set_material_override(wm);
                }

                let built = build_visual_chunk_group_geometry(
                    tiles,
                    map_w,
                    map_h,
                    bridges,
                    dams,
                    self.chunks_x,
                    self.chunks_y,
                    vx,
                    vy,
                );
                if let Some(t_mesh) = upload_surface_to_array_mesh(
                    &built.terrain_positions,
                    &built.terrain_normals,
                    &built.terrain_uvs,
                    &built.terrain_colors,
                    &built.terrain_indices,
                ) {
                    t_node.set_mesh(&t_mesh);
                }
                if let Some(w_mesh) = upload_surface_to_array_mesh(
                    &built.water_positions,
                    &built.water_normals,
                    &built.water_uvs,
                    &built.water_colors,
                    &built.water_indices,
                ) {
                    w_node.set_mesh(&w_mesh);
                    w_node.set_visible(true);
                } else {
                    w_node.set_visible(false);
                }

                parent.add_child(&t_node);
                parent.add_child(&w_node);

                self.chunks.push(ChunkSceneNodes {
                    chunk_x: vx,
                    chunk_y: vy,
                    terrain_node: t_node,
                    water_node: w_node,
                });
            }
        }

        self.last_synced_tick = world.current_tick();
    }

    /// Incrementally rebuilds only visual `2x2` groups owning dirty `16x16` chunks reported by `copy_dirty_chunks`.
    pub fn sync_dirty_chunks(&mut self, world: &dyn SimulationWorld) -> u32 {
        if self.chunks.is_empty() {
            return 0;
        }
        let dirty_count = world.copy_dirty_chunks(&mut self.dirty_scratch, self.last_synced_tick);
        self.last_synced_tick = world.current_tick();
        if dirty_count == 0 {
            return 0;
        }

        self.vis_dirty_flags.fill(false);
        for i in 0..(dirty_count as usize).min(self.dirty_scratch.len()) {
            let packed = self.dirty_scratch[i];
            let cx = (packed & 0xFFFF) as u16;
            let cy = ((packed >> 16) & 0xFFFF) as u16;
            if cx >= self.chunks_x || cy >= self.chunks_y {
                continue;
            }
            let vx = cx / VISUAL_CHUNK_GROUP_SIDE;
            let vy = cy / VISUAL_CHUNK_GROUP_SIDE;
            let v_idx = (vy as usize) * (self.vis_chunks_x as usize) + (vx as usize);
            if let Some(flag) = self.vis_dirty_flags.get_mut(v_idx) {
                *flag = true;
            }
        }

        let map_w = world.map_width();
        let map_h = world.map_height();
        let tiles = world.terrain_tiles();
        let bridges = world.bridge_spans();
        let dams = world.dam_breach_states();
        let mut rebuilt: u32 = 0;

        for (v_idx, &is_dirty) in self.vis_dirty_flags.iter().enumerate() {
            if !is_dirty {
                continue;
            }
            let vx = (v_idx % (self.vis_chunks_x as usize)) as u16;
            let vy = (v_idx / (self.vis_chunks_x as usize)) as u16;
            let Some(entry) = self.chunks.get_mut(v_idx) else {
                continue;
            };

            let built = build_visual_chunk_group_geometry(
                tiles,
                map_w,
                map_h,
                bridges,
                dams,
                self.chunks_x,
                self.chunks_y,
                vx,
                vy,
            );
            if let Some(t_mesh) = upload_surface_to_array_mesh(
                &built.terrain_positions,
                &built.terrain_normals,
                &built.terrain_uvs,
                &built.terrain_colors,
                &built.terrain_indices,
            ) {
                entry.terrain_node.set_mesh(&t_mesh);
            }
            if let Some(w_mesh) = upload_surface_to_array_mesh(
                &built.water_positions,
                &built.water_normals,
                &built.water_uvs,
                &built.water_colors,
                &built.water_indices,
            ) {
                entry.water_node.set_mesh(&w_mesh);
                entry
                    .water_node
                    .set_visible(entry.terrain_node.is_visible());
            } else {
                entry.water_node.set_visible(false);
            }
            rebuilt += 1;
        }
        rebuilt
    }

    /// Frustum-culls `32x32`-tile visual chunks (`96m x 96m`) against expanded camera ground bounds.
    pub fn apply_chunk_frustum_culling(
        &mut self,
        min_x_m: f32,
        min_z_m: f32,
        max_x_m: f32,
        max_z_m: f32,
    ) {
        let chunk_span_m =
            (CHUNK_SIDE_TILES as f32) * (VISUAL_CHUNK_GROUP_SIDE as f32) * TILE_WORLD_M; // 96.0m
        let pad = 24.0;
        for c in &mut self.chunks {
            let x0 = (c.chunk_x as f32) * chunk_span_m;
            let z0 = (c.chunk_y as f32) * chunk_span_m;
            let x1 = x0 + chunk_span_m;
            let z1 = z0 + chunk_span_m;
            let visible = x1 >= (min_x_m - pad)
                && x0 <= (max_x_m + pad)
                && z1 >= (min_z_m - pad)
                && z0 <= (max_z_m + pad);
            c.terrain_node.set_visible(visible);
            if c.water_node.get_mesh().is_some() {
                c.water_node.set_visible(visible);
            }
        }
    }

    pub fn chunk_summary(&self) -> (u16, u16, u32, u32, u32, u32) {
        let total = self.chunks.len() as u32;
        let mut water_with_mesh: u32 = 0;
        let mut visible_terrain: u32 = 0;
        let mut visible_water: u32 = 0;
        for c in &self.chunks {
            if c.terrain_node.is_visible() {
                visible_terrain += 1;
            }
            if c.water_node.get_mesh().is_some() {
                water_with_mesh += 1;
                if c.water_node.is_visible() {
                    visible_water += 1;
                }
            }
        }
        (
            self.chunks_x,
            self.chunks_y,
            total,
            water_with_mesh,
            visible_terrain,
            visible_water,
        )
    }

    fn teardown_chunks_only(&mut self) {
        for c in self.chunks.drain(..) {
            if let Some(mut parent) = c.terrain_node.get_parent() {
                parent.remove_child(&c.terrain_node);
            }
            c.terrain_node.free();
            if let Some(mut parent) = c.water_node.get_parent() {
                parent.remove_child(&c.water_node);
            }
            c.water_node.free();
        }
        self.vis_dirty_flags.clear();
        self.chunks_x = 0;
        self.chunks_y = 0;
        self.vis_chunks_x = 0;
        self.vis_chunks_y = 0;
    }

    pub fn teardown(&mut self) {
        self.teardown_chunks_only();
        self.terrain_material = None;
        self.water_material = None;
    }
}

impl Default for TerrainChunkManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_builder_generates_cliffs_ramps_intact_bridges_and_flood_water() {
        let map_w: u16 = 16;
        let map_h: u16 = 16;
        let mut tiles = vec![TilePacked4B::flat_dry_land(0, 1); (map_w * map_h) as usize];

        // Elevated Tier 2 plateau at (4, 4) -> creates 4 stepped cliff skirts
        tiles[4 * 16 + 4] = TilePacked4B::flat_dry_land(2, 2);
        // Oriented ramp climbing North at (5, 5)
        tiles[5 * 16 + 5] = TilePacked4B::ramp(0, CardinalDir::North, 1);
        // Deep naval river + intact East-West bridge at (8, 8)
        let mut bridge_tile = TilePacked4B::deep_naval_water(0, 3);
        bridge_tile.set_has_bridge(true);
        bridge_tile.set_is_intact(true);
        bridge_tile.set_bridge_or_struct_id(0);
        bridge_tile.set_bridge_slope_encoding(BridgeAxis::EastWest, 1);
        tiles[8 * 16 + 8] = bridge_tile;

        // Flood basin tile at (10, 10)
        let mut flood_tile = TilePacked4B::flat_dry_land(0, 0);
        flood_tile.set_is_flood_basin(true);
        flood_tile.set_is_flooded(true);
        flood_tile.set_visual_wave_step_clamped(9);
        tiles[10 * 16 + 10] = flood_tile;

        let mut bridges = [BridgeSpanRecord::default(); 16];
        bridges[0] = BridgeSpanRecord::new(0, 1, 0, BridgeAxis::EastWest, true, true, 900);
        let mut dams = [DamBreachState::default(); 4];
        dams[0] = DamBreachState {
            dam_id: 0,
            is_breached: 1,
            max_wave_step: 24,
            breached_tick: 10,
            dam_entity_id: 901,
        };

        let geom = build_chunk_geometry_pure(&tiles, map_w, map_h, &bridges, &dams, 0, 0);
        // 256 base tiles + 4 plateau cliffs + 4 neighbor-facing ramp cliffs + 1 intact bridge deck > 260 quads
        assert!(geom.terrain_positions.len() >= (256 + 5) * 4);
        // Both river tile (8,8) and flooded basin tile (10,10) produce water quads (2 * 4 = 8 vertices)
        assert_eq!(geom.water_positions.len(), 8);
        assert_eq!(geom.water_indices.len(), 12);

        // Verify Tier 2 plateau height is exact 2 * ELEVATION_TIER_GODOT_Y_M
        let expected_t2 = 2.0 * ELEVATION_TIER_GODOT_Y_M;
        assert!(
            geom.terrain_positions
                .iter()
                .any(|p| (p.y - expected_t2).abs() < 1e-4)
        );
    }

    #[test]
    fn visual_chunk_group_batches_2x2_sim_chunks_with_shifted_indices() {
        let map_w: u16 = 32;
        let map_h: u16 = 32;
        let mut tiles = vec![TilePacked4B::flat_dry_land(0, 0); (map_w * map_h) as usize];
        // Put water in two different 16x16 sim chunks: (0,0) and (1,1)
        tiles[2 * 32 + 2] = TilePacked4B::deep_naval_water(0, 0);
        tiles[20 * 32 + 20] = TilePacked4B::deep_naval_water(0, 0);
        let bridges = [BridgeSpanRecord::default(); 16];
        let dams = [DamBreachState::default(); 4];
        let combined =
            build_visual_chunk_group_geometry(&tiles, map_w, map_h, &bridges, &dams, 2, 2, 0, 0);
        assert_eq!(combined.terrain_positions.len(), 1024 * 4);
        assert_eq!(combined.water_positions.len(), 8);
        assert_eq!(
            combined.water_indices,
            vec![0, 1, 2, 1, 3, 2, 4, 5, 6, 5, 7, 6]
        );
    }
}
