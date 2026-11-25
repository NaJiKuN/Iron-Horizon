#include "iron_horizon/pathfinding/rvo_nonholonomic.hpp"

#include <algorithm>
#include <array>

#include "iron_horizon/math/lut_trig.hpp"

namespace iron_horizon::sim {

namespace {

// Fixed simulation timestep: dt = 1/20 s = 0.05 s = 5 cm-scale (500 bps).
constexpr Fixed64 kDt = Fixed64::FromRatio(1, 20);
constexpr Fixed64 kInvDt = Fixed64::FromMeters(20);
// RVO time horizon tau = 1.5 s (inv_tau = 2/3 s^-1).
constexpr Fixed64 kInvTimeHorizon = Fixed64::FromRatio(2, 3);
// Epsilon for numerical stability in pure Q32.32 (~0.0001 m).
constexpr Fixed64 kEpsilon = Fixed64::FromRaw(1LL << 19);
// Arrival threshold (0.65 m) and slow-down radius (2.2 m).
constexpr Fixed64 kArrivalDist = Fixed64::FromCm(65);
constexpr Fixed64 kSlowdownDist = Fixed64::FromCm(220);
// Minimum progress over 20 ticks before triggering stuck-nudge (0.35 m).
constexpr Fixed64 kStuckProgressThresholdSq =
    Fixed64::Mul(Fixed64::FromCm(35), Fixed64::FromCm(35));
// Spatial grid cell size = 5 m (guarantees all neighbors within 5 m fall inside 3x3 cells).
constexpr int32_t kSpatialCellMeters = 5;
constexpr int64_t kSearchRadiusRaw = 5LL << 32;
constexpr Fixed64 kNeighborSearchRadiusSq = Fixed64::FromMeters(25);

// Tracked vehicle 55% reverse speed factor (5500 bps).
constexpr Fixed64 kTrackedReverseFactor = Fixed64::FromBps(5500);
// Reverse maneuver activation threshold: 3 tiles = 9.0 m.
constexpr Fixed64 kTrackedReverseMaxDistSq = Fixed64::FromMeters(81);

FixedVec2 ClampMagnitude(FixedVec2 v, Fixed64 max_len) noexcept {
    const Fixed64 len_sq = v.LengthSq();
    const Fixed64 max_sq = Fixed64::Mul(max_len, max_len);
    if (len_sq <= max_sq) {
        return v;
    }
    const Fixed64 len = Fixed64::Sqrt(len_sq);
    if (len.raw <= 0) {
        return FixedVec2::Zero();
    }
    const Fixed64 scale = Fixed64::Div(max_len, len);
    return {Fixed64::Mul(v.x, scale), Fixed64::Mul(v.y, scale)};
}

}  // namespace

void RvoNonHolonomicSystem::RebuildSpatialGrid(const TerrainGrid& grid,
                                               std::span<const NavAgentState> agents) noexcept {
    const uint16_t cells_x =
        static_cast<uint16_t>((static_cast<int32_t>(grid.Width()) * kTileSizeMeters +
                               kSpatialCellMeters - 1) /
                              kSpatialCellMeters);
    const uint16_t cells_y =
        static_cast<uint16_t>((static_cast<int32_t>(grid.Height()) * kTileSizeMeters +
                               kSpatialCellMeters - 1) /
                              kSpatialCellMeters);
    const size_t cell_count = static_cast<size_t>(cells_x) * cells_y;

    if (grid_cells_x_ != cells_x || grid_cells_y_ != cells_y) {
        grid_cells_x_ = cells_x;
        grid_cells_y_ = cells_y;
        cell_offsets_.resize(cell_count + 1U);
        cell_cursor_.resize(cell_count);
    }
    std::fill(cell_offsets_.begin(), cell_offsets_.end(), 0U);

    const size_t n = agents.size();
    if (agent_cell_idx_.size() < n) {
        agent_cell_idx_.resize(n);
        sorted_agents_.resize(n);
    }

    const int32_t max_cx = static_cast<int32_t>(grid_cells_x_) - 1;
    const int32_t max_cy = static_cast<int32_t>(grid_cells_y_) - 1;
    for (size_t i = 0; i < n; ++i) {
        const int32_t cx = std::clamp<int32_t>(agents[i].pos.x.ToMetersFloor() / kSpatialCellMeters,
                                               0, max_cx);
        const int32_t cy = std::clamp<int32_t>(agents[i].pos.y.ToMetersFloor() / kSpatialCellMeters,
                                               0, max_cy);
        const uint32_t cidx = static_cast<uint32_t>(cy) * grid_cells_x_ + static_cast<uint32_t>(cx);
        agent_cell_idx_[i] = cidx;
        ++cell_offsets_[cidx + 1U];
    }

    // Prefix sum to compute contiguous CSR ranges [cell_offsets_[c], cell_offsets_[c + 1]).
    for (size_t c = 0; c < cell_count; ++c) {
        cell_offsets_[c + 1U] += cell_offsets_[c];
        cell_cursor_[c] = cell_offsets_[c];
    }

    for (size_t i = 0; i < n; ++i) {
        const uint32_t cidx = agent_cell_idx_[i];
        const uint32_t dst = cell_cursor_[cidx]++;
        sorted_agents_[dst] = SpatialAgentEntry{
            agents[i].pos.x.raw,
            agents[i].pos.y.raw,
            agents[i].entity_id,
            static_cast<uint32_t>(i),
            agents[i].passability_mask,
        };
    }
}

FixedVec2 RvoNonHolonomicSystem::ComputePreferredVelocity(const TerrainGrid& grid,
                                                          LazyFlowField& flow_field,
                                                          const NavAgentState& agent) const noexcept {
    if (!agent.has_goal) {
        return FixedVec2::Zero();
    }

    const FixedVec2 to_goal = agent.goal_pos - agent.pos;
    const Fixed64 dist_sq = to_goal.LengthSq();
    const Fixed64 arrival_sq = Fixed64::Mul(kArrivalDist, kArrivalDist);
    if (dist_sq <= arrival_sq) {
        return FixedVec2::Zero();
    }

    const TileCoord cur_tile = TerrainGrid::WorldToTile(agent.pos);
    FixedVec2 dir = FixedVec2::Zero();

    // Direct steering if already on goal tile or immediately adjacent with clean edge.
    const int32_t tile_dx = cur_tile.x >= agent.goal_tile.x ? (cur_tile.x - agent.goal_tile.x)
                                                            : (agent.goal_tile.x - cur_tile.x);
    const int32_t tile_dy = cur_tile.y >= agent.goal_tile.y ? (cur_tile.y - agent.goal_tile.y)
                                                            : (agent.goal_tile.y - cur_tile.y);
    if (tile_dx <= 1 && tile_dy <= 1) {
        dir = to_goal.Normalized();
    } else {
        dir = flow_field.SampleDirection(grid, cur_tile, agent.goal_tile, agent.passability_mask,
                                         agent.clearance_tier);
        if (dir.x.raw == 0 && dir.y.raw == 0) {
            dir = to_goal.Normalized();
        }
    }

    // Apply 20-tick stuck-nudge tangential recovery bias if active.
    if (agent.nudge_ticks_remaining > 0U && (dir.x.raw != 0 || dir.y.raw != 0)) {
        const FixedVec2 perp = agent.nudge_dir_sign >= 0 ? FixedVec2{-dir.y, dir.x}
                                                         : FixedVec2{dir.y, -dir.x};
        // Blend 65% forward + 65% tangential nudge and renormalize to break head-on deadlocks.
        const Fixed64 kBlend = Fixed64::FromBps(6500);
        dir = (dir * kBlend + perp * kBlend).Normalized();
    }

    Fixed64 desired_speed = agent.max_speed;
    const Fixed64 slow_sq = Fixed64::Mul(kSlowdownDist, kSlowdownDist);
    if (dist_sq < slow_sq) {
        const Fixed64 dist = Fixed64::Sqrt(dist_sq);
        const Fixed64 ratio = Fixed64::Div(dist, kSlowdownDist);
        desired_speed = Fixed64::Max(Fixed64::Mul(agent.max_speed, ratio),
                                     Fixed64::FromCm(40));
    }

    return dir * desired_speed;
}

bool RvoNonHolonomicSystem::SolveLinearProgram1(std::span<const OrcaLine> lines, size_t line_no,
                                                Fixed64 radius, FixedVec2 opt_vel, bool dir_opt,
                                                FixedVec2& result) noexcept {
    const FixedVec2 pt = lines[line_no].point;
    const FixedVec2 dir = lines[line_no].dir;
    const Fixed64 dot_p = FixedVec2::Dot(pt, dir);
    const Fixed64 disc = Fixed64::Sub(Fixed64::Add(Fixed64::Mul(dot_p, dot_p),
                                                   Fixed64::Mul(radius, radius)),
                                      pt.LengthSq());
    if (disc.raw < 0) {
        return false;
    }

    const Fixed64 sqrt_disc = Fixed64::Sqrt(disc);
    Fixed64 t_left = Fixed64::Sub(-dot_p, sqrt_disc);
    Fixed64 t_right = Fixed64::Add(-dot_p, sqrt_disc);

    for (size_t i = 0; i < line_no; ++i) {
        const Fixed64 denom = FixedVec2::Cross(dir, lines[i].dir);
        const Fixed64 numer = FixedVec2::Cross(lines[i].dir, pt - lines[i].point);

        if (Fixed64::Abs(denom) <= kEpsilon) {
            if (numer.raw < 0) {
                return false;
            }
            continue;
        }

        const Fixed64 t = Fixed64::Div(numer, denom);
        if (denom.raw >= 0) {
            t_right = Fixed64::Min(t_right, t);
        } else {
            t_left = Fixed64::Max(t_left, t);
        }
        if (t_left > t_right) {
            return false;
        }
    }

    if (dir_opt) {
        if (FixedVec2::Dot(opt_vel, dir).raw > 0) {
            result = pt + dir * t_right;
        } else {
            result = pt + dir * t_left;
        }
    } else {
        const Fixed64 t = FixedVec2::Dot(dir, opt_vel - pt);
        if (t < t_left) {
            result = pt + dir * t_left;
        } else if (t > t_right) {
            result = pt + dir * t_right;
        } else {
            result = pt + dir * t;
        }
    }
    return true;
}

size_t RvoNonHolonomicSystem::SolveLinearProgram2(std::span<const OrcaLine> lines, Fixed64 radius,
                                                  FixedVec2 opt_vel, bool dir_opt,
                                                  FixedVec2& result) noexcept {
    if (dir_opt) {
        result = opt_vel * radius;
    } else if (opt_vel.LengthSq() > Fixed64::Mul(radius, radius)) {
        result = opt_vel.Normalized() * radius;
    } else {
        result = opt_vel;
    }

    for (size_t i = 0; i < lines.size(); ++i) {
        if (FixedVec2::Cross(lines[i].dir, result - lines[i].point).raw < 0) {
            const FixedVec2 backup = result;
            if (!SolveLinearProgram1(lines, i, radius, opt_vel, dir_opt, result)) {
                result = backup;
                return i;
            }
        }
    }
    return lines.size();
}

void RvoNonHolonomicSystem::SolveLinearProgram3(std::span<const OrcaLine> lines,
                                                size_t num_obst_lines, size_t begin_line,
                                                Fixed64 radius, FixedVec2& result) noexcept {
    (void)num_obst_lines;
    (void)begin_line;
    // Deterministic O(K) iterative half-plane projection (3 relaxation sweeps, zero Div calls):
    // Minimizes maximum constraint penetration smoothly in dense crowds without O(K^3) stalls.
    constexpr Fixed64 kRelax = Fixed64::FromBps(5000);
    for (int pass = 0; pass < 3; ++pass) {
        FixedVec2 correction = FixedVec2::Zero();
        int32_t violated = 0;
        for (const OrcaLine& line : lines) {
            const Fixed64 signed_dist = FixedVec2::Cross(line.dir, result - line.point);
            if (signed_dist.raw < 0) {
                // Outward normal to the left of unit line.dir is (-dir.y, dir.x).
                const FixedVec2 normal{-line.dir.y, line.dir.x};
                correction = correction + normal * (-signed_dist);
                ++violated;
            }
        }
        if (violated == 0) {
            break;
        }
        const Fixed64 inv_n = Fixed64::FromRaw(
            static_cast<int64_t>((1ULL << 32) / static_cast<uint64_t>(violated)));
        result = ClampMagnitude(result + correction * Fixed64::Mul(inv_n, kRelax), radius);
    }
}

FixedVec2 RvoNonHolonomicSystem::SolveMassWeightedRvo(
    size_t self_idx, const NavAgentState& self, FixedVec2 v_pref,
    std::span<const NavAgentState> agents) const noexcept {
    if (grid_cells_x_ == 0U || grid_cells_y_ == 0U) {
        return v_pref;
    }

    const int32_t cx = std::clamp<int32_t>(self.pos.x.ToMetersFloor() / kSpatialCellMeters, 0,
                                           static_cast<int32_t>(grid_cells_x_) - 1);
    const int32_t cy = std::clamp<int32_t>(self.pos.y.ToMetersFloor() / kSpatialCellMeters, 0,
                                           static_cast<int32_t>(grid_cells_y_) - 1);

    struct NeighborRef {
        Fixed64 dist_sq;
        uint32_t entity_id;
        size_t idx;
    };
    std::array<NeighborRef, kMaxNeighbors> neighbors{};
    size_t neighbor_count = 0U;
    int64_t cutoff_d2_raw = kNeighborSearchRadiusSq.raw;
    uint32_t cutoff_eid = std::numeric_limits<uint32_t>::max();

    const int64_t self_x = self.pos.x.raw;
    const int64_t self_y = self.pos.y.raw;
    const uint8_t self_mask = self.passability_mask;
    const bool self_is_naval = (self_mask == kNavQueryNaval);
    const bool self_is_amphib = (self_mask == kNavQueryAmphibious);

    // Center cell first, then the 8 surrounding cells; strict total order (dist_sq, entity_id)
    // makes the top-k neighbor set 100% invariant to scan order while tightening cutoff_d2 early.
    static constexpr int32_t kCellDx[9] = {0, -1, 1, 0, 0, -1, 1, -1, 1};
    static constexpr int32_t kCellDy[9] = {0, 0, 0, -1, 1, -1, -1, 1, 1};
    const int32_t gx = static_cast<int32_t>(grid_cells_x_);
    const int32_t gy = static_cast<int32_t>(grid_cells_y_);

    for (int c = 0; c < 9; ++c) {
        const int32_t nx = cx + kCellDx[c];
        const int32_t ny = cy + kCellDy[c];
        if (nx < 0 || ny < 0 || nx >= gx || ny >= gy) {
            continue;
        }
        const size_t cidx = static_cast<size_t>(ny) * grid_cells_x_ + static_cast<size_t>(nx);
        const uint32_t begin = cell_offsets_[cidx];
        const uint32_t end = cell_offsets_[cidx + 1U];
        for (uint32_t slot = begin; slot < end; ++slot) {
            const SpatialAgentEntry& entry = sorted_agents_[slot];
            if (entry.orig_idx == self_idx) {
                continue;
            }
            const int64_t dx_raw = entry.x_raw - self_x;
            if (dx_raw > kSearchRadiusRaw || dx_raw < -kSearchRadiusRaw) {
                continue;
            }
            const int64_t dy_raw = entry.y_raw - self_y;
            if (dy_raw > kSearchRadiusRaw || dy_raw < -kSearchRadiusRaw) {
                continue;
            }

            // Only avoid agents occupying overlapping movement domains.
            const bool other_is_naval = (entry.passability_mask == kNavQueryNaval);
            if (self_is_naval != other_is_naval) {
                if (!self_is_amphib && entry.passability_mask != kNavQueryAmphibious) {
                    continue;
                }
            }

            // |dx|, |dy| <= 5m -> exact Q32.32 squared distance fits easily without overflow.
            const Fixed64 d2 = Fixed64::Add(
                Fixed64::Mul(Fixed64::FromRaw(dx_raw), Fixed64::FromRaw(dx_raw)),
                Fixed64::Mul(Fixed64::FromRaw(dy_raw), Fixed64::FromRaw(dy_raw)));
            if (d2.raw > cutoff_d2_raw ||
                (d2.raw == cutoff_d2_raw && entry.entity_id >= cutoff_eid)) {
                continue;
            }

            const NeighborRef cand{d2, entry.entity_id, entry.orig_idx};
            if (neighbor_count < kMaxNeighbors) {
                neighbors[neighbor_count++] = cand;
                size_t k = neighbor_count - 1U;
                while (k > 0U &&
                       (neighbors[k].dist_sq < neighbors[k - 1U].dist_sq ||
                        (neighbors[k].dist_sq == neighbors[k - 1U].dist_sq &&
                         neighbors[k].entity_id < neighbors[k - 1U].entity_id))) {
                    std::swap(neighbors[k], neighbors[k - 1U]);
                    --k;
                }
                if (neighbor_count == kMaxNeighbors) {
                    cutoff_d2_raw = neighbors[kMaxNeighbors - 1U].dist_sq.raw;
                    cutoff_eid = neighbors[kMaxNeighbors - 1U].entity_id;
                }
            } else {
                neighbors[kMaxNeighbors - 1U] = cand;
                size_t k = kMaxNeighbors - 1U;
                while (k > 0U &&
                       (neighbors[k].dist_sq < neighbors[k - 1U].dist_sq ||
                        (neighbors[k].dist_sq == neighbors[k - 1U].dist_sq &&
                         neighbors[k].entity_id < neighbors[k - 1U].entity_id))) {
                    std::swap(neighbors[k], neighbors[k - 1U]);
                    --k;
                }
                cutoff_d2_raw = neighbors[kMaxNeighbors - 1U].dist_sq.raw;
                cutoff_eid = neighbors[kMaxNeighbors - 1U].entity_id;
            }
        }
    }

    if (neighbor_count == 0U) {
        return ClampMagnitude(v_pref, self.max_speed);
    }

    std::array<OrcaLine, kMaxNeighbors> lines{};
    size_t line_count = 0U;

    const int32_t self_mass = std::max<int32_t>(1, static_cast<int32_t>(self.rvo_mass));

    for (size_t n = 0; n < neighbor_count; ++n) {
        const NavAgentState& other = agents[neighbors[n].idx];
        const FixedVec2 rel_pos = other.pos - self.pos;
        const FixedVec2 rel_vel = self.vel - other.vel;
        const Fixed64 dist_sq = rel_pos.LengthSq();
        const Fixed64 comb_r = self.radius + other.radius;
        const Fixed64 comb_r_sq = Fixed64::Mul(comb_r, comb_r);

        // Mass-weighted responsibility alpha = other_mass / (self_mass + other_mass).
        // Light units (mass 1) yield heavily to heavy Colossi (mass 8).
        const uint64_t other_mass = static_cast<uint64_t>(std::max<int32_t>(1, static_cast<int32_t>(other.rvo_mass)));
        const Fixed64 alpha = Fixed64::FromRaw(
            static_cast<int64_t>((other_mass << 32) / (static_cast<uint64_t>(self_mass) + other_mass)));

        OrcaLine line{};
        FixedVec2 u{};
        bool already_unit_dir = false;

        if (dist_sq > comb_r_sq) {
            // No collision yet: construct ORCA velocity obstacle tangent/cutoff plane.
            const FixedVec2 w = rel_vel - rel_pos * kInvTimeHorizon;
            const Fixed64 w_len_sq = w.LengthSq();
            const Fixed64 dot_p = FixedVec2::Dot(w, rel_pos);

            if (dot_p.raw < 0 &&
                Fixed64::Mul(dot_p, dot_p) > Fixed64::Mul(comb_r_sq, w_len_sq)) {
                // Project onto cutoff circle.
                const Fixed64 w_len = Fixed64::Sqrt(w_len_sq);
                const FixedVec2 unit_w =
                    w_len.raw > 0 ? (w * Fixed64::Div(Fixed64::One(), w_len))
                                  : FixedVec2{Fixed64::One(), Fixed64::Zero()};
                line.dir = {unit_w.y, -unit_w.x};
                u = unit_w * Fixed64::Sub(Fixed64::Mul(comb_r, kInvTimeHorizon), w_len);
                already_unit_dir = true;
            } else {
                // Project onto left or right VO leg (single reciprocal multiply).
                const Fixed64 leg = Fixed64::Sqrt(Fixed64::Sub(dist_sq, comb_r_sq));
                const Fixed64 inv_dist_sq = Fixed64::Div(Fixed64::One(), dist_sq);
                if (FixedVec2::Cross(rel_pos, w).raw > 0) {
                    line.dir = FixedVec2{
                        Fixed64::Sub(Fixed64::Mul(rel_pos.x, leg), Fixed64::Mul(rel_pos.y, comb_r)),
                        Fixed64::Add(Fixed64::Mul(rel_pos.x, comb_r), Fixed64::Mul(rel_pos.y, leg)),
                    } * inv_dist_sq;
                } else {
                    line.dir = -FixedVec2{
                        Fixed64::Add(Fixed64::Mul(rel_pos.x, leg), Fixed64::Mul(rel_pos.y, comb_r)),
                        Fixed64::Add(Fixed64::Mul(-rel_pos.x, comb_r), Fixed64::Mul(rel_pos.y, leg)),
                    } * inv_dist_sq;
                }
                const Fixed64 dot_p2 = FixedVec2::Dot(rel_vel, line.dir);
                u = line.dir * dot_p2 - rel_vel;
                already_unit_dir = true;
            }
        } else {
            // Already overlapping: resolve penetration cleanly over one timestep.
            FixedVec2 w = rel_vel - rel_pos * kInvDt;
            Fixed64 w_len = w.Length();
            FixedVec2 unit_w{};
            if (w_len <= kEpsilon) {
                // Coincident centers: deterministic tie-break by entity_id so zero symmetry stall!
                const int32_t angle_cdeg =
                    static_cast<int32_t>((self.entity_id * 4500U) % 36000U);
                unit_w = LutTrig::UnitDirCdeg(angle_cdeg);
                w_len = Fixed64::Zero();
            } else {
                unit_w = w * Fixed64::Div(Fixed64::One(), w_len);
            }
            line.dir = {unit_w.y, -unit_w.x};
            u = unit_w * Fixed64::Sub(Fixed64::Mul(comb_r, kInvDt), w_len);
            already_unit_dir = true;
        }

        if (!already_unit_dir) {
            const Fixed64 dir_len = line.dir.Length();
            if (dir_len <= kEpsilon) {
                continue;
            }
            line.dir = line.dir / dir_len;
        }
        line.point = self.vel + u * alpha;
        lines[line_count++] = line;
    }

    FixedVec2 result = v_pref;
    const std::span<const OrcaLine> active_lines(lines.data(), line_count);
    const size_t fail_line = SolveLinearProgram2(active_lines, self.max_speed, v_pref, false, result);
    if (fail_line < line_count) {
        SolveLinearProgram3(active_lines, 0U, fail_line, self.max_speed, result);
    }
    return ClampMagnitude(result, self.max_speed);
}

FixedVec2 RvoNonHolonomicSystem::ProjectStaticObstacles(const TerrainGrid& grid,
                                                        const NavAgentState& self,
                                                        FixedVec2 desired_vel) const noexcept {
    const Fixed64 tile_m = Fixed64::FromMeters(kTileSizeMeters);
    const Fixed64 map_w_m = Fixed64::FromMeters(static_cast<int32_t>(grid.Width()) * kTileSizeMeters);
    const Fixed64 map_h_m = Fixed64::FromMeters(static_cast<int32_t>(grid.Height()) * kTileSizeMeters);

    FixedVec2 next_pos = self.pos + desired_vel * kDt;
    bool modified = false;

    // 1. Clamp inside world bounds with agent radius margin.
    const Fixed64 min_bound = self.radius;
    const Fixed64 max_x = Fixed64::Max(min_bound, map_w_m - self.radius);
    const Fixed64 max_y = Fixed64::Max(min_bound, map_h_m - self.radius);
    if (next_pos.x < min_bound) {
        next_pos.x = min_bound;
        modified = true;
    } else if (next_pos.x > max_x) {
        next_pos.x = max_x;
        modified = true;
    }
    if (next_pos.y < min_bound) {
        next_pos.y = min_bound;
        modified = true;
    } else if (next_pos.y > max_y) {
        next_pos.y = max_y;
        modified = true;
    }

    // 2. Push out of any overlapping impassable TilePacked4B cells (AABB vs agent circle).
    const TileCoord min_tile = TerrainGrid::WorldToTile({next_pos.x - self.radius, next_pos.y - self.radius});
    const TileCoord max_tile = TerrainGrid::WorldToTile({next_pos.x + self.radius, next_pos.y + self.radius});
    for (int32_t ty = min_tile.y; ty <= max_tile.y; ++ty) {
        for (int32_t tx = min_tile.x; tx <= max_tile.x; ++tx) {
            if (!grid.InBounds(tx, ty)) {
                continue;
            }
            if (grid.IsTilePassable(tx, ty, self.passability_mask, self.clearance_tier)) {
                continue;
            }

            const Fixed64 box_min_x = Fixed64::Mul(Fixed64::FromMeters(tx), tile_m);
            const Fixed64 box_max_x = box_min_x + tile_m;
            const Fixed64 box_min_y = Fixed64::Mul(Fixed64::FromMeters(ty), tile_m);
            const Fixed64 box_max_y = box_min_y + tile_m;

            const Fixed64 closest_x = Fixed64::Clamp(next_pos.x, box_min_x, box_max_x);
            const Fixed64 closest_y = Fixed64::Clamp(next_pos.y, box_min_y, box_max_y);
            const FixedVec2 diff{next_pos.x - closest_x, next_pos.y - closest_y};
            const Fixed64 d2 = diff.LengthSq();
            const Fixed64 r2 = Fixed64::Mul(self.radius, self.radius);

            if (d2 < r2) {
                modified = true;
                if (d2 > kEpsilon) {
                    const Fixed64 dist = Fixed64::Sqrt(d2);
                    const Fixed64 push = self.radius - dist;
                    const FixedVec2 n = diff * Fixed64::Div(Fixed64::One(), dist);
                    next_pos = next_pos + n * push;
                } else {
                    const FixedVec2 from_box = self.pos - TerrainGrid::TileCenterWorld(tx, ty);
                    const FixedVec2 n = from_box.Normalized();
                    if (n.x.raw != 0 || n.y.raw != 0) {
                        next_pos = next_pos + n * self.radius;
                    }
                }
            }
        }
    }

    if (!modified) {
        return desired_vel;
    }
    const FixedVec2 projected_vel = (next_pos - self.pos) * kInvDt;
    return ClampMagnitude(projected_vel, self.max_speed);
}

void RvoNonHolonomicSystem::ApplyNonHolonomicStage2(uint32_t current_tick, const TerrainGrid& grid,
                                                    NavAgentState& agent,
                                                    FixedVec2 target_vel) const noexcept {
    const Fixed64 target_speed = target_vel.Length();
    const Fixed64 max_dv = Fixed64::Mul(agent.accel, kDt);
    const int16_t max_turn = std::max<int16_t>(50, agent.max_turn_cdeg_per_tick);

    if (target_speed <= Fixed64::FromCm(5)) {
        // Smooth deceleration to rest.
        const Fixed64 cur_speed = agent.vel.Length();
        if (cur_speed <= max_dv) {
            agent.vel = FixedVec2::Zero();
        } else {
            agent.vel = agent.vel * Fixed64::Div(cur_speed - max_dv, cur_speed);
        }
        agent.angular_vel_cdeg = 0;
    } else {
        const int16_t desired_yaw = LutTrig::Atan2Cdeg(target_vel.y, target_vel.x);
        const int16_t yaw_err = LutTrig::ShortestDeltaCdeg(agent.yaw_cdeg, desired_yaw);
        const int16_t abs_err = yaw_err >= 0 ? yaw_err : static_cast<int16_t>(-yaw_err);

        switch (agent.locomotion) {
            case LocomotionMode::Infantry: {
                // Agile infantry turns rapidly and moves holonomically along Stage-1 RVO velocity.
                const int16_t step_yaw = std::clamp<int16_t>(yaw_err, static_cast<int16_t>(-max_turn),
                                                             max_turn);
                agent.yaw_cdeg = LutTrig::WrapCdeg(static_cast<int32_t>(agent.yaw_cdeg) + step_yaw);
                const FixedVec2 dv = target_vel - agent.vel;
                agent.vel = agent.vel + ClampMagnitude(dv, max_dv);
                break;
            }

            case LocomotionMode::Tracked: {
                // Tracked MBT / Colossus:
                // - Short rear maneuver (< 3 tiles & |yaw_err| >= 125 deg): reverse at 55% max speed.
                // - Large forward heading error (> 60 deg): pivot in place before accelerating.
                const Fixed64 goal_dist_sq =
                    agent.has_goal ? FixedVec2::DistSq(agent.pos, agent.goal_pos)
                                   : Fixed64::FromMeters(1000);
                const bool use_reverse =
                    (abs_err >= 12500) && (goal_dist_sq <= kTrackedReverseMaxDistSq);

                if (use_reverse) {
                    const int16_t rev_yaw = LutTrig::WrapCdeg(static_cast<int32_t>(desired_yaw) + 18000);
                    const int16_t rev_err = LutTrig::ShortestDeltaCdeg(agent.yaw_cdeg, rev_yaw);
                    const int16_t step_yaw = std::clamp<int16_t>(rev_err, static_cast<int16_t>(-max_turn),
                                                                 max_turn);
                    agent.yaw_cdeg =
                        LutTrig::WrapCdeg(static_cast<int32_t>(agent.yaw_cdeg) + step_yaw);
                    const FixedVec2 fwd = LutTrig::UnitDirCdeg(agent.yaw_cdeg);
                    const Fixed64 rev_speed =
                        Fixed64::Min(target_speed, Fixed64::Mul(agent.max_speed, kTrackedReverseFactor));
                    const FixedVec2 desired_v = -fwd * rev_speed;
                    agent.vel = agent.vel + ClampMagnitude(desired_v - agent.vel, max_dv);
                } else {
                    const int16_t step_yaw = std::clamp<int16_t>(yaw_err, static_cast<int16_t>(-max_turn),
                                                                 max_turn);
                    agent.yaw_cdeg =
                        LutTrig::WrapCdeg(static_cast<int32_t>(agent.yaw_cdeg) + step_yaw);
                    const FixedVec2 fwd = LutTrig::UnitDirCdeg(agent.yaw_cdeg);
                    // Pivot-in-place if > 60 deg off heading; otherwise scale throttle by cos alignment.
                    Fixed64 throttle = Fixed64::Zero();
                    if (abs_err < 6000) {
                        throttle = Fixed64::Max(Fixed64::FromBps(2500), LutTrig::CosCdeg(abs_err));
                    }
                    const FixedVec2 desired_v = fwd * Fixed64::Mul(target_speed, throttle);
                    agent.vel = agent.vel + ClampMagnitude(desired_v - agent.vel, max_dv);
                }
                break;
            }

            case LocomotionMode::SoftAckermann: {
                // Wheeled Recon/IFV: turn rate scales with forward velocity + soft low-speed assist
                // (minimum 35% steering authority so vehicles never deadlock in tight chokepoints).
                const Fixed64 cur_speed = agent.vel.Length();
                const Fixed64 speed_ratio =
                    agent.max_speed.raw > 0
                        ? Fixed64::Clamp(Fixed64::Div(cur_speed, agent.max_speed),
                                         Fixed64::FromBps(3500), Fixed64::One())
                        : Fixed64::One();
                const int32_t eff_turn = std::max<int32_t>(
                    50, static_cast<int32_t>(Fixed64::Mul(Fixed64::FromMeters(max_turn),
                                                          speed_ratio).ToMetersFloor()));
                const int16_t step_yaw = std::clamp<int16_t>(
                    yaw_err, static_cast<int16_t>(-eff_turn), static_cast<int16_t>(eff_turn));
                agent.yaw_cdeg = LutTrig::WrapCdeg(static_cast<int32_t>(agent.yaw_cdeg) + step_yaw);

                const FixedVec2 fwd = LutTrig::UnitDirCdeg(agent.yaw_cdeg);
                const Fixed64 align = Fixed64::Max(Fixed64::FromBps(3000), LutTrig::CosCdeg(abs_err));
                const FixedVec2 desired_v = fwd * Fixed64::Mul(target_speed, align);
                agent.vel = agent.vel + ClampMagnitude(desired_v - agent.vel, max_dv);
                break;
            }

            case LocomotionMode::SoftHydrodynamic: {
                // Naval hull: high momentum inertia + rudder authority + slow bow-thruster yaw at low speed.
                const Fixed64 cur_speed = agent.vel.Length();
                const Fixed64 rudder_factor =
                    agent.max_speed.raw > 0
                        ? Fixed64::Clamp(Fixed64::Div(cur_speed, agent.max_speed),
                                         Fixed64::FromBps(3000), Fixed64::One())
                        : Fixed64::FromBps(3000);
                const int32_t max_yaw_rate = std::max<int32_t>(
                    30, static_cast<int32_t>(Fixed64::Mul(Fixed64::FromMeters(max_turn),
                                                          rudder_factor).ToMetersFloor()));
                const int32_t desired_rate = std::clamp<int32_t>(yaw_err, -max_yaw_rate, max_yaw_rate);
                // Smooth angular inertia (30% blend per tick).
                const int32_t blended_rate =
                    (static_cast<int32_t>(agent.angular_vel_cdeg) * 7 + desired_rate * 3) / 10;
                agent.angular_vel_cdeg = static_cast<int16_t>(blended_rate);
                agent.yaw_cdeg =
                    LutTrig::WrapCdeg(static_cast<int32_t>(agent.yaw_cdeg) + agent.angular_vel_cdeg);

                const FixedVec2 fwd = LutTrig::UnitDirCdeg(agent.yaw_cdeg);
                const Fixed64 align = Fixed64::Max(Fixed64::FromBps(2000), LutTrig::CosCdeg(abs_err));
                const FixedVec2 desired_v = fwd * Fixed64::Mul(target_speed, align);
                // Hydrodynamic drag blends 85% momentum + 15% thrust clamped by accel.
                const FixedVec2 thrust_dv = ClampMagnitude(desired_v - agent.vel, max_dv);
                agent.vel = agent.vel + thrust_dv;
                break;
            }

            case LocomotionMode::Hovercraft: {
                // Amphibious Hovercraft: smooth yaw rotation + lateral drift blending current momentum
                // with thrust vector (retains momentum slide on sharp turns).
                const int16_t step_yaw = std::clamp<int16_t>(yaw_err, static_cast<int16_t>(-max_turn),
                                                             max_turn);
                agent.yaw_cdeg = LutTrig::WrapCdeg(static_cast<int32_t>(agent.yaw_cdeg) + step_yaw);

                const FixedVec2 thrust_v = target_vel;
                // Drift damping: 78% existing momentum + 22% thrust target, clamped by hover max_speed.
                const FixedVec2 blended = agent.vel * Fixed64::FromBps(7800) +
                                          thrust_v * Fixed64::FromBps(2200);
                agent.vel = ClampMagnitude(blended, agent.max_speed);
                break;
            }
        }
    }

    // Integrate position and enforce hard static-obstacle safety clamp.
    const FixedVec2 safe_vel = ProjectStaticObstacles(grid, agent, agent.vel);
    agent.vel = safe_vel;
    agent.pos = agent.pos + agent.vel * kDt;

    // Goal completion check + 20-tick stuck-nudge recovery state machine.
    if (agent.has_goal) {
        const Fixed64 rem_sq = FixedVec2::DistSq(agent.pos, agent.goal_pos);
        if (rem_sq <= Fixed64::Mul(kArrivalDist, kArrivalDist)) {
            agent.has_goal = false;
            agent.stuck_ticks = 0U;
            agent.nudge_ticks_remaining = 0U;
        } else {
            if (agent.nudge_ticks_remaining > 0U) {
                --agent.nudge_ticks_remaining;
            }
            if (agent.stuck_ticks == 0U) {
                agent.progress_anchor = agent.pos;
            }
            ++agent.stuck_ticks;
            if (agent.stuck_ticks >= kStuckCheckTicks) {
                const Fixed64 moved_sq = FixedVec2::DistSq(agent.pos, agent.progress_anchor);
                if (moved_sq < kStuckProgressThresholdSq) {
                    // Trigger deterministic tangential nudge (zero PRNG state drift).
                    const uint32_t parity = (agent.entity_id + (current_tick / kStuckCheckTicks)) & 1U;
                    agent.nudge_dir_sign = parity == 0U ? 1 : -1;
                    agent.nudge_ticks_remaining = kNudgeDurationTicks;
                }
                agent.stuck_ticks = 0U;
                agent.progress_anchor = agent.pos;
            }
        }
    } else {
        agent.stuck_ticks = 0U;
        agent.nudge_ticks_remaining = 0U;
    }
}

void RvoNonHolonomicSystem::StepTick(uint32_t current_tick, const TerrainGrid& grid,
                                     LazyFlowField& flow_field,
                                     std::span<NavAgentState> agents) noexcept {
    if (agents.empty()) {
        return;
    }

    RebuildSpatialGrid(grid, agents);

    if (stage1_velocities_.size() < agents.size()) {
        stage1_velocities_.resize(agents.size());
    }

    // Stage 1 (Synchronous read of current positions/velocities so update order cannot introduce bias):
    // FlowField -> Mass-Weighted RVO -> Static-Obstacle Projection.
    for (size_t i = 0; i < agents.size(); ++i) {
        const FixedVec2 v_pref = ComputePreferredVelocity(grid, flow_field, agents[i]);
        const FixedVec2 v_rvo = SolveMassWeightedRvo(i, agents[i], v_pref, agents);
        stage1_velocities_[i] = ProjectStaticObstacles(grid, agents[i], v_rvo);
    }

    // Stage 2: Non-holonomic heading/throttle controller + integration + 20t stuck-nudge recovery.
    for (size_t i = 0; i < agents.size(); ++i) {
        ApplyNonHolonomicStage2(current_tick, grid, agents[i], stage1_velocities_[i]);
    }
}

}  // namespace iron_horizon::sim
