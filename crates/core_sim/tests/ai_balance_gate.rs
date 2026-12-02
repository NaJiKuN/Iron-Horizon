use std::collections::BTreeMap;
use std::time::Instant;

use core_sim::{
    AiDifficulty, AiPersonality, AiPlayerConfig, AiWeatherModifiers, BalanceMatrix, EntityKind,
    FactionRegistry, MatchEndReason, OfficialMapData, SimWorld, SimulationWorld, SocketTables,
    TraitBits, build_world_for_official_map, prototype_hash_id_from_str,
};

const BALANCE_JSON: &str = include_str!("../../../data/balance_matrix.json");
const SOCKETS_JSON: &str = include_str!("../../../data/sockets_m02_tables.json");
const ATC_JSON: &str = include_str!("../../../data/factions/atc.json");
const VID_JSON: &str = include_str!("../../../data/factions/vid.json");
const HFS_JSON: &str = include_str!("../../../data/factions/hfs.json");
const NEUTRAL_JSON: &str = include_str!("../../../data/neutral_and_sub_entities.json");
const POWERS_JSON: &str = include_str!("../../../data/general_powers.json");

const WADI_MAP_JSON: &str = include_str!("../../../data/maps/official_scorched_wadi.json");
const METRO_MAP_JSON: &str = include_str!("../../../data/maps/official_metro_crossing.json");
const DAM_MAP_JSON: &str = include_str!("../../../data/maps/official_highland_hydro_dam.json");
const STRAIT_MAP_JSON: &str = include_str!("../../../data/maps/official_archipelago_strait.json");

const MAX_MATCH_TICKS: u32 = 12_000;

const BASE_FACTIONS: [&str; 3] = ["atc", "vid", "hfs"];

const NINE_SUB_COMMANDERS: [(&str, &str); 9] = [
    ("atc", "atc_vance_air_drone"),
    ("atc", "atc_sterling_helion_def"),
    ("atc", "atc_kael_specops"),
    ("vid", "vid_kozlov_heavy_air"),
    ("vid", "vid_morozova_thermo_siege"),
    ("vid", "vid_chen_arc_emp"),
    ("hfs", "hfs_rook_tunnel_swarm"),
    ("hfs", "hfs_nyx_ew_chameleon"),
    ("hfs", "hfs_kestrel_breach_hazmat"),
];

#[derive(Clone, Copy)]
struct MapSpec {
    short_name: &'static str,
    preset_id: &'static str,
    json: &'static str,
}

const OFFICIAL_MAPS: [MapSpec; 4] = [
    MapSpec {
        short_name: "Wadi",
        preset_id: "1v1",
        json: WADI_MAP_JSON,
    },
    MapSpec {
        short_name: "Metro",
        preset_id: "1v1",
        json: METRO_MAP_JSON,
    },
    MapSpec {
        short_name: "Dam",
        preset_id: "1v1",
        json: DAM_MAP_JSON,
    },
    MapSpec {
        short_name: "Strait",
        preset_id: "2v2",
        json: STRAIT_MAP_JSON,
    },
];

#[derive(Clone)]
struct CanonicalBundle {
    balance: BalanceMatrix,
    sockets: SocketTables,
    registry: FactionRegistry,
    maps: [OfficialMapData; 4],
    proto_names: BTreeMap<u32, String>,
    proto_traits: BTreeMap<u32, u64>,
}

fn load_canonical_bundle() -> CanonicalBundle {
    let balance = BalanceMatrix::from_json_str(BALANCE_JSON).expect("valid balance_matrix.json");
    let sockets = SocketTables::from_json_str(SOCKETS_JSON).expect("valid sockets_m02_tables.json");
    let mut registry = FactionRegistry::new();
    registry
        .load_full_canonical_bundle(ATC_JSON, VID_JSON, HFS_JSON, NEUTRAL_JSON, POWERS_JSON)
        .expect("full canonical 149-entity bundle must load cleanly");

    let mut proto_names = BTreeMap::new();
    let mut proto_traits = BTreeMap::new();
    for fb in registry.factions.values() {
        for s in fb.structures.values() {
            proto_names.insert(s.prototype_hash_id, s.id.clone());
            let mut mask = 0_u64;
            for t in &s.traits {
                if let Ok((b, _)) = core_sim::parse_trait_tag(t) {
                    mask |= b;
                }
            }
            proto_traits.insert(s.prototype_hash_id, mask);
        }
        for u in fb.units.values() {
            proto_names.insert(u.prototype_hash_id, u.id.clone());
            let mut mask = 0_u64;
            for t in &u.traits {
                if let Ok((b, _)) = core_sim::parse_trait_tag(t) {
                    mask |= b;
                }
            }
            proto_traits.insert(u.prototype_hash_id, mask);
        }
    }
    for n in registry.neutral_entities.values() {
        proto_names.insert(n.prototype_hash_id, n.id.clone());
    }

    let maps = [
        OfficialMapData::from_json_str(OFFICIAL_MAPS[0].json).expect("wadi map"),
        OfficialMapData::from_json_str(OFFICIAL_MAPS[1].json).expect("metro map"),
        OfficialMapData::from_json_str(OFFICIAL_MAPS[2].json).expect("dam map"),
        OfficialMapData::from_json_str(OFFICIAL_MAPS[3].json).expect("strait map"),
    ];

    CanonicalBundle {
        balance,
        sockets,
        registry,
        maps,
        proto_names,
        proto_traits,
    }
}

