#include "iron_horizon/world/sim_world.hpp"

#include <algorithm>
#include <limits>

#include "iron_horizon/math/lut_trig.hpp"
#include "iron_horizon/serialization/split_sub_hasher.hpp"

namespace iron_horizon::sim {

namespace {

int32_t DistanceCm(FixedVec2 a, FixedVec2 b) noexcept {
    const Fixed64 dx = b.x - a.x;
    const Fixed64 dy = b.y - a.y;
    const Fixed64 d = Fixed64::Sqrt(dx * dx + dy * dy);
    return static_cast<int32_t>((d.raw * 100LL) >> Fixed64::kFracBits);
}

FixedVec2 CmToMetersVec(int32_t x_cm, int32_t y_cm) noexcept {
    return {Fixed64::FromRaw((static_cast<int64_t>(x_cm) << Fixed64::kFracBits) / 100LL),
            Fixed64::FromRaw((static_cast<int64_t>(y_cm) << Fixed64::kFracBits) / 100LL)};
}

int32_t MetersToCm(Fixed64 m) noexcept {
    return static_cast<int32_t>((m.raw * 100LL) >> Fixed64::kFracBits);
}

void SerializeEntity(BinaryWriter& w, const Entity& e) noexcept {
    w.WriteU32(e.entity_id);
    w.WriteU32(e.def_hash);
    w.WriteU16(e.archetype_bucket_id);
    w.WriteU8(e.owner_slot);
    w.WriteU8(static_cast<uint8_t>((e.is_structure ? 1U : 0U) | (e.is_vital ? 2U : 0U) |
                                   (e.alive ? 4U : 0U) | (e.has_goal ? 8U : 0U) |
                                   (e.attack_move ? 16U : 0U) |
                                   (e.attack_ground_active ? 32U : 0U) |
                                   (e.ghost_attack_active ? 64U : 0U) |
                                   (e.is_cloaked ? 128U : 0U)));
    w.WriteU8(static_cast<uint8_t>((e.emcon_active ? 1U : 0U) | (e.overcharge_active ? 2U : 0U) |
                                   (e.scaffold_active ? 4U : 0U) |
                                   (e.is_tunnel_drill_scaffold ? 8U : 0U) |
                                   (e.has_rally_override ? 16U : 0U) |
                                   (e.in_tunnel_network ? 32U : 0U) |
                                   (e.mcr_transforming ? 64U : 0U)));

    w.WriteI64(e.pos.x.raw);
    w.WriteI64(e.pos.y.raw);
    w.WriteI64(e.vel.x.raw);
    w.WriteI64(e.vel.y.raw);
    w.WriteI32(e.pos_z_cm);
    w.WriteI16(e.hull_yaw_cdeg);
    w.WriteI16(e.turret_yaw_cdeg);
    w.WriteI16(e.pitch_cdeg);
    w.WriteI16(e.roll_cdeg);
    w.WriteU8(static_cast<uint8_t>(e.altitude_layer));
    w.WriteU8(static_cast<uint8_t>(e.locomotion));
    w.WriteU8(e.passability_mask);
    w.WriteU8(e.clearance_tier);
    w.WriteU8(e.rvo_mass);
    w.WriteI64(e.radius.raw);
    w.WriteI64(e.max_speed.raw);
    w.WriteI64(e.accel.raw);
    w.WriteI16(e.max_turn_cdeg_per_tick);

    w.WriteI64(e.goal_pos.x.raw);
    w.WriteI64(e.goal_pos.y.raw);
    w.WriteI16(e.goal_tile.x);
    w.WriteI16(e.goal_tile.y);
    w.WriteU8(e.stuck_ticks);
    w.WriteU8(e.nudge_ticks_remaining);
    w.WriteU8(static_cast<uint8_t>(e.nudge_dir_sign));
    w.WriteI64(e.progress_anchor.x.raw);
    w.WriteI64(e.progress_anchor.y.raw);

    w.WriteI16(e.footprint_origin.x);
    w.WriteI16(e.footprint_origin.y);
    w.WriteU8(e.footprint_w);
    w.WriteU8(e.footprint_h);

    w.WriteI32(e.hp);
    w.WriteI32(e.max_hp);
    w.WriteU8(e.squad_alive);
    w.WriteU8(e.squad_max);
    w.WriteU8(e.veterancy_rank);
    w.WriteI32(e.xp_value_killed);
    w.WriteI32(e.cost_value);
    w.WriteU8(e.salvage_tier);
    w.WriteU8(static_cast<uint8_t>(e.stance));

    w.WriteU16(e.weapon_cooldown[0]);
    w.WriteU16(e.weapon_cooldown[1]);
    w.WriteU8(e.ammo[0]);
    w.WriteU8(e.ammo[1]);
    w.WriteU16(e.intercept_cooldown);
    w.WriteU32(e.target_entity_id);
    w.WriteI64(e.attack_ground_pos.x.raw);
    w.WriteI64(e.attack_ground_pos.y.raw);
    w.WriteI64(e.ghost_attack_pos.x.raw);
    w.WriteI64(e.ghost_attack_pos.y.raw);
    w.WriteI16(e.ghost_attack_tile.x);
    w.WriteI16(e.ghost_attack_tile.y);

    w.WriteU16(e.aps_cooldown_ticks);
    w.WriteU16(e.emp_disabled_ticks);
    w.WriteU16(e.emp_grace_ticks);
    w.WriteU16(e.emp_slow_ticks);
    w.WriteI32(e.emp_slow_mult_bps);
    w.WriteU16(e.target_mark_ticks);
    w.WriteI32(e.target_mark_bonus_bps);
    w.WriteU16(e.cyber_override_ticks);
    w.WriteU8(e.original_owner_slot);
    w.WriteU32(e.last_damaged_tick);
    w.WriteU16(e.battery_remaining_ticks);
    w.WriteU16(e.drone_spawn_cooldown);

    w.WriteU16(e.fire_reveal_ticks);
    w.WriteU8(e.anim_clip);
    w.WriteU8(e.custom_state);

    w.WriteU8(e.scaffold_line);
    w.WriteU16(e.build_progress_bps);
    w.WriteI32(e.paid_so_far);
    w.WriteI64(e.rally_override_pos.x.raw);
    w.WriteI64(e.rally_override_pos.y.raw);

    w.WriteU8(static_cast<uint8_t>(e.harvester_state));
    w.WriteI32(e.harvester_cargo);
    w.WriteU16(e.harvester_gather_ticks);
    w.WriteU32(e.harvester_refinery_id);
    w.WriteI16(e.harvester_node_tile.x);
    w.WriteI16(e.harvester_node_tile.y);
    w.WriteU8(e.assigned_dock_bay);

    w.WriteU32(e.transport_parent_id);
    w.WriteU8(e.embarked_count);
    for (uint32_t eid : e.embarked_ids) {
        w.WriteU32(eid);
    }

    w.WriteU32(e.airfield_home_id);
    w.WriteU8(e.airfield_pad_index);
    w.WriteU8(static_cast<uint8_t>(e.airfield_state));
    w.WriteU16(e.airfield_timer_ticks);
    w.WriteI64(e.loiter_anchor.x.raw);
    w.WriteI64(e.loiter_anchor.y.raw);

    w.WriteU8(e.bridge_repair_struct_id);
    w.WriteU16(e.bridge_repair_ticks);
    w.WriteU16(e.mcr_transform_ticks);
    w.WriteU32(e.interact_target_id);
    w.WriteU32(e.refinery_dock_occupants[0]);
    w.WriteU32(e.refinery_dock_occupants[1]);
    for (uint32_t occ : e.airfield_pad_occupants) {
        w.WriteU32(occ);
    }
    w.WriteU16(e.tunnel_exit_cooldown);
}

bool DeserializeEntity(BinaryReader& r, Entity& e) noexcept {
    uint8_t b0 = 0U;
    uint8_t b1 = 0U;
    uint8_t alt_raw = 0U;
    uint8_t loco_raw = 0U;
    uint8_t nudge_raw = 0U;
    uint8_t stance_raw = 0U;
    uint8_t hstate_raw = 0U;
    uint8_t astate_raw = 0U;

    if (!r.ReadU32(e.entity_id) || !r.ReadU32(e.def_hash) || !r.ReadU16(e.archetype_bucket_id) ||
        !r.ReadU8(e.owner_slot) || !r.ReadU8(b0) || !r.ReadU8(b1)) {
        return false;
    }
    e.is_structure = (b0 & 1U) != 0U;
    e.is_vital = (b0 & 2U) != 0U;
    e.alive = (b0 & 4U) != 0U;
    e.has_goal = (b0 & 8U) != 0U;
    e.attack_move = (b0 & 16U) != 0U;
    e.attack_ground_active = (b0 & 32U) != 0U;
    e.ghost_attack_active = (b0 & 64U) != 0U;
    e.is_cloaked = (b0 & 128U) != 0U;

    e.emcon_active = (b1 & 1U) != 0U;
    e.overcharge_active = (b1 & 2U) != 0U;
    e.scaffold_active = (b1 & 4U) != 0U;
    e.is_tunnel_drill_scaffold = (b1 & 8U) != 0U;
    e.has_rally_override = (b1 & 16U) != 0U;
    e.in_tunnel_network = (b1 & 32U) != 0U;
    e.mcr_transforming = (b1 & 64U) != 0U;

    if (!r.ReadI64(e.pos.x.raw) || !r.ReadI64(e.pos.y.raw) || !r.ReadI64(e.vel.x.raw) ||
        !r.ReadI64(e.vel.y.raw) || !r.ReadI32(e.pos_z_cm) || !r.ReadI16(e.hull_yaw_cdeg) ||
        !r.ReadI16(e.turret_yaw_cdeg) || !r.ReadI16(e.pitch_cdeg) || !r.ReadI16(e.roll_cdeg) ||
        !r.ReadU8(alt_raw) || !r.ReadU8(loco_raw) || !r.ReadU8(e.passability_mask) ||
        !r.ReadU8(e.clearance_tier) || !r.ReadU8(e.rvo_mass) || !r.ReadI64(e.radius.raw) ||
        !r.ReadI64(e.max_speed.raw) || !r.ReadI64(e.accel.raw) ||
        !r.ReadI16(e.max_turn_cdeg_per_tick)) {
        return false;
    }
    e.altitude_layer = static_cast<AltitudeLayer>(alt_raw);
    e.locomotion = static_cast<LocomotionMode>(loco_raw);

    if (!r.ReadI64(e.goal_pos.x.raw) || !r.ReadI64(e.goal_pos.y.raw) || !r.ReadI16(e.goal_tile.x) ||
        !r.ReadI16(e.goal_tile.y) || !r.ReadU8(e.stuck_ticks) ||
        !r.ReadU8(e.nudge_ticks_remaining) || !r.ReadU8(nudge_raw) ||
        !r.ReadI64(e.progress_anchor.x.raw) || !r.ReadI64(e.progress_anchor.y.raw)) {
        return false;
    }
    e.nudge_dir_sign = static_cast<int8_t>(nudge_raw);

    if (!r.ReadI16(e.footprint_origin.x) || !r.ReadI16(e.footprint_origin.y) ||
        !r.ReadU8(e.footprint_w) || !r.ReadU8(e.footprint_h) || !r.ReadI32(e.hp) ||
        !r.ReadI32(e.max_hp) || !r.ReadU8(e.squad_alive) || !r.ReadU8(e.squad_max) ||
        !r.ReadU8(e.veterancy_rank) || !r.ReadI32(e.xp_value_killed) || !r.ReadI32(e.cost_value) ||
        !r.ReadU8(e.salvage_tier) || !r.ReadU8(stance_raw)) {
        return false;
    }
    e.stance = static_cast<UnitStance>(stance_raw);

    if (!r.ReadU16(e.weapon_cooldown[0]) || !r.ReadU16(e.weapon_cooldown[1]) ||
        !r.ReadU8(e.ammo[0]) || !r.ReadU8(e.ammo[1]) || !r.ReadU16(e.intercept_cooldown) ||
        !r.ReadU32(e.target_entity_id) || !r.ReadI64(e.attack_ground_pos.x.raw) ||
        !r.ReadI64(e.attack_ground_pos.y.raw) || !r.ReadI64(e.ghost_attack_pos.x.raw) ||
        !r.ReadI64(e.ghost_attack_pos.y.raw) || !r.ReadI16(e.ghost_attack_tile.x) ||
        !r.ReadI16(e.ghost_attack_tile.y)) {
        return false;
    }

    if (!r.ReadU16(e.aps_cooldown_ticks) || !r.ReadU16(e.emp_disabled_ticks) ||
        !r.ReadU16(e.emp_grace_ticks) || !r.ReadU16(e.emp_slow_ticks) ||
        !r.ReadI32(e.emp_slow_mult_bps) || !r.ReadU16(e.target_mark_ticks) ||
        !r.ReadI32(e.target_mark_bonus_bps) || !r.ReadU16(e.cyber_override_ticks) ||
        !r.ReadU8(e.original_owner_slot) || !r.ReadU32(e.last_damaged_tick) ||
        !r.ReadU16(e.battery_remaining_ticks) || !r.ReadU16(e.drone_spawn_cooldown) ||
        !r.ReadU16(e.fire_reveal_ticks) || !r.ReadU8(e.anim_clip) || !r.ReadU8(e.custom_state) ||
        !r.ReadU8(e.scaffold_line) || !r.ReadU16(e.build_progress_bps) ||
        !r.ReadI32(e.paid_so_far) || !r.ReadI64(e.rally_override_pos.x.raw) ||
        !r.ReadI64(e.rally_override_pos.y.raw)) {
        return false;
    }

    if (!r.ReadU8(hstate_raw) || !r.ReadI32(e.harvester_cargo) ||
        !r.ReadU16(e.harvester_gather_ticks) || !r.ReadU32(e.harvester_refinery_id) ||
        !r.ReadI16(e.harvester_node_tile.x) || !r.ReadI16(e.harvester_node_tile.y) ||
        !r.ReadU8(e.assigned_dock_bay) || !r.ReadU32(e.transport_parent_id) ||
        !r.ReadU8(e.embarked_count)) {
        return false;
    }
    e.harvester_state = static_cast<HarvesterState>(hstate_raw);
    for (uint32_t& eid : e.embarked_ids) {
        if (!r.ReadU32(eid)) {
            return false;
        }
    }

    if (!r.ReadU32(e.airfield_home_id) || !r.ReadU8(e.airfield_pad_index) ||
        !r.ReadU8(astate_raw) || !r.ReadU16(e.airfield_timer_ticks) ||
        !r.ReadI64(e.loiter_anchor.x.raw) || !r.ReadI64(e.loiter_anchor.y.raw) ||
        !r.ReadU8(e.bridge_repair_struct_id) || !r.ReadU16(e.bridge_repair_ticks) ||
        !r.ReadU16(e.mcr_transform_ticks) || !r.ReadU32(e.interact_target_id) ||
        !r.ReadU32(e.refinery_dock_occupants[0]) || !r.ReadU32(e.refinery_dock_occupants[1])) {
        return false;
    }
    e.airfield_state = static_cast<AirfieldUnitState>(astate_raw);
    for (uint32_t& occ : e.airfield_pad_occupants) {
        if (!r.ReadU32(occ)) {
            return false;
        }
    }
    return r.ReadU16(e.tunnel_exit_cooldown);
}

}  // namespace

SimWorld::SimWorld() noexcept {
    nav_agents_.reserve(1024U);
    nav_entity_ids_.reserve(1024U);
    pending_destroy_ids_.reserve(256U);
    entities_.Reserve(1024U);
}

bool SimWorld::Initialize(uint16_t width, uint16_t height, uint64_t prng_seed) noexcept {
    if (!terrain_.Resize(width, height)) {
        return false;
    }
    current_tick_ = 0U;
    next_entity_id_ = 1U;
    rejected_cmd_count_ = 0U;
    paused_ = false;
    prng_.Seed(prng_seed);

    entities_.Clear();
    sensors_.Resize(width, height);
    ghosts_.Clear();
    ballistics_.Clear();
    economy_.Clear();
    flow_field_.ClearCache();
    hpa_star_.ClearCache();
    vfx_count_ = 0U;
    audio_count_ = 0U;
    hpa_dirty_ = true;
    return true;
}

bool SimWorld::LoadBalanceMatrixJson(std::string_view json_text, std::string& error_out) noexcept {
    return balance_.LoadFromJsonText(json_text, error_out);
}

bool SimWorld::LoadFactionPackJson(std::string_view json_text, std::string& error_out) noexcept {
    return registry_.LoadPackJsonText(json_text, error_out);
}

void SimWorld::ConfigurePlayer(uint8_t player_slot, uint32_t faction_hash,
                               uint32_t sub_commander_hash, int32_t starting_cash) noexcept {
    economy_.InitPlayer(player_slot, faction_hash, sub_commander_hash, starting_cash);
}

void SimWorld::AddSupplyNode(TileCoord tile, int32_t remaining_cash) noexcept {
    economy_.AddSupplyNode(tile, remaining_cash);
}

void SimWorld::RebuildNavigationGraph() noexcept {
    hpa_star_.ClearCache();
    flow_field_.ClearCache();
    hpa_dirty_ = false;
}

uint32_t SimWorld::SpawnEntity(uint8_t owner_slot, uint32_t def_hash, FixedVec2 pos,
                               bool as_scaffold, TileCoord footprint_origin) noexcept {
    const EntityDef* def = registry_.FindEntity(def_hash);
    if (def == nullptr) {
        return 0U;
    }

    Entity e{};
    e.entity_id = next_entity_id_++;
    e.def_hash = def_hash;
    e.archetype_bucket_id = def->archetype_bucket_id;
    e.owner_slot = owner_slot;
    e.original_owner_slot = owner_slot;
    e.is_structure = def->is_structure;
    e.is_vital = def->is_vital;
    e.alive = true;

    e.pos = pos;
    e.progress_anchor = pos;
    e.altitude_layer = def->altitude_layer;
    if (def->altitude_layer == AltitudeLayer::HighAlt) {
        e.pos_z_cm = AirfieldFsm::kHighAltCruiseZCm;
    } else if (def->altitude_layer == AltitudeLayer::LowAlt) {
        e.pos_z_cm = AirfieldFsm::kLowAltCruiseZCm;
    } else {
        e.pos_z_cm = 0;
    }

    e.locomotion = def->locomotion;
    e.passability_mask = def->passability_mask;
    e.clearance_tier = def->clearance_tier;
    e.rvo_mass = def->rvo_mass;
    e.radius = Fixed64::FromRaw((static_cast<int64_t>(def->radius_cm) << Fixed64::kFracBits) / 100LL);
    e.max_speed = Fixed64::FromRaw(
        (static_cast<int64_t>(def->max_speed_cm_per_sec) << Fixed64::kFracBits) / 100LL);
    e.accel = Fixed64::FromRaw(
        (static_cast<int64_t>(def->accel_cm_per_sec2) << Fixed64::kFracBits) / 100LL);
    e.max_turn_cdeg_per_tick = def->max_turn_cdeg_per_tick;

    // Apply Sub-Commander HP multiplier on spawn.
    int32_t max_hp = def->max_hp;
    if (owner_slot < kMaxPlayers) {
        if (const SubCommanderDef* sc =
                registry_.FindSubCommander(economy_.Player(owner_slot).sub_commander_hash)) {
            max_hp = static_cast<int32_t>((static_cast<int64_t>(max_hp) * sc->hp_mult_bps) / 10000LL);
        }
    }
    e.max_hp = std::max(1, max_hp);
    e.squad_max = std::max<uint8_t>(1U, def->squad_size);
    e.cost_value = economy_.EffectiveCost(owner_slot, def->cost, registry_);

    for (uint8_t w = 0U; w < def->weapon_count && w < EntityDef::kMaxNativeWeapons; ++w) {
        e.ammo[w] = def->weapons[w].ammo_capacity;
    }
    if (def->traits.self_detonate.enabled && def->traits.self_detonate.battery_ticks > 0U) {
        e.battery_remaining_ticks = def->traits.self_detonate.battery_ticks;
    }

    if (def->is_structure) {
        e.footprint_w = def->footprint_w;
        e.footprint_h = def->footprint_h;
        e.footprint_origin = (footprint_origin.x >= 0 && footprint_origin.y >= 0)
                                 ? footprint_origin
                                 : TerrainGrid::WorldToTile(pos);
        terrain_.AddBuildingFootprint(e.footprint_origin.x, e.footprint_origin.y, e.footprint_w,
                                      e.footprint_h);
        hpa_dirty_ = true;

        if (as_scaffold) {
            e.scaffold_active = true;
            e.scaffold_line = def->scaffold_line;
            e.build_progress_bps = static_cast<uint16_t>(EconomyProduction::kScaffoldDownPaymentBps);
            e.paid_so_far = static_cast<int32_t>(
                (static_cast<int64_t>(e.cost_value) * EconomyProduction::kScaffoldDownPaymentBps) /
                10000LL);
            e.hp = std::max(1, static_cast<int32_t>(
                                   (static_cast<int64_t>(e.max_hp) * e.build_progress_bps) / 10000LL));
            if (def->traits.tunnel.enabled && !def->traits.tunnel.is_hub) {
                e.is_tunnel_drill_scaffold = true;
            }
        } else {
            e.scaffold_active = false;
            e.build_progress_bps = 10000U;
            e.paid_so_far = e.cost_value;
            e.hp = e.max_hp;
            if (def->traits.superweapon.enabled && owner_slot < kMaxPlayers) {
                economy_.Player(owner_slot).superweapon_entity_id = e.entity_id;
                economy_.Player(owner_slot).superweapon_remaining_ticks =
                    def->traits.superweapon.countdown_ticks;
            }
        }
    } else {
        e.hp = e.max_hp;
    }
    e.SyncSquadAlive();

    Entity& inserted = entities_.Emplace(e.entity_id, e);
    if (!def->is_structure && def->altitude_layer == AltitudeLayer::HighAlt) {
        AirfieldFsm::BindToFreePad(inserted, entities_, registry_);
    }
    return inserted.entity_id;
}

void SimWorld::DestroyEntity(uint32_t entity_id) noexcept {
    Entity* e = entities_.Find(entity_id);
    if (e == nullptr) {
        return;
    }
    if (e->is_structure) {
        const EntityDef* def = registry_.FindEntity(e->def_hash);
        if (def != nullptr && def->is_airfield) {
            AirfieldFsm::OnAirfieldDestroyed(entity_id, e->owner_slot, entities_, registry_);
        }
        terrain_.RemoveBuildingFootprint(e->footprint_origin.x, e->footprint_origin.y,
                                         e->footprint_w, e->footprint_h);
        hpa_dirty_ = true;
    } else if (e->airfield_home_id != 0U) {
        AirfieldFsm::OnAircraftDestroyed(*e, entities_);
    }
    // Eject or kill embarked infantry if transport dies.
    for (uint8_t i = 0U; i < e->embarked_count; ++i) {
        if (Entity* passenger = entities_.Find(e->embarked_ids[i])) {
            passenger->transport_parent_id = 0U;
            passenger->pos = e->pos;
        }
    }
    economy_.OnEntityDestroyed(*e, entities_, registry_);
    entities_.Erase(entity_id);
}

void SimWorld::RefreshSensorsNow() noexcept {
    std::array<SmokeZoneRef, Ballistics384::kMaxTacticalZones> smoke_refs{};
    const size_t smoke_count = ballistics_.FillSmokeZoneRefs(smoke_refs);
    sensors_.StepUpdate(current_tick_, true, terrain_, entities_, registry_,
                        economy_.PowerStates(), std::span<const SmokeZoneRef>(smoke_refs.data(), smoke_count));
    ghosts_.UpdateFromVisual(sensors_, entities_);
}

void SimWorld::OnVfxThunk(void* user, const SimVfxEvent& ev) noexcept {
    static_cast<SimWorld*>(user)->PushVfxEvent(ev);
}

void SimWorld::OnAudioThunk(void* user, const SimAudioEvent& ev) noexcept {
    static_cast<SimWorld*>(user)->PushAudioEvent(ev);
}

void SimWorld::OnEntityKilledThunk(void* user, uint32_t victim_id, uint32_t killer_id,
                                   uint8_t killer_slot) noexcept {
    auto* self = static_cast<SimWorld*>(user);
    (void)killer_id;
    if (const Entity* victim = self->entities_.Find(victim_id)) {
        self->economy_.AwardKillXp(killer_slot, victim->cost_value);
        self->pending_destroy_ids_.push_back(victim_id);
    }
}

uint32_t SimWorld::SpawnEntityThunk(void* user, uint8_t owner_slot, uint32_t def_hash,
                                    FixedVec2 pos, bool as_scaffold,
                                    TileCoord footprint_origin) noexcept {
    return static_cast<SimWorld*>(user)->SpawnEntity(owner_slot, def_hash, pos, as_scaffold,
                                                     footprint_origin);
}

void SimWorld::DestroyEntityThunk(void* user, uint32_t entity_id) noexcept {
    static_cast<SimWorld*>(user)->DestroyEntity(entity_id);
}

void SimWorld::PushVfxEvent(const SimVfxEvent& ev) noexcept {
    if (vfx_count_ < kMaxVfxEvents) {
        vfx_events_[vfx_count_++] = ev;
    }
}

void SimWorld::PushAudioEvent(const SimAudioEvent& ev) noexcept {
    if (audio_count_ < kMaxAudioEvents) {
        audio_events_[audio_count_++] = ev;
    }
}

void SimWorld::DispatchGatedCommand(const GatedCommand& gc,
                                    std::span<const uint32_t> unit_ids) noexcept {
    if (gc.rejected_to_noop) {
        ++rejected_cmd_count_;
        return;
    }
    const CommandHeader& h = gc.hdr;
    if (h.opcode == CommandOpcode::NoOp || h.player_slot >= kMaxPlayers) {
        return;
    }

    const EconomyCallbacks eco_cb{&SimWorld::SpawnEntityThunk, &SimWorld::DestroyEntityThunk,
                                  &SimWorld::OnVfxThunk, &SimWorld::OnAudioThunk, this};
    const FixedVec2 target_m = CmToMetersVec(h.target_x_cm, h.target_y_cm);
    const FixedVec2 aux_m = CmToMetersVec(h.aux_x_cm, h.aux_y_cm);

    switch (h.opcode) {
        case CommandOpcode::Move:
        case CommandOpcode::AttackMove:
        case CommandOpcode::RetreatToRepair: {
            const bool is_amove = (h.opcode == CommandOpcode::AttackMove);
            for (const uint32_t uid : unit_ids) {
                Entity* u = entities_.Find(uid);
                if (u == nullptr || !u->alive || u->owner_slot != h.player_slot ||
                    u->is_structure || u->in_tunnel_network || u->transport_parent_id != 0U) {
                    continue;
                }
                u->goal_pos = target_m;
                u->goal_tile = TerrainGrid::WorldToTile(target_m);
                u->has_goal = true;
                u->attack_move = is_amove;
                u->target_entity_id = 0U;
                u->attack_ground_active = false;
                u->ghost_attack_active = false;
                u->stuck_ticks = 0U;
                u->progress_anchor = u->pos;
                if (u->airfield_state == AirfieldUnitState::Parked) {
                    u->airfield_state = AirfieldUnitState::Takeoff;
                    u->airfield_timer_ticks = AirfieldFsm::kTakeoffTicks;
                }
            }
            break;
        }
        case CommandOpcode::AttackEntity: {
            const Entity* tgt = entities_.Find(h.target_entity_id);
            if (tgt == nullptr || !tgt->alive) {
                break;
            }
            for (const uint32_t uid : unit_ids) {
                Entity* u = entities_.Find(uid);
                if (u == nullptr || !u->alive || u->owner_slot != h.player_slot ||
                    u->in_tunnel_network || u->transport_parent_id != 0U) {
                    continue;
                }
                u->target_entity_id = h.target_entity_id;
                u->attack_ground_active = false;
                u->ghost_attack_active = false;
                if (!u->is_structure) {
                    u->goal_pos = tgt->pos;
                    u->goal_tile = TerrainGrid::WorldToTile(tgt->pos);
                    u->has_goal = true;
                    if (u->airfield_state == AirfieldUnitState::Parked) {
                        u->airfield_state = AirfieldUnitState::Takeoff;
                        u->airfield_timer_ticks = AirfieldFsm::kTakeoffTicks;
                    }
                }
            }
            break;
        }
        case CommandOpcode::AttackGhostFootprint: {
            const TileCoord gtile = TerrainGrid::WorldToTile(target_m);
            for (const uint32_t uid : unit_ids) {
                Entity* u = entities_.Find(uid);
                if (u == nullptr || !u->alive || u->owner_slot != h.player_slot ||
                    u->is_structure || u->in_tunnel_network || u->transport_parent_id != 0U) {
                    continue;
                }
                u->target_entity_id = 0U;
                u->attack_ground_active = false;
                u->ghost_attack_active = true;
                u->ghost_attack_pos = target_m;
                u->ghost_attack_tile = gtile;
                u->goal_pos = target_m;
                u->goal_tile = gtile;
                u->has_goal = true;
            }
            break;
        }
        case CommandOpcode::AttackGround: {
            for (const uint32_t uid : unit_ids) {
                Entity* u = entities_.Find(uid);
                if (u == nullptr || !u->alive || u->owner_slot != h.player_slot ||
                    u->in_tunnel_network || u->transport_parent_id != 0U) {
                    continue;
                }
                u->target_entity_id = 0U;
                u->ghost_attack_active = false;
                u->attack_ground_active = true;
                u->attack_ground_pos = target_m;
            }
            break;
        }
        case CommandOpcode::DrawFormation: {
            const size_t n = unit_ids.size();
            if (n == 0U) {
                break;
            }
            const Fixed64 dx = aux_m.x - target_m.x;
            const Fixed64 dy = aux_m.y - target_m.y;
            for (size_t i = 0; i < n; ++i) {
                Entity* u = entities_.Find(unit_ids[i]);
                if (u == nullptr || !u->alive || u->owner_slot != h.player_slot ||
                    u->is_structure || u->in_tunnel_network) {
                    continue;
                }
                const Fixed64 t =
                    (n > 1U) ? Fixed64::FromRatio(static_cast<int32_t>(i), static_cast<int32_t>(n - 1U))
                             : Fixed64::Zero();
                u->goal_pos = {target_m.x + dx * t, target_m.y + dy * t};
                u->goal_tile = TerrainGrid::WorldToTile(u->goal_pos);
                u->has_goal = true;
                u->attack_move = false;
            }
            break;
        }
        case CommandOpcode::Stop: {
            for (const uint32_t uid : unit_ids) {
                if (Entity* u = entities_.Find(uid)) {
                    if (u->alive && u->owner_slot == h.player_slot) {
                        u->has_goal = false;
                        u->attack_move = false;
                        u->target_entity_id = 0U;
                        u->attack_ground_active = false;
                        u->ghost_attack_active = false;
                    }
                }
            }
            break;
        }
        case CommandOpcode::SetStance: {
            const auto stance = static_cast<UnitStance>(std::clamp(h.aux_y_cm, 0, 3));
            for (const uint32_t uid : unit_ids) {
                if (Entity* u = entities_.Find(uid)) {
                    if (u->alive && u->owner_slot == h.player_slot) {
                        u->stance = stance;
                    }
                }
            }
            break;
        }
        case CommandOpcode::InteractTarget: {
            // Supports Transport embark, Tunnel enter, Engineer capture/bridge repair, Infiltrate.
            if (h.primary_id > 0U && h.primary_id <= 15U && h.target_entity_id == 0U) {
                for (const uint32_t uid : unit_ids) {
                    if (economy_.StartBridgeRepair(h.player_slot, uid,
                                                   static_cast<uint8_t>(h.primary_id), entities_,
                                                   registry_, terrain_)) {
                        break;
                    }
                }
                break;
            }
            Entity* tgt = entities_.Find(h.target_entity_id);
            if (tgt == nullptr || !tgt->alive) {
                break;
            }
            const EntityDef* tdef = registry_.FindEntity(tgt->def_hash);
            for (const uint32_t uid : unit_ids) {
                Entity* u = entities_.Find(uid);
                if (u == nullptr || !u->alive || u->owner_slot != h.player_slot) {
                    continue;
                }
                if (tgt->owner_slot == h.player_slot && tdef != nullptr) {
                    if (tdef->traits.tunnel.enabled) {
                        economy_.EnterTunnelNetwork(h.player_slot, uid, tgt->entity_id, entities_,
                                                    registry_);
                    } else if (tdef->traits.transport.enabled &&
                               tgt->embarked_count < tdef->traits.transport.cargo_slots &&
                               tgt->embarked_count < Entity::kMaxEmbarked &&
                               u->transport_parent_id == 0U && !u->is_structure) {
                        tgt->embarked_ids[tgt->embarked_count++] = uid;
                        u->transport_parent_id = tgt->entity_id;
                        u->has_goal = false;
                    }
                } else {
                    if (economy_.ExecuteEngineerCapture(h.player_slot, uid, tgt->entity_id,
                                                        entities_, registry_, eco_cb)) {
                        continue;
                    }
                    economy_.ExecuteInfiltration(h.player_slot, uid, tgt->entity_id, entities_,
                                                 registry_, eco_cb);
                }
            }
            break;
        }
        case CommandOpcode::Evacuate: {
            // Unload transport or pop 1 entity from HFS Tunnel Network mouth.
            const uint32_t src_id =
                h.primary_id != 0U ? h.primary_id : (!unit_ids.empty() ? unit_ids[0] : 0U);
            Entity* src = entities_.Find(src_id);
            if (src == nullptr || !src->alive || src->owner_slot != h.player_slot) {
                break;
            }
            const EntityDef* sdef = registry_.FindEntity(src->def_hash);
            if (sdef != nullptr && sdef->traits.tunnel.enabled) {
                economy_.ExitTunnelNetwork(h.player_slot, src->entity_id, entities_, registry_);
            } else {
                for (uint8_t i = 0U; i < src->embarked_count; ++i) {
                    if (Entity* p = entities_.Find(src->embarked_ids[i])) {
                        p->transport_parent_id = 0U;
                        p->pos = {src->pos.x + Fixed64::FromMeters(static_cast<int32_t>(i) + 1),
                                  src->pos.y};
                    }
                    src->embarked_ids[i] = 0U;
                }
                src->embarked_count = 0U;
            }
            break;
        }
        case CommandOpcode::UseUnitAbility: {
            // Supports v1.1 CyberOverrideTrait, SmokeZone deploy, and SelfDetonate.
            const CombatEventSink sink{&SimWorld::OnVfxThunk, &SimWorld::OnAudioThunk,
                                       &SimWorld::OnEntityKilledThunk, this};
            for (const uint32_t uid : unit_ids) {
                Entity* u = entities_.Find(uid);
                if (u == nullptr || !u->alive || u->owner_slot != h.player_slot ||
                    u->emp_disabled_ticks > 0U) {
                    continue;
                }
                const EntityDef* udef = registry_.FindEntity(u->def_hash);
                if (udef == nullptr) {
                    continue;
                }
                if (udef->traits.cyber_override.enabled && h.target_entity_id != 0U) {
                    Entity* tgt = entities_.Find(h.target_entity_id);
                    if (tgt != nullptr && tgt->alive && tgt->owner_slot != h.player_slot &&
                        !tgt->is_structure &&
                        DistanceCm(u->pos, tgt->pos) <= udef->traits.cyber_override.range_cm) {
                        tgt->original_owner_slot = tgt->owner_slot;
                        tgt->owner_slot = h.player_slot;
                        tgt->cyber_override_ticks = udef->traits.cyber_override.duration_ticks;
                    }
                } else if (udef->traits.self_detonate.enabled) {
                    WeaponTraitBundle wt{};
                    if (udef->traits.self_detonate.leaves_hazmat_ticks > 0U) {
                        wt.hazmat_zone.enabled = true;
                        wt.hazmat_zone.radius_cm = udef->traits.self_detonate.radius_cm;
                        wt.hazmat_zone.duration_ticks = udef->traits.self_detonate.leaves_hazmat_ticks;
                        wt.hazmat_zone.dps_per_tick = 3;
                    }
                    ballistics_.ApplyAreaDamage(
                        current_tick_, u->entity_id, u->owner_slot, u->pos,
                        udef->traits.self_detonate.radius_cm, udef->traits.self_detonate.damage,
                        DamageType::ThermobaricHazmat, true, true, 10000, wt, balance_, registry_,
                        terrain_, entities_, sink);
                    u->hp = 0;
                    u->alive = false;
                    pending_destroy_ids_.push_back(u->entity_id);
                } else if (h.aux_y_cm == 1) {
                    // Deploy tactical LOS-blocking smoke screen.
                    ballistics_.SpawnTacticalZone(h.player_slot, target_m, 900, 160U, 0, true, false);
                }
            }
            break;
        }
        case CommandOpcode::ToggleEmcon: {
            for (const uint32_t uid : unit_ids) {
                if (Entity* u = entities_.Find(uid)) {
                    if (u->alive && u->owner_slot == h.player_slot) {
                        u->emcon_active = !u->emcon_active;
                    }
                }
            }
            break;
        }
        case CommandOpcode::ToggleOvercharge: {
            const uint32_t bid =
                h.primary_id != 0U ? h.primary_id : (!unit_ids.empty() ? unit_ids[0] : 0U);
            economy_.ToggleOvercharge(h.player_slot, bid, entities_);
            break;
        }
        case CommandOpcode::DeployOrPackMcr: {
            const uint32_t eid =
                h.primary_id != 0U ? h.primary_id : (!unit_ids.empty() ? unit_ids[0] : 0U);
            economy_.DeployOrPackMcr(h.player_slot, eid, entities_, registry_);
            break;
        }
        case CommandOpcode::PlaceScaffold: {
            const TileCoord origin = TerrainGrid::WorldToTile(target_m);
            economy_.PlaceScaffold(h.player_slot, h.primary_id, origin, registry_, terrain_,
                                   sensors_, entities_, eco_cb);
            break;
        }
        case CommandOpcode::CancelScaffold: {
            economy_.CancelScaffold(h.player_slot, h.primary_id, entities_, terrain_, eco_cb);
            break;
        }
        case CommandOpcode::SellStructure: {
            economy_.SellStructure(h.player_slot, h.primary_id, entities_, terrain_, registry_,
                                   eco_cb);
            break;
        }
        case CommandOpcode::EnqueueOrCancelUnit: {
            if (h.aux_x_cm < 0) {
                economy_.CancelUnitOrder(h.player_slot, h.primary_id);
            } else {
                const int32_t count = std::clamp(h.aux_x_cm == 0 ? 1 : h.aux_x_cm, 1, 5);
                for (int32_t i = 0; i < count; ++i) {
                    economy_.EnqueueUnit(h.player_slot, h.primary_id, registry_, entities_);
                }
            }
            break;
        }
        case CommandOpcode::SetRallyPoint: {
            const bool per_building = (h.flags & 2U) != 0U;
            economy_.SetRallyPoint(h.player_slot, h.primary_id, per_building, target_m, entities_);
            break;
        }
        case CommandOpcode::ResearchDoctrine: {
            economy_.ResearchDoctrine(h.player_slot, h.primary_id, registry_);
            break;
        }
        case CommandOpcode::CastGeneralPower: {
            const GeneralPowerDef* gp = registry_.FindGeneralPower(h.primary_id);
            if (economy_.CastGeneralPower(current_tick_, h.player_slot, h.primary_id, target_m,
                                          registry_, sensors_, balance_, terrain_, entities_,
                                          ballistics_, eco_cb)) {
                if (gp != nullptr && gp->trait.mode == GeneralPowerMode::ReconSweep) {
                    sensors_.StampTemporaryReveal(h.player_slot, target_m, gp->trait.radius_cm,
                                                  true);
                }
            }
            break;
        }
        case CommandOpcode::LaunchSuperweapon: {
            economy_.LaunchSuperweapon(current_tick_, h.player_slot, target_m, aux_m, registry_,
                                       balance_, terrain_, entities_, ballistics_, eco_cb);
            break;
        }
        case CommandOpcode::PauseOrResume: {
            paused_ = !paused_;
            break;
        }
        case CommandOpcode::Surrender: {
            economy_.SurrenderPlayer(h.player_slot);
            break;
        }
        case CommandOpcode::BuyBuildingUpgrade:
        case CommandOpcode::TacticalPing:
        case CommandOpcode::NoOp:
            break;
    }
}

void SimWorld::StepStatusTimersAndStealth() noexcept {
    for (Entity& e : entities_.Dense()) {
        if (!e.alive) {
            continue;
        }
        if (e.weapon_cooldown[0] > 0U) {
            --e.weapon_cooldown[0];
        }
        if (e.weapon_cooldown[1] > 0U) {
            --e.weapon_cooldown[1];
        }
        if (e.aps_cooldown_ticks > 0U) {
            --e.aps_cooldown_ticks;
        }
        if (e.emp_disabled_ticks > 0U) {
            --e.emp_disabled_ticks;
        }
        if (e.emp_grace_ticks > 0U) {
            --e.emp_grace_ticks;
        }
        if (e.emp_slow_ticks > 0U) {
            --e.emp_slow_ticks;
            if (e.emp_slow_ticks == 0U) {
                e.emp_slow_mult_bps = 10000;
            }
        }
        if (e.target_mark_ticks > 0U) {
            --e.target_mark_ticks;
            if (e.target_mark_ticks == 0U) {
                e.target_mark_bonus_bps = 0;
            }
        }
        if (e.cyber_override_ticks > 0U) {
            --e.cyber_override_ticks;
            if (e.cyber_override_ticks == 0U) {
                e.owner_slot = e.original_owner_slot;
            }
        }
        if (e.fire_reveal_ticks > 0U) {
            --e.fire_reveal_ticks;
        }
        if (e.battery_remaining_ticks > 0U) {
            --e.battery_remaining_ticks;
            if (e.battery_remaining_ticks == 0U) {
                e.hp = 0;
                e.alive = false;
                pending_destroy_ids_.push_back(e.entity_id);
                continue;
            }
        }

        // Update cloaking state based purely on CloakRuleTrait.
        const EntityDef* def = registry_.FindEntity(e.def_hash);
        if (def != nullptr && def->traits.cloak.enabled && !e.scaffold_active &&
            e.emp_disabled_ticks == 0U) {
            if (e.fire_reveal_ticks > 0U) {
                e.is_cloaked = false;
            } else if (def->traits.cloak.cloak_while_moving) {
                e.is_cloaked = true;
            } else {
                // Chameleon Plating: cloaks at <= max_cloak_speed_bps (e.g. 50%) of max_speed.
                const Fixed64 speed_limit = Fixed64::FromRaw(
                    (e.max_speed.raw * def->traits.cloak.max_cloak_speed_bps) / 10000LL);
                const Fixed64 speed_sq = e.vel.x * e.vel.x + e.vel.y * e.vel.y;
                e.is_cloaked = (speed_sq.raw <= (speed_limit * speed_limit).raw);
            }
        } else {
            e.is_cloaked = false;
        }
    }
}

void SimWorld::StepNavigation() noexcept {
    if (hpa_dirty_) {
        hpa_star_.ClearCache();
        hpa_dirty_ = false;
    }

    nav_agents_.clear();
    nav_entity_ids_.clear();

    for (const Entity& e : entities_.Dense()) {
        if (!e.alive || e.is_structure || e.in_tunnel_network || e.transport_parent_id != 0U ||
            e.emp_disabled_ticks > 0U || e.mcr_transforming || e.bridge_repair_ticks > 0U ||
            e.airfield_state == AirfieldUnitState::Parked ||
            e.airfield_state == AirfieldUnitState::Takeoff) {
            continue;
        }
        if (e.max_speed.raw <= 0) {
            continue;
        }

        NavAgentState a{};
        a.entity_id = e.entity_id;
        a.owner_slot = e.owner_slot;
        a.pos = e.pos;
        a.vel = e.vel;
        a.yaw_cdeg = e.hull_yaw_cdeg;
        a.radius = e.radius;

        int64_t eff_speed = e.max_speed.raw;
        eff_speed = (eff_speed * e.VeterancySpeedBps()) / 10000LL;
        eff_speed = (eff_speed * economy_.PlayerSpeedBonusBps(e.owner_slot, registry_)) / 10000LL;
        if (e.emp_slow_ticks > 0U) {
            eff_speed = (eff_speed * e.emp_slow_mult_bps) / 10000LL;
        }
        a.max_speed = Fixed64::FromRaw(std::max<int64_t>(1LL, eff_speed));
        a.accel = e.accel;
        a.max_turn_cdeg_per_tick = e.max_turn_cdeg_per_tick;
        a.locomotion = e.locomotion;
        a.passability_mask = e.passability_mask;
        a.clearance_tier = e.clearance_tier;
        a.rvo_mass = e.rvo_mass;
        a.goal_pos = e.goal_pos;
        a.goal_tile = e.goal_tile;
        a.has_goal = e.has_goal;
        a.stuck_ticks = e.stuck_ticks;
        a.nudge_ticks_remaining = e.nudge_ticks_remaining;
        a.nudge_dir_sign = e.nudge_dir_sign;
        a.progress_anchor = e.progress_anchor;

        nav_agents_.push_back(a);
        nav_entity_ids_.push_back(e.entity_id);
    }

    if (nav_agents_.empty()) {
        return;
    }

    rvo_.StepTick(current_tick_, terrain_, flow_field_, nav_agents_);

    for (size_t i = 0; i < nav_agents_.size(); ++i) {
        if (Entity* e = entities_.Find(nav_entity_ids_[i])) {
            const NavAgentState& a = nav_agents_[i];
            e->pos = a.pos;
            e->vel = a.vel;
            e->hull_yaw_cdeg = a.yaw_cdeg;
            e->has_goal = a.has_goal;
            e->stuck_ticks = a.stuck_ticks;
            e->nudge_ticks_remaining = a.nudge_ticks_remaining;
            e->nudge_dir_sign = a.nudge_dir_sign;
            e->progress_anchor = a.progress_anchor;
            // Sync embarked passengers' coordinates to parent transport.
            for (uint8_t p = 0U; p < e->embarked_count; ++p) {
                if (Entity* passenger = entities_.Find(e->embarked_ids[p])) {
                    passenger->pos = e->pos;
                }
            }
        }
    }
}

void SimWorld::RebuildCombatSpatialGrid() noexcept {
    spatial_head_.fill(-1);
    spatial_count_ = 0U;
    const uint16_t w = std::max<uint16_t>(1U, terrain_.Width());
    const uint16_t h = std::max<uint16_t>(1U, terrain_.Height());
    const int32_t cell_w = std::max<int32_t>(1, (w + static_cast<int32_t>(kSpatialGridDim) - 1) /
                                                    static_cast<int32_t>(kSpatialGridDim));
    const int32_t cell_h = std::max<int32_t>(1, (h + static_cast<int32_t>(kSpatialGridDim) - 1) /
                                                    static_cast<int32_t>(kSpatialGridDim));

    for (const Entity& e : entities_.Dense()) {
        if (!e.alive || e.in_tunnel_network || e.transport_parent_id != 0U ||
            spatial_count_ >= kMaxSpatialEntities) {
            continue;
        }
        const TileCoord tc = TerrainGrid::WorldToTile(e.pos);
        const int32_t cx =
            std::clamp(static_cast<int32_t>(tc.x) / cell_w, 0, static_cast<int32_t>(kSpatialGridDim) - 1);
        const int32_t cy =
            std::clamp(static_cast<int32_t>(tc.y) / cell_h, 0, static_cast<int32_t>(kSpatialGridDim) - 1);
        const size_t cell = static_cast<size_t>(cy) * kSpatialGridDim + static_cast<size_t>(cx);
        const int32_t idx = static_cast<int32_t>(spatial_count_++);
        spatial_eid_[static_cast<size_t>(idx)] = e.entity_id;
        spatial_next_[static_cast<size_t>(idx)] = spatial_head_[cell];
        spatial_head_[cell] = idx;
    }
}

uint32_t SimWorld::FindBestTargetFor(const Entity& attacker, const EntityDef& adef,
                                     const WeaponDef& weapon) const noexcept {
    (void)adef;
    const uint16_t w = std::max<uint16_t>(1U, terrain_.Width());
    const uint16_t h = std::max<uint16_t>(1U, terrain_.Height());
    const int32_t cell_w = std::max<int32_t>(1, (w + static_cast<int32_t>(kSpatialGridDim) - 1) /
                                                    static_cast<int32_t>(kSpatialGridDim));
    const int32_t cell_h = std::max<int32_t>(1, (h + static_cast<int32_t>(kSpatialGridDim) - 1) /
                                                    static_cast<int32_t>(kSpatialGridDim));
    const int32_t max_range_tiles = (weapon.range_cm + 299) / 300 + 2;
    const int32_t rad_cx = std::max<int32_t>(1, (max_range_tiles + cell_w - 1) / cell_w);
    const int32_t rad_cy = std::max<int32_t>(1, (max_range_tiles + cell_h - 1) / cell_h);

    const TileCoord atc = TerrainGrid::WorldToTile(attacker.pos);
    const int32_t acx =
        std::clamp(static_cast<int32_t>(atc.x) / cell_w, 0, static_cast<int32_t>(kSpatialGridDim) - 1);
    const int32_t acy =
        std::clamp(static_cast<int32_t>(atc.y) / cell_h, 0, static_cast<int32_t>(kSpatialGridDim) - 1);

    uint32_t best_id = 0U;
    int32_t best_dist = std::numeric_limits<int32_t>::max();
    const uint8_t revealed_mask = economy_.GlobalRevealedPlayerMask();

    const int32_t y0 = std::max<int32_t>(0, acy - rad_cy);
    const int32_t y1 = std::min<int32_t>(static_cast<int32_t>(kSpatialGridDim) - 1, acy + rad_cy);
    const int32_t x0 = std::max<int32_t>(0, acx - rad_cx);
    const int32_t x1 = std::min<int32_t>(static_cast<int32_t>(kSpatialGridDim) - 1, acx + rad_cx);

    for (int32_t cy = y0; cy <= y1; ++cy) {
        for (int32_t cx = x0; cx <= x1; ++cx) {
            int32_t idx = spatial_head_[static_cast<size_t>(cy) * kSpatialGridDim +
                                        static_cast<size_t>(cx)];
            while (idx >= 0) {
                const uint32_t cid = spatial_eid_[static_cast<size_t>(idx)];
                idx = spatial_next_[static_cast<size_t>(idx)];
                const Entity* cand = entities_.Find(cid);
                if (cand == nullptr || !cand->alive || cand->owner_slot == attacker.owner_slot) {
                    continue;
                }
                if (!AirfieldFsm::CanWeaponTargetAltitude(weapon, cand->altitude_layer)) {
                    continue;
                }
                const int32_t eff_range = SensorGrid4Hz::EffectiveWeaponRangeCm(
                    attacker, *cand, weapon.range_cm, terrain_);
                const int32_t d = DistanceCm(attacker.pos, cand->pos);
                if (d > eff_range) {
                    continue;
                }
                const VisibilityLevel vis = sensors_.QueryEntityVisibility(
                    attacker.owner_slot, *cand, entities_, registry_, revealed_mask);
                if (vis != VisibilityLevel::Visual) {
                    continue;
                }
                if (d < best_dist || (d == best_dist && cand->entity_id < best_id)) {
                    best_dist = d;
                    best_id = cand->entity_id;
                }
            }
        }
    }
    return best_id;
}

void SimWorld::StepGhostAttackResolution() noexcept {
    for (Entity& e : entities_.Dense()) {
        if (!e.alive || !e.ghost_attack_active) {
            continue;
        }
        // Only check reality once player's live Visual actually covers ghost_attack_tile!
        if (!sensors_.IsTileVisual(e.owner_slot, e.ghost_attack_tile.x, e.ghost_attack_tile.y)) {
            continue;
        }
        uint32_t found_enemy = 0U;
        for (const Entity& cand : entities_.Dense()) {
            if (!cand.alive || cand.owner_slot == e.owner_slot || !cand.is_structure) {
                continue;
            }
            if (DistanceCm(cand.pos, e.ghost_attack_pos) <= 450) {
                found_enemy = cand.entity_id;
                break;
            }
        }
        e.ghost_attack_active = false;
        if (found_enemy != 0U) {
            e.target_entity_id = found_enemy;
        } else {
            // Structure was destroyed/sold while shrouded; stop cleanly with zero prior FoW leak.
            e.has_goal = false;
        }
    }
}

void SimWorld::StepCombatAndFireports() noexcept {
    RebuildCombatSpatialGrid();

    const CombatEventSink sink{&SimWorld::OnVfxThunk, &SimWorld::OnAudioThunk,
                               &SimWorld::OnEntityKilledThunk, this};
    const auto power_states = economy_.PowerStates();
    const uint8_t revealed_mask = economy_.GlobalRevealedPlayerMask();

    const auto& dense = entities_.Dense();
    for (size_t i = 0; i < dense.size(); ++i) {
        const uint32_t eid = dense[i].entity_id;
        Entity* attacker = entities_.Find(eid);
        if (attacker == nullptr || !attacker->alive || attacker->scaffold_active ||
            attacker->in_tunnel_network || attacker->transport_parent_id != 0U ||
            attacker->emp_disabled_ticks > 0U || attacker->stance == UnitStance::HoldFire) {
            continue;
        }
        const EntityDef* adef = registry_.FindEntity(attacker->def_hash);
        if (adef == nullptr) {
            continue;
        }

        const uint8_t pstate =
            attacker->owner_slot < kMaxPlayers ? power_states[attacker->owner_slot] : 0U;
        const int32_t base_bonus_bps = static_cast<int32_t>(
            (static_cast<int64_t>(attacker->VeterancyDpsBps()) *
             economy_.PlayerDpsBonusBps(attacker->owner_slot, registry_)) /
            10000LL);

        // 1. Fire <= 2 native weapons.
        for (uint8_t w = 0U; w < adef->weapon_count && w < EntityDef::kMaxNativeWeapons; ++w) {
            const WeaponDef& weapon = adef->weapons[w];
            if (weapon.damage <= 0 || attacker->weapon_cooldown[w] > 0U) {
                continue;
            }
            // Energy defense 2-Tier Power rule:
            // - Total Blackout (power_state == 2): energy defense offline (-15 deg droop).
            // - Low Power (power_state == 1): 50% fire rate (2x reload_ticks).
            if (attacker->is_structure && weapon.is_energy_weapon && pstate >= 2U) {
                continue;
            }
            if (weapon.ammo_capacity > 0U && attacker->ammo[w] == 0U) {
                continue;
            }

            if (attacker->attack_ground_active) {
                const int32_t d = DistanceCm(attacker->pos, attacker->attack_ground_pos);
                if (d <= weapon.range_cm) {
                    const uint16_t eff_reload =
                        (attacker->is_structure && weapon.is_energy_weapon && pstate == 1U)
                            ? static_cast<uint16_t>(weapon.reload_ticks * 2U)
                            : weapon.reload_ticks;
                    attacker->weapon_cooldown[w] = eff_reload;
                    if (weapon.ammo_capacity > 0U) {
                        --attacker->ammo[w];
                    }
                    if (adef->traits.cloak.enabled) {
                        attacker->fire_reveal_ticks = economy_.PlayerFireRevealTicks(
                            attacker->owner_slot, adef->traits.cloak.fire_reveal_ticks, registry_);
                        attacker->is_cloaked = false;
                    }
                    ballistics_.FireWeapon(current_tick_, *attacker, weapon, 0U,
                                           attacker->attack_ground_pos, true, base_bonus_bps,
                                           balance_, registry_, terrain_, entities_, sink);
                }
                continue;
            }

            // Validate or acquire target.
            uint32_t tid = attacker->target_entity_id;
            const Entity* target = tid != 0U ? entities_.Find(tid) : nullptr;
            if (target == nullptr || !target->alive || target->in_tunnel_network ||
                target->transport_parent_id != 0U ||
                !AirfieldFsm::CanWeaponTargetAltitude(weapon, target->altitude_layer)) {
                tid = 0U;
                target = nullptr;
            }
            if (tid == 0U && ((attacker->entity_id + current_tick_) % 4U == 0U)) {
                tid = FindBestTargetFor(*attacker, *adef, weapon);
                target = tid != 0U ? entities_.Find(tid) : nullptr;
            }
            if (target == nullptr) {
                continue;
            }
            const VisibilityLevel vis = sensors_.QueryEntityVisibility(
                attacker->owner_slot, *target, entities_, registry_, revealed_mask);
            if (vis == VisibilityLevel::Hidden) {
                continue;
            }
            const int32_t eff_range = SensorGrid4Hz::EffectiveWeaponRangeCm(
                *attacker, *target, weapon.range_cm, terrain_);
            if (DistanceCm(attacker->pos, target->pos) > eff_range) {
                continue;
            }

            // Aim turret & fire!
            attacker->turret_yaw_cdeg = static_cast<int16_t>(
                LutTrig::Atan2Cdeg(target->pos.y - attacker->pos.y, target->pos.x - attacker->pos.x));
            const uint16_t eff_reload =
                (attacker->is_structure && weapon.is_energy_weapon && pstate == 1U)
                    ? static_cast<uint16_t>(weapon.reload_ticks * 2U)
                    : weapon.reload_ticks;
            attacker->weapon_cooldown[w] = eff_reload;
            if (weapon.ammo_capacity > 0U) {
                --attacker->ammo[w];
            }
            if (adef->traits.cloak.enabled) {
                attacker->fire_reveal_ticks = economy_.PlayerFireRevealTicks(
                    attacker->owner_slot, adef->traits.cloak.fire_reveal_ticks, registry_);
                attacker->is_cloaked = false;
            }
            ballistics_.FireWeapon(current_tick_, *attacker, weapon, target->entity_id, target->pos,
                                   false, base_bonus_bps, balance_, registry_, terrain_, entities_,
                                   sink);
        }

        // 2. Fireport Proxy: embarked infantry fire weapon 0 from parent transport's position.
        if (adef->traits.transport.enabled && attacker->embarked_count > 0U) {
            const uint8_t ports =
                std::min(attacker->embarked_count, adef->traits.transport.fireport_slots);
            for (uint8_t p = 0U; p < ports; ++p) {
                Entity* passenger = entities_.Find(attacker->embarked_ids[p]);
                if (passenger == nullptr || !passenger->alive || passenger->weapon_cooldown[0] > 0U) {
                    continue;
                }
                const EntityDef* pdef = registry_.FindEntity(passenger->def_hash);
                if (pdef == nullptr || pdef->weapon_count == 0U) {
                    continue;
                }
                const WeaponDef& pweap = pdef->weapons[0];
                uint32_t tid = attacker->target_entity_id;
                const Entity* target = tid != 0U ? entities_.Find(tid) : nullptr;
                if (target == nullptr || !target->alive ||
                    !AirfieldFsm::CanWeaponTargetAltitude(pweap, target->altitude_layer)) {
                    tid = FindBestTargetFor(*attacker, *pdef, pweap);
                    target = tid != 0U ? entities_.Find(tid) : nullptr;
                }
                if (target == nullptr) {
                    continue;
                }
                if (DistanceCm(attacker->pos, target->pos) > pweap.range_cm) {
                    continue;
                }
                passenger->pos = attacker->pos;
                passenger->weapon_cooldown[0] = pweap.reload_ticks;
                const int32_t p_bonus = static_cast<int32_t>(
                    (static_cast<int64_t>(passenger->VeterancyDpsBps()) *
                     economy_.PlayerDpsBonusBps(passenger->owner_slot, registry_)) /
                    10000LL);
                ballistics_.FireWeapon(current_tick_, *passenger, pweap, target->entity_id,
                                       target->pos, false, p_bonus, balance_, registry_, terrain_,
                                       entities_, sink);
            }
        }
    }
}

void SimWorld::PurgeDeadEntities() noexcept {
    if (pending_destroy_ids_.empty()) {
        return;
    }
    std::sort(pending_destroy_ids_.begin(), pending_destroy_ids_.end());
    pending_destroy_ids_.erase(
        std::unique(pending_destroy_ids_.begin(), pending_destroy_ids_.end()),
        pending_destroy_ids_.end());
    for (const uint32_t eid : pending_destroy_ids_) {
        DestroyEntity(eid);
    }
    pending_destroy_ids_.clear();
}

void SimWorld::StepTick(std::span<const LockstepCommandView> turn_cmds) noexcept {
    vfx_count_ = 0U;
    audio_count_ = 0U;
    pending_destroy_ids_.clear();

    // 1. VisibilityCommandGate + deterministic command dispatch.
    const uint8_t revealed_mask = economy_.GlobalRevealedPlayerMask();
    for (const LockstepCommandView& cmd : turn_cmds) {
        const GatedCommand gc = VisibilityCommandGate::Filter(cmd, entities_, sensors_, ghosts_,
                                                              registry_, revealed_mask);
        DispatchGatedCommand(gc, cmd.unit_ids);
    }

    if (paused_) {
        return;
    }

    // 2. Status timers & cloak rules.
    StepStatusTimersAndStealth();

    // 3. Economy, 2-Tier Power, Auto-Scaffold, Harvesters, MCR/Bridge & Victory.
    const EconomyCallbacks eco_cb{&SimWorld::SpawnEntityThunk, &SimWorld::DestroyEntityThunk,
                                  &SimWorld::OnVfxThunk, &SimWorld::OnAudioThunk, this};
    economy_.StepTick(current_tick_, registry_, terrain_, entities_, eco_cb);

    // 4. Airfield 4-pad 5-state FSM & OrphanLoiter.
    AirfieldFsm::StepAll(current_tick_, entities_, registry_);

    // 5. 2-Stage Non-Holonomic RVO + LazyFlowField Navigation.
    StepNavigation();

    // 6. Ghost attack resolution (strictly once live Visual reaches ghost_attack_tile).
    StepGhostAttackResolution();

    // 7. Combat target acquisition, <=2 native weapons, Fireport Proxy & Ballistics384.
    StepCombatAndFireports();
    const CombatEventSink sink{&SimWorld::OnVfxThunk, &SimWorld::OnAudioThunk,
                               &SimWorld::OnEntityKilledThunk, this};
    ballistics_.StepTick(current_tick_, balance_, registry_, terrain_, economy_.PowerStates(),
                         entities_, sink);

    // 8. Dam Flood Basin wave progression (if dam breached).
    if (terrain_.IsDamBreached()) {
        const auto flooded = terrain_.StepDamFlood(current_tick_);
        if (!flooded.empty()) {
            hpa_dirty_ = true;
            for (Entity& e : entities_.Dense()) {
                if (!e.alive || e.altitude_layer == AltitudeLayer::HighAlt ||
                    e.altitude_layer == AltitudeLayer::LowAlt ||
                    e.locomotion == LocomotionMode::Hovercraft ||
                    e.locomotion == LocomotionMode::SoftHydrodynamic) {
                    continue;
                }
                const TileCoord tc = TerrainGrid::WorldToTile(e.pos);
                if (terrain_.InBounds(tc.x, tc.y) && terrain_.At(tc.x, tc.y).IsFlooded()) {
                    e.hp = 0;
                    e.alive = false;
                    pending_destroy_ids_.push_back(e.entity_id);
                }
            }
        }
    }

    // 9. Clean up killed entities deterministically.
    PurgeDeadEntities();

    // 10. 4 Hz Sensor Grid & Per-Player Frozen Ghost Map synchronization.
    std::array<SmokeZoneRef, Ballistics384::kMaxTacticalZones> smoke_refs{};
    const size_t smoke_count = ballistics_.FillSmokeZoneRefs(smoke_refs);
    sensors_.StepUpdate(current_tick_, false, terrain_, entities_, registry_,
                        economy_.PowerStates(),
                        std::span<const SmokeZoneRef>(smoke_refs.data(), smoke_count));
    if (current_tick_ % SensorGrid4Hz::kUpdateIntervalTicks == 0U) {
        ghosts_.UpdateFromVisual(sensors_, entities_);
    }

    ++current_tick_;
}

bool SimWorld::HasEnergyWeapon(const EntityDef& def) noexcept {
    for (uint8_t w = 0U; w < def.weapon_count && w < EntityDef::kMaxNativeWeapons; ++w) {
        if (def.weapons[w].is_energy_weapon) {
            return true;
        }
    }
    return false;
}

void SimWorld::ExtractRenderState(uint8_t viewer_slot, RenderFrameBuffer& out) const noexcept {
    // STRICT CONTRACT: ZERO heap allocations permitted anywhere in this call path!
    out.tick = current_tick_;
    out.visible_entity_count = 0U;
    out.radar_blip_count = 0U;
    out.vfx_event_count = 0U;
    out.audio_event_count = 0U;

    // 1. Export Fog-of-War R8 grid directly into pre-allocated span.
    sensors_.ExportFowR8(viewer_slot, out.fow_r8_grid);

    const uint8_t revealed_mask = economy_.GlobalRevealedPlayerMask();
    const auto power_states = economy_.PowerStates();
    const uint8_t viewer_power = viewer_slot < kMaxPlayers ? power_states[viewer_slot] : 0U;

    uint16_t viewer_entity_count = 0U;

    // 2. Export live visible entities & RadarBlips (ONLY if viewer has Normal power).
    for (const Entity& e : entities_.Dense()) {
        if (!e.alive || e.in_tunnel_network || e.transport_parent_id != 0U) {
            continue;
        }
        if (e.owner_slot == viewer_slot) {
            ++viewer_entity_count;
        }

        const VisibilityLevel vis =
            sensors_.QueryEntityVisibility(viewer_slot, e, entities_, registry_, revealed_mask);

        if (vis == VisibilityLevel::Visual) {
            if (out.visible_entity_count < out.entities.size()) {
                RenderEntityPacked rp{};
                rp.entity_id = e.entity_id;
                rp.archetype_bucket_id = e.archetype_bucket_id;
                rp.owner_slot = e.owner_slot;
                rp.pos_x_cm = MetersToCm(e.pos.x);
                rp.pos_y_cm = MetersToCm(e.pos.y);
                rp.pos_z_cm = e.pos_z_cm;
                rp.hull_yaw_cdeg = e.hull_yaw_cdeg;
                rp.turret_yaw_cdeg = e.turret_yaw_cdeg;
                rp.pitch_cdeg = e.pitch_cdeg;
                rp.roll_cdeg = e.roll_cdeg;
                rp.hp_ratio_bps =
                    e.max_hp > 0
                        ? static_cast<uint16_t>(std::clamp<int64_t>(
                              (static_cast<int64_t>(e.hp) * 10000LL) / e.max_hp, 0LL, 10000LL))
                        : 0U;
                rp.build_progress_bps = e.build_progress_bps;
                rp.squad_alive = e.squad_alive;
                rp.veterancy_rank = e.veterancy_rank;
                rp.anim_clip = e.anim_clip;
                rp.custom_state = e.custom_state;

                uint8_t flags = 0U;
                if (e.owner_slot == viewer_slot && e.is_cloaked) {
                    flags |= kRenderFlagCloakedFriendly;
                }
                const EntityDef* def = registry_.FindEntity(e.def_hash);
                const uint8_t owner_pwr =
                    e.owner_slot < kMaxPlayers ? power_states[e.owner_slot] : 0U;
                const bool energy_def =
                    (def != nullptr && e.is_structure && !e.scaffold_active && HasEnergyWeapon(*def));

                if (e.emp_disabled_ticks > 0U || (energy_def && owner_pwr >= 2U)) {
                    flags |= kRenderFlagEmpDisabled;
                    rp.pitch_cdeg = -1500;  // Canonical -15 deg barrel droop on EMP / Total Blackout
                } else if (energy_def && owner_pwr == 1U) {
                    flags |= kRenderFlagLowPowerDim;  // 50% energy dim, NO -15 deg droop
                }

                rp.flags = flags;
                out.entities[out.visible_entity_count++] = rp;
            }
        } else if (vis == VisibilityLevel::RadarBlip && viewer_power == 0U &&
                   out.radar_blip_count < out.radar_blips.size()) {
            const TileCoord tc = TerrainGrid::WorldToTile(e.pos);
            if (tc.x >= 0 && tc.y >= 0) {
                const uint8_t btype = e.is_structure ? 2U : (e.altitude_layer != AltitudeLayer::Ground ? 1U : 0U);
                out.radar_blips[out.radar_blip_count++] = PackRadarBlip(
                    static_cast<uint16_t>(tc.x), static_cast<uint16_t>(tc.y), btype, e.owner_slot);
            }
        }
    }

    // 3. Export FrozenGhost structures for tiles NOT currently inside live Visual.
    for (const FrozenGhost& g : ghosts_.GhostsFor(viewer_slot)) {
        if (sensors_.IsTileVisual(viewer_slot, g.anchor_tile.x, g.anchor_tile.y)) {
            continue;
        }
        if (out.visible_entity_count >= out.entities.size()) {
            break;
        }
        RenderEntityPacked rp{};
        rp.entity_id = g.entity_id;
        rp.archetype_bucket_id = g.archetype_bucket_id;
        rp.owner_slot = g.owner_slot;
        rp.flags = kRenderFlagFrozenGhost;
        rp.pos_x_cm = g.pos_x_cm;
        rp.pos_y_cm = g.pos_y_cm;
        rp.pos_z_cm = g.pos_z_cm;
        rp.hull_yaw_cdeg = g.hull_yaw_cdeg;
        rp.turret_yaw_cdeg = g.hull_yaw_cdeg;
        rp.hp_ratio_bps = g.hp_ratio_bps;
        rp.build_progress_bps = g.build_progress_bps;
        rp.squad_alive = 1U;
        out.entities[out.visible_entity_count++] = rp;
    }

    // 4. Export FoW-gated VFX events.
    for (uint32_t i = 0U; i < vfx_count_ && out.vfx_event_count < out.vfx_events.size(); ++i) {
        const SimVfxEvent& ev = vfx_events_[i];
        const TileCoord tc = TerrainGrid::WorldToTile(CmToMetersVec(ev.x0_cm, ev.y0_cm));
        if (ev.owner_slot == viewer_slot || sensors_.IsTileVisual(viewer_slot, tc.x, tc.y)) {
            out.vfx_events[out.vfx_event_count++] = ev;
        }
    }

    // 5. Export FoW-gated Audio events.
    for (uint32_t i = 0U; i < audio_count_ && out.audio_event_count < out.audio_events.size(); ++i) {
        const SimAudioEvent& ev = audio_events_[i];
        const TileCoord tc = TerrainGrid::WorldToTile(CmToMetersVec(ev.x_cm, ev.y_cm));
        if (sensors_.IsTileVisual(viewer_slot, tc.x, tc.y)) {
            out.audio_events[out.audio_event_count++] = ev;
        }
    }

    // 6. Export PlayerHudTelemetry.
    if (viewer_slot < kMaxPlayers) {
        const PlayerEconomyState& p = economy_.Player(viewer_slot);
        out.hud.cash = p.cash;
        out.hud.power_produced = p.power_produced;
        out.hud.power_consumed = p.power_consumed;
        out.hud.power_state = p.power_state;
        out.hud.entity_count = viewer_entity_count;
        out.hud.entity_cap = EconomyProduction::kEntityCapPerPlayer;
        out.hud.commander_xp_points = p.commander_xp_points;
        out.hud.active_doctrine_id = p.active_doctrine_id;
        out.hud.superweapon_remaining_ticks = p.superweapon_remaining_ticks;
    }
}

void SimWorld::SerializeEntities(BinaryWriter& w) const noexcept {
    w.WriteU32(next_entity_id_);
    w.WriteU32(static_cast<uint32_t>(entities_.Size()));
    for (const Entity& e : entities_.Dense()) {
        SerializeEntity(w, e);
    }
}

bool SimWorld::DeserializeEntities(BinaryReader& r) noexcept {
    entities_.Clear();
    uint32_t count = 0U;
    if (!r.ReadU32(next_entity_id_) || !r.ReadU32(count) || count > 8192U) {
        return false;
    }
    entities_.Reserve(count);
    for (uint32_t i = 0U; i < count; ++i) {
        Entity e{};
        if (!DeserializeEntity(r, e)) {
            return false;
        }
        entities_.Emplace(e.entity_id, e);
    }
    return true;
}

uint64_t SimWorld::ComputeEntitiesHash() const noexcept {
    BinaryWriter w;
    SerializeEntities(w);
    return SplitSubHasher::HashBytes(w.Data(), SplitSubHasher::kSeedEntities);
}

SplitSubHashes SimWorld::ComputeHashes() const noexcept {
    SplitSubHashes h{};
    h.entities = ComputeEntitiesHash();
    h.economy = economy_.ComputeHash();
    h.projectiles = ballistics_.ComputeHash();

    BinaryWriter sensor_buf;
    sensors_.Serialize(sensor_buf);
    ghosts_.Serialize(sensor_buf);
    h.sensors = SplitSubHasher::HashBytes(sensor_buf.Data(), SplitSubHasher::kSeedSensors);

    h.prng = SplitSubHasher::HashPrng(prng_);
    h.terrain = SplitSubHasher::HashTerrain(terrain_);
    h.world = SplitSubHasher::CombineWorldHash(current_tick_, h);
    return h;
}

size_t SimWorld::WriteLz4Snapshot(std::span<uint8_t> dst) const noexcept {
    BinaryWriter w;
    w.WriteU32(kSnapshotMagic);
    w.WriteU16(kSnapshotVersion);
    w.WriteU16(terrain_.Width());
    w.WriteU16(terrain_.Height());
    w.WriteU8(paused_ ? 1U : 0U);
    w.WriteU32(current_tick_);
    w.WriteU32(rejected_cmd_count_);

    // PRNG state
    const auto st = prng_.State();
    for (uint64_t s : st) {
        w.WriteU64(s);
    }

    // Terrain dynamic state
    const auto tiles = terrain_.Tiles();
    w.WriteU32(static_cast<uint32_t>(tiles.size()));
    for (const TilePacked4B t : tiles) {
        w.WriteU8(t.nav_elev);
        w.WriteU8(t.biome_slope);
        w.WriteU8(t.cover_flood);
        w.WriteU8(t.res_bridge);
    }
    const auto occ = terrain_.BuildingOccupancy();
    w.WriteU32(static_cast<uint32_t>(occ.size()));
    w.WriteBytes(occ);
    const auto cvers = terrain_.ChunkVersions();
    w.WriteU32(static_cast<uint32_t>(cvers.size()));
    for (uint32_t v : cvers) {
        w.WriteU32(v);
    }
    w.WriteU32(terrain_.GlobalTerrainVersion());
    w.WriteU32(terrain_.DamBreachedTick());
    w.WriteU8(terrain_.CurrentFloodWaveStep());

    // Entities, Economy, Ballistics, Sensors & Ghosts
    SerializeEntities(w);
    economy_.Serialize(w);
    ballistics_.Serialize(w);
    sensors_.Serialize(w);
    ghosts_.Serialize(w);

    return Lz4Snapshot::Compress(w.Data(), dst);
}

bool SimWorld::ReadLz4Snapshot(std::span<const uint8_t> src) noexcept {
    std::vector<uint8_t> raw;
    if (!Lz4Snapshot::Decompress(src, raw)) {
        return false;
    }
    BinaryReader r(raw);
    uint32_t magic = 0U;
    uint16_t ver = 0U;
    uint16_t width = 0U;
    uint16_t height = 0U;
    uint8_t paused_byte = 0U;
    if (!r.ReadU32(magic) || magic != kSnapshotMagic || !r.ReadU16(ver) || ver != kSnapshotVersion ||
        !r.ReadU16(width) || !r.ReadU16(height) || !r.ReadU8(paused_byte) ||
        !r.ReadU32(current_tick_) || !r.ReadU32(rejected_cmd_count_)) {
        return false;
    }
    paused_ = (paused_byte != 0U);

    std::array<uint64_t, 4> st{};
    for (uint64_t& s : st) {
        if (!r.ReadU64(s)) {
            return false;
        }
    }
    prng_.SetState(st);

    if (!terrain_.Resize(width, height)) {
        return false;
    }
    uint32_t tile_count = 0U;
    if (!r.ReadU32(tile_count) || tile_count != terrain_.TileCount()) {
        return false;
    }
    std::vector<TilePacked4B> tiles(tile_count);
    for (uint32_t i = 0U; i < tile_count; ++i) {
        if (!r.ReadU8(tiles[i].nav_elev) || !r.ReadU8(tiles[i].biome_slope) ||
            !r.ReadU8(tiles[i].cover_flood) || !r.ReadU8(tiles[i].res_bridge)) {
            return false;
        }
    }
    uint32_t occ_count = 0U;
    if (!r.ReadU32(occ_count) || occ_count != tile_count) {
        return false;
    }
    std::vector<uint8_t> occ(occ_count);
    if (!r.ReadBytes(occ)) {
        return false;
    }
    uint32_t cver_count = 0U;
    if (!r.ReadU32(cver_count) || cver_count != terrain_.ChunkCount()) {
        return false;
    }
    std::vector<uint32_t> cvers(cver_count);
    for (uint32_t i = 0U; i < cver_count; ++i) {
        if (!r.ReadU32(cvers[i])) {
            return false;
        }
    }
    uint32_t gver = 0U;
    uint32_t dam_tick = 0U;
    uint8_t wave_step = 0U;
    if (!r.ReadU32(gver) || !r.ReadU32(dam_tick) || !r.ReadU8(wave_step)) {
        return false;
    }
    terrain_.RestoreDynamicState(tiles, occ, cvers, gver, dam_tick, wave_step);

    if (!DeserializeEntities(r) || !economy_.Deserialize(r) || !ballistics_.Deserialize(r) ||
        !sensors_.Deserialize(r) || !ghosts_.Deserialize(r)) {
        return false;
    }

    flow_field_.ClearCache();
    hpa_star_.ClearCache();
    hpa_dirty_ = false;
    vfx_count_ = 0U;
    audio_count_ = 0U;
    pending_destroy_ids_.clear();
    return true;
}

}  // namespace iron_horizon::sim
