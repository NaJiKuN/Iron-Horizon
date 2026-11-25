#include "iron_horizon/data/faction_registry.hpp"

#include <algorithm>

namespace iron_horizon::sim {

namespace {

int32_t ReadI32(const JsonValue& obj, std::string_view key, int32_t fallback) noexcept {
    const JsonValue* v = obj.Find(key);
    return (v != nullptr && v->IsInt64()) ? static_cast<int32_t>(v->AsInt64()) : fallback;
}

uint16_t ReadU16(const JsonValue& obj, std::string_view key, uint16_t fallback) noexcept {
    const int32_t raw = ReadI32(obj, key, static_cast<int32_t>(fallback));
    return static_cast<uint16_t>(std::clamp<int32_t>(raw, 0, 65535));
}

uint8_t ReadU8(const JsonValue& obj, std::string_view key, uint8_t fallback) noexcept {
    const int32_t raw = ReadI32(obj, key, static_cast<int32_t>(fallback));
    return static_cast<uint8_t>(std::clamp<int32_t>(raw, 0, 255));
}

bool ReadBool(const JsonValue& obj, std::string_view key, bool fallback) noexcept {
    const JsonValue* v = obj.Find(key);
    return (v != nullptr && v->IsBool()) ? v->AsBool() : fallback;
}

bool ParseAltitudeLayer(std::string_view s, AltitudeLayer& out) noexcept {
    if (s == "Ground") { out = AltitudeLayer::Ground; return true; }
    if (s == "LowAlt") { out = AltitudeLayer::LowAlt; return true; }
    if (s == "HighAlt") { out = AltitudeLayer::HighAlt; return true; }
    if (s == "Naval") { out = AltitudeLayer::Naval; return true; }
    return false;
}

bool ParseLocomotionMode(std::string_view s, LocomotionMode& out) noexcept {
    if (s == "Infantry") { out = LocomotionMode::Infantry; return true; }
    if (s == "Tracked") { out = LocomotionMode::Tracked; return true; }
    if (s == "SoftAckermann") { out = LocomotionMode::SoftAckermann; return true; }
    if (s == "SoftHydrodynamic") { out = LocomotionMode::SoftHydrodynamic; return true; }
    if (s == "Hovercraft") { out = LocomotionMode::Hovercraft; return true; }
    return false;
}

bool ParseBallisticTier(std::string_view s, BallisticTier& out) noexcept {
    if (s == "Hitscan") { out = BallisticTier::Hitscan; return true; }
    if (s == "DirectApOccluded") { out = BallisticTier::DirectApOccluded; return true; }
    if (s == "BallisticArc") { out = BallisticTier::BallisticArc; return true; }
    return false;
}

}  // namespace

void FactionRegistry::Clear() noexcept {
    entities_.clear();
    doctrines_.clear();
    sub_commanders_.clear();
    general_powers_.clear();
}

bool FactionRegistry::ParseWeaponDef(const JsonValue& obj, WeaponDef& out,
                                     std::string& error_out) noexcept {
    if (!obj.IsObject()) {
        error_out = "weapon entry must be an object";
        return false;
    }
    out.damage = ReadI32(obj, "damage", out.damage);
    if (const JsonValue* dt = obj.Find("damage_type"); dt != nullptr && dt->IsString()) {
        if (!BalanceMatrix::ParseDamageType(dt->AsString(), out.damage_type)) {
            error_out = "invalid weapon damage_type: " + dt->AsString();
            return false;
        }
    }
    out.reload_ticks = std::max<uint16_t>(1U, ReadU16(obj, "reload_ticks", out.reload_ticks));
    out.range_cm = ReadI32(obj, "range_cm", out.range_cm);
    out.splash_radius_cm = ReadI32(obj, "splash_radius_cm", out.splash_radius_cm);
    if (const JsonValue* bt = obj.Find("ballistic_tier"); bt != nullptr && bt->IsString()) {
        if (!ParseBallisticTier(bt->AsString(), out.ballistic_tier)) {
            error_out = "invalid ballistic_tier: " + bt->AsString();
            return false;
        }
    }
    out.projectile_speed_cm_per_sec =
        ReadI32(obj, "projectile_speed_cm_per_sec", out.projectile_speed_cm_per_sec);
    out.intercept_hp = ReadI32(obj, "intercept_hp", out.intercept_hp);
    out.ammo_capacity = ReadU8(obj, "ammo_capacity", out.ammo_capacity);
    out.clears_cover = ReadBool(obj, "clears_cover", out.clears_cover);
    out.can_target_ground = ReadBool(obj, "can_target_ground", out.can_target_ground);
    out.can_target_low_air = ReadBool(obj, "can_target_low_air", out.can_target_low_air);
    out.can_target_high_air = ReadBool(obj, "can_target_high_air", out.can_target_high_air);
    out.is_energy_weapon = ReadBool(obj, "is_energy_weapon", out.is_energy_weapon);
    TraitRegistry::MergeWeaponTraits(out.traits, obj.Find("traits"));
    return true;
}

bool FactionRegistry::ApplyEntityFields(const JsonValue& obj, EntityDef& out, bool is_override,
                                        std::string& error_out) noexcept {
    if (!obj.IsObject()) {
        error_out = "entity definition must be an object";
        return false;
    }

    const JsonValue* id_v = obj.Find("id");
    if (id_v == nullptr || !id_v->IsString() || id_v->AsString().empty()) {
        error_out = "entity definition missing string 'id'";
        return false;
    }
    out.id = id_v->AsString();
    out.hash_id = HashId32(out.id);

    out.archetype_bucket_id = ReadU16(obj, "archetype_bucket_id", out.archetype_bucket_id);
    out.is_vital = ReadBool(obj, "is_vital", out.is_vital);
    out.is_refinery = ReadBool(obj, "is_refinery", out.is_refinery);
    out.is_airfield = ReadBool(obj, "is_airfield", out.is_airfield);
    out.is_late_econ = ReadBool(obj, "is_late_econ", out.is_late_econ);
    out.is_engineer = ReadBool(obj, "is_engineer", out.is_engineer);
    out.is_infiltrator = ReadBool(obj, "is_infiltrator", out.is_infiltrator);
    out.can_garrison = ReadBool(obj, "can_garrison", out.can_garrison);

    out.cost = ReadI32(obj, "cost", out.cost);
    out.build_ticks = std::max<uint16_t>(1U, ReadU16(obj, "build_ticks", out.build_ticks));
    out.max_hp = std::max<int32_t>(1, ReadI32(obj, "max_hp", out.max_hp));
    out.squad_size = std::max<uint8_t>(1U, ReadU8(obj, "squad_size", out.squad_size));

    if (const JsonValue* ac = obj.Find("armor_class"); ac != nullptr && ac->IsString()) {
        if (!BalanceMatrix::ParseArmorClass(ac->AsString(), out.armor_class)) {
            error_out = "invalid armor_class on " + out.id + ": " + ac->AsString();
            return false;
        }
    }

    out.power_delta = ReadI32(obj, "power_delta", out.power_delta);
    out.build_radius_tiles = ReadU8(obj, "build_radius_tiles", out.build_radius_tiles);
    out.footprint_w = std::max<uint8_t>(1U, ReadU8(obj, "footprint_w", out.footprint_w));
    out.footprint_h = std::max<uint8_t>(1U, ReadU8(obj, "footprint_h", out.footprint_h));
    out.scaffold_line = std::min<uint8_t>(1U, ReadU8(obj, "scaffold_line", out.scaffold_line));
    out.airfield_pads = std::min<uint8_t>(4U, ReadU8(obj, "airfield_pads", out.airfield_pads));
    out.limit_per_player = ReadU8(obj, "limit_per_player", out.limit_per_player);
    out.late_econ_income_per_sec =
        ReadI32(obj, "late_econ_income_per_sec", out.late_econ_income_per_sec);

    out.sight_range_cm = ReadI32(obj, "sight_range_cm", out.sight_range_cm);
    out.radar_range_cm = ReadI32(obj, "radar_range_cm", out.radar_range_cm);

    if (const JsonValue* alt = obj.Find("altitude_layer"); alt != nullptr && alt->IsString()) {
        if (!ParseAltitudeLayer(alt->AsString(), out.altitude_layer)) {
            error_out = "invalid altitude_layer on " + out.id;
            return false;
        }
    }
    if (const JsonValue* loco = obj.Find("locomotion"); loco != nullptr && loco->IsString()) {
        if (!ParseLocomotionMode(loco->AsString(), out.locomotion)) {
            error_out = "invalid locomotion on " + out.id;
            return false;
        }
    }

    out.passability_mask = ReadU8(obj, "passability_mask", out.passability_mask);
    out.clearance_tier = std::clamp<uint8_t>(ReadU8(obj, "clearance_tier", out.clearance_tier), 1U, 2U);
    out.rvo_mass = std::max<uint8_t>(1U, ReadU8(obj, "rvo_mass", out.rvo_mass));
    out.radius_cm = std::max<int32_t>(20, ReadI32(obj, "radius_cm", out.radius_cm));
    out.max_speed_cm_per_sec = ReadI32(obj, "max_speed_cm_per_sec", out.max_speed_cm_per_sec);
    out.accel_cm_per_sec2 = ReadI32(obj, "accel_cm_per_sec2", out.accel_cm_per_sec2);
    out.max_turn_cdeg_per_tick = static_cast<int16_t>(
        std::clamp<int32_t>(ReadI32(obj, "max_turn_cdeg_per_tick", out.max_turn_cdeg_per_tick),
                            50, 18000));

    if (const JsonValue* pby = obj.Find("produced_by"); pby != nullptr && pby->IsString()) {
        out.produced_by_tag_hash = HashId32(pby->AsString());
    }
    if (const JsonValue* ptag = obj.Find("producer_tag"); ptag != nullptr && ptag->IsString()) {
        out.producer_tag_hash = HashId32(ptag->AsString());
    }
    if (const JsonValue* fharv = obj.Find("free_harvester_id");
        fharv != nullptr && fharv->IsString() && !fharv->AsString().empty()) {
        out.free_harvester_hash = HashId32(fharv->AsString());
    }
    if (const JsonValue* pcat = obj.Find("production_category"); pcat != nullptr && pcat->IsInt64()) {
        const uint8_t c = static_cast<uint8_t>(std::clamp<int64_t>(pcat->AsInt64(), 0, 3));
        out.production_category = static_cast<ProductionCategory>(c);
    }

    if (const JsonValue* prereqs = obj.Find("prerequisites");
        prereqs != nullptr && prereqs->IsArray()) {
        out.prerequisite_hashes.clear();
        for (const JsonValue& p : prereqs->AsArray()) {
            if (!p.IsString() || p.AsString().empty()) {
                error_out = "prerequisite must be non-empty string on " + out.id;
                return false;
            }
            out.prerequisite_hashes.push_back(HashId32(p.AsString()));
        }
    }

    if (const JsonValue* weapons = obj.Find("weapons"); weapons != nullptr && weapons->IsArray()) {
        if (weapons->AsArray().size() > EntityDef::kMaxNativeWeapons) {
            error_out = "entity exceeds max 2 native weapons: " + out.id;
            return false;
        }
        out.weapon_count = static_cast<uint8_t>(weapons->AsArray().size());
        for (size_t i = 0; i < weapons->AsArray().size(); ++i) {
            WeaponDef w{};
            if (!ParseWeaponDef(weapons->AsArray()[i], w, error_out)) {
                return false;
            }
            out.weapons[i] = w;
        }
    } else if (!is_override && obj.Find("weapons") == nullptr) {
        out.weapon_count = 0U;
    }

    TraitRegistry::MergeEntityTraits(out.traits, obj.Find("traits"));
    return true;
}

bool FactionRegistry::LoadPackJsonText(std::string_view json_text,
                                       std::string& error_out) noexcept {
    const JsonParseResult parsed = PureIntJson::Parse(json_text);
    if (!parsed.ok) {
        error_out = parsed.error;
        return false;
    }
    return LoadPackJson(parsed.root, error_out);
}

bool FactionRegistry::LoadPackJson(const JsonValue& root, std::string& error_out) noexcept {
    if (!root.IsObject()) {
        error_out = "faction pack root must be an object";
        return false;
    }

    const JsonValue* factions = root.Find("factions");
    if (factions == nullptr || !factions->IsArray()) {
        error_out = "faction pack missing 'factions' array";
        return false;
    }

    struct PendingVariant {
        std::string faction_id;
        uint32_t faction_hash;
        const JsonValue* obj;
    };
    std::vector<PendingVariant> pending_variants;

    for (const JsonValue& fval : factions->AsArray()) {
        if (!fval.IsObject()) {
            error_out = "faction entry must be an object";
            return false;
        }
        const JsonValue* fid = fval.Find("id");
        if (fid == nullptr || !fid->IsString() || fid->AsString().empty()) {
            error_out = "faction missing 'id'";
            return false;
        }
        const std::string& faction_id = fid->AsString();
        const uint32_t faction_hash = HashId32(faction_id);

        if (const JsonValue* bldgs = fval.Find("buildings");
            bldgs != nullptr && bldgs->IsArray()) {
            for (const JsonValue& bobj : bldgs->AsArray()) {
                EntityDef def{};
                def.faction_id = faction_id;
                def.faction_hash = faction_hash;
                def.is_structure = true;
                if (!ApplyEntityFields(bobj, def, false, error_out)) {
                    return false;
                }
                entities_.push_back(std::move(def));
            }
        }

        if (const JsonValue* units = fval.Find("units"); units != nullptr && units->IsArray()) {
            for (const JsonValue& uobj : units->AsArray()) {
                EntityDef def{};
                def.faction_id = faction_id;
                def.faction_hash = faction_hash;
                def.is_structure = false;
                if (!ApplyEntityFields(uobj, def, false, error_out)) {
                    return false;
                }
                entities_.push_back(std::move(def));
            }
        }

        if (const JsonValue* vars = fval.Find("variants"); vars != nullptr && vars->IsArray()) {
            for (const JsonValue& vobj : vars->AsArray()) {
                pending_variants.push_back({faction_id, faction_hash, &vobj});
            }
        }

        if (const JsonValue* docs = fval.Find("doctrines"); docs != nullptr && docs->IsArray()) {
            for (const JsonValue& dobj : docs->AsArray()) {
                if (!dobj.IsObject()) {
                    error_out = "doctrine must be object";
                    return false;
                }
                const JsonValue* did = dobj.Find("id");
                if (did == nullptr || !did->IsString() || did->AsString().empty()) {
                    error_out = "doctrine missing id";
                    return false;
                }
                DoctrineDef d{};
                d.id = did->AsString();
                d.hash_id = HashId32(d.id);
                d.faction_id = faction_id;
                d.faction_hash = faction_hash;
                d.cost = ReadI32(dobj, "cost", 1200);
                d.research_ticks = std::max<uint16_t>(1U, ReadU16(dobj, "research_ticks", 600U));
                d.dps_mult_bps = ReadI32(dobj, "dps_mult_bps", 10000);
                d.hp_mult_bps = ReadI32(dobj, "hp_mult_bps", 10000);
                d.speed_mult_bps = ReadI32(dobj, "speed_mult_bps", 10000);
                d.fire_reveal_ticks_override = ReadU16(dobj, "fire_reveal_ticks_override", 0U);
                d.tunnel_heal_bonus_bps = ReadI32(dobj, "tunnel_heal_bonus_bps", 0);
                doctrines_.push_back(std::move(d));
            }
        }

        if (const JsonValue* scs = fval.Find("sub_commanders");
            scs != nullptr && scs->IsArray()) {
            for (const JsonValue& sobj : scs->AsArray()) {
                if (!sobj.IsObject()) {
                    error_out = "sub_commander must be object";
                    return false;
                }
                const JsonValue* sid = sobj.Find("id");
                if (sid == nullptr || !sid->IsString() || sid->AsString().empty()) {
                    error_out = "sub_commander missing id";
                    return false;
                }
                SubCommanderDef sc{};
                sc.id = sid->AsString();
                sc.hash_id = HashId32(sc.id);
                sc.faction_id = faction_id;
                sc.faction_hash = faction_hash;
                sc.cost_mult_bps = ReadI32(sobj, "cost_mult_bps", 10000);
                sc.hp_mult_bps = ReadI32(sobj, "hp_mult_bps", 10000);
                sc.dps_mult_bps = ReadI32(sobj, "dps_mult_bps", 10000);
                sc.speed_mult_bps = ReadI32(sobj, "speed_mult_bps", 10000);
                sub_commanders_.push_back(std::move(sc));
            }
        }
    }

    // Optional general_powers array at pack root.
    if (const JsonValue* gps = root.Find("general_powers"); gps != nullptr && gps->IsArray()) {
        for (const JsonValue& gpobj : gps->AsArray()) {
            if (!gpobj.IsObject()) {
                continue;
            }
            const JsonValue* gpid = gpobj.Find("id");
            if (gpid == nullptr || !gpid->IsString() || gpid->AsString().empty()) {
                continue;
            }
            GeneralPowerDef gp{};
            gp.id = gpid->AsString();
            gp.hash_id = HashId32(gp.id);
            EntityTraitBundle tmp = TraitRegistry::ParseEntityTraits(&gpobj);
            gp.trait = tmp.general_power;
            general_powers_.push_back(std::move(gp));
        }
    }

    SortIndices();

    // Resolve "extends" variants iteratively (supports multi-level inheritance + cycle detection).
    size_t remaining = pending_variants.size();
    std::vector<bool> resolved(pending_variants.size(), false);
    for (size_t pass = 0; pass < pending_variants.size() && remaining > 0U; ++pass) {
        bool progress = false;
        for (size_t i = 0; i < pending_variants.size(); ++i) {
            if (resolved[i]) {
                continue;
            }
            const JsonValue* vobj = pending_variants[i].obj;
            if (vobj == nullptr || !vobj->IsObject()) {
                error_out = "variant must be object";
                return false;
            }
            const JsonValue* ext = vobj->Find("extends");
            if (ext == nullptr || !ext->IsString() || ext->AsString().empty()) {
                error_out = "variant missing 'extends' parent id";
                return false;
            }
            const EntityDef* parent = FindEntityByName(ext->AsString());
            if (parent == nullptr) {
                continue;
            }
            EntityDef child = *parent;
            child.is_variant = true;
            child.extends_id = ext->AsString();
            child.faction_id = pending_variants[i].faction_id;
            child.faction_hash = pending_variants[i].faction_hash;
            if (!ApplyEntityFields(*vobj, child, true, error_out)) {
                return false;
            }
            entities_.push_back(std::move(child));
            SortIndices();
            resolved[i] = true;
            --remaining;
            progress = true;
        }
        if (!progress) {
            break;
        }
    }

    if (remaining > 0U) {
        error_out = "unresolved or cyclic 'extends' parent in variants";
        return false;
    }

    return true;
}

void FactionRegistry::SortIndices() noexcept {
    auto cmp_e = [](const EntityDef& a, const EntityDef& b) { return a.hash_id < b.hash_id; };
    std::sort(entities_.begin(), entities_.end(), cmp_e);
    auto cmp_d = [](const DoctrineDef& a, const DoctrineDef& b) { return a.hash_id < b.hash_id; };
    std::sort(doctrines_.begin(), doctrines_.end(), cmp_d);
    auto cmp_s = [](const SubCommanderDef& a, const SubCommanderDef& b) {
        return a.hash_id < b.hash_id;
    };
    std::sort(sub_commanders_.begin(), sub_commanders_.end(), cmp_s);
    auto cmp_g = [](const GeneralPowerDef& a, const GeneralPowerDef& b) {
        return a.hash_id < b.hash_id;
    };
    std::sort(general_powers_.begin(), general_powers_.end(), cmp_g);
}

void FactionRegistry::RegisterGeneralPower(const GeneralPowerDef& gp) noexcept {
    general_powers_.push_back(gp);
    SortIndices();
}

const EntityDef* FactionRegistry::FindEntity(uint32_t hash_id) const noexcept {
    const auto it = std::lower_bound(
        entities_.begin(), entities_.end(), hash_id,
        [](const EntityDef& def, uint32_t h) { return def.hash_id < h; });
    if (it != entities_.end() && it->hash_id == hash_id) {
        return &(*it);
    }
    return nullptr;
}

const DoctrineDef* FactionRegistry::FindDoctrine(uint32_t hash_id) const noexcept {
    const auto it = std::lower_bound(
        doctrines_.begin(), doctrines_.end(), hash_id,
        [](const DoctrineDef& def, uint32_t h) { return def.hash_id < h; });
    if (it != doctrines_.end() && it->hash_id == hash_id) {
        return &(*it);
    }
    return nullptr;
}

const SubCommanderDef* FactionRegistry::FindSubCommander(uint32_t hash_id) const noexcept {
    const auto it = std::lower_bound(
        sub_commanders_.begin(), sub_commanders_.end(), hash_id,
        [](const SubCommanderDef& def, uint32_t h) { return def.hash_id < h; });
    if (it != sub_commanders_.end() && it->hash_id == hash_id) {
        return &(*it);
    }
    return nullptr;
}

const GeneralPowerDef* FactionRegistry::FindGeneralPower(uint32_t hash_id) const noexcept {
    const auto it = std::lower_bound(
        general_powers_.begin(), general_powers_.end(), hash_id,
        [](const GeneralPowerDef& def, uint32_t h) { return def.hash_id < h; });
    if (it != general_powers_.end() && it->hash_id == hash_id) {
        return &(*it);
    }
    return nullptr;
}

bool FactionRegistry::ValidateAll(std::string& error_out) const noexcept {
    // 1. Verify unique hash IDs.
    for (size_t i = 1; i < entities_.size(); ++i) {
        if (entities_[i].hash_id == entities_[i - 1U].hash_id) {
            error_out = "duplicate entity hash_id: " + entities_[i].id;
            return false;
        }
    }

    // 2. Validate Sub-Commander [8500, 11500] bps modifier bounds.
    for (const SubCommanderDef& sc : sub_commanders_) {
        auto check_bps = [&](int32_t v, const char* field) -> bool {
            if (v < kSubCommanderMinBps || v > kSubCommanderMaxBps) {
                error_out = "Sub-Commander " + sc.id + " " + field + " out of [8500, 11500] bps";
                return false;
            }
            return true;
        };
        if (!check_bps(sc.cost_mult_bps, "cost_mult_bps") ||
            !check_bps(sc.hp_mult_bps, "hp_mult_bps") ||
            !check_bps(sc.dps_mult_bps, "dps_mult_bps") ||
            !check_bps(sc.speed_mult_bps, "speed_mult_bps")) {
            return false;
        }
    }

    // 3. Validate Tech Tree prerequisites & produced_by producer tags per faction.
    std::vector<uint32_t> faction_hashes;
    for (const EntityDef& def : entities_) {
        if (std::find(faction_hashes.begin(), faction_hashes.end(), def.faction_hash) ==
            faction_hashes.end()) {
            faction_hashes.push_back(def.faction_hash);
        }
        for (const uint32_t pre : def.prerequisite_hashes) {
            if (FindEntity(pre) == nullptr) {
                error_out = "missing prerequisite on entity: " + def.id;
                return false;
            }
        }
        if (!def.is_structure && def.produced_by_tag_hash != 0U) {
            bool has_producer = false;
            for (const EntityDef& cand : entities_) {
                if (cand.is_structure && cand.faction_hash == def.faction_hash &&
                    cand.producer_tag_hash == def.produced_by_tag_hash) {
                    has_producer = true;
                    break;
                }
            }
            if (!has_producer) {
                error_out = "unit has no matching produced_by structure in faction: " + def.id;
                return false;
            }
        }
    }

    // 4. Baseline Counter Floor per faction:
    // Every faction must field at least one Anti-Infantry, Anti-Armor, Anti-Air (HighAlt), and Detector.
    for (const uint32_t fhash : faction_hashes) {
        bool has_anti_infantry = false;
        bool has_anti_armor = false;
        bool has_anti_high_air = false;
        bool has_detector = false;

        for (const EntityDef& def : entities_) {
            if (def.faction_hash != fhash) {
                continue;
            }
            if (def.traits.detector.enabled) {
                has_detector = true;
            }
            for (uint8_t w = 0; w < def.weapon_count; ++w) {
                const WeaponDef& wd = def.weapons[w];
                if (wd.damage_type == DamageType::SmallArmsMg ||
                    wd.damage_type == DamageType::AutoCannonCiws ||
                    wd.damage_type == DamageType::ArtilleryHeSiege ||
                    wd.damage_type == DamageType::ThermobaricHazmat) {
                    has_anti_infantry = true;
                }
                if (wd.damage_type == DamageType::AtKineticAp ||
                    wd.damage_type == DamageType::AtgmTopAttack ||
                    wd.damage_type == DamageType::HelionArcEnergy) {
                    has_anti_armor = true;
                }
                if (wd.can_target_high_air && wd.damage_type == DamageType::FlakSamAa) {
                    has_anti_high_air = true;
                }
            }
        }
        if (!has_anti_infantry || !has_anti_armor || !has_anti_high_air || !has_detector) {
            error_out = "faction failed Baseline Counter Floor check (requires Anti-Infantry, "
                        "Anti-Armor, High-Alt AA, and Stealth Detector)";
            return false;
        }
    }

    return true;
}

}  // namespace iron_horizon::sim