#[derive(Clone, Debug)]
struct MatchSideSpec {
    label: String,
    faction_id: &'static str,
    sub_commander_id: Option<&'static str>,
}

#[derive(Clone, Debug)]
struct MatchConfigSpec {
    map_idx: usize,
    seed: u64,
    personality: AiPersonality,
    team0: MatchSideSpec,
    team1: MatchSideSpec,
}

#[derive(Clone, Debug, Default)]
struct TeamTelemetry {
    shots_fired: u64,
    losses_total: u64,
    structures_lost: u64,
    powers_cast: u64,
    units_built: BTreeMap<String, u32>,
    structs_built: u32,
    credits_t2000: i32,
    credits_t4000: i32,
    credits_end: i32,
    structs_t2000: u32,
    structs_t4000: u32,
    structs_end: u32,
    xp_end: u8,
    doctrine_done: bool,
    // Signature trait activations observed
    beam_cascade_units: u32,
    chain_jump_units: u32,
    reactive_plating_units: u32,
    aps_triggers: u32,
    hazmat_zones: u32,
    salvage_crates: u32,
    salvage_tiers_earned: u32,
    tunnels_built: u32,
    drone_bays_active: u32,
    emp_disables_inflicted: u32,
    superweapons_launched: u32,
    holo_decoys_spawned: u32,
    burrows_started: u32,
    remaining_struct_hp: i64,
    remaining_army_value: i64,
    combat_score: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResolutionKind {
    Elimination,
    TimeoutAdvantage,
    Draw,
}

#[derive(Clone, Debug)]
struct MatchResult {
    map_name: &'static str,
    preset_id: &'static str,
    seed: u64,
    team0_label: String,
    team1_label: String,
    winning_team: Option<u8>,
    resolution_kind: ResolutionKind,
    resolution_tick: u32,
    wall_ms: f64,
    team0: TeamTelemetry,
    team1: TeamTelemetry,
}

fn run_single_match(bundle: &CanonicalBundle, cfg: &MatchConfigSpec) -> MatchResult {
    let t_start = Instant::now();
    let map_spec = OFFICIAL_MAPS[cfg.map_idx];
    let map = &bundle.maps[cfg.map_idx];
    let preset = map
        .find_preset(map_spec.preset_id)
        .expect("preset must exist");

    let mut player_factions: Vec<&str> = Vec::with_capacity(preset.spawns.len());
    for sp in &preset.spawns {
        if sp.team_id == 0 {
            player_factions.push(cfg.team0.faction_id);
        } else {
            player_factions.push(cfg.team1.faction_id);
        }
    }

    let mut world = build_world_for_official_map(
        map,
        map_spec.preset_id,
        cfg.seed,
        true,
        bundle.balance.clone(),
        bundle.sockets.clone(),
        &bundle.registry,
        &player_factions,
    )
    .expect("build_world_for_official_map must succeed");

    world
        .register_neutral_and_sub_entities_json(NEUTRAL_JSON)
        .expect("neutral/sub entities register cleanly");

    for sp in &preset.spawns {
        let side = if sp.team_id == 0 {
            &cfg.team0
        } else {
            &cfg.team1
        };
        assert!(
            world.configure_player_sub_commander(
                sp.slot_index,
                &bundle.registry,
                side.faction_id,
                side.sub_commander_id,
            ),
            "configure_player_sub_commander failed for {} / {:?}",
            side.faction_id,
            side.sub_commander_id
        );
        let sc_hash = side
            .sub_commander_id
            .map(prototype_hash_id_from_str)
            .unwrap_or(0);
        let ai_cfg = AiPlayerConfig {
            difficulty: AiDifficulty::Adaptive,
            personality: cfg.personality,
            weather: AiWeatherModifiers::default(),
            sub_commander_hash: sc_hash,
        };
        assert!(
            world.configure_ai_player_from_registry(
                sp.slot_index,
                &bundle.registry,
                Some(side.faction_id),
                ai_cfg,
            ),
            "configure_ai_player_from_registry failed for slot {}",
            sp.slot_index
        );
    }

    let mut t0 = TeamTelemetry::default();
    let mut t1 = TeamTelemetry::default();
    let mut max_seen_eid: u32 = 0;
    for e in world.entities.as_slice() {
        max_seen_eid = max_seen_eid.max(e.entity_id);
    }

    let mut active_sw_uids = [false; 8];
    let mut active_hazmat = [false; 32];
    let mut active_crates = [false; 32];
    let mut active_burrows = [false; 32];
    let mut active_decoys = [false; 32];
    let mut prev_aps_active_ids: Vec<u32> = Vec::new();
    let mut prev_emp_active_ids: Vec<u32> = Vec::new();
    let mut seen_salvage_tiers: Vec<(u32, u8)> = Vec::new();

    let micro_drone_hash = prototype_hash_id_from_str("sub_pegasus_micro_drone");
    let holo_decoy_hash = prototype_hash_id_from_str("sub_eclipse_holo_decoy");

    for tick_idx in 1..=MAX_MATCH_TICKS {
        world.step_tick(&[]);

        // Count VFX events emitted this tick (shots fired, kills, powers)
        let vfx_n = (world.vfx_count_this_tick as usize).min(world.vfx_ring.len());
        for ev in &world.vfx_ring[..vfx_n] {
            let slot = ev.owner_slot as usize;
            if slot < preset.spawns.len() {
                let team = world.economy.players[slot].team_id;
                let tm = if team == 0 { &mut t0 } else { &mut t1 };
                if ev.vfx_id == 1 {
                    tm.shots_fired += 1;
                } else if ev.vfx_id == 2 {
                    tm.losses_total += 1;
                } else if ev.vfx_id >= 10 {
                    tm.powers_cast += 1;
                }
            }
        }

        // Detect newly spawned units/structures for composition & trait counts
        let mut new_max_eid = max_seen_eid;
        for e in world.entities.as_slice() {
            if e.entity_id > max_seen_eid {
                new_max_eid = new_max_eid.max(e.entity_id);
                if (e.owner_slot as usize) < preset.spawns.len() {
                    let team = e.team_id;
                    let tm = if team == 0 { &mut t0 } else { &mut t1 };
                    let tmask = bundle
                        .proto_traits
                        .get(&e.prototype_hash_id)
                        .copied()
                        .unwrap_or(0);
                    if e.kind == EntityKind::Structure {
                        tm.structs_built += 1;
                        if (tmask & TraitBits::TUNNEL_NETWORK) != 0 {
                            tm.tunnels_built += 1;
                        }
                    } else if e.kind == EntityKind::Unit {
                        let name = bundle
                            .proto_names
                            .get(&e.prototype_hash_id)
                            .cloned()
                            .unwrap_or_else(|| format!("proto_{}", e.prototype_hash_id));
                        *tm.units_built.entry(name).or_insert(0) += 1;
                        if (tmask & TraitBits::BEAM_CASCADE) != 0 {
                            tm.beam_cascade_units += 1;
                        }
                        if (tmask & TraitBits::CHAIN_JUMP) != 0 {
                            tm.chain_jump_units += 1;
                        }
                        if (tmask & TraitBits::REACTIVE_PLATING) != 0 {
                            tm.reactive_plating_units += 1;
                        }
                        if (tmask & TraitBits::DRONE_BAY_SPAWNER) != 0 {
                            tm.drone_bays_active += 1;
                        }
                        if e.prototype_hash_id == micro_drone_hash {
                            tm.drone_bays_active += 1;
                        }
                        if e.prototype_hash_id == holo_decoy_hash {
                            tm.holo_decoys_spawned += 1;
                        }
                    }
                }
            }
        }
        max_seen_eid = new_max_eid;

        // Sample trait arena transitions every 10 ticks for minimal overhead
        if tick_idx % 10 == 0 {
            for (i, sw) in world.traits.superweapon_strikes.iter().enumerate() {
                if sw.active && !active_sw_uids[i] {
                    let tm = if sw.team_id == 0 { &mut t0 } else { &mut t1 };
                    tm.superweapons_launched += 1;
                }
                active_sw_uids[i] = sw.active;
            }
            for (i, hz) in world.traits.hazmat_zones.iter().enumerate() {
                if hz.active && !active_hazmat[i] {
                    let tm = if hz.team_id == 0 { &mut t0 } else { &mut t1 };
                    tm.hazmat_zones += 1;
                }
                active_hazmat[i] = hz.active;
            }
            for (i, sc) in world.traits.salvage_crates.iter().enumerate() {
                if sc.active && !active_crates[i] {
                    t0.salvage_crates += 1;
                }
                active_crates[i] = sc.active;
            }
            for (i, br) in world.traits.burrow_ops.iter().enumerate() {
                if br.active && !active_burrows[i] {
                    let team = world.economy.players[br.owner_slot as usize].team_id;
                    let tm = if team == 0 { &mut t0 } else { &mut t1 };
                    tm.burrows_started += 1;
                }
                active_burrows[i] = br.active;
            }
            for (i, hd) in world.traits.holo_decoys.iter().enumerate() {
                if hd.active
                    && !active_decoys[i]
                    && let Some(ent) = world.entities.get(hd.entity_id)
                {
                    let tm = if ent.team_id == 0 { &mut t0 } else { &mut t1 };
                    tm.holo_decoys_spawned += 1;
                }
                active_decoys[i] = hd.active;
            }
            for st in &world.traits.salvage_tiers {
                if st.entity_id != 0
                    && st.tier > 0
                    && !seen_salvage_tiers
                        .iter()
                        .any(|&(id, tr)| id == st.entity_id && tr == st.tier)
                {
                    seen_salvage_tiers.push((st.entity_id, st.tier));
                    if let Some(ent) = world.entities.get(st.entity_id) {
                        let tm = if ent.team_id == 0 { &mut t0 } else { &mut t1 };
                        tm.salvage_tiers_earned += 1;
                    }
                }
            }
            let mut cur_aps = Vec::new();
            let mut cur_emp = Vec::new();
            for e in world.entities.as_slice() {
                if e.hp_current > 0 && (e.owner_slot as usize) < preset.spawns.len() {
                    if e.aps_cooldown_remaining_ticks > 0 {
                        cur_aps.push(e.entity_id);
                        if !prev_aps_active_ids.contains(&e.entity_id) {
                            let tm = if e.team_id == 0 { &mut t0 } else { &mut t1 };
                            tm.aps_triggers += 1;
                        }
                    }
                    if e.emp_disabled_ticks > 0 {
                        cur_emp.push(e.entity_id);
                        if !prev_emp_active_ids.contains(&e.entity_id) {
                            // Attributed to opposing team inflicting EMP
                            let tm = if e.team_id == 0 { &mut t1 } else { &mut t0 };
                            tm.emp_disables_inflicted += 1;
                        }
                    }
                }
            }
            prev_aps_active_ids = cur_aps;
            prev_emp_active_ids = cur_emp;
        }

        if tick_idx == 2_000 || tick_idx == 4_000 {
            record_econ_snapshot(&world, preset.spawns.len(), tick_idx, &mut t0, &mut t1);
        }

        if world.economy.match_end_reason != MatchEndReason::None {
            break;
        }
    }

    let resolution_tick = world.current_tick();
    record_econ_snapshot(&world, preset.spawns.len(), u32::MAX, &mut t0, &mut t1);

    // Evaluate final remaining assets & combat score
    for e in world.entities.as_slice() {
        if e.hp_current > 0 && (e.owner_slot as usize) < preset.spawns.len() {
            let tm = if e.team_id == 0 { &mut t0 } else { &mut t1 };
            if e.kind == EntityKind::Structure {
                tm.remaining_struct_hp += e.hp_current as i64;
            } else if e.kind == EntityKind::Unit && !e.is_harvester && !e.is_mcr_unit {
                tm.remaining_army_value += e.base_cost_credits as i64;
            }
        }
    }

    // Track enemy structures destroyed roughly via built - surviving completed/active
    let mut t0_surv_structs = 0_u64;
    let mut t1_surv_structs = 0_u64;
    for e in world.entities.as_slice() {
        if e.hp_current > 0
            && e.kind == EntityKind::Structure
            && (e.owner_slot as usize) < preset.spawns.len()
        {
            if e.team_id == 0 {
                t0_surv_structs += 1;
            } else {
                t1_surv_structs += 1;
            }
        }
    }
    let init_per_team = (preset.spawns.len() as u64) / 2;
    t0.structures_lost = (t0.structs_built as u64 + init_per_team).saturating_sub(t0_surv_structs);
    t1.structures_lost = (t1.structs_built as u64 + init_per_team).saturating_sub(t1_surv_structs);

    t0.combat_score = t0.remaining_struct_hp / 5
        + t0.remaining_army_value / 4
        + (t1.structures_lost as i64) * 800
        + (t1.losses_total as i64) * 120;
    t1.combat_score = t1.remaining_struct_hp / 5
        + t1.remaining_army_value / 4
        + (t0.structures_lost as i64) * 800
        + (t0.losses_total as i64) * 120;

    let (winning_team, resolution_kind) = match world.economy.match_end_reason {
        MatchEndReason::Elimination | MatchEndReason::Surrender => (
            Some(world.economy.winning_team_id),
            ResolutionKind::Elimination,
        ),
        MatchEndReason::None | MatchEndReason::StalemateDraw => {
            let total_shots = t0.shots_fired + t1.shots_fired;
            let total_losses = t0.losses_total + t1.losses_total;
            if total_shots >= 50 && total_losses >= 10 {
                let max_s = t0.combat_score.max(t1.combat_score).max(1);
                let diff = (t0.combat_score - t1.combat_score).abs();
                // Require at least 12% genuine combat/asset advantage to adjudicate timeout
                if diff * 100 >= max_s * 12 {
                    let w = if t0.combat_score > t1.combat_score {
                        0
                    } else {
                        1
                    };
                    (Some(w), ResolutionKind::TimeoutAdvantage)
                } else {
                    (None, ResolutionKind::Draw)
                }
            } else {
                (None, ResolutionKind::Draw)
            }
        }
        _ => (None, ResolutionKind::Draw),
    };

    // Anti-rigging: every match MUST exhibit real active combat
    assert!(
        t0.shots_fired + t1.shots_fired > 0,
        "Match {} ({} vs {}, seed={}) had ZERO shots fired!",
        map_spec.short_name,
        cfg.team0.label,
        cfg.team1.label,
        cfg.seed
    );
    assert!(
        t0.losses_total + t1.losses_total > 0,
        "Match {} ({} vs {}, seed={}) had ZERO units/structures destroyed!",
        map_spec.short_name,
        cfg.team0.label,
        cfg.team1.label,
        cfg.seed
    );

    MatchResult {
        map_name: map_spec.short_name,
        preset_id: map_spec.preset_id,
        seed: cfg.seed,
        team0_label: cfg.team0.label.clone(),
        team1_label: cfg.team1.label.clone(),
        winning_team,
        resolution_kind,
        resolution_tick,
        wall_ms: t_start.elapsed().as_secs_f64() * 1_000.0,
        team0: t0,
        team1: t1,
    }
}

fn record_econ_snapshot(
    world: &SimWorld,
    player_count: usize,
    tick_tag: u32,
    t0: &mut TeamTelemetry,
    t1: &mut TeamTelemetry,
) {
    let mut c0 = 0_i32;
    let mut c1 = 0_i32;
    let mut xp0 = 0_u8;
    let mut xp1 = 0_u8;
    let mut doc0 = false;
    let mut doc1 = false;
    for ps in world.economy.players.iter().take(player_count) {
        if ps.team_id == 0 {
            c0 += ps.credits;
            xp0 = xp0.max(ps.commander_xp_points);
            doc0 |= ps.researched_doctrine_id != 0;
        } else {
            c1 += ps.credits;
            xp1 = xp1.max(ps.commander_xp_points);
            doc1 |= ps.researched_doctrine_id != 0;
        }
    }
    let mut s0 = 0_u32;
    let mut s1 = 0_u32;
    for e in world.entities.as_slice() {
        if e.hp_current > 0
            && e.kind == EntityKind::Structure
            && e.is_completed_structure()
            && (e.owner_slot as usize) < player_count
        {
            if e.team_id == 0 {
                s0 += 1;
            } else {
                s1 += 1;
            }
        }
    }
    match tick_tag {
        2_000 => {
            t0.credits_t2000 = c0;
            t1.credits_t2000 = c1;
            t0.structs_t2000 = s0;
            t1.structs_t2000 = s1;
        }
        4_000 => {
            t0.credits_t4000 = c0;
            t1.credits_t4000 = c1;
            t0.structs_t4000 = s0;
            t1.structs_t4000 = s1;
        }
        _ => {
            t0.credits_end = c0;
            t1.credits_end = c1;
            t0.structs_end = s0;
            t1.structs_end = s1;
            t0.xp_end = xp0;
            t1.xp_end = xp1;
            t0.doctrine_done = doc0;
            t1.doctrine_done = doc1;
        }
    }
}

fn run_matches_parallel(bundle: &CanonicalBundle, configs: &[MatchConfigSpec]) -> Vec<MatchResult> {
    let worker_count = std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 8))
        .unwrap_or(4);
    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let results: Vec<std::sync::Mutex<Option<MatchResult>>> = (0..configs.len())
        .map(|_| std::sync::Mutex::new(None))
        .collect();

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| {
                loop {
                    let idx = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if idx >= configs.len() {
                        break;
                    }
                    let res = run_single_match(bundle, &configs[idx]);
                    *results[idx].lock().unwrap() = Some(res);
                }
            });
        }
    });

    results
        .into_iter()
        .map(|m| m.into_inner().unwrap().unwrap())
        .collect()
}

