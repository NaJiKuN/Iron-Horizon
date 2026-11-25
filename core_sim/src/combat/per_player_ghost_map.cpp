#include "iron_horizon/combat/per_player_ghost_map.hpp"

#include <algorithm>

#include "iron_horizon/serialization/split_sub_hasher.hpp"

namespace iron_horizon::sim {

void PerPlayerGhostMap::Clear() noexcept {
    for (auto& v : ghosts_) {
        v.clear();
    }
}

void PerPlayerGhostMap::UpdateFromVisual(const SensorGrid4Hz& sensors,
                                         const SparseSet<Entity>& entities) noexcept {
    for (uint8_t viewer = 0; viewer < kMaxPlayers; ++viewer) {
        auto& list = ghosts_[viewer];

        // 1. Prune ghosts ONLY if their tile is currently in live Visual and the structure is gone.
        list.erase(std::remove_if(list.begin(), list.end(),
                                  [&](const FrozenGhost& g) {
                                      const TileCoord center =
                                          TerrainGrid::WorldToTile({Fixed64::FromCm(g.pos_x_cm),
                                                                    Fixed64::FromCm(g.pos_y_cm)});
                                      if (!sensors.IsTileVisual(viewer, center.x, center.y)) {
                                          return false;  // Keep frozen! Zero FoW leak!
                                      }
                                      const Entity* live = entities.Find(g.entity_id);
                                      return (live == nullptr || !live->alive ||
                                              !live->is_structure || live->owner_slot == viewer);
                                  }),
                   list.end());

        // 2. Insert or refresh ghosts for every live enemy structure currently inside live Visual.
        for (const Entity& e : entities.Dense()) {
            if (!e.alive || !e.is_structure || e.owner_slot == viewer) {
                continue;
            }
            const TileCoord center = TerrainGrid::WorldToTile(e.pos);
            if (!sensors.IsTileVisual(viewer, center.x, center.y)) {
                continue;
            }

            FrozenGhost snap{};
            snap.entity_id = e.entity_id;
            snap.def_hash = e.def_hash;
            snap.archetype_bucket_id = e.archetype_bucket_id;
            snap.owner_slot = e.owner_slot;
            snap.footprint_w = e.footprint_w;
            snap.footprint_h = e.footprint_h;
            snap.pos_x_cm = e.pos.x.ToCm();
            snap.pos_y_cm = e.pos.y.ToCm();
            snap.pos_z_cm = e.pos_z_cm;
            snap.hull_yaw_cdeg = e.hull_yaw_cdeg;
            snap.hp_ratio_bps =
                e.max_hp > 0
                    ? static_cast<uint16_t>(std::clamp<int64_t>(
                          (static_cast<int64_t>(e.hp) * 10000LL) / e.max_hp, 0, 10000))
                    : 0U;
            snap.build_progress_bps = e.build_progress_bps;
            snap.anchor_tile = e.footprint_origin;

            const auto it = std::lower_bound(
                list.begin(), list.end(), e.entity_id,
                [](const FrozenGhost& g, uint32_t id) { return g.entity_id < id; });
            if (it != list.end() && it->entity_id == e.entity_id) {
                *it = snap;
            } else {
                list.insert(it, snap);
            }
        }
    }
}

const FrozenGhost* PerPlayerGhostMap::FindGhostNear(uint8_t viewer_slot, int32_t x_cm, int32_t y_cm,
                                                    int32_t max_dist_cm) const noexcept {
    if (viewer_slot >= kMaxPlayers) {
        return nullptr;
    }
    const int64_t max_d2 = static_cast<int64_t>(max_dist_cm) * max_dist_cm;
    const FrozenGhost* best = nullptr;
    int64_t best_d2 = max_d2 + 1LL;
    for (const FrozenGhost& g : ghosts_[viewer_slot]) {
        const int64_t dx = static_cast<int64_t>(g.pos_x_cm) - x_cm;
        const int64_t dy = static_cast<int64_t>(g.pos_y_cm) - y_cm;
        const int64_t d2 = dx * dx + dy * dy;
        if (d2 <= max_d2 && d2 < best_d2) {
            best_d2 = d2;
            best = &g;
        }
    }
    return best;
}

const FrozenGhost* PerPlayerGhostMap::FindGhostById(uint8_t viewer_slot,
                                                    uint32_t entity_id) const noexcept {
    if (viewer_slot >= kMaxPlayers) {
        return nullptr;
    }
    const auto& list = ghosts_[viewer_slot];
    const auto it = std::lower_bound(
        list.begin(), list.end(), entity_id,
        [](const FrozenGhost& g, uint32_t id) { return g.entity_id < id; });
    if (it != list.end() && it->entity_id == entity_id) {
        return &(*it);
    }
    return nullptr;
}

void PerPlayerGhostMap::Serialize(BinaryWriter& w) const noexcept {
    for (uint8_t p = 0; p < kMaxPlayers; ++p) {
        w.WriteU32(static_cast<uint32_t>(ghosts_[p].size()));
        for (const FrozenGhost& g : ghosts_[p]) {
            w.WriteU32(g.entity_id);
            w.WriteU32(g.def_hash);
            w.WriteU16(g.archetype_bucket_id);
            w.WriteU8(g.owner_slot);
            w.WriteU8(g.footprint_w);
            w.WriteU8(g.footprint_h);
            w.WriteI32(g.pos_x_cm);
            w.WriteI32(g.pos_y_cm);
            w.WriteI32(g.pos_z_cm);
            w.WriteI16(g.hull_yaw_cdeg);
            w.WriteU16(g.hp_ratio_bps);
            w.WriteU16(g.build_progress_bps);
            w.WriteI16(g.anchor_tile.x);
            w.WriteI16(g.anchor_tile.y);
        }
    }
}

bool PerPlayerGhostMap::Deserialize(BinaryReader& r) noexcept {
    Clear();
    for (uint8_t p = 0; p < kMaxPlayers; ++p) {
        uint32_t count = 0U;
        if (!r.ReadU32(count) || count > 1024U) {
            return false;
        }
        ghosts_[p].resize(count);
        for (uint32_t i = 0; i < count; ++i) {
            FrozenGhost& g = ghosts_[p][i];
            if (!r.ReadU32(g.entity_id) || !r.ReadU32(g.def_hash) ||
                !r.ReadU16(g.archetype_bucket_id) || !r.ReadU8(g.owner_slot) ||
                !r.ReadU8(g.footprint_w) || !r.ReadU8(g.footprint_h) || !r.ReadI32(g.pos_x_cm) ||
                !r.ReadI32(g.pos_y_cm) || !r.ReadI32(g.pos_z_cm) || !r.ReadI16(g.hull_yaw_cdeg) ||
                !r.ReadU16(g.hp_ratio_bps) || !r.ReadU16(g.build_progress_bps) ||
                !r.ReadI16(g.anchor_tile.x) || !r.ReadI16(g.anchor_tile.y)) {
                return false;
            }
        }
    }
    return true;
}

uint64_t PerPlayerGhostMap::ComputeHash() const noexcept {
    BinaryWriter w;
    Serialize(w);
    return SplitSubHasher::HashBytes(w.Data(), SplitSubHasher::kSeedSensors ^ 0xA5A55A5AU);
}

}  // namespace iron_horizon::sim
