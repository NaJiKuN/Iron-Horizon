#include "iron_horizon/world/economy_production.hpp"

#include <algorithm>
#include <limits>

#include "iron_horizon/combat/airfield_fsm.hpp"
#include "iron_horizon/serialization/split_sub_hasher.hpp"

namespace iron_horizon::sim {

namespace {

int32_t DistCm(FixedVec2 a, FixedVec2 b) noexcept {
    const Fixed64 dx = b.x - a.x;
    const Fixed64 dy = b.y - a.y;
    const Fixed64 d = Fixed64::Sqrt(dx * dx + dy * dy);
    return static_cast<int32_t>((d.raw * 100LL) >> Fixed64::kFracBits);
}

FixedVec2 FootprintCenterWorld(TileCoord origin, uint8_t w, uint8_t h) noexcept {
    const Fixed64 cx =
        Fixed64::FromMeters(origin.x * kTileSizeMeters) + Fixed64::FromRatio(w * kTileSizeMeters, 2);
    const Fixed64 cy =
        Fixed64::FromMeters(origin.y * kTileSizeMeters) + Fixed64::FromRatio(h * kTileSizeMeters, 2);
    return {cx, cy};
}

}  // namespace

void EconomyProduction::Clear() noexcept {
    for (auto& p : players_) {
        p = PlayerEconomyState{};
    }
    supply_nodes_.clear();
    prod_queues_.clear();
    global_revealed_mask_ = 0U;
    match_over_ = false;
    winner_slot_ = 0xFFU;
}

void EconomyProduction::InitPlayer(uint8_t player_slot, uint32_t faction_hash,
                                   uint32_t sub_commander_hash, int32_t starting_cash) noexcept {
    if (player_slot >= kMaxPlayers) {
        return;
    }
    PlayerEconomyState& p = players_[player_slot];
    p = PlayerEconomyState{};
    p.cash = starting_cash;
    p.faction_hash = faction_hash;
    p.sub_commander_hash = sub_commander_hash;
    p.active_in_match = true;
}

void EconomyProduction::AddSupplyNode(TileCoord tile, int32_t remaining_cash) noexcept {
    SupplyNode n{};
    n.tile = tile;
    n.pos = TerrainGrid::TileCenterWorld(tile.x, tile.y);
    n.remaining_cash = remaining_cash;
    supply_nodes_.push_back(n);
}

uint8_t EconomyProduction::TunnelWeightFor(const EntityDef& def) noexcept {
    if (def.armor_class == ArmorClass::InfantryUnarmored) {
        return 1U;
    }
    if (def.armor_class == ArmorClass::LightVehicleDrone) {
        return 1U;
    }
    if (def.armor_class == ArmorClass::HeavyArmor) {
        return def.rvo_mass >= 8U ? 4U : 2U;
    }
    return 4U;
}

bool EconomyProduction::HasPrerequisites(uint8_t player_slot, const EntityDef& def,
                                         const SparseSet<Entity>& entities) const noexcept {
    for (const uint32_t req_hash : def.prerequisite_hashes) {
        bool satisfied = false;
        for (const Entity& e : entities.Dense()) {
            if (e.alive && e.owner_slot == player_slot && !e.scaffold_active &&
                e.def_hash == req_hash) {
                satisfied = true;
                break;
            }
        }
        if (!satisfied) {
            return false;
        }
    }
    return true;
}

int32_t EconomyProduction::EffectiveCost(uint8_t player_slot, int32_t base_cost,
                                         const FactionRegistry& registry) const noexcept {
    if (player_slot >= kMaxPlayers || base_cost <= 0) {
        return base_cost;
    }
    const SubCommanderDef* sc = registry.FindSubCommander(players_[player_slot].sub_commander_hash);
    if (sc == nullptr) {
        return base_cost;
    }
    return static_cast<int32_t>((static_cast<int64_t>(base_cost) * sc->cost_mult_bps) / 10000LL);
}

int32_t EconomyProduction::PlayerDpsBonusBps(uint8_t player_slot,
                                             const FactionRegistry& registry) const noexcept {
    if (player_slot >= kMaxPlayers) {
        return 10000;
    }
    int64_t bps = 10000;
    if (const SubCommanderDef* sc =
            registry.FindSubCommander(players_[player_slot].sub_commander_hash)) {
        bps = (bps * sc->dps_mult_bps) / 10000LL;
    }
    if (const DoctrineDef* doc = registry.FindDoctrine(players_[player_slot].active_doctrine_hash)) {
        bps = (bps * doc->dps_mult_bps) / 10000LL;
    }
    return static_cast<int32_t>(bps);
}

int32_t EconomyProduction::PlayerSpeedBonusBps(uint8_t player_slot,
                                               const FactionRegistry& registry) const noexcept {
    if (player_slot >= kMaxPlayers) {
        return 10000;
    }
    int64_t bps = 10000;
    if (const SubCommanderDef* sc =
            registry.FindSubCommander(players_[player_slot].sub_commander_hash)) {
        bps = (bps * sc->speed_mult_bps) / 10000LL;
    }
    if (const DoctrineDef* doc = registry.FindDoctrine(players_[player_slot].active_doctrine_hash)) {
        bps = (bps * doc->speed_mult_bps) / 10000LL;
    }
    return static_cast<int32_t>(bps);
}

uint16_t EconomyProduction::PlayerFireRevealTicks(uint8_t player_slot, uint16_t base_ticks,
                                                  const FactionRegistry& registry) const noexcept {
    if (player_slot >= kMaxPlayers) {
        return base_ticks;
    }
    if (const DoctrineDef* doc = registry.FindDoctrine(players_[player_slot].active_doctrine_hash)) {
        if (doc->fire_reveal_ticks_override > 0U) {
            return doc->fire_reveal_ticks_override;
        }
    }
    return base_ticks;
}

int32_t EconomyProduction::PowerSpeedMultiplierBps(uint8_t power_state) const noexcept {
    if (power_state >= 2U) {
        return 4000;  // Total Blackout: -60% speed
    }
    if (power_state == 1U) {
        return 6000;  // Low Power: -40% speed
    }
    return 10000;
}

uint32_t EconomyProduction::PlaceScaffold(uint8_t player_slot, uint32_t def_hash, TileCoord origin,
                                          const FactionRegistry& registry,
                                          const TerrainGrid& terrain, const SensorGrid4Hz& sensors,
                                          const SparseSet<Entity>& entities,
                                          const EconomyCallbacks& cb) noexcept {
    if (player_slot >= kMaxPlayers || cb.spawn_entity == nullptr) {
        return 0U;
    }
    const EntityDef* def = registry.FindEntity(def_hash);
    if (def == nullptr || !def->is_structure) {
        return 0U;
    }
    if (!HasPrerequisites(player_slot, *def, entities)) {
        return 0U;
    }
    if (def->limit_per_player > 0U) {
        uint32_t existing = 0U;
        for (const Entity& e : entities.Dense()) {
            if (e.alive && e.owner_slot == player_slot && e.def_hash == def_hash) {
                ++existing;
            }
        }
        if (existing >= def->limit_per_player) {
            return 0U;
        }
    }

    // Validate footprint passability and non-overlapping tiles.
    for (int32_t dy = 0; dy < def->footprint_h; ++dy) {
        for (int32_t dx = 0; dx < def->footprint_w; ++dx) {
            const int32_t tx = origin.x + dx;
            const int32_t ty = origin.y + dy;
            if (!terrain.InBounds(tx, ty)) {
                return 0U;
            }
            const TilePacked4B t = terrain.At(tx, ty);
            if (!t.HasPassability(kPassGround) ||
                terrain.BuildingOccupancy()[terrain.TileIndex(tx, ty)] != 0U || t.IsFlooded()) {
                return 0U;
            }
        }
    }

    const FixedVec2 center = FootprintCenterWorld(origin, def->footprint_w, def->footprint_h);

    // Placement radius check:
    // - HFS forward TunnelNetwork outlet: anywhere in live Visual passable ground >= 10t from enemy HQ.
    // - Normal structures: within build_radius_tiles of any owned completed structure with build_radius_tiles > 0.
    if (def->traits.tunnel.enabled && !def->traits.tunnel.is_hub) {
        if (!sensors.IsTileVisual(player_slot, origin.x, origin.y)) {
            return 0U;
        }
        for (const Entity& e : entities.Dense()) {
            if (!e.alive || e.owner_slot == player_slot || !e.is_structure) {
                continue;
            }
            const EntityDef* edef = registry.FindEntity(e.def_hash);
            if (edef != nullptr && edef->build_radius_tiles >= 12U &&
                DistCm(center, e.pos) < def->traits.tunnel.min_enemy_hq_dist_cm) {
                return 0U;
            }
        }
    } else {
        bool within_build_radius = false;
        for (const Entity& e : entities.Dense()) {
            if (!e.alive || e.owner_slot != player_slot || !e.is_structure || e.scaffold_active) {
                continue;
            }
            const EntityDef* edef = registry.FindEntity(e.def_hash);
            if (edef != nullptr && edef->build_radius_tiles > 0U) {
                const int32_t radius_cm =
                    static_cast<int32_t>(edef->build_radius_tiles) * kTileSizeMeters * 100;
                if (DistCm(center, e.pos) <= radius_cm) {
                    within_build_radius = true;
                    break;
                }
            }
        }
        if (!within_build_radius) {
            return 0U;
        }
    }

    const int32_t eff_cost = EffectiveCost(player_slot, def->cost, registry);
    const int32_t down_payment =
        static_cast<int32_t>((static_cast<int64_t>(eff_cost) * kScaffoldDownPaymentBps) / 10000LL);
    PlayerEconomyState& p = players_[player_slot];
    if (p.cash < down_payment) {
        return 0U;
    }

    p.cash -= down_payment;
    const uint32_t eid = cb.spawn_entity(cb.user, player_slot, def_hash, center, true, origin);
    if (eid == 0U) {
        p.cash += down_payment;
        return 0U;
    }
    return eid;
}

bool EconomyProduction::CancelScaffold(uint8_t player_slot, uint32_t scaffold_id,
                                       SparseSet<Entity>& entities, TerrainGrid& terrain,
                                       const EconomyCallbacks& cb) noexcept {
    if (player_slot >= kMaxPlayers) {
        return false;
    }
    Entity* e = entities.Find(scaffold_id);
    if (e == nullptr || !e->alive || e->owner_slot != player_slot || !e->scaffold_active) {
        return false;
    }
    // Refund 80% of paid_so_far * (current_hp / current_max_hp).
    const int32_t cur_max = std::max(1, e->max_hp);
    const int32_t hp_clamped = std::clamp(e->hp, 0, cur_max);
    const int64_t refund = (static_cast<int64_t>(e->paid_so_far) * kCancelRefundBps * hp_clamped) /
                           (10000LL * cur_max);
    players_[player_slot].cash += static_cast<int32_t>(refund);

    terrain.RemoveBuildingFootprint(e->footprint_origin.x, e->footprint_origin.y, e->footprint_w,
                                    e->footprint_h);
    if (cb.destroy_entity != nullptr) {
        cb.destroy_entity(cb.user, scaffold_id);
    }
    return true;
}

bool EconomyProduction::SellStructure(uint8_t player_slot, uint32_t building_id,
                                      SparseSet<Entity>& entities, TerrainGrid& terrain,
                                      const FactionRegistry& registry,
                                      const EconomyCallbacks& cb) noexcept {
    if (player_slot >= kMaxPlayers) {
        return false;
    }
    Entity* e = entities.Find(building_id);
    if (e == nullptr || !e->alive || e->owner_slot != player_slot || !e->is_structure) {
        return false;
    }
    if (e->scaffold_active) {
        return CancelScaffold(player_slot, building_id, entities, terrain, cb);
    }
    const int32_t cur_max = std::max(1, e->max_hp);
    const int32_t hp_clamped = std::clamp(e->hp, 0, cur_max);
    const int64_t refund =
        (static_cast<int64_t>(e->cost_value) * kSellRefundBps * hp_clamped) / (10000LL * cur_max);
    players_[player_slot].cash += static_cast<int32_t>(refund);

    const EntityDef* def = registry.FindEntity(e->def_hash);
    if (def != nullptr && def->is_airfield) {
        AirfieldFsm::OnAirfieldDestroyed(building_id, player_slot, entities, registry);
    }
    RemoveQueueForBuilding(building_id);
    terrain.RemoveBuildingFootprint(e->footprint_origin.x, e->footprint_origin.y, e->footprint_w,
                                    e->footprint_h);
    if (cb.destroy_entity != nullptr) {
        cb.destroy_entity(cb.user, building_id);
    }
    return true;
}

BuildingProdQueue* EconomyProduction::FindOrCreateQueue(uint32_t building_id,
                                                        uint8_t owner_slot) noexcept {
    for (auto& q : prod_queues_) {
        if (q.building_id == building_id) {
            return &q;
        }
    }
    BuildingProdQueue q{};
    q.building_id = building_id;
    q.owner_slot = owner_slot;
    prod_queues_.push_back(q);
    std::sort(prod_queues_.begin(), prod_queues_.end(),
              [](const BuildingProdQueue& a, const BuildingProdQueue& b) {
                  return a.building_id < b.building_id;
              });
    for (auto& item : prod_queues_) {
        if (item.building_id == building_id) {
            return &item;
        }
    }
    return nullptr;
}

void EconomyProduction::RemoveQueueForBuilding(uint32_t building_id) noexcept {
    for (size_t i = 0; i < prod_queues_.size(); ++i) {
        if (prod_queues_[i].building_id == building_id) {
            const uint8_t owner = prod_queues_[i].owner_slot;
            if (owner < kMaxPlayers) {
                for (uint8_t k = 0U; k < prod_queues_[i].count; ++k) {
                    players_[owner].cash += prod_queues_[i].orders[k].paid_so_far;
                }
            }
            prod_queues_.erase(prod_queues_.begin() + static_cast<std::ptrdiff_t>(i));
            return;
        }
    }
}

bool EconomyProduction::EnqueueUnit(uint8_t player_slot, uint32_t unit_def_hash,
                                    const FactionRegistry& registry,
                                    const SparseSet<Entity>& entities) noexcept {
    if (player_slot >= kMaxPlayers) {
        return false;
    }
    const EntityDef* udef = registry.FindEntity(unit_def_hash);
    if (udef == nullptr || udef->is_structure || udef->produced_by_tag_hash == 0U) {
        return false;
    }
    if (!HasPrerequisites(player_slot, *udef, entities)) {
        return false;
    }

    // Auto Round-Robin: select owned completed matching producer with min remaining_ticks,
    // tie-broken strictly by building EntityId ASC.
    uint32_t best_building_id = 0U;
    uint32_t best_ticks = std::numeric_limits<uint32_t>::max();
    for (const Entity& e : entities.Dense()) {
        if (!e.alive || e.owner_slot != player_slot || !e.is_structure || e.scaffold_active ||
            e.emp_disabled_ticks > 0U) {
            continue;
        }
        const EntityDef* bdef = registry.FindEntity(e.def_hash);
        if (bdef == nullptr || bdef->producer_tag_hash != udef->produced_by_tag_hash) {
            continue;
        }
        uint32_t rem = 0U;
        uint8_t qcount = 0U;
        for (const auto& q : prod_queues_) {
            if (q.building_id == e.entity_id) {
                rem = q.TotalRemainingTicks();
                qcount = q.count;
                break;
            }
        }
        if (qcount >= BuildingProdQueue::kMaxQueueDepth) {
            continue;
        }
        if (rem < best_ticks || (rem == best_ticks && e.entity_id < best_building_id)) {
            best_ticks = rem;
            best_building_id = e.entity_id;
        }
    }

    if (best_building_id == 0U) {
        return false;
    }

    BuildingProdQueue* q = FindOrCreateQueue(best_building_id, player_slot);
    if (q == nullptr || q->count >= BuildingProdQueue::kMaxQueueDepth) {
        return false;
    }
    ProductionOrder order{};
    order.def_hash = unit_def_hash;
    order.total_ticks = std::max<uint16_t>(1U, udef->build_ticks);
    order.remaining_ticks = order.total_ticks;
    order.total_cost = EffectiveCost(player_slot, udef->cost, registry);
    order.paid_so_far = 0;
    q->orders[q->count++] = order;
    return true;
}

bool EconomyProduction::CancelUnitOrder(uint8_t player_slot, uint32_t unit_def_hash) noexcept {
    if (player_slot >= kMaxPlayers) {
        return false;
    }
    // Cancel last matching order across this player's queues (deterministic reverse scan).
    for (size_t qi = prod_queues_.size(); qi > 0U; --qi) {
        BuildingProdQueue& q = prod_queues_[qi - 1U];
        if (q.owner_slot != player_slot) {
            continue;
        }
        for (uint8_t oi = q.count; oi > 0U; --oi) {
            const uint8_t idx = static_cast<uint8_t>(oi - 1U);
            if (q.orders[idx].def_hash == unit_def_hash) {
                players_[player_slot].cash += q.orders[idx].paid_so_far;
                for (uint8_t k = idx; k + 1U < q.count; ++k) {
                    q.orders[k] = q.orders[k + 1U];
                }
                --q.count;
                return true;
            }
        }
    }
    return false;
}

void EconomyProduction::SetRallyPoint(uint8_t player_slot, uint32_t building_or_cat_id,
                                      bool per_building_override, FixedVec2 rally_pos,
                                      SparseSet<Entity>& entities) noexcept {
    if (player_slot >= kMaxPlayers) {
        return;
    }
    if (per_building_override) {
        if (Entity* b = entities.Find(building_or_cat_id)) {
            if (b->alive && b->owner_slot == player_slot && b->is_structure) {
                b->has_rally_override = true;
                b->rally_override_pos = rally_pos;
            }
        }
        return;
    }
    const uint32_t cat_idx = building_or_cat_id < 4U ? building_or_cat_id : 0U;
    players_[player_slot].category_rally_points[cat_idx] = rally_pos;
    players_[player_slot].has_category_rally[cat_idx] = true;
}

bool EconomyProduction::ToggleOvercharge(uint8_t player_slot, uint32_t building_id,
                                         SparseSet<Entity>& entities) noexcept {
    if (player_slot >= kMaxPlayers) {
        return false;
    }
    Entity* b = entities.Find(building_id);
    if (b == nullptr || !b->alive || b->owner_slot != player_slot || !b->is_structure ||
        b->scaffold_active) {
        return false;
    }
    b->overcharge_active = !b->overcharge_active;
    return true;
}

bool EconomyProduction::DeployOrPackMcr(uint8_t player_slot, uint32_t entity_id,
                                        SparseSet<Entity>& entities,
                                        const FactionRegistry& registry) noexcept {
    if (player_slot >= kMaxPlayers) {
        return false;
    }
    Entity* e = entities.Find(entity_id);
    if (e == nullptr || !e->alive || e->owner_slot != player_slot || e->scaffold_active ||
        e->mcr_transforming || e->emp_disabled_ticks > 0U) {
        return false;
    }
    const EntityDef* def = registry.FindEntity(e->def_hash);
    if (def == nullptr || !def->traits.mcr_deploy.enabled) {
        return false;
    }
    e->mcr_transforming = true;
    e->mcr_transform_ticks = def->traits.mcr_deploy.transform_ticks;
    e->has_goal = false;
    return true;
}

bool EconomyProduction::StartBridgeRepair(uint8_t player_slot, uint32_t engineer_id,
                                          uint8_t bridge_struct_id, SparseSet<Entity>& entities,
                                          const FactionRegistry& registry,
                                          const TerrainGrid& terrain) noexcept {
    if (player_slot >= kMaxPlayers || bridge_struct_id == 0U || bridge_struct_id > 15U) {
        return false;
    }
    if (terrain.IsBridgeIntact(bridge_struct_id)) {
        return false;
    }
    Entity* eng = entities.Find(engineer_id);
    if (eng == nullptr || !eng->alive || eng->owner_slot != player_slot) {
        return false;
    }
    const EntityDef* def = registry.FindEntity(eng->def_hash);
    if (def == nullptr || !def->is_engineer) {
        return false;
    }
    if (players_[player_slot].cash < kBridgeRepairCost) {
        return false;
    }
    players_[player_slot].cash -= kBridgeRepairCost;
    eng->bridge_repair_struct_id = bridge_struct_id;
    eng->bridge_repair_ticks = kBridgeRepairTicks;
    eng->has_goal = false;
    return true;
}

bool EconomyProduction::ExecuteEngineerCapture(uint8_t player_slot, uint32_t engineer_id,
                                               uint32_t target_id, SparseSet<Entity>& entities,
                                               const FactionRegistry& registry,
                                               const EconomyCallbacks& cb) noexcept {
    if (player_slot >= kMaxPlayers) {
        return false;
    }
    Entity* eng = entities.Find(engineer_id);
    Entity* tgt = entities.Find(target_id);
    if (eng == nullptr || tgt == nullptr || !eng->alive || !tgt->alive ||
        eng->owner_slot != player_slot || !tgt->is_structure || tgt->owner_slot == player_slot) {
        return false;
    }
    const EntityDef* edef = registry.FindEntity(eng->def_hash);
    if (edef == nullptr || !edef->is_engineer) {
        return false;
    }
    if (DistCm(eng->pos, tgt->pos) > 900) {
        return false;
    }
    RemoveQueueForBuilding(tgt->entity_id);
    tgt->owner_slot = player_slot;
    tgt->original_owner_slot = player_slot;
    if (cb.destroy_entity != nullptr) {
        cb.destroy_entity(cb.user, engineer_id);
    }
    return true;
}

bool EconomyProduction::ExecuteInfiltration(uint8_t player_slot, uint32_t infiltrator_id,
                                            uint32_t target_id, SparseSet<Entity>& entities,
                                            const FactionRegistry& registry,
                                            const EconomyCallbacks& cb) noexcept {
    if (player_slot >= kMaxPlayers) {
        return false;
    }
    Entity* inf = entities.Find(infiltrator_id);
    Entity* tgt = entities.Find(target_id);
    if (inf == nullptr || tgt == nullptr || !inf->alive || !tgt->alive ||
        inf->owner_slot != player_slot || !tgt->is_structure || tgt->owner_slot == player_slot ||
        tgt->owner_slot >= kMaxPlayers) {
        return false;
    }
    const EntityDef* idef = registry.FindEntity(inf->def_hash);
    const EntityDef* tdef = registry.FindEntity(tgt->def_hash);
    if (idef == nullptr || !idef->is_infiltrator || tdef == nullptr ||
        tdef->traits.infiltrate_tag == InfiltrateTag::None) {
        return false;
    }
    if (DistCm(inf->pos, tgt->pos) > 900) {
        return false;
    }

    PlayerEconomyState& victim = players_[tgt->owner_slot];
    PlayerEconomyState& actor = players_[player_slot];
    switch (tdef->traits.infiltrate_tag) {
        case InfiltrateTag::Power:
            victim.blackout_infiltrate_ticks = PlayerEconomyState::kInfiltratePowerTicks;
            break;
        case InfiltrateTag::Refinery: {
            const int32_t steal = std::min<int32_t>(2000, victim.cash / 4);
            victim.cash -= steal;
            actor.cash += steal;
            break;
        }
        case InfiltrateTag::Superweapon:
            victim.superweapon_remaining_ticks += 1800U;
            break;
        case InfiltrateTag::Production:
            actor.veteran_production_ticks = PlayerEconomyState::kInfiltrateProdTicks;
            break;
        case InfiltrateTag::StrategyCenter:
            victim.infiltrated_reveal_ticks = PlayerEconomyState::kInfiltrateRevealTicks;
            AwardKillXp(player_slot, 1500);
            break;
        case InfiltrateTag::None:
            return false;
    }

    if (cb.destroy_entity != nullptr) {
        cb.destroy_entity(cb.user, infiltrator_id);
    }
    return true;
}

bool EconomyProduction::EnterTunnelNetwork(uint8_t player_slot, uint32_t unit_id,
                                           uint32_t tunnel_id, SparseSet<Entity>& entities,
                                           const FactionRegistry& registry) noexcept {
    if (player_slot >= kMaxPlayers) {
        return false;
    }
    Entity* unit = entities.Find(unit_id);
    Entity* tunnel = entities.Find(tunnel_id);
    if (unit == nullptr || tunnel == nullptr || !unit->alive || !tunnel->alive ||
        unit->owner_slot != player_slot || tunnel->owner_slot != player_slot ||
        unit->is_structure || unit->in_tunnel_network || tunnel->scaffold_active) {
        return false;
    }
    const EntityDef* tdef = registry.FindEntity(tunnel->def_hash);
    const EntityDef* udef = registry.FindEntity(unit->def_hash);
    if (tdef == nullptr || !tdef->traits.tunnel.enabled || udef == nullptr ||
        udef->altitude_layer != AltitudeLayer::Ground) {
        return false;
    }
    PlayerEconomyState& p = players_[player_slot];
    const uint8_t weight = TunnelWeightFor(*udef);
    if (p.tunnel_pocket_count >= PlayerEconomyState::kMaxTunnelPocket ||
        static_cast<uint32_t>(p.tunnel_weight_used) + weight > kMaxTunnelWeightSlots) {
        return false;
    }

    p.tunnel_pocket_ids[p.tunnel_pocket_count++] = unit_id;
    p.tunnel_weight_used = static_cast<uint8_t>(p.tunnel_weight_used + weight);
    unit->in_tunnel_network = true;
    unit->has_goal = false;
    unit->vel = {Fixed64::Zero(), Fixed64::Zero()};
    return true;
}

bool EconomyProduction::ExitTunnelNetwork(uint8_t player_slot, uint32_t tunnel_id,
                                          SparseSet<Entity>& entities,
                                          const FactionRegistry& registry) noexcept {
    if (player_slot >= kMaxPlayers) {
        return false;
    }
    Entity* tunnel = entities.Find(tunnel_id);
    if (tunnel == nullptr || !tunnel->alive || tunnel->owner_slot != player_slot ||
        tunnel->scaffold_active || tunnel->tunnel_exit_cooldown > 0U) {
        return false;
    }
    const EntityDef* tdef = registry.FindEntity(tunnel->def_hash);
    if (tdef == nullptr || !tdef->traits.tunnel.enabled) {
        return false;
    }
    PlayerEconomyState& p = players_[player_slot];
    if (p.tunnel_pocket_count == 0U) {
        return false;
    }

    // Pop FIFO unit from shared tunnel pocket (1 entity / 12t per tunnel mouth).
    const uint32_t unit_id = p.tunnel_pocket_ids[0];
    for (uint8_t i = 0U; i + 1U < p.tunnel_pocket_count; ++i) {
        p.tunnel_pocket_ids[i] = p.tunnel_pocket_ids[i + 1U];
    }
    --p.tunnel_pocket_count;
    p.tunnel_pocket_ids[p.tunnel_pocket_count] = 0U;

    if (Entity* unit = entities.Find(unit_id)) {
        const EntityDef* udef = registry.FindEntity(unit->def_hash);
        if (udef != nullptr) {
            const uint8_t weight = TunnelWeightFor(*udef);
            p.tunnel_weight_used =
                p.tunnel_weight_used >= weight ? static_cast<uint8_t>(p.tunnel_weight_used - weight)
                                               : 0U;
        }
        unit->in_tunnel_network = false;
        unit->pos = {tunnel->pos.x + Fixed64::FromMeters(3), tunnel->pos.y};
    }
    tunnel->tunnel_exit_cooldown = kTunnelExitThrottleTicks;
    return true;
}

bool EconomyProduction::ResearchDoctrine(uint8_t player_slot, uint32_t doctrine_hash,
                                         const FactionRegistry& registry) noexcept {
    if (player_slot >= kMaxPlayers) {
        return false;
    }
    PlayerEconomyState& p = players_[player_slot];
    if (p.active_doctrine_hash != 0U || p.doctrine_research_hash != 0U) {
        return false;  // Mutually exclusive, once per match
    }
    const DoctrineDef* doc = registry.FindDoctrine(doctrine_hash);
    if (doc == nullptr || p.cash < doc->cost) {
        return false;
    }
    p.cash -= doc->cost;
    p.doctrine_research_hash = doctrine_hash;
    p.doctrine_remaining_ticks = doc->research_ticks;
    return true;
}

bool EconomyProduction::CastGeneralPower(uint32_t current_tick, uint8_t player_slot,
                                         uint32_t power_hash, FixedVec2 target_pos,
                                         const FactionRegistry& registry,
                                         const SensorGrid4Hz& sensors,
                                         const BalanceMatrix& balance, const TerrainGrid& terrain,
                                         SparseSet<Entity>& entities, Ballistics384& ballistics,
                                         const EconomyCallbacks& cb) noexcept {
    if (player_slot >= kMaxPlayers) {
        return false;
    }
    const GeneralPowerDef* gp = registry.FindGeneralPower(power_hash);
    if (gp == nullptr || !gp->trait.enabled) {
        return false;
    }
    PlayerEconomyState& p = players_[player_slot];
    if (p.commander_xp_points < gp->trait.xp_cost) {
        return false;
    }
    const TileCoord tc = TerrainGrid::WorldToTile(target_pos);
    if (gp->trait.requires_live_visual && !sensors.IsTileVisual(player_slot, tc.x, tc.y)) {
        return false;
    }

    // Check cooldown slot.
    GeneralPowerCooldown* cd_slot = nullptr;
    for (auto& cd : p.power_cooldowns) {
        if (cd.power_hash == power_hash) {
            if (cd.remaining_ticks > 0U) {
                return false;
            }
            cd_slot = &cd;
            break;
        }
        if (cd.power_hash == 0U && cd_slot == nullptr) {
            cd_slot = &cd;
        }
    }
    if (cd_slot == nullptr) {
        return false;
    }

    p.commander_xp_points = static_cast<uint8_t>(p.commander_xp_points - gp->trait.xp_cost);
    cd_slot->power_hash = power_hash;
    cd_slot->remaining_ticks = gp->trait.cooldown_ticks;

    CombatEventSink sink{cb.on_vfx, cb.on_audio, nullptr, cb.user};
    switch (gp->trait.mode) {
        case GeneralPowerMode::FieldRepairDrones:
            for (Entity& e : entities.Dense()) {
                if (e.alive && e.owner_slot == player_slot &&
                    DistCm(e.pos, target_pos) <= gp->trait.radius_cm) {
                    e.hp = std::min(e.max_hp, e.hp + e.max_hp / 3);
                    e.SyncSquadAlive();
                }
            }
            break;
        case GeneralPowerMode::GlideStrike:
        case GeneralPowerMode::ClusterMineDrop:
        case GeneralPowerMode::EmpSwarmOverload: {
            WeaponTraitBundle traits{};
            if (gp->trait.mode == GeneralPowerMode::EmpSwarmOverload) {
                traits.emp_pulse.enabled = true;
                traits.emp_pulse.radius_cm = gp->trait.radius_cm;
                traits.emp_pulse.disable_ticks = 60U;
            }
            ballistics.ApplyAreaDamage(current_tick, 0U, player_slot, target_pos,
                                       gp->trait.radius_cm, gp->trait.damage,
                                       DamageType::ArtilleryHeSiege, false, false, 10000, traits,
                                       balance, registry, terrain, entities, sink);
            break;
        }
        case GeneralPowerMode::AirborneDrop:
        case GeneralPowerMode::TunnelAmbushPod:
            if (cb.spawn_entity != nullptr && gp->trait.spawn_def_hash != 0U) {
                for (uint8_t i = 0U; i < gp->trait.spawn_count; ++i) {
                    const FixedVec2 offset{
                        target_pos.x + Fixed64::FromMeters(static_cast<int32_t>(i) * 2 - 1),
                        target_pos.y};
                    cb.spawn_entity(cb.user, player_slot, gp->trait.spawn_def_hash, offset, false,
                                    tc);
                }
            }
            break;
        case GeneralPowerMode::ReconSweep:
        case GeneralPowerMode::BastionOverdrive:
        case GeneralPowerMode::None:
            break;
    }
    return true;
}

bool EconomyProduction::LaunchSuperweapon(uint32_t current_tick, uint8_t player_slot,
                                          FixedVec2 target_pos, FixedVec2 aux_pos,
                                          const FactionRegistry& registry,
                                          const BalanceMatrix& balance, const TerrainGrid& terrain,
                                          SparseSet<Entity>& entities, Ballistics384& ballistics,
                                          const EconomyCallbacks& cb) noexcept {
    if (player_slot >= kMaxPlayers) {
        return false;
    }
    PlayerEconomyState& p = players_[player_slot];
    if (p.superweapon_entity_id == 0U || p.superweapon_remaining_ticks > 0U || p.power_state >= 2U) {
        return false;
    }
    const Entity* sw_ent = entities.Find(p.superweapon_entity_id);
    if (sw_ent == nullptr || !sw_ent->alive || sw_ent->scaffold_active ||
        sw_ent->emp_disabled_ticks > 0U) {
        return false;
    }
    const EntityDef* sw_def = registry.FindEntity(sw_ent->def_hash);
    if (sw_def == nullptr || !sw_def->traits.superweapon.enabled) {
        return false;
    }
    const SuperweaponTrait& sw = sw_def->traits.superweapon;
    p.superweapon_remaining_ticks = sw.countdown_ticks;

    WeaponTraitBundle traits{};
    if (sw.emp_ticks > 0U) {
        traits.emp_pulse.enabled = true;
        traits.emp_pulse.radius_cm = sw.radius_cm;
        traits.emp_pulse.disable_ticks = sw.emp_ticks;
    }
    if (sw.hazmat_ticks > 0U) {
        traits.hazmat_zone.enabled = true;
        traits.hazmat_zone.radius_cm = sw.radius_cm;
        traits.hazmat_zone.duration_ticks = sw.hazmat_ticks;
        traits.hazmat_zone.dps_per_tick = 4;
    }
    CombatEventSink sink{cb.on_vfx, cb.on_audio, nullptr, cb.user};

    const DamageType dt = (sw.mode == SuperweaponMode::SweepingBeam) ? DamageType::HelionArcEnergy
                                                                     : DamageType::ArtilleryHeSiege;
    (void)aux_pos;
    ballistics.ApplyAreaDamage(current_tick, sw_ent->entity_id, player_slot, target_pos,
                               sw.radius_cm, sw.total_damage, dt, true, true, 10000, traits,
                               balance, registry, terrain, entities, sink);
    return true;
}

void EconomyProduction::SurrenderPlayer(uint8_t player_slot) noexcept {
    if (player_slot < kMaxPlayers) {
        players_[player_slot].surrendered = true;
        players_[player_slot].eliminated = true;
    }
}

void EconomyProduction::AwardKillXp(uint8_t killer_slot, int32_t victim_cost) noexcept {
    if (killer_slot >= kMaxPlayers || victim_cost <= 0) {
        return;
    }
    PlayerEconomyState& p = players_[killer_slot];
    p.commander_xp_accum += victim_cost;
    while (p.commander_xp_accum >= 1500 && p.commander_xp_points < 10U) {
        p.commander_xp_accum -= 1500;
        ++p.commander_xp_points;
    }
}

void EconomyProduction::ReleaseHarvesterFromNode(uint32_t harvester_id) noexcept {
    for (auto& node : supply_nodes_) {
        for (uint32_t& slot : node.active_harvesters) {
            if (slot == harvester_id) {
                slot = 0U;
            }
        }
    }
}

void EconomyProduction::ReleaseHarvesterFromDock(uint32_t harvester_id,
                                                 SparseSet<Entity>& entities) noexcept {
    for (Entity& e : entities.Dense()) {
        if (!e.is_structure) {
            continue;
        }
        for (uint32_t& occ : e.refinery_dock_occupants) {
            if (occ == harvester_id) {
                occ = 0U;
            }
        }
    }
}

void EconomyProduction::OnEntityDestroyed(const Entity& victim, SparseSet<Entity>& entities,
                                          const FactionRegistry& registry) noexcept {
    if (victim.is_structure) {
        RemoveQueueForBuilding(victim.entity_id);
        if (victim.owner_slot < kMaxPlayers &&
            players_[victim.owner_slot].superweapon_entity_id == victim.entity_id) {
            players_[victim.owner_slot].superweapon_entity_id = 0U;
            players_[victim.owner_slot].superweapon_remaining_ticks = 0U;
        }
        // Release docked harvesters back to Idle so they never deadlock.
        for (uint32_t hid : victim.refinery_dock_occupants) {
            if (hid != 0U) {
                if (Entity* h = entities.Find(hid)) {
                    h->harvester_refinery_id = 0U;
                    h->assigned_dock_bay = 0xFFU;
                    h->harvester_state =
                        h->harvester_cargo > 0 ? HarvesterState::MovingToRefinery : HarvesterState::Idle;
                }
            }
        }
        // If all tunnels for this player are destroyed, units inside tunnel pocket are lost cleanly.
        const EntityDef* vdef = registry.FindEntity(victim.def_hash);
        if (vdef != nullptr && vdef->traits.tunnel.enabled && victim.owner_slot < kMaxPlayers) {
            bool any_tunnel_left = false;
            for (const Entity& e : entities.Dense()) {
                if (e.alive && e.entity_id != victim.entity_id &&
                    e.owner_slot == victim.owner_slot && !e.scaffold_active) {
                    const EntityDef* ed = registry.FindEntity(e.def_hash);
                    if (ed != nullptr && ed->traits.tunnel.enabled) {
                        any_tunnel_left = true;
                        break;
                    }
                }
            }
            if (!any_tunnel_left) {
                PlayerEconomyState& p = players_[victim.owner_slot];
                for (uint8_t i = 0U; i < p.tunnel_pocket_count; ++i) {
                    if (Entity* u = entities.Find(p.tunnel_pocket_ids[i])) {
                        u->alive = false;
                        u->hp = 0;
                    }
                }
                p.tunnel_pocket_count = 0U;
                p.tunnel_weight_used = 0U;
            }
        }
    } else {
        ReleaseHarvesterFromNode(victim.entity_id);
        ReleaseHarvesterFromDock(victim.entity_id, entities);
    }
}

void EconomyProduction::RecomputePower(const SparseSet<Entity>& entities,
                                       const FactionRegistry& registry) noexcept {
    for (uint8_t slot = 0U; slot < kMaxPlayers; ++slot) {
        players_[slot].power_produced = 0;
        players_[slot].power_consumed = 0;
    }

    for (const Entity& e : entities.Dense()) {
        if (!e.alive || !e.is_structure || e.scaffold_active || e.owner_slot >= kMaxPlayers) {
            continue;
        }
        const EntityDef* def = registry.FindEntity(e.def_hash);
        if (def == nullptr) {
            continue;
        }
        if (def->power_delta > 0) {
            if (e.emp_disabled_ticks == 0U) {
                int32_t prod = def->power_delta;
                if (e.overcharge_active) {
                    prod = static_cast<int32_t>((static_cast<int64_t>(prod) * 13500LL) / 10000LL);
                }
                players_[e.owner_slot].power_produced += prod;
            }
        } else if (def->power_delta < 0) {
            players_[e.owner_slot].power_consumed += -def->power_delta;
        }
    }

    for (uint8_t slot = 0U; slot < kMaxPlayers; ++slot) {
        PlayerEconomyState& p = players_[slot];
        if (p.blackout_infiltrate_ticks > 0U ||
            (p.power_consumed > 0 && p.power_produced * 2 < p.power_consumed)) {
            p.power_state = 2U;  // Total Blackout (<50% or infiltrated)
        } else if (p.power_consumed <= 0 || p.power_produced >= p.power_consumed) {
            p.power_state = 0U;  // Normal (>=100%)
        } else {
            p.power_state = 1U;  // Low Power (50%..99%)
        }
    }
}

FixedVec2 EconomyProduction::ResolveSpawnRallyPos(uint8_t owner_slot, const Entity& producer,
                                                  ProductionCategory cat) const noexcept {
    if (producer.has_rally_override) {
        return producer.rally_override_pos;
    }
    const size_t cat_idx = static_cast<size_t>(cat);
    if (owner_slot < kMaxPlayers && cat_idx < 4U && players_[owner_slot].has_category_rally[cat_idx]) {
        return players_[owner_slot].category_rally_points[cat_idx];
    }
    return {producer.pos.x + Fixed64::FromMeters(4), producer.pos.y + Fixed64::FromMeters(4)};
}

void EconomyProduction::StepScaffoldsAndProduction(const FactionRegistry& registry,
                                                   SparseSet<Entity>& entities,
                                                   const EconomyCallbacks& cb) noexcept {
    // Process per-player proportional cash starvation across active scaffolds (2 lines) + unit queues.
    for (uint8_t slot = 0U; slot < kMaxPlayers; ++slot) {
        PlayerEconomyState& p = players_[slot];
        if (!p.active_in_match || p.eliminated) {
            continue;
        }
        const int32_t speed_bps = PowerSpeedMultiplierBps(p.power_state);

        // Identify up to 1 draining scaffold per construction line (0 = Base&Tech, 1 = Defense&Strat).
        std::array<uint32_t, 2> line_scaffolds{0U, 0U};
        for (const Entity& e : entities.Dense()) {
            if (!e.alive || e.owner_slot != slot || !e.scaffold_active) {
                continue;
            }
            const uint8_t line = e.scaffold_line < 2U ? e.scaffold_line : 0U;
            if (line_scaffolds[line] == 0U || e.entity_id < line_scaffolds[line]) {
                line_scaffolds[line] = e.entity_id;
            }
        }

        // Compute total desired cash drain this tick across active scaffolds + active unit queues.
        int32_t total_desired_drain = 0;
        std::array<int32_t, 2> scaffold_drain{0, 0};
        for (size_t l = 0; l < 2U; ++l) {
            if (line_scaffolds[l] == 0U) {
                continue;
            }
            const Entity* s = entities.Find(line_scaffolds[l]);
            if (s == nullptr) {
                continue;
            }
            const EntityDef* sdef = registry.FindEntity(s->def_hash);
            if (sdef == nullptr) {
                continue;
            }
            const int32_t remaining_cost = std::max(0, s->cost_value - s->paid_so_far);
            const int32_t build_ticks =
                std::max<int32_t>(1, s->is_tunnel_drill_scaffold ? kTunnelDrillTicks : sdef->build_ticks);
            const int32_t raw_drain = std::max(
                1, static_cast<int32_t>((static_cast<int64_t>(s->cost_value) * 8500LL * speed_bps) /
                                        (10000LL * 10000LL * build_ticks)));
            scaffold_drain[l] = std::min(remaining_cost, raw_drain);
            total_desired_drain += scaffold_drain[l];
        }

        for (const auto& q : prod_queues_) {
            if (q.owner_slot != slot || q.count == 0U) {
                continue;
            }
            const Entity* b = entities.Find(q.building_id);
            if (b == nullptr || !b->alive || b->emp_disabled_ticks > 0U) {
                continue;
            }
            const ProductionOrder& ord = q.orders[0];
            const int32_t rem_cost = std::max(0, ord.total_cost - ord.paid_so_far);
            const int32_t raw_drain = std::max(
                1, static_cast<int32_t>((static_cast<int64_t>(ord.total_cost) * speed_bps) /
                                        (10000LL * std::max<int32_t>(1, ord.total_ticks))));
            total_desired_drain += std::min(rem_cost, raw_drain);
        }

        // Proportional starvation factor in bps [0..10000] when cash < total_desired_drain.
        int32_t budget_scale_bps = 10000;
        if (total_desired_drain > 0 && p.cash < total_desired_drain) {
            budget_scale_bps = static_cast<int32_t>(
                (static_cast<int64_t>(std::max(0, p.cash)) * 10000LL) / total_desired_drain);
        }

        // Advance active scaffolds.
        for (size_t l = 0; l < 2U; ++l) {
            if (line_scaffolds[l] == 0U) {
                continue;
            }
            Entity* s = entities.Find(line_scaffolds[l]);
            if (s == nullptr || !s->alive) {
                continue;
            }
            const EntityDef* sdef = registry.FindEntity(s->def_hash);
            if (sdef == nullptr) {
                continue;
            }
            const int32_t pay =
                static_cast<int32_t>((static_cast<int64_t>(scaffold_drain[l]) * budget_scale_bps) /
                                     10000LL);
            const int32_t rem_cost = std::max(0, s->cost_value - s->paid_so_far);
            if (rem_cost > 0 && pay <= 0) {
                continue;  // Starved at $0 cash
            }
            const int32_t actual_pay = std::min(p.cash, std::min(rem_cost, pay));
            p.cash -= actual_pay;
            s->paid_so_far += actual_pay;

            const int32_t build_ticks =
                std::max<int32_t>(1, s->is_tunnel_drill_scaffold ? kTunnelDrillTicks : sdef->build_ticks);
            const int32_t step_bps = std::max<int32_t>(
                1, static_cast<int32_t>((8500LL * speed_bps * budget_scale_bps) /
                                        (10000LL * 10000LL * build_ticks)));
            const uint16_t prev_prog = s->build_progress_bps;
            s->build_progress_bps = static_cast<uint16_t>(
                std::min<int32_t>(10000, static_cast<int32_t>(s->build_progress_bps) + step_bps));

            // Scale HP proportionally with build progress delta.
            const int32_t delta_hp = static_cast<int32_t>(
                (static_cast<int64_t>(s->max_hp) * (s->build_progress_bps - prev_prog)) / 10000LL);
            s->hp = std::min(s->max_hp, s->hp + delta_hp);

            if (s->build_progress_bps >= 10000U && s->paid_so_far >= s->cost_value) {
                s->scaffold_active = false;
                s->build_progress_bps = 10000U;
                s->is_tunnel_drill_scaffold = false;
                // Refinery completion spawns free Harvester if configured.
                if (sdef->is_refinery && sdef->free_harvester_hash != 0U &&
                    cb.spawn_entity != nullptr) {
                    const FixedVec2 spawn_pos{s->pos.x + Fixed64::FromMeters(4), s->pos.y};
                    const uint32_t hid = cb.spawn_entity(cb.user, slot, sdef->free_harvester_hash,
                                                         spawn_pos, false, s->footprint_origin);
                    if (Entity* h = entities.Find(hid)) {
                        h->harvester_refinery_id = s->entity_id;
                    }
                }
                // Superweapon completion starts countdown.
                if (sdef->traits.superweapon.enabled) {
                    p.superweapon_entity_id = s->entity_id;
                    p.superweapon_remaining_ticks = sdef->traits.superweapon.countdown_ticks;
                }
            }
        }

        // Advance active unit production queues.
        for (auto& q : prod_queues_) {
            if (q.owner_slot != slot || q.count == 0U) {
                continue;
            }
            Entity* b = entities.Find(q.building_id);
            if (b == nullptr || !b->alive || b->emp_disabled_ticks > 0U) {
                continue;
            }
            ProductionOrder& ord = q.orders[0];
            const int32_t rem_cost = std::max(0, ord.total_cost - ord.paid_so_far);
            const int32_t raw_drain = std::max(
                1, static_cast<int32_t>((static_cast<int64_t>(ord.total_cost) * speed_bps) /
                                        (10000LL * std::max<int32_t>(1, ord.total_ticks))));
            const int32_t pay = static_cast<int32_t>(
                (static_cast<int64_t>(std::min(rem_cost, raw_drain)) * budget_scale_bps) / 10000LL);
            if (rem_cost > 0 && pay <= 0) {
                continue;  // Starved at $0 cash
            }
            const int32_t actual_pay = std::min(p.cash, std::min(rem_cost, pay));
            p.cash -= actual_pay;
            ord.paid_so_far += actual_pay;

            const uint16_t progress_step = static_cast<uint16_t>(
                std::max<int32_t>(1, (speed_bps * budget_scale_bps) / (10000 * 10000)));
            // Under Low Power / Blackout, slow down by accumulating fractional rate deterministically.
            if (speed_bps >= 10000 || (ord.remaining_ticks % 2U == 0U) ||
                (speed_bps >= 6000 && (ord.remaining_ticks % 5U != 0U))) {
                ord.remaining_ticks =
                    ord.remaining_ticks > progress_step
                        ? static_cast<uint16_t>(ord.remaining_ticks - progress_step)
                        : 0U;
            }

            if (ord.remaining_ticks == 0U && ord.paid_so_far >= ord.total_cost) {
                const uint32_t unit_def_hash = ord.def_hash;
                for (uint8_t k = 0U; k + 1U < q.count; ++k) {
                    q.orders[k] = q.orders[k + 1U];
                }
                --q.count;

                if (cb.spawn_entity != nullptr) {
                    const EntityDef* udef = registry.FindEntity(unit_def_hash);
                    const FixedVec2 spawn_pos{b->pos.x + Fixed64::FromMeters(3),
                                              b->pos.y + Fixed64::FromMeters(2)};
                    const uint32_t uid = cb.spawn_entity(cb.user, slot, unit_def_hash, spawn_pos,
                                                         false, b->footprint_origin);
                    if (Entity* u = entities.Find(uid)) {
                        if (p.veteran_production_ticks > 0U && u->veterancy_rank == 0U) {
                            u->AddKillXp(u->cost_value);
                        }
                        if (udef != nullptr) {
                            if (udef->altitude_layer == AltitudeLayer::HighAlt) {
                                AirfieldFsm::BindToFreePad(*u, entities, registry);
                            } else if (!udef->traits.harvester.enabled) {
                                u->goal_pos = ResolveSpawnRallyPos(slot, *b, udef->production_category);
                                u->goal_tile = TerrainGrid::WorldToTile(u->goal_pos);
                                u->has_goal = true;
                            }
                        }
                    }
                }
            }
        }
    }
}

void EconomyProduction::StepHarvesters(const FactionRegistry& registry,
                                       SparseSet<Entity>& entities) noexcept {
    for (Entity& h : entities.Dense()) {
        if (!h.alive || h.is_structure || h.emp_disabled_ticks > 0U || h.in_tunnel_network) {
            continue;
        }
        const EntityDef* hdef = registry.FindEntity(h.def_hash);
        if (hdef == nullptr || !hdef->traits.harvester.enabled) {
            continue;
        }
        const HarvesterSpecTrait& spec = hdef->traits.harvester;

        auto find_best_node = [&]() -> SupplyNode* {
            SupplyNode* best = nullptr;
            int32_t best_dist = std::numeric_limits<int32_t>::max();
            for (auto& node : supply_nodes_) {
                if (node.remaining_cash <= 0) {
                    continue;
                }
                bool has_slot = false;
                for (uint32_t occ : node.active_harvesters) {
                    if (occ == 0U || occ == h.entity_id) {
                        has_slot = true;
                        break;
                    }
                }
                const int32_t d = DistCm(h.pos, node.pos) + (has_slot ? 0 : 1200);
                if (d < best_dist) {
                    best_dist = d;
                    best = &node;
                }
            }
            return best;
        };

        auto find_best_refinery = [&]() -> Entity* {
            Entity* best = nullptr;
            int32_t best_dist = std::numeric_limits<int32_t>::max();
            for (Entity& r : entities.Dense()) {
                if (!r.alive || !r.is_structure || r.scaffold_active || r.owner_slot != h.owner_slot) {
                    continue;
                }
                const EntityDef* rdef = registry.FindEntity(r.def_hash);
                if (rdef == nullptr || !rdef->is_refinery) {
                    continue;
                }
                const bool free_bay =
                    (r.refinery_dock_occupants[0] == 0U || r.refinery_dock_occupants[0] == h.entity_id ||
                     r.refinery_dock_occupants[1] == 0U || r.refinery_dock_occupants[1] == h.entity_id);
                const int32_t d = DistCm(h.pos, r.pos) + (free_bay ? 0 : 900);
                if (d < best_dist) {
                    best_dist = d;
                    best = &r;
                }
            }
            return best;
        };

        // Reset RVO mass unless docking inside apron.
        h.rvo_mass = hdef->rvo_mass;

        switch (h.harvester_state) {
            case HarvesterState::Idle: {
                if (SupplyNode* node = find_best_node()) {
                    h.harvester_node_tile = node->tile;
                    h.goal_pos = node->pos;
                    h.goal_tile = node->tile;
                    h.has_goal = true;
                    h.harvester_state = HarvesterState::MovingToNode;
                }
                break;
            }
            case HarvesterState::MovingToNode: {
                SupplyNode* target_node = nullptr;
                for (auto& node : supply_nodes_) {
                    if (node.tile == h.harvester_node_tile && node.remaining_cash > 0) {
                        target_node = &node;
                        break;
                    }
                }
                if (target_node == nullptr) {
                    // Auto-seek nearest non-empty node on depletion.
                    h.harvester_state = HarvesterState::Idle;
                    break;
                }
                if (DistCm(h.pos, target_node->pos) <= 450) {
                    // Claim one of the 3 concurrent gather slots.
                    bool claimed = false;
                    for (uint32_t& occ : target_node->active_harvesters) {
                        if (occ == h.entity_id || occ == 0U) {
                            occ = h.entity_id;
                            claimed = true;
                            break;
                        }
                    }
                    if (claimed) {
                        h.has_goal = false;
                        h.harvester_gather_ticks = spec.gather_ticks;
                        h.harvester_state = HarvesterState::Gathering;
                    }
                }
                break;
            }
            case HarvesterState::Gathering: {
                SupplyNode* target_node = nullptr;
                for (auto& node : supply_nodes_) {
                    if (node.tile == h.harvester_node_tile) {
                        target_node = &node;
                        break;
                    }
                }
                if (target_node == nullptr || target_node->remaining_cash <= 0) {
                    ReleaseHarvesterFromNode(h.entity_id);
                    h.harvester_state =
                        h.harvester_cargo > 0 ? HarvesterState::MovingToRefinery : HarvesterState::Idle;
                    break;
                }
                if (h.harvester_gather_ticks > 1U) {
                    --h.harvester_gather_ticks;
                } else {
                    const int32_t taken = std::min(spec.carry_capacity, target_node->remaining_cash);
                    target_node->remaining_cash -= taken;
                    h.harvester_cargo += taken;
                    ReleaseHarvesterFromNode(h.entity_id);
                    if (Entity* ref = find_best_refinery()) {
                        h.harvester_refinery_id = ref->entity_id;
                        h.goal_pos = ref->pos;
                        h.goal_tile = TerrainGrid::WorldToTile(ref->pos);
                        h.has_goal = true;
                        h.harvester_state = HarvesterState::MovingToRefinery;
                    } else {
                        h.harvester_state = HarvesterState::Idle;
                    }
                }
                break;
            }
            case HarvesterState::MovingToRefinery:
            case HarvesterState::DockingWait: {
                Entity* ref = entities.Find(h.harvester_refinery_id);
                if (ref == nullptr || !ref->alive || ref->scaffold_active) {
                    ref = find_best_refinery();
                    if (ref == nullptr) {
                        h.harvester_state = HarvesterState::Idle;
                        break;
                    }
                    h.harvester_refinery_id = ref->entity_id;
                    h.goal_pos = ref->pos;
                    h.goal_tile = TerrainGrid::WorldToTile(ref->pos);
                    h.has_goal = true;
                }
                if (DistCm(h.pos, ref->pos) <= 600) {
                    h.rvo_mass = spec.dock_rvo_mass;  // Weight 6 in docking apron
                    // Try claiming one of the 2 docking bays (FIFO).
                    uint8_t bay = 0xFFU;
                    for (uint8_t b = 0U; b < 2U; ++b) {
                        if (ref->refinery_dock_occupants[b] == h.entity_id ||
                            ref->refinery_dock_occupants[b] == 0U) {
                            ref->refinery_dock_occupants[b] = h.entity_id;
                            bay = b;
                            break;
                        }
                    }
                    if (bay != 0xFFU) {
                        h.assigned_dock_bay = bay;
                        h.has_goal = false;
                        h.harvester_gather_ticks = 10U;  // 0.5s unload
                        h.harvester_state = HarvesterState::Unloading;
                    } else {
                        h.has_goal = false;
                        h.harvester_state = HarvesterState::DockingWait;
                    }
                }
                break;
            }
            case HarvesterState::Unloading: {
                h.rvo_mass = spec.dock_rvo_mass;
                if (h.harvester_gather_ticks > 1U) {
                    --h.harvester_gather_ticks;
                } else {
                    if (h.owner_slot < kMaxPlayers) {
                        players_[h.owner_slot].cash += h.harvester_cargo;
                    }
                    h.harvester_cargo = 0;
                    ReleaseHarvesterFromDock(h.entity_id, entities);
                    h.assigned_dock_bay = 0xFFU;
                    h.harvester_state = HarvesterState::Idle;
                }
                break;
            }
        }
    }
}

void EconomyProduction::StepMcrAndBridgeRepair(const FactionRegistry& registry,
                                               TerrainGrid& terrain, SparseSet<Entity>& entities,
                                               const EconomyCallbacks& cb) noexcept {
    // Collect IDs to avoid iterator invalidation when spawning/destroying during MCR transform.
    std::vector<uint32_t> completed_mcrs;
    for (Entity& e : entities.Dense()) {
        if (!e.alive) {
            continue;
        }
        if (e.bridge_repair_ticks > 0U && e.bridge_repair_struct_id != 0U) {
            if (e.bridge_repair_ticks == 1U) {
                terrain.SetBridgeIntact(e.bridge_repair_struct_id, true);
                e.bridge_repair_ticks = 0U;
                e.bridge_repair_struct_id = 0U;
            } else {
                --e.bridge_repair_ticks;
            }
        }
        if (e.mcr_transforming && e.mcr_transform_ticks > 0U) {
            if (e.mcr_transform_ticks == 1U) {
                e.mcr_transform_ticks = 0U;
                completed_mcrs.push_back(e.entity_id);
            } else {
                --e.mcr_transform_ticks;
            }
        }
    }

    for (const uint32_t eid : completed_mcrs) {
        Entity* e = entities.Find(eid);
        if (e == nullptr || !e->alive) {
            continue;
        }
        const EntityDef* def = registry.FindEntity(e->def_hash);
        if (def == nullptr || !def->traits.mcr_deploy.enabled) {
            continue;
        }
        const uint32_t target_hash =
            e->is_structure ? def->traits.mcr_deploy.packed_def_hash
                            : def->traits.mcr_deploy.deployed_def_hash;
        if (target_hash == 0U || cb.spawn_entity == nullptr) {
            e->mcr_transforming = false;
            continue;
        }
        const uint8_t owner = e->owner_slot;
        const FixedVec2 pos = e->pos;
        const TileCoord tc = TerrainGrid::WorldToTile(pos);
        const int32_t hp_ratio_bps =
            e->max_hp > 0 ? static_cast<int32_t>((static_cast<int64_t>(e->hp) * 10000LL) / e->max_hp)
                          : 10000;
        if (e->is_structure) {
            terrain.RemoveBuildingFootprint(e->footprint_origin.x, e->footprint_origin.y,
                                            e->footprint_w, e->footprint_h);
        }
        if (cb.destroy_entity != nullptr) {
            cb.destroy_entity(cb.user, eid);
        }
        const uint32_t new_id = cb.spawn_entity(cb.user, owner, target_hash, pos, false, tc);
        if (Entity* spawned = entities.Find(new_id)) {
            spawned->hp = std::max(1, static_cast<int32_t>(
                                          (static_cast<int64_t>(spawned->max_hp) * hp_ratio_bps) /
                                          10000LL));
        }
    }
}

void EconomyProduction::StepVictoryAndAntiHide(const SparseSet<Entity>& entities) noexcept {
    global_revealed_mask_ = 0U;
    uint8_t alive_players = 0U;
    uint8_t last_alive = 0xFFU;

    for (uint8_t slot = 0U; slot < kMaxPlayers; ++slot) {
        PlayerEconomyState& p = players_[slot];
        if (!p.active_in_match) {
            continue;
        }
        if (p.infiltrated_reveal_ticks > 0U) {
            global_revealed_mask_ |= static_cast<uint8_t>(1U << slot);
        }
        if (p.eliminated || p.surrendered) {
            continue;
        }

        uint32_t total_entities = 0U;
        uint32_t structures = 0U;
        for (const Entity& e : entities.Dense()) {
            if (!e.alive || e.owner_slot != slot) {
                continue;
            }
            ++total_entities;
            if (e.is_structure) {
                ++structures;
            }
        }

        if (total_entities == 0U) {
            p.eliminated = true;
            continue;
        }

        if (structures == 0U) {
            if (p.zero_structure_ticks < PlayerEconomyState::kAntiHideTicks) {
                ++p.zero_structure_ticks;
            }
            if (p.zero_structure_ticks >= PlayerEconomyState::kAntiHideTicks) {
                global_revealed_mask_ |= static_cast<uint8_t>(1U << slot);
            }
        } else {
            p.zero_structure_ticks = 0U;
        }

        ++alive_players;
        last_alive = slot;
    }

    uint8_t total_active = 0U;
    for (const auto& p : players_) {
        if (p.active_in_match) {
            ++total_active;
        }
    }
    if (total_active >= 2U && alive_players <= 1U) {
        match_over_ = true;
        winner_slot_ = last_alive;
    }
}

void EconomyProduction::StepTick(uint32_t current_tick, const FactionRegistry& registry,
                                 TerrainGrid& terrain, SparseSet<Entity>& entities,
                                 const EconomyCallbacks& cb) noexcept {
    // 1. Decrement player-level timers, Overcharge wear, Tunnel exit throttle, and Late-Econ income.
    for (uint8_t slot = 0U; slot < kMaxPlayers; ++slot) {
        PlayerEconomyState& p = players_[slot];
        if (!p.active_in_match) {
            continue;
        }
        if (p.blackout_infiltrate_ticks > 0U) {
            --p.blackout_infiltrate_ticks;
        }
        if (p.infiltrated_reveal_ticks > 0U) {
            --p.infiltrated_reveal_ticks;
        }
        if (p.veteran_production_ticks > 0U) {
            --p.veteran_production_ticks;
        }
        for (auto& cd : p.power_cooldowns) {
            if (cd.remaining_ticks > 0U) {
                --cd.remaining_ticks;
            }
        }
        if (p.doctrine_research_hash != 0U && p.doctrine_remaining_ticks > 0U) {
            if (p.doctrine_remaining_ticks == 1U) {
                p.active_doctrine_hash = p.doctrine_research_hash;
                p.active_doctrine_id = 1U;
                p.doctrine_research_hash = 0U;
                p.doctrine_remaining_ticks = 0U;
            } else {
                --p.doctrine_remaining_ticks;
            }
        }
        if (p.superweapon_entity_id != 0U && p.superweapon_remaining_ticks > 0U &&
            p.power_state < 2U) {
            --p.superweapon_remaining_ticks;
        }
    }

    // Overcharge wear (down to 50% HP, 1 HP / 4 ticks) and Tunnel exit cooldowns.
    for (Entity& e : entities.Dense()) {
        if (!e.alive) {
            continue;
        }
        if (e.tunnel_exit_cooldown > 0U) {
            --e.tunnel_exit_cooldown;
        }
        if (e.overcharge_active && e.is_structure && !e.scaffold_active && (current_tick % 4U == 0U)) {
            const int32_t min_hp = std::max(1, e.max_hp / 2);
            if (e.hp > min_hp) {
                --e.hp;
            } else {
                e.overcharge_active = false;
            }
        }
    }

    // 2. Recompute 2-Tier Power states.
    RecomputePower(entities, registry);

    // 3. Late-Econ passive income every 20 ticks (1s), penalized -50% LowPower / -60% Blackout.
    for (uint8_t slot = 0U; slot < kMaxPlayers; ++slot) {
        PlayerEconomyState& p = players_[slot];
        if (!p.active_in_match || p.eliminated) {
            continue;
        }
        ++p.late_econ_accum_ticks;
        if (p.late_econ_accum_ticks >= 20U) {
            p.late_econ_accum_ticks = 0U;
            int32_t income = 0;
            for (const Entity& e : entities.Dense()) {
                if (!e.alive || !e.is_structure || e.scaffold_active || e.owner_slot != slot ||
                    e.emp_disabled_ticks > 0U) {
                    continue;
                }
                const EntityDef* def = registry.FindEntity(e.def_hash);
                if (def != nullptr && def->is_late_econ && def->late_econ_income_per_sec > 0) {
                    income += def->late_econ_income_per_sec;
                }
            }
            if (income > 0) {
                const int32_t mult_bps =
                    (p.power_state >= 2U) ? 4000 : ((p.power_state == 1U) ? 5000 : 10000);
                p.cash += static_cast<int32_t>((static_cast<int64_t>(income) * mult_bps) / 10000LL);
            }
        }
    }

    // 4. Advance Auto-Scaffolds & Auto Round-Robin Production Queues.
    StepScaffoldsAndProduction(registry, entities, cb);

    // 5. Advance Harvesters (2-Bay Docking & 3-Slot Supply Nodes).
    StepHarvesters(registry, entities);

    // 6. Advance MCR Pack/Unpack & Engineer Bridge Repair.
    StepMcrAndBridgeRepair(registry, terrain, entities, cb);

    // 7. Victory / Defeat & 90s Anti-Hide Global Reveal.
    StepVictoryAndAntiHide(entities);
}

void EconomyProduction::Serialize(BinaryWriter& w) const noexcept {
    w.WriteU8(global_revealed_mask_);
    w.WriteU8(match_over_ ? 1U : 0U);
    w.WriteU8(winner_slot_);

    for (const auto& p : players_) {
        w.WriteI32(p.cash);
        w.WriteI32(p.power_produced);
        w.WriteI32(p.power_consumed);
        w.WriteU8(p.power_state);
        w.WriteU16(p.blackout_infiltrate_ticks);
        w.WriteU16(p.infiltrated_reveal_ticks);
        w.WriteU16(p.veteran_production_ticks);
        w.WriteU32(p.faction_hash);
        w.WriteU32(p.sub_commander_hash);
        w.WriteU32(p.active_doctrine_hash);
        w.WriteU8(p.active_doctrine_id);
        w.WriteU32(p.doctrine_research_hash);
        w.WriteU16(p.doctrine_remaining_ticks);
        w.WriteI32(p.commander_xp_accum);
        w.WriteU8(p.commander_xp_points);
        for (const auto& cd : p.power_cooldowns) {
            w.WriteU32(cd.power_hash);
            w.WriteU16(cd.remaining_ticks);
        }
        w.WriteU32(p.superweapon_entity_id);
        w.WriteU32(p.superweapon_remaining_ticks);
        for (size_t i = 0; i < 4U; ++i) {
            w.WriteI64(p.category_rally_points[i].x.raw);
            w.WriteI64(p.category_rally_points[i].y.raw);
            w.WriteU8(p.has_category_rally[i] ? 1U : 0U);
        }
        w.WriteU8(p.tunnel_pocket_count);
        w.WriteU8(p.tunnel_weight_used);
        for (uint32_t tid : p.tunnel_pocket_ids) {
            w.WriteU32(tid);
        }
        w.WriteU16(p.zero_structure_ticks);
        w.WriteU16(p.late_econ_accum_ticks);
        w.WriteU8(static_cast<uint8_t>((p.active_in_match ? 1U : 0U) | (p.eliminated ? 2U : 0U) |
                                       (p.surrendered ? 4U : 0U)));
    }

    w.WriteU32(static_cast<uint32_t>(supply_nodes_.size()));
    for (const auto& n : supply_nodes_) {
        w.WriteI16(n.tile.x);
        w.WriteI16(n.tile.y);
        w.WriteI64(n.pos.x.raw);
        w.WriteI64(n.pos.y.raw);
        w.WriteI32(n.remaining_cash);
        w.WriteU32(n.active_harvesters[0]);
        w.WriteU32(n.active_harvesters[1]);
        w.WriteU32(n.active_harvesters[2]);
    }

    w.WriteU32(static_cast<uint32_t>(prod_queues_.size()));
    for (const auto& q : prod_queues_) {
        w.WriteU32(q.building_id);
        w.WriteU8(q.owner_slot);
        w.WriteU8(q.count);
        for (uint8_t i = 0U; i < q.count; ++i) {
            w.WriteU32(q.orders[i].def_hash);
            w.WriteU16(q.orders[i].total_ticks);
            w.WriteU16(q.orders[i].remaining_ticks);
            w.WriteI32(q.orders[i].total_cost);
            w.WriteI32(q.orders[i].paid_so_far);
        }
    }
}

bool EconomyProduction::Deserialize(BinaryReader& r) noexcept {
    Clear();
    uint8_t mo = 0U;
    if (!r.ReadU8(global_revealed_mask_) || !r.ReadU8(mo) || !r.ReadU8(winner_slot_)) {
        return false;
    }
    match_over_ = (mo != 0U);

    for (auto& p : players_) {
        if (!r.ReadI32(p.cash) || !r.ReadI32(p.power_produced) || !r.ReadI32(p.power_consumed) ||
            !r.ReadU8(p.power_state) || !r.ReadU16(p.blackout_infiltrate_ticks) ||
            !r.ReadU16(p.infiltrated_reveal_ticks) || !r.ReadU16(p.veteran_production_ticks) ||
            !r.ReadU32(p.faction_hash) || !r.ReadU32(p.sub_commander_hash) ||
            !r.ReadU32(p.active_doctrine_hash) || !r.ReadU8(p.active_doctrine_id) ||
            !r.ReadU32(p.doctrine_research_hash) || !r.ReadU16(p.doctrine_remaining_ticks) ||
            !r.ReadI32(p.commander_xp_accum) || !r.ReadU8(p.commander_xp_points)) {
            return false;
        }
        for (auto& cd : p.power_cooldowns) {
            if (!r.ReadU32(cd.power_hash) || !r.ReadU16(cd.remaining_ticks)) {
                return false;
            }
        }
        if (!r.ReadU32(p.superweapon_entity_id) || !r.ReadU32(p.superweapon_remaining_ticks)) {
            return false;
        }
        for (size_t i = 0; i < 4U; ++i) {
            uint8_t hr = 0U;
            if (!r.ReadI64(p.category_rally_points[i].x.raw) ||
                !r.ReadI64(p.category_rally_points[i].y.raw) || !r.ReadU8(hr)) {
                return false;
            }
            p.has_category_rally[i] = (hr != 0U);
        }
        if (!r.ReadU8(p.tunnel_pocket_count) || !r.ReadU8(p.tunnel_weight_used)) {
            return false;
        }
        for (uint32_t& tid : p.tunnel_pocket_ids) {
            if (!r.ReadU32(tid)) {
                return false;
            }
        }
        uint8_t pflags = 0U;
        if (!r.ReadU16(p.zero_structure_ticks) || !r.ReadU16(p.late_econ_accum_ticks) ||
            !r.ReadU8(pflags)) {
            return false;
        }
        p.active_in_match = (pflags & 1U) != 0U;
        p.eliminated = (pflags & 2U) != 0U;
        p.surrendered = (pflags & 4U) != 0U;
    }

    uint32_t node_count = 0U;
    if (!r.ReadU32(node_count) || node_count > 512U) {
        return false;
    }
    supply_nodes_.resize(node_count);
    for (auto& n : supply_nodes_) {
        if (!r.ReadI16(n.tile.x) || !r.ReadI16(n.tile.y) || !r.ReadI64(n.pos.x.raw) ||
            !r.ReadI64(n.pos.y.raw) || !r.ReadI32(n.remaining_cash) ||
            !r.ReadU32(n.active_harvesters[0]) || !r.ReadU32(n.active_harvesters[1]) ||
            !r.ReadU32(n.active_harvesters[2])) {
            return false;
        }
    }

    uint32_t q_count = 0U;
    if (!r.ReadU32(q_count) || q_count > 1024U) {
        return false;
    }
    prod_queues_.resize(q_count);
    for (auto& q : prod_queues_) {
        if (!r.ReadU32(q.building_id) || !r.ReadU8(q.owner_slot) || !r.ReadU8(q.count) ||
            q.count > BuildingProdQueue::kMaxQueueDepth) {
            return false;
        }
        for (uint8_t i = 0U; i < q.count; ++i) {
            if (!r.ReadU32(q.orders[i].def_hash) || !r.ReadU16(q.orders[i].total_ticks) ||
                !r.ReadU16(q.orders[i].remaining_ticks) || !r.ReadI32(q.orders[i].total_cost) ||
                !r.ReadI32(q.orders[i].paid_so_far)) {
                return false;
            }
        }
    }
    return true;
}

uint64_t EconomyProduction::ComputeHash() const noexcept {
    BinaryWriter w;
    Serialize(w);
    return SplitSubHasher::HashBytes(w.Data(), SplitSubHasher::kSeedEconomy);
}

}  // namespace iron_horizon::sim