#[derive(Default)]
struct CompetitorStats {
    wins: u32,
    losses: u32,
    draws: u32,
    elim_wins: u32,
    timeout_wins: u32,
    total_shots: u64,
    total_kills: u64,
    total_resolution_ticks: u64,
    matches: u32,
    units_built: BTreeMap<String, u32>,
    beam_cascade_units: u32,
    chain_jump_units: u32,
    reactive_plating_units: u32,
    aps_triggers: u32,
    hazmat_zones: u32,
    salvage_crates: u32,
    salvage_tiers_earned: u32,
    tunnels_built: u32,
    drone_bays_active: u32,
    emp_disables_inflicted: u32,
    superweapons_launched: u32,
    holo_decoys_spawned: u32,
    burrows_started: u32,
    powers_cast: u64,
    doctrines_done: u32,
}

impl CompetitorStats {
    fn win_rate_pct(&self) -> f64 {
        if self.matches == 0 {
            return 0.0;
        }
        ((self.wins as f64) + 0.5 * (self.draws as f64)) * 100.0 / (self.matches as f64)
    }

    fn record(
        &mut self,
        won: Option<bool>,
        kind: ResolutionKind,
        ticks: u32,
        own: &TeamTelemetry,
        opp: &TeamTelemetry,
    ) {
        self.matches += 1;
        match won {
            Some(true) => {
                self.wins += 1;
                if kind == ResolutionKind::Elimination {
                    self.elim_wins += 1;
                } else {
                    self.timeout_wins += 1;
                }
            }
            Some(false) => self.losses += 1,
            None => self.draws += 1,
        }
        self.total_shots += own.shots_fired;
        self.total_kills += opp.losses_total;
        self.total_resolution_ticks += ticks as u64;
        for (k, v) in &own.units_built {
            *self.units_built.entry(k.clone()).or_insert(0) += *v;
        }
        self.beam_cascade_units += own.beam_cascade_units;
        self.chain_jump_units += own.chain_jump_units;
        self.reactive_plating_units += own.reactive_plating_units;
        self.aps_triggers += own.aps_triggers;
        self.hazmat_zones += own.hazmat_zones;
        self.salvage_crates += own.salvage_crates;
        self.salvage_tiers_earned += own.salvage_tiers_earned;
        self.tunnels_built += own.tunnels_built;
        self.drone_bays_active += own.drone_bays_active;
        self.emp_disables_inflicted += own.emp_disables_inflicted;
        self.superweapons_launched += own.superweapons_launched;
        self.holo_decoys_spawned += own.holo_decoys_spawned;
        self.burrows_started += own.burrows_started;
        self.powers_cast += own.powers_cast;
        if own.doctrine_done {
            self.doctrines_done += 1;
        }
    }
}

