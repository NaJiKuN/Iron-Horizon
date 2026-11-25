#include "iron_horizon/combat/sensor_grid_4hz.hpp"

#include <algorithm>

#include "iron_horizon/serialization/render_state_view.hpp"
#include "iron_horizon/serialization/split_sub_hasher.hpp"

namespace iron_horizon::sim {

void SensorGrid4Hz::Resize(uint16_t width, uint16_t height) noexcept {
    width_ = width;
    height_ = height;
    const size_t count = static_cast<size_t>(width_) * height_;
    for (auto& g : grids_) {
        g.assign(count, 0U);
    }
}

void SensorGrid4Hz::Clear() noexcept {
    for (auto& g : grids_) {
        std::fill(g.begin(), g.end(), 0U);
    }
}

uint8_t SensorGrid4Hz::TileMask(uint8_t player_slot, int32_t tx, int32_t ty) const noexcept {
    if (player_slot >= kMaxPlayers || tx < 0 || ty < 0 || tx >= width_ || ty >= height_) {
        return 0U;
    }
    return grids_[player_slot][static_cast<size_t>(ty) * width_ + static_cast<size_t>(tx)];
}

bool SensorGrid4Hz::HasLineOfSight(const TerrainGrid& terrain, TileCoord from, TileCoord to,
                                   uint8_t observer_elev,
                                   std::span<const SmokeZoneRef> smoke_zones) noexcept {
    int32_t x0 = from.x;
    int32_t y0 = from.y;
    const int32_t x1 = to.x;
    const int32_t y1 = to.y;

    const int32_t dx = x1 >= x0 ? (x1 - x0) : (x0 - x1);
    const int32_t dy = y1 >= y0 ? (y1 - y0) : (y0 - y1);
    const int32_t sx = x0 < x1 ? 1 : -1;
    const int32_t sy = y0 < y1 ? 1 : -1;
    int32_t err = dx - dy;

    while (x0 != x1 || y0 != y1) {
        const int32_t e2 = err * 2;
        if (e2 > -dy) {
            err -= dy;
            x0 += sx;
        }
        if (e2 < dx) {
            err += dx;
            y0 += sy;
        }
        if (x0 == x1 && y0 == y1) {
            break;
        }
        if (!terrain.InBounds(x0, y0)) {
            return false;
        }
        const TilePacked4B tile = terrain.At(x0, y0);
        // Strictly higher elevation ridge or cliff blocks ground LOS.
        if (tile.Elevation() > observer_elev) {
            return false;
        }
        // Dense building occupancy blocks LOS for same/lower elevation observers.
        const uint32_t tidx = terrain.TileIndex(x0, y0);
        if (terrain.BuildingOccupancy()[tidx] > 0U && observer_elev <= tile.Elevation()) {
            return false;
        }
        // Smoke zones block optical LOS.
        if (!smoke_zones.empty()) {
            const FixedVec2 tc = TerrainGrid::TileCenterWorld(x0, y0);
            for (const SmokeZoneRef& sz : smoke_zones) {
                if (!sz.blocks_los || sz.radius_cm <= 0) {
                    continue;
                }
                const Fixed64 r = Fixed64::FromCm(sz.radius_cm);
                if (FixedVec2::DistSq(tc, sz.pos) <= Fixed64::Mul(r, r)) {
                    return false;
                }
            }
        }
    }
    return true;
}

void SensorGrid4Hz::StampCircle(uint8_t player_slot, const TerrainGrid& terrain, TileCoord origin,
                                int32_t radius_cm, uint8_t bit_flag, bool check_los,
                                uint8_t observer_elev, bool high_ground_bonus,
                                std::span<const SmokeZoneRef> smoke_zones) noexcept {
    if (player_slot >= kMaxPlayers || radius_cm <= 0 || width_ == 0U || height_ == 0U) {
        return;
    }

    // Max possible radius includes +15% high-ground bonus if observer is elevated.
    const int32_t max_r_cm =
        (high_ground_bonus && observer_elev > 0U)
            ? static_cast<int32_t>((static_cast<int64_t>(radius_cm) * kHighGroundSightBonusBps) /
                                   10000LL)
            : radius_cm;
    const int32_t r_tiles = (max_r_cm + kTileSizeCm - 1) / kTileSizeCm;
    const int32_t min_x = std::max<int32_t>(0, origin.x - r_tiles);
    const int32_t max_x = std::min<int32_t>(width_ - 1, origin.x + r_tiles);
    const int32_t min_y = std::max<int32_t>(0, origin.y - r_tiles);
    const int32_t max_y = std::min<int32_t>(height_ - 1, origin.y + r_tiles);

    const int64_t base_r_sq_cm = static_cast<int64_t>(radius_cm) * radius_cm;
    const int64_t bonus_r_sq_cm = static_cast<int64_t>(max_r_cm) * max_r_cm;
    const uint8_t sticky = (bit_flag & kSensorVisual) != 0U ? kSensorExplored : 0U;
    uint8_t* grid = grids_[player_slot].data();

    for (int32_t ty = min_y; ty <= max_y; ++ty) {
        const int64_t dy_cm = static_cast<int64_t>(ty - origin.y) * kTileSizeCm;
        const int64_t dy2 = dy_cm * dy_cm;
        const size_t row = static_cast<size_t>(ty) * width_;
        for (int32_t tx = min_x; tx <= max_x; ++tx) {
            const size_t idx = row + static_cast<size_t>(tx);
            // Idempotent bitmask skip: if bit_flag (and sticky Explored if Visual) already set, skip LOS!
            if ((grid[idx] & bit_flag) == bit_flag) {
                continue;
            }
            const int64_t dx_cm = static_cast<int64_t>(tx - origin.x) * kTileSizeCm;
            const int64_t d2 = dx_cm * dx_cm + dy2;
            if (d2 > bonus_r_sq_cm) {
                continue;
            }
            if (d2 > base_r_sq_cm) {
                const uint8_t target_elev = terrain.At(tx, ty).Elevation();
                if (!high_ground_bonus || observer_elev <= target_elev) {
                    continue;
                }
            }
            if (check_los && (tx != origin.x || ty != origin.y)) {
                if (!HasLineOfSight(terrain, origin, {static_cast<int16_t>(tx), static_cast<int16_t>(ty)},
                                    observer_elev, smoke_zones)) {
                    continue;
                }
            }
            grid[idx] = static_cast<uint8_t>(grid[idx] | bit_flag | sticky);
        }
    }
}

void SensorGrid4Hz::StepUpdate(uint32_t current_tick, bool force, const TerrainGrid& terrain,
                               const SparseSet<Entity>& entities, const FactionRegistry& registry,
                               const std::array<uint8_t, kMaxPlayers>& player_power_state,
                               std::span<const SmokeZoneRef> smoke_zones) noexcept {
    if (width_ == 0U || height_ == 0U) {
        return;
    }
    if (!force && (current_tick % kUpdateIntervalTicks) != 0U) {
        return;
    }

    // Clear all live transient bits while preserving sticky kSensorExplored.
    for (uint8_t p = 0; p < kMaxPlayers; ++p) {
        for (uint8_t& cell : grids_[p]) {
            cell &= kSensorExplored;
        }
    }

    // Cache max terrain elevation and building presence per GlobalTerrainVersion (mathematically exact).
    const uint32_t cur_tver = terrain.GlobalTerrainVersion();
    if (cached_terrain_version_ != cur_tver) {
        uint8_t max_e = 0U;
        for (const TilePacked4B t : terrain.Tiles()) {
            const uint8_t e = t.Elevation();
            if (e > max_e) {
                max_e = e;
            }
        }
        bool any_bldg = false;
        for (const uint8_t occ : terrain.BuildingOccupancy()) {
            if (occ > 0U) {
                any_bldg = true;
                break;
            }
        }
        cached_max_elev_ = max_e;
        cached_has_buildings_ = any_bldg;
        cached_terrain_version_ = cur_tver;
    }

    const bool has_smoke = !smoke_zones.empty();

    for (const Entity& e : entities.Dense()) {
        if (!e.alive || e.in_tunnel_network || e.transport_parent_id != 0U) {
            continue;
        }
        if (e.owner_slot >= kMaxPlayers) {
            continue;
        }
        const EntityDef* def = registry.FindEntity(e.def_hash);
        if (def == nullptr) {
            continue;
        }

        const TileCoord origin = TerrainGrid::WorldToTile(e.pos);
        if (!terrain.InBounds(origin.x, origin.y)) {
            continue;
        }
        const bool is_air = (e.altitude_layer == AltitudeLayer::LowAlt ||
                             e.altitude_layer == AltitudeLayer::HighAlt);
        const uint8_t obs_elev = is_air ? 3U : terrain.At(origin.x, origin.y).Elevation();
        const bool need_los =
            !is_air && (has_smoke || cached_has_buildings_ || obs_elev < cached_max_elev_);

        // 1. Live Optical Sight (Visual + sticky Explored).
        // Note: Incomplete scaffolds still provide 50% sight so builder can see around placed site.
        int32_t sight_cm = def->sight_range_cm;
        if (e.scaffold_active) {
            sight_cm /= 2;
        }
        if (sight_cm > 0) {
            StampCircle(e.owner_slot, terrain, origin, sight_cm, kSensorVisual, need_los, obs_elev,
                        !is_air, smoke_zones);
        }

        // 2. Radar Coverage (active ONLY when owner's power_state == 0 Normal, not EMP'd, not EMCON, not scaffold).
        const bool radar_online = (player_power_state[e.owner_slot] == 0U) &&
                                  (e.emp_disabled_ticks == 0U) && !e.emcon_active &&
                                  !e.scaffold_active;
        if (radar_online && def->radar_range_cm > 0) {
            StampCircle(e.owner_slot, terrain, origin, def->radar_range_cm, kSensorRadar, false,
                        obs_elev, false, {});
        }

        // 3. Dedicated Stealth Detector (8..10 tiles; offline on EMP/scaffold or Total Blackout for energy turrets).
        const bool detector_online =
            def->traits.detector.enabled && !e.scaffold_active && (e.emp_disabled_ticks == 0U) &&
            !(e.is_structure && player_power_state[e.owner_slot] == 2U);
        if (detector_online && def->traits.detector.detect_range_cm > 0) {
            StampCircle(e.owner_slot, terrain, origin, def->traits.detector.detect_range_cm,
                        kSensorDetectStealth, need_los, obs_elev, false, smoke_zones);
        }

        // 4. EW Jammer Aura (stamps kSensorEwJammed onto all OTHER players' grids).
        if (def->traits.ew_jam.enabled && !e.scaffold_active && (e.emp_disabled_ticks == 0U) &&
            def->traits.ew_jam.jam_radius_cm > 0) {
            for (uint8_t other = 0; other < kMaxPlayers; ++other) {
                if (other != e.owner_slot) {
                    StampCircle(other, terrain, origin, def->traits.ew_jam.jam_radius_cm,
                                kSensorEwJammed, false, 3U, false, {});
                }
            }
        }
    }
}

void SensorGrid4Hz::StampTemporaryReveal(uint8_t player_slot, FixedVec2 center, int32_t radius_cm,
                                         bool reveal_stealth) noexcept {
    if (player_slot >= kMaxPlayers || radius_cm <= 0 || width_ == 0U || height_ == 0U) {
        return;
    }
    const TileCoord origin = TerrainGrid::WorldToTile(center);
    const int32_t r_tiles = (radius_cm + kTileSizeCm - 1) / kTileSizeCm;
    const int32_t min_x = std::max<int32_t>(0, origin.x - r_tiles);
    const int32_t max_x = std::min<int32_t>(width_ - 1, origin.x + r_tiles);
    const int32_t min_y = std::max<int32_t>(0, origin.y - r_tiles);
    const int32_t max_y = std::min<int32_t>(height_ - 1, origin.y + r_tiles);
    const int64_t r_sq_cm = static_cast<int64_t>(radius_cm) * radius_cm;
    const uint8_t mask = static_cast<uint8_t>(kSensorVisual | kSensorExplored |
                                              (reveal_stealth ? kSensorDetectStealth : 0U));
    uint8_t* grid = grids_[player_slot].data();
    for (int32_t ty = min_y; ty <= max_y; ++ty) {
        const int64_t dy_cm = static_cast<int64_t>(ty - origin.y) * kTileSizeCm;
        const size_t row = static_cast<size_t>(ty) * width_;
        for (int32_t tx = min_x; tx <= max_x; ++tx) {
            const int64_t dx_cm = static_cast<int64_t>(tx - origin.x) * kTileSizeCm;
            if (dx_cm * dx_cm + dy_cm * dy_cm <= r_sq_cm) {
                grid[row + static_cast<size_t>(tx)] |= mask;
            }
        }
    }
}

void SensorGrid4Hz::RevealEntireMapForPlayer(uint8_t player_slot) noexcept {
    if (player_slot >= kMaxPlayers) {
        return;
    }
    for (uint8_t& cell : grids_[player_slot]) {
        cell |= static_cast<uint8_t>(kSensorVisual | kSensorExplored);
    }
}

VisibilityLevel SensorGrid4Hz::QueryEntityVisibility(
    uint8_t viewer_slot, const Entity& target, const SparseSet<Entity>& entities,
    const FactionRegistry& registry, uint8_t global_revealed_player_mask) const noexcept {
    if (!target.alive || target.in_tunnel_network || target.transport_parent_id != 0U) {
        return VisibilityLevel::Hidden;
    }
    if (target.owner_slot == viewer_slot) {
        return VisibilityLevel::Visual;
    }
    if ((global_revealed_player_mask & static_cast<uint8_t>(1U << target.owner_slot)) != 0U) {
        return VisibilityLevel::Visual;
    }
    if (viewer_slot >= kMaxPlayers) {
        return VisibilityLevel::Hidden;
    }

    const TileCoord tile = TerrainGrid::WorldToTile(target.pos);
    const uint8_t cell = TileMask(viewer_slot, tile.x, tile.y);
    const EntityDef* def = registry.FindEntity(target.def_hash);

    const bool active_optical_cloak =
        target.is_cloaked && (target.fire_reveal_ticks == 0U) &&
        (def != nullptr && def->traits.cloak.enabled && def->traits.cloak.optical_stealth);
    const bool active_radar_stealth =
        target.is_cloaked && (target.fire_reveal_ticks == 0U) &&
        (def != nullptr && def->traits.cloak.enabled && def->traits.cloak.radar_stealth);

    if (active_optical_cloak) {
        bool detected = (cell & kSensorDetectStealth) != 0U;
        if (!detected) {
            // Proximity auto-reveal: any live enemy unit within <= 2.5 tiles (750 cm).
            const int32_t prox_cm = def->traits.cloak.proximity_reveal_cm > 0
                                        ? def->traits.cloak.proximity_reveal_cm
                                        : 750;
            const Fixed64 prox_m = Fixed64::FromCm(prox_cm);
            const Fixed64 prox_sq = Fixed64::Mul(prox_m, prox_m);
            for (const Entity& obs : entities.Dense()) {
                if (!obs.alive || obs.owner_slot != viewer_slot || obs.in_tunnel_network ||
                    obs.transport_parent_id != 0U) {
                    continue;
                }
                if (FixedVec2::DistSq(obs.pos, target.pos) <= prox_sq) {
                    detected = true;
                    break;
                }
            }
        }
        if (detected) {
            return VisibilityLevel::Visual;
        }
        if (!active_radar_stealth && (cell & kSensorRadar) != 0U && (cell & kSensorEwJammed) == 0U) {
            return VisibilityLevel::RadarBlip;
        }
        return VisibilityLevel::Hidden;
    }

    if ((cell & kSensorVisual) != 0U) {
        return VisibilityLevel::Visual;
    }
    if (!active_radar_stealth && (cell & kSensorRadar) != 0U && (cell & kSensorEwJammed) == 0U) {
        return VisibilityLevel::RadarBlip;
    }
    return VisibilityLevel::Hidden;
}

int32_t SensorGrid4Hz::EffectiveWeaponRangeCm(const Entity& attacker, const Entity& target,
                                              int32_t base_range_cm,
                                              const TerrainGrid& terrain) noexcept {
    if (attacker.altitude_layer == AltitudeLayer::HighAlt ||
        attacker.altitude_layer == AltitudeLayer::LowAlt) {
        return base_range_cm;
    }
    const TileCoord at = TerrainGrid::WorldToTile(attacker.pos);
    const TileCoord tt = TerrainGrid::WorldToTile(target.pos);
    if (terrain.InBounds(at.x, at.y) && terrain.InBounds(tt.x, tt.y)) {
        if (terrain.At(at.x, at.y).Elevation() > terrain.At(tt.x, tt.y).Elevation()) {
            return static_cast<int32_t>((static_cast<int64_t>(base_range_cm) *
                                         kHighGroundRangeBonusBps) /
                                        10000LL);
        }
    }
    return base_range_cm;
}

void SensorGrid4Hz::ExportFowR8(uint8_t viewer_slot, std::span<uint8_t> out_r8) const noexcept {
    if (viewer_slot >= kMaxPlayers) {
        return;
    }
    const auto& g = grids_[viewer_slot];
    const size_t n = std::min(g.size(), out_r8.size());
    for (size_t i = 0; i < n; ++i) {
        const uint8_t m = g[i];
        if ((m & kSensorVisual) != 0U) {
            out_r8[i] = kFowR8Visual;
        } else if ((m & kSensorExplored) != 0U) {
            out_r8[i] = kFowR8Explored;
        } else {
            out_r8[i] = kFowR8Shroud;
        }
    }
}

void SensorGrid4Hz::Serialize(BinaryWriter& w) const noexcept {
    w.WriteU16(width_);
    w.WriteU16(height_);
    for (uint8_t p = 0; p < kMaxPlayers; ++p) {
        w.WriteBytes(grids_[p]);
    }
}

bool SensorGrid4Hz::Deserialize(BinaryReader& r) noexcept {
    uint16_t w = 0;
    uint16_t h = 0;
    if (!r.ReadU16(w) || !r.ReadU16(h)) {
        return false;
    }
    if (w > 256U || h > 256U) {
        return false;
    }
    Resize(w, h);
    for (uint8_t p = 0; p < kMaxPlayers; ++p) {
        if (!r.ReadBytes(grids_[p])) {
            return false;
        }
    }
    return true;
}

uint64_t SensorGrid4Hz::ComputeHash() const noexcept {
    BinaryWriter w;
    w.Reserve(4U + static_cast<size_t>(width_) * height_ * kMaxPlayers);
    Serialize(w);
    return SplitSubHasher::HashBytes(w.Data(), SplitSubHasher::kSeedSensors);
}

}  // namespace iron_horizon::sim