fn top_units_str(map: &BTreeMap<String, u32>, limit: usize) -> String {
    let mut items: Vec<(&String, &u32)> = map.iter().collect();
    items.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    items
        .into_iter()
        .take(limit)
        .map(|(k, v)| format!("{k}:{v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn print_report(
    title: &str,
    results: &[MatchResult],
    tracked_labels: &[&str],
    min_pct: f64,
    max_pct: f64,
) -> BTreeMap<String, f64> {
    println!("\n================================================================================");
    println!(" {title} ({} matches)", results.len());
    println!("================================================================================");

    let mut by_competitor: BTreeMap<String, CompetitorStats> = BTreeMap::new();
    for &lbl in tracked_labels {
        by_competitor.insert(String::from(lbl), CompetitorStats::default());
    }

    #[derive(Default)]
    struct PairRow {
        t0_wins: u32,
        t1_wins: u32,
        draws: u32,
        elims: u32,
        timeouts: u32,
        total_ticks: u64,
        total_shots: u64,
        total_kills: u64,
        matches: u32,
    }
    let mut pair_rows: BTreeMap<(String, String, String), PairRow> = BTreeMap::new();

    for r in results {
        let t0_won = r.winning_team.map(|w| w == 0);
        let t1_won = r.winning_team.map(|w| w == 1);

        if let Some(st) = by_competitor.get_mut(&r.team0_label) {
            st.record(
                t0_won,
                r.resolution_kind,
                r.resolution_tick,
                &r.team0,
                &r.team1,
            );
        }
        if let Some(st) = by_competitor.get_mut(&r.team1_label) {
            st.record(
                t1_won,
                r.resolution_kind,
                r.resolution_tick,
                &r.team1,
                &r.team0,
            );
        }

        let (a_lbl, b_lbl, a_won, b_won) = if r.team0_label <= r.team1_label {
            (
                r.team0_label.clone(),
                r.team1_label.clone(),
                t0_won == Some(true),
                t1_won == Some(true),
            )
        } else {
            (
                r.team1_label.clone(),
                r.team0_label.clone(),
                t1_won == Some(true),
                t0_won == Some(true),
            )
        };
        let key = (a_lbl, b_lbl, String::from(r.map_name));
        let pr = pair_rows.entry(key).or_default();
        pr.matches += 1;
        if a_won {
            pr.t0_wins += 1;
        } else if b_won {
            pr.t1_wins += 1;
        } else {
            pr.draws += 1;
        }
        match r.resolution_kind {
            ResolutionKind::Elimination => pr.elims += 1,
            ResolutionKind::TimeoutAdvantage => pr.timeouts += 1,
            ResolutionKind::Draw => {}
        }
        pr.total_ticks += r.resolution_tick as u64;
        pr.total_shots += r.team0.shots_fired + r.team1.shots_fired;
        pr.total_kills += r.team0.losses_total + r.team1.losses_total;
    }

    println!("\n--- Per-Matchup Map Breakdown (Slot 0 <-> Slot 1 Swapped) ---");
    for ((a, b, map), pr) in &pair_rows {
        let avg_ticks = pr.total_ticks / (pr.matches.max(1) as u64);
        println!(
            "  [{map:6}] {a:28} vs {b:28} | W-L-D={}-{}-{} | elim={} t/o={} | avg_tick={avg_ticks:5} | shots={} kills={}",
            pr.t0_wins, pr.t1_wins, pr.draws, pr.elims, pr.timeouts, pr.total_shots, pr.total_kills
        );
    }

    println!(
        "\n--- Aggregate Win Rates & Signature Telemetry (Target [{min_pct:.0}%, {max_pct:.0}%]) ---"
    );
    let mut win_rates = BTreeMap::new();
    for (lbl, st) in &by_competitor {
        let wr = st.win_rate_pct();
        let avg_ticks = if st.matches > 0 {
            st.total_resolution_ticks / (st.matches as u64)
        } else {
            0
        };
        println!(
            "  {lbl:28} | {}-{} (D:{}) / {:2} = {wr:5.1}% | elimW={} toW={} | avg_t={avg_ticks:5} | shots={} kills={} | docs={} pwr={} sw={}",
            st.wins,
            st.losses,
            st.draws,
            st.matches,
            st.elim_wins,
            st.timeout_wins,
            st.total_shots,
            st.total_kills,
            st.doctrines_done,
            st.powers_cast,
            st.superweapons_launched,
        );
        println!(
            "    Traits: Beam={} Chain={} APS(units={},trig={}) Hazmat={} Salvage(cr={},tier={}) Tunnel={} DroneBay={} EMP={} Holo={} Burrow={}",
            st.beam_cascade_units,
            st.chain_jump_units,
            st.reactive_plating_units,
            st.aps_triggers,
            st.hazmat_zones,
            st.salvage_crates,
            st.salvage_tiers_earned,
            st.tunnels_built,
            st.drone_bays_active,
            st.emp_disables_inflicted,
            st.holo_decoys_spawned,
            st.burrows_started,
        );
        println!("    Top Units: {}", top_units_str(&st.units_built, 7));
        win_rates.insert(lbl.clone(), wr);
    }

    // Print sample economy curve from first 3 matches
    println!("\n--- Sample Economy Curves (t=2000 -> t=4000 -> end) ---");
    for r in results.iter().take(4) {
        println!(
            "  [{} {} seed={:#x}] end={:?}@{} ({:.0}ms): T0({}): ${}/{}s -> ${}/{}s -> ${}/{}s (xp={},doc={}) | T1({}): ${}/{}s -> ${}/{}s -> ${}/{}s (xp={},doc={})",
            r.map_name,
            r.preset_id,
            r.seed,
            r.resolution_kind,
            r.resolution_tick,
            r.wall_ms,
            r.team0_label,
            r.team0.credits_t2000,
            r.team0.structs_t2000,
            r.team0.credits_t4000,
            r.team0.structs_t4000,
            r.team0.credits_end,
            r.team0.structs_end,
            r.team0.xp_end,
            r.team0.doctrine_done,
            r.team1_label,
            r.team1.credits_t2000,
            r.team1.structs_t2000,
            r.team1.credits_t4000,
            r.team1.structs_t4000,
            r.team1.credits_end,
            r.team1.structs_end,
            r.team1.xp_end,
            r.team1.doctrine_done,
        );
    }

    win_rates
}

#[test]
fn tier1_base_factions_balance_gate() {
    let t0 = Instant::now();
    let bundle = load_canonical_bundle();
    let pairs = [("atc", "vid"), ("vid", "hfs"), ("hfs", "atc")];
    let seeds = [0xB107_0001_u64, 0xB107_0002_u64];

    let mut configs = Vec::new();
    for (pair_idx, &(fa, fb)) in pairs.iter().enumerate() {
        for map_idx in 0..OFFICIAL_MAPS.len() {
            for (seed_idx, &base_seed) in seeds.iter().enumerate() {
                let personality = if seed_idx == 0 {
                    AiPersonality::Balanced
                } else {
                    AiPersonality::ArmorSpearhead
                };
                let seed = base_seed ^ ((pair_idx as u64) << 16) ^ ((map_idx as u64) << 8);
                // Slot 0 = A, Slot 1 = B
                configs.push(MatchConfigSpec {
                    map_idx,
                    seed,
                    personality,
                    team0: MatchSideSpec {
                        label: String::from(fa),
                        faction_id: fa,
                        sub_commander_id: None,
                    },
                    team1: MatchSideSpec {
                        label: String::from(fb),
                        faction_id: fb,
                        sub_commander_id: None,
                    },
                });
                // Swapped: Slot 0 = B, Slot 1 = A (same seed to isolate spawn bias!)
                configs.push(MatchConfigSpec {
                    map_idx,
                    seed,
                    personality,
                    team0: MatchSideSpec {
                        label: String::from(fb),
                        faction_id: fb,
                        sub_commander_id: None,
                    },
                    team1: MatchSideSpec {
                        label: String::from(fa),
                        faction_id: fa,
                        sub_commander_id: None,
                    },
                });
            }
        }
    }

    let results = run_matches_parallel(&bundle, &configs);
    let win_rates = print_report(
        "TIER 1 BASE FACTIONS ROUND-ROBIN BALANCE GATE",
        &results,
        &BASE_FACTIONS,
        40.0,
        60.0,
    );
    println!("Tier 1 wall time: {:.2}s", t0.elapsed().as_secs_f64());

    for &fid in &BASE_FACTIONS {
        let wr = win_rates[fid];
        assert!(
            (40.0..=60.0).contains(&wr),
            "Tier 1 Balance Gate FAILED: base faction '{fid}' win rate {wr:.2}% is outside [40.0%, 60.0%]"
        );
    }
}

#[test]
fn tier2_nine_sub_commanders_balance_gate() {
    let t0 = Instant::now();
    let bundle = load_canonical_bundle();
    let mut configs = Vec::new();

    // 1. Each of the 9 Sub-Commanders vs BOTH opposing base factions across official maps with Slot 0 <-> Slot 1 swap
    //    (9 SCs * 4 map-opponent pairings * 2 slot swaps = 72 SC-vs-Base matches, 8 each)
    for (sc_idx, &(sc_faction, sc_id)) in NINE_SUB_COMMANDERS.iter().enumerate() {
        let opps: [&str; 2] = match sc_faction {
            "atc" => ["vid", "hfs"],
            "vid" => ["hfs", "atc"],
            _ => ["atc", "vid"],
        };
        // Pair each SC against Opp0 on Wadi & Dam, Opp1 on Metro & Strait (covering all 4 maps)
        let pairings = [
            (0_usize, opps[0]),
            (1_usize, opps[1]),
            (2_usize, opps[0]),
            (3_usize, opps[1]),
        ];
        for (p_i, &(map_idx, opp_faction)) in pairings.iter().enumerate() {
            let seed = 0xB207_0000_u64 ^ ((sc_idx as u64) << 16) ^ ((p_i as u64) << 8);
            configs.push(MatchConfigSpec {
                map_idx,
                seed,
                personality: AiPersonality::Balanced,
                team0: MatchSideSpec {
                    label: String::from(sc_id),
                    faction_id: sc_faction,
                    sub_commander_id: Some(sc_id),
                },
                team1: MatchSideSpec {
                    label: String::from(opp_faction),
                    faction_id: opp_faction,
                    sub_commander_id: None,
                },
            });
            configs.push(MatchConfigSpec {
                map_idx,
                seed,
                personality: AiPersonality::Balanced,
                team0: MatchSideSpec {
                    label: String::from(opp_faction),
                    faction_id: opp_faction,
                    sub_commander_id: None,
                },
                team1: MatchSideSpec {
                    label: String::from(sc_id),
                    faction_id: sc_faction,
                    sub_commander_id: Some(sc_id),
                },
            });
        }
    }

    // 2. Cross-faction Sub-Commander vs Sub-Commander matchups (9 pairings * 2 maps * 2 swaps = 36 matches -> +4 per SC = 12 total per SC!)
    let cross_sc_pairs = [
        (0_usize, 3_usize, 0_usize), // Vance vs Kozlov on Wadi
        (0_usize, 6_usize, 1_usize), // Vance vs Rook on Metro
        (1_usize, 4_usize, 2_usize), // Sterling vs Morozova on Dam
        (1_usize, 7_usize, 0_usize), // Sterling vs Nyx on Wadi
        (2_usize, 5_usize, 1_usize), // Kael vs Chen on Metro
        (2_usize, 8_usize, 2_usize), // Kael vs Kestrel on Dam
        (3_usize, 7_usize, 3_usize), // Kozlov vs Nyx on Strait
        (4_usize, 8_usize, 0_usize), // Morozova vs Kestrel on Wadi
        (5_usize, 6_usize, 2_usize), // Chen vs Rook on Dam
    ];
    for (c_i, &(idx_a, idx_b, map_idx)) in cross_sc_pairs.iter().enumerate() {
        let (fa, sca) = NINE_SUB_COMMANDERS[idx_a];
        let (fb, scb) = NINE_SUB_COMMANDERS[idx_b];
        let seed = 0xC207_0000_u64 ^ ((c_i as u64) << 12);
        configs.push(MatchConfigSpec {
            map_idx,
            seed,
            personality: AiPersonality::Balanced,
            team0: MatchSideSpec {
                label: String::from(sca),
                faction_id: fa,
                sub_commander_id: Some(sca),
            },
            team1: MatchSideSpec {
                label: String::from(scb),
                faction_id: fb,
                sub_commander_id: Some(scb),
            },
        });
        configs.push(MatchConfigSpec {
            map_idx,
            seed,
            personality: AiPersonality::Balanced,
            team0: MatchSideSpec {
                label: String::from(scb),
                faction_id: fb,
                sub_commander_id: Some(scb),
            },
            team1: MatchSideSpec {
                label: String::from(sca),
                faction_id: fa,
                sub_commander_id: Some(sca),
            },
        });
    }

    let results = run_matches_parallel(&bundle, &configs);
    let sc_labels: Vec<&str> = NINE_SUB_COMMANDERS.iter().map(|&(_, id)| id).collect();
    let win_rates = print_report(
        "TIER 2 NINE SUB-COMMANDERS BALANCE GATE",
        &results,
        &sc_labels,
        38.0,
        62.0,
    );
    println!("Tier 2 wall time: {:.2}s", t0.elapsed().as_secs_f64());

    for &(_, sc_id) in &NINE_SUB_COMMANDERS {
        let wr = win_rates[sc_id];
        assert!(
            (38.0..=62.0).contains(&wr),
            "Tier 2 Balance Gate FAILED: Sub-Commander '{sc_id}' win rate {wr:.2}% is outside [38.0%, 62.0%]"
        );
    }
}
