use alloc::vec;
use alloc::vec::Vec;

use wire_protocol::{CommandHeader, CommandOpcode, LockstepCommandView};

use crate::ai::{AiArena, AiCatalog, AiCommander4Layer, AiPlayerConfig, FixedAiCommandBuffer};
use crate::combat::airfield_fsm::{AircraftFlightState, AirfieldFsmArena, DEFAULT_STRIKE_JET_AMMO};
use crate::combat::ballistics_384::{
    BallisticsArena384, BallisticsTickReport, FireWeaponParams, MAX_ACTIVE_PROJECTILES,
    ProjectileArchetype, ProjectileFlags,
};
use crate::combat::per_player_ghost_map::PerPlayerGhostMap;
use crate::combat::sensor_grid_4hz::{
    ENTITY_VIS_STEALTH_REVEALED, PlayerSensorContext, SensorGrid4Hz, SensorMask,
};
use crate::data::balance_matrix::{ArmorClass, BPS_SCALE, BalanceMatrix, WeaponDamageType};
use crate::data::faction_registry::{
    AltitudeBand, FactionRegistry, FactionRegistryError, ProductionCategory, WeaponBlueprint,
    prototype_hash_id_from_str,
};
use crate::data::pure_int_json::{PureIntJsonValue, parse_pure_int_json};
use crate::data::socket_tables::{OffsetCm3, SocketProfileKind, SocketTables};
use crate::maps::OfficialMapData;
use crate::math::lut_trig::atan2_cm;
use crate::math::xoshiro256ss::Xoshiro256StarStar;
use crate::pathfinding::chunked_hpa::{ChunkedHpaStar, resolve_destination_with_radial_fallback};
use crate::pathfinding::lazy_flow_field::LazyFlowFieldCache;
use crate::pathfinding::rvo_nonholonomic::{LocomotionMode, RvoAgentState, RvoLocomotionArena};
use crate::pathfinding::terrain_grid::{ELEVATION_STEP_CM, TILE_SIZE_CM, TerrainGrid};
use crate::pathfinding::tile_packed::{
    BridgeSpanRecord, DamBreachState, NavDomain, PassabilityBits, TilePacked4B,
};
use crate::scenario::{
    CompiledScenarioAction, ScenarioActionKind, ScenarioBridgeEventKind, ScenarioDefinition,
    ScenarioError, ScenarioRunner, ScenarioTargetDomainKind,
};
use crate::serialization::lz4_snapshot::{
    LZ4_SNAPSHOT_HEADER_BYTES, SnapshotError, SnapshotReader, SnapshotWriter,
    pack_lz4_snapshot_into, unpack_lz4_snapshot_into,
};
use crate::serialization::render_state_view::{
    FOW_R8_SHROUD_EXPLORED, FOW_R8_UNEXPLORED, FOW_R8_VISIBLE, PlayerHudTelemetry,
    ProductionQueueSlot, RENDER_AUDIO_EVENT_CAPACITY, RENDER_ENTITY_CAPACITY,
    RENDER_PRODUCTION_QUEUE_CAPACITY, RENDER_PROJECTILE_CAPACITY, RENDER_RADAR_BLIP_CAPACITY,
    RENDER_RALLY_POINT_CAPACITY, RENDER_TACTICAL_PING_CAPACITY, RENDER_VFX_EVENT_CAPACITY,
    RENDER_WAYPOINT_SEGMENT_CAPACITY, RadarBlipRelation, RadarBlipType, RenderEntityFlags,
    RenderEntityPacked, RenderFrameBuffer, RenderProjectileFlags, RenderProjectilePacked,
    RenderRallyPoint, RenderWaypointSegment, ScenarioHudState, SelectedEntityTelemetry,
    SimAudioEvent, SimVfxEvent, SuperweaponTimerView, TacticalPingEvent, pack_radar_blip_u32,
    pack_render_custom_state,
};
use crate::serialization::split_sub_hasher::{SplitSubHasher, SplitSubHashes};
use crate::serialization::visibility_command_gate::{
    VisibilityGateVerdict, apply_gated_attack_order_to_selection, gate_player_command,
    step_visibility_target_locks,
};
use crate::traits::trait_registry::{
    LoiterWarheadRecord, SalvageCrateRecord, TraitBits, TraitRegistry, TraitStepOutputs,
    TraitValidationError, apply_production_veterancy_boost_if_active,
};
use crate::world::economy_production::{
    EconomyProductionSystem, MAX_PLAYERS, MAX_SUB_COMMANDER_DISABLED_UNITS, MatchEndReason,
    MatchOutcome, PowerGridTier, SUB_COMMANDER_CAT_AIR, SUB_COMMANDER_CAT_INFANTRY,
    SUB_COMMANDER_CAT_NAVAL, SUB_COMMANDER_CAT_STRUCTURE, SUB_COMMANDER_CAT_SUPERWEAPON,
    SUB_COMMANDER_CAT_VEHICLES, StructureRuntimeSpec, SubCommanderRuntimeProfile, UnitRuntimeSpec,
};
use crate::world::entity::{
    CloakMode, EntityKind, EntityState, EntityStatusFlags, NEUTRAL_OWNER_SLOT, NativeWeaponSlot,
    UnitStance, WeaponSlotFlags,
};
use crate::world::sparse_set::{INVALID_ENTITY_ID, SparseSet};

pub const MAX_WORLD_ENTITY_CAPACITY: u32 = 2_048;
pub const PLAYER_ENTITY_CAP_DEFAULT: u16 = 200;

/// Normative `SPEC.md` §8.2 `SimulationWorld` boundary contract.
pub trait SimulationWorld {
    fn current_tick(&self) -> u32;
    fn map_width(&self) -> u16;
    fn map_height(&self) -> u16;
    fn terrain_tiles(&self) -> &[TilePacked4B];
    fn bridge_spans(&self) -> &[BridgeSpanRecord];
    fn dam_breach_states(&self) -> &[DamBreachState];
    fn chunk_terrain_version(&self, chunk_x: u16, chunk_y: u16) -> u32;
    fn copy_dirty_chunks(&self, out_chunk_coords: &mut [u32], since_tick: u32) -> u32;
    fn step_tick(&mut self, turn_cmds: &[LockstepCommandView<'_>]);
    fn extract_render_state(
        &self,
        viewer_slot: u8,
        out: &mut RenderFrameBuffer<'_>,
        inspected_entity_id: u32,
    );
    fn compute_hashes(&self) -> SplitSubHashes;
    fn write_lz4_snapshot(&self, dst: &mut [u8]) -> u32;
    fn read_lz4_snapshot(&mut self, src: &[u8]) -> bool;
}

/// Complete `#![no_std]` + `#![forbid(unsafe_code)]` deterministic RTS simulation world (`v4.2`).
/// Executes `step_tick`, `extract_render_state`, `copy_dirty_chunks`, and `Lz4Snapshot` I/O
/// with strictly **`0` heap allocations**.
pub struct SimWorld {
    pub tick: u32,
    pub prng: Xoshiro256StarStar,
    pub terrain: TerrainGrid,
    pub hpa: ChunkedHpaStar,
    pub flow_cache: LazyFlowFieldCache,
    pub rvo: RvoLocomotionArena,
    pub entities: SparseSet<EntityState>,
    pub balance: BalanceMatrix,
    pub sockets: SocketTables,
    pub traits: TraitRegistry,
    pub economy: EconomyProductionSystem,
    pub sensors: SensorGrid4Hz,
    pub ghost_map: PerPlayerGhostMap,
    pub ballistics: BallisticsArena384,
    pub airfields: AirfieldFsmArena,
    pub tactical_pings: [TacticalPingEvent; 16],
    pub vfx_ring: [SimVfxEvent; 512],
    pub vfx_count_this_tick: u32,
    pub audio_ring: [SimAudioEvent; 128],
    pub audio_count_this_tick: u32,
    pub power_cooldown_ticks: [[u16; 6]; 8],
    pub scenario_hud: ScenarioHudState,
    pub scenario: ScenarioRunner,
    pub ai: AiArena,
    ai_cmd_scratch: FixedAiCommandBuffer,
    airfield_proto_hashes: [u32; 8],
    airfield_proto_count: u32,
    default_airdrop_infantry_proto_by_slot: [u32; 8],
    snapshot_raw_scratch: Vec<u8>,
}

impl SimWorld {
    pub fn new(
        map_width: u16,
        map_height: u16,
        seed: u64,
        enable_stalemate_detector: bool,
        balance: BalanceMatrix,
        sockets: SocketTables,
    ) -> Self {
        let terrain = TerrainGrid::new_flat_dry(map_width, map_height, 0, 0);
        let hpa = ChunkedHpaStar::new(map_width, map_height);
        let flow_cache = LazyFlowFieldCache::new(map_width, map_height, 96);
        let rvo = RvoLocomotionArena::new(map_width, map_height);
        let entities = SparseSet::new(MAX_WORLD_ENTITY_CAPACITY, MAX_WORLD_ENTITY_CAPACITY + 2);
        let sensors = SensorGrid4Hz::new(map_width, map_height, MAX_WORLD_ENTITY_CAPACITY + 1);
        let ghost_map = PerPlayerGhostMap::new();
        let tile_count = (map_width as u32) * (map_height as u32);
        let scratch_len = 2_097_152_u32.saturating_add(tile_count.saturating_mul(16));

        Self {
            tick: 0,
            prng: Xoshiro256StarStar::from_seed(seed),
            terrain,
            hpa,
            flow_cache,
            rvo,
            entities,
            balance,
            sockets,
            traits: TraitRegistry::new(),
            economy: EconomyProductionSystem::new(enable_stalemate_detector),
            sensors,
            ghost_map,
            ballistics: BallisticsArena384::new(),
            airfields: AirfieldFsmArena::new(),
            tactical_pings: [TacticalPingEvent::default(); 16],
            vfx_ring: [SimVfxEvent::default(); 512],
            vfx_count_this_tick: 0,
            audio_ring: [SimAudioEvent::default(); 128],
            audio_count_this_tick: 0,
            power_cooldown_ticks: [[0_u16; 6]; 8],
            scenario_hud: ScenarioHudState::default(),
            scenario: ScenarioRunner::new(),
            ai: AiArena::new(),
            ai_cmd_scratch: FixedAiCommandBuffer::new(),
            airfield_proto_hashes: [0_u32; 8],
            airfield_proto_count: 0,
            default_airdrop_infantry_proto_by_slot: [0_u32; 8],
            snapshot_raw_scratch: vec![0_u8; scratch_len as usize],
        }
    }

    /// Configures `slot`'s runtime Sub-Commander modifiers (`cost_bps`, `hp_bps`, `damage_bps`,
    /// `speed_bps`, `build_time_bps`, `category_modifiers_bps`, `disabled_units`, `exclusive_prototype`)
    /// from `FactionRegistry`. Pass `None` (or `Some("")`) to reset to the base faction identity (`10_000` bps).
    pub fn configure_player_sub_commander(
        &mut self,
        slot: u8,
        registry: &FactionRegistry,
        faction_id: &str,
        sub_commander_id: Option<&str>,
    ) -> bool {
        if (slot as u32) >= MAX_PLAYERS {
            return false;
        }
        let Some(fb) = registry.factions.get(faction_id) else {
            return false;
        };

        let sc_len = fb.sub_commanders.len() as u32;
        let mut s_i: u32 = 0;
        while s_i < sc_len {
            let sc = &fb.sub_commanders[s_i as usize];
            if let Some(ref excl_id) = sc.exclusive_prototype {
                self.economy.register_exclusive_prototype(
                    prototype_hash_id_from_str(excl_id),
                    prototype_hash_id_from_str(&sc.id),
                );
            }
            s_i += 1;
        }

        let clean_id = sub_commander_id.map(str::trim).filter(|s| !s.is_empty());
        let profile = if let Some(sc_id) = clean_id {
            let Some(sc) = fb.find_sub_commander(sc_id) else {
                return false;
            };
            let mut cat_mods = [BPS_SCALE; 6];
            for (ckey, cval) in &sc.category_modifiers_bps {
                match ckey.as_str() {
                    "Infantry" => cat_mods[SUB_COMMANDER_CAT_INFANTRY as usize] = *cval,
                    "Vehicles" | "Vehicle" => cat_mods[SUB_COMMANDER_CAT_VEHICLES as usize] = *cval,
                    "Air" => cat_mods[SUB_COMMANDER_CAT_AIR as usize] = *cval,
                    "Naval" => cat_mods[SUB_COMMANDER_CAT_NAVAL as usize] = *cval,
                    "Structure" | "Structures" => {
                        cat_mods[SUB_COMMANDER_CAT_STRUCTURE as usize] = *cval
                    }
                    "Superweapon" | "Superweapons" => {
                        cat_mods[SUB_COMMANDER_CAT_SUPERWEAPON as usize] = *cval
                    }
                    _ => {}
                }
            }
            let mut disabled_hashes = [0_u32; 8];
            let mut disabled_count: u8 = 0;
            for du in &sc.disabled_units {
                if (disabled_count as u32) >= MAX_SUB_COMMANDER_DISABLED_UNITS {
                    break;
                }
                disabled_hashes[disabled_count as usize] = prototype_hash_id_from_str(du);
                disabled_count += 1;
            }
            SubCommanderRuntimeProfile {
                sub_commander_hash: prototype_hash_id_from_str(&sc.id),
                cost_bps: sc.cost_bps,
                hp_bps: sc.hp_bps,
                damage_bps: sc.damage_bps,
                speed_bps: sc.speed_bps,
                build_time_bps: sc.build_time_bps,
                category_modifiers_bps: cat_mods,
                disabled_unit_hashes: disabled_hashes,
                disabled_unit_count: disabled_count,
                exclusive_prototype_hash: sc
                    .exclusive_prototype
                    .as_deref()
                    .map_or(0, prototype_hash_id_from_str),
            }
        } else {
            SubCommanderRuntimeProfile::default()
        };

        self.economy
            .configure_player_sub_commander_profile(slot, profile);

        if self.tick == 0 {
            let ids_len = self.entities.len();
            let mut idx: u32 = 0;
            while idx < ids_len {
                let eid = self.entities.ids_slice()[idx as usize];
                let Some(e_snap) = self.entities.get(eid).copied() else {
                    idx += 1;
                    continue;
                };
                if e_snap.owner_slot == slot && e_snap.hp_current > 0 && !e_snap.is_scaffold {
                    if e_snap.kind == EntityKind::Structure
                        && let Some(spec) =
                            self.economy.find_structure_spec(e_snap.prototype_hash_id)
                    {
                        let eff_hp = self.economy.effective_structure_max_hp(slot, &spec);
                        let eff_cost = self.economy.effective_structure_cost(slot, &spec);
                        if let Some(e_mut) = self.entities.get_mut(eid) {
                            e_mut.hp_max_base = eff_hp;
                            e_mut.base_cost_credits = eff_cost;
                            e_mut.recompute_effective_max_hp(false);
                            e_mut.hp_current = e_mut.hp_max_effective;
                        }
                    } else if e_snap.kind == EntityKind::Unit
                        && let Some(spec) = self.economy.find_unit_spec(e_snap.prototype_hash_id)
                    {
                        let eff_hp = self.economy.effective_unit_max_hp(slot, &spec);
                        let eff_cost = self.economy.effective_unit_cost(slot, &spec);
                        let eff_speed = self.economy.effective_unit_speed(slot, &spec);
                        if let Some(e_mut) = self.entities.get_mut(eid) {
                            e_mut.hp_max_base = eff_hp;
                            e_mut.base_cost_credits = eff_cost;
                            e_mut.base_speed_cm_per_sec = eff_speed;
                            e_mut.recompute_effective_max_hp(false);
                            e_mut.hp_current = e_mut.hp_max_effective;
                        }
                        if let Some(ag_mut) = self.rvo.agent_by_id_mut(eid) {
                            ag_mut.max_speed_cm_ps = eff_speed.max(100);
                        }
                    }
                }
                idx += 1;
            }
        }
        true
    }

    /// Configures `slot` as a faction-agnostic `4`-Layer Adaptive AI player (`0` hardcoded faction IDs).
    /// Discovers all structures, units, weapons, traits, doctrines, and powers from `FactionRegistry`,
    /// honoring any Sub-Commander specified in `config.sub_commander_hash` (or already configured on `slot`).
    pub fn configure_ai_player_from_registry(
        &mut self,
        slot: u8,
        registry: &FactionRegistry,
        faction_id_opt: Option<&str>,
        mut config: AiPlayerConfig,
    ) -> bool {
        if (slot as u32) >= MAX_PLAYERS {
            return false;
        }
        let resolved_fid = if let Some(fid) = faction_id_opt {
            fid
        } else {
            let hq_hash = self.economy.players[slot as usize].hq_proto_hash;
            let Some((fid, _)) = registry.structures_by_hash.get(&hq_hash) else {
                return false;
            };
            fid.as_str()
        };
        let Some(fb) = registry.factions.get(resolved_fid) else {
            return false;
        };
        if config.sub_commander_hash != 0 {
            let Some(sc) = fb.find_sub_commander_by_hash(config.sub_commander_hash) else {
                return false;
            };
            let sc_id = sc.id.as_str();
            if !self.configure_player_sub_commander(slot, registry, resolved_fid, Some(sc_id)) {
                return false;
            }
        } else {
            let existing_sc_hash = self.economy.players[slot as usize]
                .sub_commander
                .sub_commander_hash;
            if existing_sc_hash != 0 {
                config.sub_commander_hash = existing_sc_hash;
            } else {
                let _ = self.configure_player_sub_commander(slot, registry, resolved_fid, None);
            }
        }
        let catalog = AiCatalog::from_faction_blueprint(
            fb,
            &self.traits,
            &self.balance,
            config.sub_commander_hash,
        );
        if self.default_airdrop_infantry_proto_by_slot[slot as usize] == 0
            && catalog.default_airdrop_infantry_proto != 0
        {
            self.default_airdrop_infantry_proto_by_slot[slot as usize] =
                catalog.default_airdrop_infantry_proto;
        }
        self.ai.slots[slot as usize].configure(slot, config, catalog, &self.terrain);
        true
    }

    pub fn configure_ai_player_with_sub_commander(
        &mut self,
        slot: u8,
        registry: &FactionRegistry,
        faction_id_opt: Option<&str>,
        sub_commander_id: Option<&str>,
        mut config: AiPlayerConfig,
    ) -> bool {
        if (slot as u32) >= MAX_PLAYERS {
            return false;
        }
        let resolved_fid = if let Some(fid) = faction_id_opt {
            fid
        } else {
            let hq_hash = self.economy.players[slot as usize].hq_proto_hash;
            let Some((fid, _)) = registry.structures_by_hash.get(&hq_hash) else {
                return false;
            };
            fid.as_str()
        };
        if !self.configure_player_sub_commander(slot, registry, resolved_fid, sub_commander_id) {
            return false;
        }
        config.sub_commander_hash = sub_commander_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or(0, prototype_hash_id_from_str);
        self.configure_ai_player_from_registry(slot, registry, Some(resolved_fid), config)
    }

    pub fn disable_ai_player(&mut self, slot: u8) {
        if (slot as u32) < MAX_PLAYERS {
            self.ai.slots[slot as usize].enabled = false;
        }
    }

    pub fn is_ai_player(&self, slot: u8) -> bool {
        (slot as u32) < MAX_PLAYERS && self.ai.slots[slot as usize].enabled
    }

    pub fn ai_slot(&self, slot: u8) -> Option<&AiCommander4Layer> {
        if (slot as u32) < MAX_PLAYERS {
            Some(&self.ai.slots[slot as usize])
        } else {
            None
        }
    }

    pub fn ai_slot_mut(&mut self, slot: u8) -> Option<&mut AiCommander4Layer> {
        if (slot as u32) < MAX_PLAYERS {
            Some(&mut self.ai.slots[slot as usize])
        } else {
            None
        }
    }

    /// Registers all structures, units, weapons, and composable SAGE traits from `FactionRegistry`
    /// without any faction-specific `enum` or string switch.
    pub fn register_faction_registry(
        &mut self,
        registry: &FactionRegistry,
    ) -> Result<(), TraitValidationError> {
        self.traits
            .register_from_faction_registry(registry, &self.sockets)?;

        let mut next_archetype: u16 = 1;
        for fb in registry.factions.values() {
            let mut faction_hq_hash: u32 = 0;
            let mut faction_harv_hash: u32 = 0;
            for s in fb.structures.values() {
                if s.is_hq {
                    faction_hq_hash = s.prototype_hash_id;
                }
                let arch = next_archetype;
                next_archetype = next_archetype.saturating_add(1);
                let trait_spec = self
                    .traits
                    .find_spec(s.prototype_hash_id)
                    .unwrap_or_default();
                let (w_count, native_weapons) = Self::build_native_weapons(
                    &s.weapons,
                    trait_spec.trait_mask,
                    trait_spec.emp_pulse_ticks,
                );
                let is_tunnel = self.sockets.profile_for_entity(&s.id)
                    == Some(SocketProfileKind::TunnelNetworkNode)
                    || (trait_spec.trait_mask & TraitBits::TUNNEL_NETWORK) != 0;
                let is_airfield = self.sockets.profile_for_entity(&s.id)
                    == Some(SocketProfileKind::TacticalAirfield4Pad);
                if is_airfield && self.airfield_proto_count < 8 {
                    let mut dup = false;
                    let mut k: u32 = 0;
                    while k < self.airfield_proto_count {
                        if self.airfield_proto_hashes[k as usize] == s.prototype_hash_id {
                            dup = true;
                            break;
                        }
                        k += 1;
                    }
                    if !dup {
                        self.airfield_proto_hashes[self.airfield_proto_count as usize] =
                            s.prototype_hash_id;
                        self.airfield_proto_count += 1;
                    }
                }
                self.economy.register_structure_spec(StructureRuntimeSpec {
                    prototype_hash_id: s.prototype_hash_id,
                    archetype_id: arch,
                    armor_class: s.armor_class,
                    build_line: s.build_line,
                    footprint_w: s.footprint_tiles[0].max(1),
                    footprint_h: s.footprint_tiles[1].max(1),
                    max_hp: s.max_hp.max(100),
                    max_shield: s.max_shield,
                    cost_credits: s.cost_credits,
                    build_ticks: s.build_ticks.max(1),
                    power_output: s.power_output,
                    power_draw: s.power_draw,
                    sight_radius_cm: s.sight_radius_cm.max(1_800),
                    stealth_detect_radius_cm: s.stealth_detect_radius_cm,
                    build_radius_tiles: if s.build_radius_tiles > 0 {
                        s.build_radius_tiles
                    } else if s.is_hq {
                        12
                    } else if s.is_refinery || s.is_war_factory {
                        5
                    } else {
                        3
                    },
                    is_hq: s.is_hq,
                    is_war_factory: s.is_war_factory,
                    is_refinery: s.is_refinery,
                    is_radar: s.is_radar,
                    is_tactical_dome: s.is_tactical_dome,
                    is_superweapon: s.is_superweapon,
                    is_late_econ: s.is_late_econ,
                    is_energy_defense: s.is_energy_defense,
                    is_hfs_tunnel_hub: is_tunnel,
                    fireport_capacity: trait_spec.fireport_capacity,
                    native_weapon_count: w_count,
                    native_weapons,
                });
            }

            for u in fb.units.values() {
                if u.is_harvester && faction_harv_hash == 0 {
                    faction_harv_hash = u.prototype_hash_id;
                }
                let arch = next_archetype;
                next_archetype = next_archetype.saturating_add(1);
                let trait_spec = self
                    .traits
                    .find_spec(u.prototype_hash_id)
                    .unwrap_or_default();
                let (w_count, native_weapons) = Self::build_native_weapons(
                    &u.weapons,
                    trait_spec.trait_mask,
                    trait_spec.emp_pulse_ticks,
                );
                let mut prod_hashes = [0_u32; 2];
                let plen = (u.produced_by.len() as u32).min(2);
                let mut pi: u32 = 0;
                while pi < plen {
                    prod_hashes[pi as usize] =
                        crate::data::faction_registry::prototype_hash_id_from_str(
                            &u.produced_by[pi as usize],
                        );
                    pi += 1;
                }
                self.economy.register_unit_spec(UnitRuntimeSpec {
                    prototype_hash_id: u.prototype_hash_id,
                    archetype_id: arch,
                    domain: u.domain,
                    altitude_band: u.altitude_band,
                    production_category: u.production_category,
                    armor_class: u.armor_class,
                    max_hp: u.max_hp.max(50),
                    max_shield: u.max_shield,
                    cost_credits: u.cost_credits,
                    build_ticks: u.build_ticks.max(1),
                    speed_cm_per_sec: u.speed_cm_per_sec.max(120),
                    sight_radius_cm: u.sight_radius_cm.max(1_800),
                    stealth_detect_radius_cm: u.stealth_detect_radius_cm,
                    squad_max: u.squad_max.max(1),
                    rvo_mass: u.rvo_mass.max(1),
                    clearance_tier: u.clearance_tier.max(1),
                    is_mcr: u.is_mcr,
                    is_harvester: u.is_harvester,
                    is_engineer: u.is_engineer,
                    is_commando: u.is_commando,
                    required_sub_commander_hash: u
                        .required_sub_commander
                        .as_deref()
                        .map_or(0, prototype_hash_id_from_str),
                    producer_hashes: prod_hashes,
                    fireport_capacity: trait_spec.fireport_capacity,
                    native_weapon_count: w_count,
                    native_weapons,
                });
            }
            for sc in &fb.sub_commanders {
                if let Some(ref excl_id) = sc.exclusive_prototype {
                    self.economy.register_exclusive_prototype(
                        prototype_hash_id_from_str(excl_id),
                        prototype_hash_id_from_str(&sc.id),
                    );
                }
            }
            if faction_hq_hash != 0 && faction_harv_hash != 0 {
                self.economy
                    .register_hq_harvester_pair(faction_hq_hash, faction_harv_hash);
            }
        }
        self.register_default_sub_entity_fallbacks(&mut next_archetype);
        Ok(())
    }

    fn register_default_sub_entity_fallbacks(&mut self, next_archetype: &mut u16) {
        let micro_hash = prototype_hash_id_from_str("sub_pegasus_micro_drone");
        if self.economy.find_unit_spec(micro_hash).is_none() {
            let mut mw = [NativeWeaponSlot::default(); 2];
            mw[0] = NativeWeaponSlot {
                active: true,
                damage_type: WeaponDamageType::AtKineticAp,
                base_damage_hp: 20,
                base_cooldown_ticks: 15,
                cooldown_remaining_ticks: 0,
                range_cm: 1_500,
                splash_radius_cm: 0,
                projectile_speed_cm_per_sec: 4_800,
                intercept_hp_max: 0,
                emp_pulse_disable_ticks: 0,
                emp_slow_bps: 0,
                emp_slow_ticks: 0,
                flags: WeaponSlotFlags::CAN_TARGET_GROUND | WeaponSlotFlags::CAN_TARGET_LOW_ALT,
                muzzle_local_cm: OffsetCm3::new(0, 40, 0),
            };
            self.economy.register_unit_spec(UnitRuntimeSpec {
                prototype_hash_id: micro_hash,
                archetype_id: *next_archetype,
                domain: NavDomain::Air,
                altitude_band: AltitudeBand::LowAlt,
                production_category: ProductionCategory::Air,
                armor_class: ArmorClass::LightVehicleDrone,
                max_hp: 95,
                max_shield: 0,
                cost_credits: 0,
                build_ticks: 1,
                speed_cm_per_sec: 1_200,
                sight_radius_cm: 2_400,
                stealth_detect_radius_cm: 0,
                squad_max: 1,
                rvo_mass: 1,
                clearance_tier: 1,
                is_mcr: false,
                is_harvester: false,
                is_engineer: false,
                is_commando: false,
                required_sub_commander_hash: 0,
                producer_hashes: [0; 2],
                fireport_capacity: 0,
                native_weapon_count: 1,
                native_weapons: mw,
            });
            *next_archetype = next_archetype.saturating_add(1);
        }

        let decoy_hash = prototype_hash_id_from_str("sub_eclipse_holo_decoy");
        if self.economy.find_unit_spec(decoy_hash).is_none() {
            self.economy.register_unit_spec(UnitRuntimeSpec {
                prototype_hash_id: decoy_hash,
                archetype_id: *next_archetype,
                domain: NavDomain::Ground,
                altitude_band: AltitudeBand::Surface,
                production_category: ProductionCategory::Vehicles,
                armor_class: ArmorClass::HeavyArmor,
                max_hp: 150,
                max_shield: 0,
                cost_credits: 0,
                build_ticks: 1,
                speed_cm_per_sec: 900,
                sight_radius_cm: 1_500,
                stealth_detect_radius_cm: 0,
                squad_max: 1,
                rvo_mass: 2,
                clearance_tier: 1,
                is_mcr: false,
                is_harvester: false,
                is_engineer: false,
                is_commando: false,
                required_sub_commander_hash: 0,
                producer_hashes: [0; 2],
                fireport_capacity: 0,
                native_weapon_count: 0,
                native_weapons: [NativeWeaponSlot::default(); 2],
            });
            *next_archetype = next_archetype.saturating_add(1);
        }

        let loiter_hash = prototype_hash_id_from_str("sub_eclipse_loiter_warhead");
        if self.economy.find_unit_spec(loiter_hash).is_none() {
            self.economy.register_unit_spec(UnitRuntimeSpec {
                prototype_hash_id: loiter_hash,
                archetype_id: *next_archetype,
                domain: NavDomain::Air,
                altitude_band: AltitudeBand::LowAlt,
                production_category: ProductionCategory::Air,
                armor_class: ArmorClass::AircraftLightAir,
                max_hp: 40,
                max_shield: 0,
                cost_credits: 0,
                build_ticks: 1,
                speed_cm_per_sec: 900,
                sight_radius_cm: 1_200,
                stealth_detect_radius_cm: 0,
                squad_max: 1,
                rvo_mass: 1,
                clearance_tier: 1,
                is_mcr: false,
                is_harvester: false,
                is_engineer: false,
                is_commando: false,
                required_sub_commander_hash: 0,
                producer_hashes: [0; 2],
                fireport_capacity: 0,
                native_weapon_count: 0,
                native_weapons: [NativeWeaponSlot::default(); 2],
            });
            *next_archetype = next_archetype.saturating_add(1);
        }
    }

    /// Registers `data/neutral_and_sub_entities.json` sub-entities (`sub_*`) and neutral props
    /// into runtime `economy` & `traits` catalogs without modifying `FactionRegistry` (`0` FP).
    pub fn register_neutral_and_sub_entities_json(
        &mut self,
        src: &str,
    ) -> Result<u32, FactionRegistryError> {
        let doc = parse_pure_int_json(src).map_err(FactionRegistryError::JsonParse)?;
        let mut registered: u32 = 0;
        let mut next_arch: u16 = 4_000;
        for key in ["sub_entities", "neutral_entities", "entities"] {
            if let Some(arr) = doc.get_field(key).and_then(PureIntJsonValue::as_array) {
                for item in arr {
                    let Some(id_str) = item.get_field("id").and_then(PureIntJsonValue::as_str)
                    else {
                        continue;
                    };
                    let domain = item
                        .get_field("domain")
                        .and_then(PureIntJsonValue::as_str)
                        .and_then(|s| match s {
                            "Ground" => Some(NavDomain::Ground),
                            "Naval" => Some(NavDomain::Naval),
                            "Amphibious" => Some(NavDomain::Amphibious),
                            "Air" => Some(NavDomain::Air),
                            _ => None,
                        })
                        .unwrap_or(NavDomain::Ground);
                    let alt = item
                        .get_field("altitude_band")
                        .and_then(PureIntJsonValue::as_str)
                        .and_then(AltitudeBand::from_canonical_str)
                        .unwrap_or(if domain == NavDomain::Air {
                            AltitudeBand::LowAlt
                        } else {
                            AltitudeBand::Surface
                        });
                    let armor = item
                        .get_field("armor_class")
                        .and_then(PureIntJsonValue::as_str)
                        .and_then(ArmorClass::from_canonical_str)
                        .unwrap_or(ArmorClass::LightVehicleDrone);
                    let max_hp = item
                        .get_field("max_hp")
                        .and_then(PureIntJsonValue::as_i32)
                        .unwrap_or(100)
                        .max(1);
                    let speed = item
                        .get_field("speed_cm_per_sec")
                        .and_then(PureIntJsonValue::as_i32)
                        .unwrap_or(600);
                    let sight = item
                        .get_field("sight_radius_cm")
                        .and_then(PureIntJsonValue::as_i32)
                        .unwrap_or(1_500);
                    let proto_hash = prototype_hash_id_from_str(id_str);
                    self.economy.register_unit_spec(UnitRuntimeSpec {
                        prototype_hash_id: proto_hash,
                        archetype_id: next_arch,
                        domain,
                        altitude_band: alt,
                        production_category: if domain == NavDomain::Air {
                            ProductionCategory::Air
                        } else {
                            ProductionCategory::Vehicles
                        },
                        armor_class: armor,
                        max_hp,
                        max_shield: 0,
                        cost_credits: 0,
                        build_ticks: 1,
                        speed_cm_per_sec: speed.max(0),
                        sight_radius_cm: sight.max(600),
                        stealth_detect_radius_cm: 0,
                        squad_max: 1,
                        rvo_mass: 1,
                        clearance_tier: 1,
                        is_mcr: false,
                        is_harvester: false,
                        is_engineer: false,
                        is_commando: false,
                        required_sub_commander_hash: 0,
                        producer_hashes: [0; 2],
                        fireport_capacity: 0,
                        native_weapon_count: 0,
                        native_weapons: [NativeWeaponSlot::default(); 2],
                    });
                    next_arch = next_arch.saturating_add(1);
                    registered += 1;
                }
            }
        }
        Ok(registered)
    }

    fn build_native_weapons(
        blueprints: &[WeaponBlueprint],
        trait_mask: u64,
        emp_pulse_ticks: u16,
    ) -> (u8, [NativeWeaponSlot; 2]) {
        let mut slots = [NativeWeaponSlot::default(); 2];
        let count = (blueprints.len() as u32).min(2);
        let mut i: u32 = 0;
        while i < count {
            let wb = &blueprints[i as usize];
            let mut flags: u8 = 0;
            if wb.can_target_ground {
                flags |= WeaponSlotFlags::CAN_TARGET_GROUND;
            }
            if wb.can_target_low_alt {
                flags |= WeaponSlotFlags::CAN_TARGET_LOW_ALT;
            }
            if wb.can_target_high_alt {
                flags |= WeaponSlotFlags::CAN_TARGET_HIGH_ALT;
            }
            if wb.is_ciws || (trait_mask & TraitBits::INTERCEPT_ORDNANCE) != 0 {
                flags |= WeaponSlotFlags::IS_CIWS;
            }
            if wb.clears_cover {
                flags |= WeaponSlotFlags::CLEARS_COVER;
            }
            if (trait_mask & TraitBits::ARM_HOMING) != 0 {
                flags |= WeaponSlotFlags::IS_ANTI_RADIATION_ARM;
            }
            let emp_ticks = if wb.emp_pulse_disable_ticks > 0 {
                wb.emp_pulse_disable_ticks.clamp(50, 80)
            } else if (trait_mask & TraitBits::EMP_PULSE) != 0 {
                emp_pulse_ticks.clamp(50, 80)
            } else {
                0
            };
            slots[i as usize] = NativeWeaponSlot {
                active: true,
                damage_type: wb.damage_type,
                base_damage_hp: wb.damage_hp.max(1),
                base_cooldown_ticks: if wb.cooldown_ticks > 0 {
                    wb.cooldown_ticks
                } else {
                    20
                },
                cooldown_remaining_ticks: 0,
                range_cm: if wb.range_cm > 0 { wb.range_cm } else { 1_800 },
                splash_radius_cm: wb.splash_radius_cm,
                projectile_speed_cm_per_sec: 0,
                intercept_hp_max: 0,
                emp_pulse_disable_ticks: emp_ticks,
                emp_slow_bps: (wb.emp_slow_bps.clamp(0, 10_000)) as i16,
                emp_slow_ticks: wb.emp_slow_ticks,
                flags,
                muzzle_local_cm: OffsetCm3::new(0, 120, 80),
            };
            i += 1;
        }
        (count as u8, slots)
    }

    pub fn set_player_default_airdrop_infantry(&mut self, slot: u8, unit_proto_hash: u32) {
        if (slot as u32) < MAX_PLAYERS {
            self.default_airdrop_infantry_proto_by_slot[slot as usize] = unit_proto_hash;
        }
    }

    pub fn mark_airfield_prototype(&mut self, structure_proto_hash: u32) {
        let mut i: u32 = 0;
        while i < self.airfield_proto_count {
            if self.airfield_proto_hashes[i as usize] == structure_proto_hash {
                return;
            }
            i += 1;
        }
        if self.airfield_proto_count < 8 {
            self.airfield_proto_hashes[self.airfield_proto_count as usize] = structure_proto_hash;
            self.airfield_proto_count += 1;
        }
    }

    fn is_airfield_proto(&self, proto_hash: u32) -> bool {
        let mut i: u32 = 0;
        while i < self.airfield_proto_count {
            if self.airfield_proto_hashes[i as usize] == proto_hash {
                return true;
            }
            i += 1;
        }
        false
    }

    /// Spawns a pre-completed structure and wires its traits + Airfield FSM (`0` heap allocations).
    pub fn spawn_starting_structure(
        &mut self,
        owner_slot: u8,
        proto_hash: u32,
        tile_x0: u16,
        tile_y0: u16,
    ) -> Option<u32> {
        let prev_id = self.economy.next_entity_id;
        let eid = self.economy.spawn_completed_structure(
            owner_slot,
            proto_hash,
            tile_x0,
            tile_y0,
            self.tick,
            &mut self.entities,
            &mut self.terrain,
        )?;
        self.sync_spawned_entities_range(prev_id, self.economy.next_entity_id);
        self.reconcile_completed_airfields();
        Some(eid)
    }

    /// Spawns a unit directly and registers its traits + RVO agent or Airfield pad (`0` heap allocations).
    pub fn spawn_unit(
        &mut self,
        owner_slot: u8,
        unit_proto_hash: u32,
        pos_x_cm: i32,
        pos_y_cm: i32,
        preferred_refinery_id: u32,
    ) -> Option<u32> {
        let prev_id = self.economy.next_entity_id;
        let eid = self.economy.spawn_unit_direct(
            owner_slot,
            unit_proto_hash,
            pos_x_cm,
            pos_y_cm,
            preferred_refinery_id,
            &mut self.entities,
        )?;
        self.sync_spawned_entities_range(prev_id, self.economy.next_entity_id);
        Some(eid)
    }

    pub fn spawn_supply_node(
        &mut self,
        tile_x: u16,
        tile_y: u16,
        credits_pool: i32,
        is_rich: bool,
    ) -> Option<u32> {
        let pos_z_cm =
            (self.terrain.tile_at(tile_x, tile_y).base_elevation() as i32) * ELEVATION_STEP_CM;
        self.economy.spawn_supply_node_with_z(
            tile_x,
            tile_y,
            pos_z_cm,
            credits_pool,
            is_rich,
            &mut self.entities,
        )
    }

    /// Force-refreshes `SensorGrid4Hz` and `PerPlayerGhostMap` immediately at current tick (useful right after scenario/test spawn).
    /// Loads a validated `ScenarioDefinition` onto this world (`map` + `registry` must match).
    pub fn load_scenario(
        &mut self,
        scenario: &ScenarioDefinition,
        map: &OfficialMapData,
        registry: &FactionRegistry,
    ) -> Result<(), ScenarioError> {
        crate::scenario::apply_scenario_to_world(self, scenario, map, registry)
    }

    pub fn refresh_sensors_now(&mut self) {
        let ctxs = self.build_sensor_contexts();
        let (player_teams, player_active) = self.build_player_team_and_active_arrays();
        self.sensors
            .recompute_all_now(self.tick, &self.terrain, self.entities.as_slice(), &ctxs);
        self.apply_active_recon_sweeps(&ctxs);
        self.ghost_map.sync_visual_only(
            self.tick,
            &player_teams,
            &player_active,
            &self.sensors,
            &self.entities,
        );
    }

    fn build_player_team_and_active_arrays(&self) -> ([u8; 8], [bool; 8]) {
        let mut teams = [0xFF_u8; 8];
        let mut active = [false; 8];
        let mut s: u32 = 0;
        while s < MAX_PLAYERS {
            let ps = &self.economy.players[s as usize];
            teams[s as usize] = ps.team_id;
            active[s as usize] = ps.active && !ps.eliminated;
            s += 1;
        }
        (teams, active)
    }

    fn build_sensor_contexts(&self) -> [PlayerSensorContext; 8] {
        let mut ctxs = [PlayerSensorContext::default(); 8];
        let mut s: u32 = 0;
        while s < MAX_PLAYERS {
            let ps = &self.economy.players[s as usize];
            ctxs[s as usize] = PlayerSensorContext {
                active: ps.active && !ps.eliminated,
                team_id: ps.team_id,
                power_tier: ps.power_tier,
                has_active_radar_provider: ps.power_tier.radar_and_domes_online(),
                global_revealed: ps.global_revealed,
            };
            s += 1;
        }
        ctxs
    }

    fn apply_active_recon_sweeps(&mut self, ctxs: &[PlayerSensorContext; 8]) {
        let mut i: u32 = 0;
        while i < 16 {
            let rs = &self.traits.recon_sweeps[i as usize];
            if rs.active {
                self.sensors.stamp_recon_sweep_reveal(
                    rs.team_id,
                    ctxs,
                    rs.center_x_cm,
                    rs.center_y_cm,
                    rs.radius_cm,
                    self.entities.as_slice(),
                );
            }
            i += 1;
        }
    }

    fn make_rvo_agent_for_entity(ent: &EntityState) -> RvoAgentState {
        let locomotion = match ent.domain {
            NavDomain::Air => LocomotionMode::AirborneCraft,
            NavDomain::Naval => LocomotionMode::NavalSoftHydrodynamic,
            NavDomain::Amphibious => LocomotionMode::HovercraftAmphibious,
            NavDomain::Ground => match ent.armor_class {
                ArmorClass::InfantryUnarmored => LocomotionMode::InfantryHolonomic,
                ArmorClass::HeavyArmor => LocomotionMode::TrackedVehicle,
                _ => LocomotionMode::WheeledSoftAckermann,
            },
        };
        let (radius_cm, turn_rate_cdeg_pt): (i32, i16) = match ent.rvo_mass {
            0 | 1 => (65, 4_500),
            2 => (105, 1_800),
            3 | 4 => (135, 1_200),
            _ => (155, 900),
        };
        let cruise_alt_cm = match ent.altitude_band {
            AltitudeBand::Surface => 0,
            AltitudeBand::LowAlt => 450,
            AltitudeBand::HighAlt => 900,
        };
        RvoAgentState {
            entity_id: ent.entity_id,
            owner_slot: ent.owner_slot,
            domain: ent.domain,
            locomotion,
            clearance_tier: ent.clearance_tier.max(1),
            rvo_mass: ent.rvo_mass.max(1),
            has_move_goal: 0,
            is_reversing: 0,
            nudge_ticks_remaining: 0,
            nudge_sign: if (ent.entity_id & 1) == 0 { 1 } else { -1 },
            reserved: [0; 3],
            radius_cm,
            max_speed_cm_ps: ent.base_speed_cm_per_sec.max(100),
            cruise_alt_cm,
            turn_rate_cdeg_pt,
            hull_yaw_cdeg: ent.hull_yaw_cdeg,
            roll_cdeg: 0,
            stuck_ticks: 0,
            pos_x_cm: ent.pos_x_cm,
            pos_y_cm: ent.pos_y_cm,
            pos_z_cm: ent.pos_z_cm,
            vel_x_cm_ps: 0,
            vel_y_cm_ps: 0,
            sub_x_rem: 0,
            sub_y_rem: 0,
            goal_x_cm: ent.pos_x_cm,
            goal_y_cm: ent.pos_y_cm,
            goal_tile: Default::default(),
            stuck_anchor_x_cm: ent.pos_x_cm,
            stuck_anchor_y_cm: ent.pos_y_cm,
        }
    }

    fn researched_doctrine_array(&self) -> [u32; 8] {
        let mut docs = [0_u32; 8];
        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            docs[p as usize] = self.economy.players[p as usize].researched_doctrine_id;
            p += 1;
        }
        docs
    }

    fn apply_doctrine_bonuses_to_entity(
        ent: &mut EntityState,
        researched_doctrine_id: u32,
        base_sight_radius_cm: i32,
        trait_mask: u64,
    ) {
        if researched_doctrine_id == prototype_hash_id_from_str("Ghost_Frequency") {
            ent.has_ghost_frequency_doctrine = true;
        }
        let is_uav_or_drone = ent.domain == NavDomain::Air
            && (ent.armor_class == ArmorClass::LightVehicleDrone
                || (ent.altitude_band == AltitudeBand::LowAlt && ent.hp_max_base <= 250)
                || (trait_mask & TraitBits::SELF_DETONATE) != 0);
        if researched_doctrine_id == prototype_hash_id_from_str("Drone_Mesh_Link")
            && is_uav_or_drone
            && ent.sight_radius_cm <= base_sight_radius_cm
        {
            ent.sight_radius_cm = base_sight_radius_cm.saturating_add(600);
            let hp_bump = (ent.hp_max_base / 5).max(15);
            ent.hp_max_effective = ent.hp_max_effective.saturating_add(hp_bump);
            ent.hp_current = (ent.hp_current + hp_bump).min(ent.hp_max_effective);
            ent.recompute_squad_alive();
        }
    }

    fn sync_researched_doctrines_to_entities(&mut self) {
        let docs = self.researched_doctrine_array();
        let ids_len = self.entities.len();
        let mut i: u32 = 0;
        while i < ids_len {
            let eid = self.entities.ids_slice()[i as usize];
            let Some(ent_snap) = self.entities.get(eid).copied() else {
                i += 1;
                continue;
            };
            if ent_snap.hp_current > 0
                && ent_snap.kind == EntityKind::Unit
                && (ent_snap.owner_slot as u32) < MAX_PLAYERS
            {
                let doc_id = docs[ent_snap.owner_slot as usize];
                if doc_id != 0 {
                    let base_sight = self
                        .economy
                        .find_unit_spec(ent_snap.prototype_hash_id)
                        .map_or(ent_snap.sight_radius_cm, |u| u.sight_radius_cm);
                    let mask = self.traits.trait_mask_for(ent_snap.prototype_hash_id);
                    if let Some(ent_mut) = self.entities.get_mut(eid) {
                        Self::apply_doctrine_bonuses_to_entity(ent_mut, doc_id, base_sight, mask);
                    }
                }
            }
            i += 1;
        }
    }

    fn sync_spawned_entities_range(&mut self, start_id: u32, end_id_exclusive: u32) {
        let mut eid = start_id;
        while eid < end_id_exclusive {
            let doc_and_base = self.entities.get(eid).map(|e| {
                let doc = if (e.owner_slot as u32) < MAX_PLAYERS {
                    self.economy.players[e.owner_slot as usize].researched_doctrine_id
                } else {
                    0
                };
                let base_sight = self
                    .economy
                    .find_unit_spec(e.prototype_hash_id)
                    .map_or(e.sight_radius_cm, |u| u.sight_radius_cm);
                let mask = self.traits.trait_mask_for(e.prototype_hash_id);
                (doc, base_sight, mask)
            });
            if let Some(ent_mut) = self.entities.get_mut(eid) {
                self.traits.apply_spawn_traits(ent_mut);
                if let Some((doc, base_sight, mask)) = doc_and_base
                    && ent_mut.kind == EntityKind::Unit
                    && doc != 0
                {
                    Self::apply_doctrine_bonuses_to_entity(ent_mut, doc, base_sight, mask);
                }
                if ent_mut.kind == EntityKind::Unit && (ent_mut.owner_slot as u32) < MAX_PLAYERS {
                    let boost = self.traits.production_vet_boost_ticks[ent_mut.owner_slot as usize];
                    apply_production_veterancy_boost_if_active(ent_mut, boost);
                }
            }
            if let Some(ent_snap) = self.entities.get(eid).copied()
                && ent_snap.kind == EntityKind::Unit
                && ent_snap.hp_current > 0
            {
                if ent_snap.domain != NavDomain::Air {
                    let surface_z = self.terrain.sample_surface_z_cm(
                        ent_snap.pos_x_cm,
                        ent_snap.pos_y_cm,
                        ent_snap.domain,
                    );
                    if let Some(u_mut) = self.entities.get_mut(eid) {
                        u_mut.pos_z_cm = surface_z;
                    }
                }
                if ent_snap.domain == NavDomain::Air {
                    let home_af = self.find_airfield_for_new_aircraft(
                        ent_snap.owner_slot,
                        ent_snap.altitude_band,
                    );
                    if let Some(u_mut) = self.entities.get_mut(eid)
                        && ent_snap.altitude_band == AltitudeBand::HighAlt
                    {
                        u_mut.ammo_max = DEFAULT_STRIKE_JET_AMMO;
                        u_mut.ammo_current = DEFAULT_STRIKE_JET_AMMO;
                    }
                    let (rx, ry) = self.resolve_player_rally_for_category(
                        ent_snap.owner_slot,
                        ent_snap.production_category,
                        ent_snap.pos_x_cm,
                        ent_snap.pos_y_cm + 600,
                    );
                    let _ = self.airfields.register_aircraft(
                        eid,
                        home_af,
                        ent_snap.altitude_band,
                        rx,
                        ry,
                        &self.sockets.airfield,
                        &mut self.entities,
                    );
                } else if !ent_snap.is_harvester {
                    let ag = Self::make_rvo_agent_for_entity(&ent_snap);
                    let _ = self.rvo.spawn_or_replace(ag, &self.terrain);
                    let (rx, ry) = self.resolve_spawn_rally_if_configured(
                        ent_snap.owner_slot,
                        ent_snap.production_category,
                        ent_snap.pos_x_cm,
                        ent_snap.pos_y_cm,
                    );
                    if rx != ent_snap.pos_x_cm || ry != ent_snap.pos_y_cm {
                        self.issue_surface_move_to_unit(eid, rx, ry);
                    }
                }
            }
            eid = eid.saturating_add(1);
        }
    }

    fn reconcile_completed_airfields(&mut self) {
        let slice = self.entities.as_slice();
        let len = slice.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let e = &slice[i as usize];
            if e.hp_current > 0
                && e.is_completed_structure()
                && self.is_airfield_proto(e.prototype_hash_id)
            {
                let _ = self
                    .airfields
                    .register_airfield(e.entity_id, e.owner_slot, e.team_id);
            }
            i += 1;
        }
    }

    fn find_airfield_for_new_aircraft(&self, owner_slot: u8, alt: AltitudeBand) -> u32 {
        if alt != AltitudeBand::HighAlt {
            return INVALID_ENTITY_ID;
        }
        let slice = self.entities.as_slice();
        let len = slice.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let e = &slice[i as usize];
            if e.hp_current > 0
                && e.owner_slot == owner_slot
                && e.is_completed_structure()
                && self.is_airfield_proto(e.prototype_hash_id)
                && self.airfields.free_pad_count(e.entity_id) > 0
            {
                return e.entity_id;
            }
            i += 1;
        }
        INVALID_ENTITY_ID
    }

    fn resolve_player_rally_for_category(
        &self,
        owner_slot: u8,
        cat: ProductionCategory,
        fallback_x_cm: i32,
        fallback_y_cm: i32,
    ) -> (i32, i32) {
        if (owner_slot as u32) < MAX_PLAYERS {
            let ps = &self.economy.players[owner_slot as usize];
            let rx = ps.category_rally_x_cm[cat as usize];
            let ry = ps.category_rally_y_cm[cat as usize];
            if rx != 0 || ry != 0 {
                return (rx, ry);
            }
        }
        (fallback_x_cm, fallback_y_cm)
    }

    fn resolve_spawn_rally_if_configured(
        &self,
        owner_slot: u8,
        cat: ProductionCategory,
        cur_x_cm: i32,
        cur_y_cm: i32,
    ) -> (i32, i32) {
        let mut q: u32 = 0;
        while q < self.economy.producer_queue_count {
            let pq = &self.economy.producer_queues[q as usize];
            if pq.active && pq.owner_slot == owner_slot && pq.category == cat && pq.has_custom_rally
            {
                return (pq.custom_rally_x_cm, pq.custom_rally_y_cm);
            }
            q += 1;
        }
        self.resolve_player_rally_for_category(owner_slot, cat, cur_x_cm, cur_y_cm)
    }

    fn issue_surface_move_to_unit(
        &mut self,
        unit_id: u32,
        target_x_cm: i32,
        target_y_cm: i32,
    ) -> bool {
        let Some(ent) = self.entities.get(unit_id).copied() else {
            return false;
        };
        if ent.hp_current <= 0
            || ent.kind != EntityKind::Unit
            || ent.domain == NavDomain::Air
            || (ent.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) != 0
        {
            return false;
        }
        let start_tile = self
            .terrain
            .world_cm_to_clamped_tile(ent.pos_x_cm, ent.pos_y_cm);
        let res = resolve_destination_with_radial_fallback(
            &self.terrain,
            ent.domain,
            ent.clearance_tier.max(1),
            start_tile,
            target_x_cm,
            target_y_cm,
        );
        let (goal_tile, gx, gy) = match res {
            crate::pathfinding::chunked_hpa::TargetTileResolution::Direct(tc) => {
                (tc, target_x_cm, target_y_cm)
            }
            crate::pathfinding::chunked_hpa::TargetTileResolution::SnappedRadial {
                tile: tc,
                ..
            } => (tc, tc.center_x_cm(), tc.center_y_cm()),
            crate::pathfinding::chunked_hpa::TargetTileResolution::UnreachableIsolated => {
                return false;
            }
        };
        if let Some(ag_idx) = self.rvo.find_agent_index(unit_id) {
            self.rvo
                .assign_resolved_move_goal(ag_idx, goal_tile, gx, gy);
            return true;
        }
        false
    }

    fn push_vfx(&mut self, ev: SimVfxEvent) {
        if self.vfx_count_this_tick < RENDER_VFX_EVENT_CAPACITY {
            self.vfx_ring[self.vfx_count_this_tick as usize] = ev;
            self.vfx_count_this_tick += 1;
        }
    }

    fn push_audio(&mut self, ev: SimAudioEvent) {
        if self.audio_count_this_tick < RENDER_AUDIO_EVENT_CAPACITY {
            self.audio_ring[self.audio_count_this_tick as usize] = ev;
            self.audio_count_this_tick += 1;
        }
    }

    fn push_ping(&mut self, ping: TacticalPingEvent) {
        let mut best: u32 = 0;
        let mut min_ttl: u16 = u16::MAX;
        let mut i: u32 = 0;
        while i < 16 {
            if self.tactical_pings[i as usize].remaining_ticks == 0 {
                best = i;
                break;
            }
            if self.tactical_pings[i as usize].remaining_ticks < min_ttl {
                min_ttl = self.tactical_pings[i as usize].remaining_ticks;
                best = i;
            }
            i += 1;
        }
        self.tactical_pings[best as usize] = ping;
    }

    fn process_player_command(&mut self, cmd: &LockstepCommandView<'_>) {
        let hdr = &cmd.hdr;
        let slot = hdr.player_slot;
        if (slot as u32) >= MAX_PLAYERS {
            return;
        }
        if !self.economy.players[slot as usize].active
            || self.economy.players[slot as usize].eliminated
        {
            return;
        }
        let sel = cmd.unit_ids;
        let sel_len = sel.len() as u32;

        match hdr.opcode {
            CommandOpcode::NoOp | CommandOpcode::PauseOrResume => {}
            CommandOpcode::Move
            | CommandOpcode::AttackMove
            | CommandOpcode::DrawFormation
            | CommandOpcode::RetreatToRepair => {
                let mut i: u32 = 0;
                while i < sel_len {
                    let uid = sel[i as usize];
                    if let Some(u_snap) = self.entities.get(uid).copied()
                        && u_snap.owner_slot == slot
                        && u_snap.hp_current > 0
                        && u_snap.kind == EntityKind::Unit
                    {
                        if let Some(u_mut) = self.entities.get_mut(uid) {
                            u_mut.explicit_target_entity_id = INVALID_ENTITY_ID;
                            u_mut.ghost_target_entity_id = INVALID_ENTITY_ID;
                            u_mut.ghost_target_x_cm = 0;
                            u_mut.ghost_target_y_cm = 0;
                            u_mut.attack_ground_active = false;
                            if hdr.opcode == CommandOpcode::AttackMove {
                                u_mut.stance = UnitStance::Aggressive;
                            }
                        }
                        if u_snap.domain == NavDomain::Air {
                            let _ =
                                self.airfields
                                    .order_sortie(uid, hdr.target_x_cm, hdr.target_y_cm);
                        } else {
                            let _ = self.issue_surface_move_to_unit(
                                uid,
                                hdr.target_x_cm,
                                hdr.target_y_cm,
                            );
                        }
                    }
                    i += 1;
                }
            }
            CommandOpcode::Stop => {
                let mut i: u32 = 0;
                while i < sel_len {
                    let uid = sel[i as usize];
                    if let Some(u_mut) = self.entities.get_mut(uid)
                        && u_mut.owner_slot == slot
                        && u_mut.hp_current > 0
                    {
                        u_mut.explicit_target_entity_id = INVALID_ENTITY_ID;
                        u_mut.ghost_target_entity_id = INVALID_ENTITY_ID;
                        u_mut.ghost_target_x_cm = 0;
                        u_mut.ghost_target_y_cm = 0;
                        u_mut.attack_ground_active = false;
                    }
                    if let Some(ag_idx) = self.rvo.find_agent_index(uid) {
                        self.rvo.stop_agent(ag_idx);
                    }
                    i += 1;
                }
            }
            CommandOpcode::SetStance => {
                let Some(stance) = UnitStance::from_u8((hdr.flags & 0b11) as u8) else {
                    return;
                };
                let mut i: u32 = 0;
                while i < sel_len {
                    let uid = sel[i as usize];
                    if let Some(u_mut) = self.entities.get_mut(uid)
                        && u_mut.owner_slot == slot
                    {
                        u_mut.stance = stance;
                    }
                    i += 1;
                }
            }
            CommandOpcode::ToggleEmcon => {
                let mut i: u32 = 0;
                while i < sel_len {
                    let uid = sel[i as usize];
                    if let Some(u_mut) = self.entities.get_mut(uid)
                        && u_mut.owner_slot == slot
                    {
                        u_mut.status_flags ^= EntityStatusFlags::EMCON_ACTIVE;
                    }
                    i += 1;
                }
                if sel_len == 0
                    && hdr.primary_id != INVALID_ENTITY_ID
                    && let Some(e_mut) = self.entities.get_mut(hdr.primary_id)
                    && e_mut.owner_slot == slot
                {
                    e_mut.status_flags ^= EntityStatusFlags::EMCON_ACTIVE;
                }
            }
            CommandOpcode::AttackEntity | CommandOpcode::AttackGhostFootprint => {
                let (player_teams, _) = self.build_player_team_and_active_arrays();
                let verdict = gate_player_command(
                    *hdr,
                    &player_teams,
                    &self.sensors,
                    &self.ghost_map,
                    &self.entities,
                );
                let gated_hdr = verdict.header();
                let _ = apply_gated_attack_order_to_selection(gated_hdr, sel, &mut self.entities);
                match verdict {
                    VisibilityGateVerdict::RejectedAsNoOp(_) => {}
                    VisibilityGateVerdict::AllowedLive(live_hdr) => {
                        if let Some(t_snap) = self.entities.get(live_hdr.target_entity_id).copied()
                        {
                            let mut i: u32 = 0;
                            while i < sel_len {
                                let uid = sel[i as usize];
                                if let Some(u_snap) = self.entities.get(uid).copied()
                                    && u_snap.owner_slot == slot
                                    && u_snap.hp_current > 0
                                    && u_snap.kind == EntityKind::Unit
                                {
                                    if let Some(u_mut) = self.entities.get_mut(uid) {
                                        u_mut.attack_ground_active = false;
                                    }
                                    if u_snap.domain == NavDomain::Air {
                                        let _ = self.airfields.order_sortie(
                                            uid,
                                            t_snap.pos_x_cm,
                                            t_snap.pos_y_cm,
                                        );
                                    } else {
                                        let max_r = u_snap.native_weapons[0]
                                            .range_cm
                                            .max(u_snap.native_weapons[1].range_cm);
                                        let dx = (t_snap.pos_x_cm - u_snap.pos_x_cm) as i64;
                                        let dy = (t_snap.pos_y_cm - u_snap.pos_y_cm) as i64;
                                        if dx * dx + dy * dy > (max_r as i64) * (max_r as i64) {
                                            let _ = self.issue_surface_move_to_unit(
                                                uid,
                                                t_snap.pos_x_cm,
                                                t_snap.pos_y_cm,
                                            );
                                        }
                                    }
                                }
                                i += 1;
                            }
                        }
                    }
                    VisibilityGateVerdict::RewrittenToGhostFootprint { ghost, .. } => {
                        let mut i: u32 = 0;
                        while i < sel_len {
                            let uid = sel[i as usize];
                            if let Some(u_snap) = self.entities.get(uid).copied()
                                && u_snap.owner_slot == slot
                                && u_snap.hp_current > 0
                                && u_snap.kind == EntityKind::Unit
                            {
                                if let Some(u_mut) = self.entities.get_mut(uid) {
                                    u_mut.attack_ground_active = false;
                                }
                                if u_snap.domain == NavDomain::Air {
                                    let _ = self.airfields.order_sortie(
                                        uid,
                                        ghost.pos_x_cm,
                                        ghost.pos_y_cm,
                                    );
                                } else {
                                    let _ = self.issue_surface_move_to_unit(
                                        uid,
                                        ghost.pos_x_cm,
                                        ghost.pos_y_cm,
                                    );
                                }
                            }
                            i += 1;
                        }
                    }
                }
            }
            CommandOpcode::AttackGround => {
                let mut i: u32 = 0;
                while i < sel_len {
                    let uid = sel[i as usize];
                    if let Some(u_mut) = self.entities.get_mut(uid)
                        && u_mut.owner_slot == slot
                        && u_mut.hp_current > 0
                    {
                        u_mut.explicit_target_entity_id = INVALID_ENTITY_ID;
                        u_mut.ghost_target_entity_id = INVALID_ENTITY_ID;
                        u_mut.ghost_target_x_cm = 0;
                        u_mut.ghost_target_y_cm = 0;
                        u_mut.attack_ground_active = true;
                        u_mut.attack_ground_x_cm = hdr.target_x_cm;
                        u_mut.attack_ground_y_cm = hdr.target_y_cm;
                    }
                    if let Some(u_snap) = self.entities.get(uid).copied()
                        && u_snap.domain == NavDomain::Air
                    {
                        let _ = self
                            .airfields
                            .order_sortie(uid, hdr.target_x_cm, hdr.target_y_cm);
                    }
                    i += 1;
                }
            }
            CommandOpcode::InteractTarget => {
                // First delegate Engineer bridge-repair / derrick-capture if primary_id resolves cleanly
                if hdr.primary_id != INVALID_ENTITY_ID
                    && self
                        .entities
                        .get(hdr.primary_id)
                        .is_some_and(|e| e.is_engineer)
                    && self
                        .economy
                        .apply_command(
                            hdr,
                            self.tick,
                            &mut self.entities,
                            &mut self.terrain,
                            &self.sockets,
                        )
                        .is_ok()
                {
                    if self.entities.get(hdr.primary_id).is_none() {
                        let _ = self.rvo.remove_agent(hdr.primary_id);
                    }
                    return;
                }

                let carrier_id = hdr.target_entity_id;
                let Some(c_snap) = self.entities.get(carrier_id).copied() else {
                    return;
                };
                if c_snap.hp_current <= 0 {
                    return;
                }
                let is_tunnel = (self.traits.trait_mask_for(c_snap.prototype_hash_id)
                    & TraitBits::TUNNEL_NETWORK)
                    != 0;
                let mut fallback_one = [hdr.primary_id; 1];
                let actors: &[u32] = if sel_len > 0 {
                    sel
                } else if hdr.primary_id != INVALID_ENTITY_ID {
                    fallback_one[0] = hdr.primary_id;
                    &fallback_one
                } else {
                    return;
                };
                let act_len = actors.len() as u32;
                let mut i: u32 = 0;
                while i < act_len {
                    let uid = actors[i as usize];
                    if is_tunnel {
                        if self.traits.enter_tunnel_hub(
                            uid,
                            carrier_id,
                            &self.sockets,
                            &mut self.economy,
                            &mut self.entities,
                        ) {
                            let _ = self.rvo.remove_agent(uid);
                        }
                    } else if let Some(u_snap) = self.entities.get(uid).copied()
                        && u_snap.owner_slot == slot
                        && u_snap.hp_current > 0
                        && u_snap.armor_class == ArmorClass::InfantryUnarmored
                        && (c_snap.owner_slot == slot || c_snap.owner_slot == NEUTRAL_OWNER_SLOT)
                    {
                        let w0 = u_snap.native_weapons[0];
                        let embarked = if let Some(c_mut) = self.entities.get_mut(carrier_id) {
                            if c_mut.owner_slot == NEUTRAL_OWNER_SLOT {
                                c_mut.owner_slot = slot;
                                c_mut.team_id = self.economy.players[slot as usize].team_id;
                            }
                            c_mut
                                .fireport_proxy
                                .try_embark(uid, w0, OffsetCm3::new(0, 60, 80))
                        } else {
                            false
                        };
                        if embarked {
                            if let Some(u_mut) = self.entities.get_mut(uid) {
                                u_mut.status_flags |= EntityStatusFlags::GARRISONED_OR_EMBARKED;
                            }
                            let _ = self.rvo.remove_agent(uid);
                        }
                    }
                    i += 1;
                }
            }
            CommandOpcode::Evacuate => {
                let carrier_id = if hdr.primary_id != INVALID_ENTITY_ID {
                    hdr.primary_id
                } else if sel_len > 0 {
                    sel[0]
                } else {
                    return;
                };
                let Some(c_snap) = self.entities.get(carrier_id).copied() else {
                    return;
                };
                if c_snap.owner_slot != slot || c_snap.hp_current <= 0 {
                    return;
                }
                let is_tunnel = (self.traits.trait_mask_for(c_snap.prototype_hash_id)
                    & TraitBits::TUNNEL_NETWORK)
                    != 0;
                if is_tunnel {
                    if let Some(emerged_id) = self.traits.exit_tunnel_hub(
                        slot,
                        carrier_id,
                        &self.sockets,
                        &mut self.economy,
                        &mut self.entities,
                    ) && let Some(e_snap) = self.entities.get(emerged_id).copied()
                    {
                        let ag = Self::make_rvo_agent_for_entity(&e_snap);
                        let _ = self.rvo.spawn_or_replace(ag, &self.terrain);
                    }
                } else {
                    let mut out_ids = [INVALID_ENTITY_ID; 6];
                    let cnt = TraitRegistry::disembark_all_passengers(
                        carrier_id,
                        &self.sockets,
                        &mut self.entities,
                        &mut out_ids,
                    );
                    let mut k: u32 = 0;
                    while k < (cnt as u32) {
                        if let Some(e_snap) = self.entities.get(out_ids[k as usize]).copied() {
                            let ag = Self::make_rvo_agent_for_entity(&e_snap);
                            let _ = self.rvo.spawn_or_replace(ag, &self.terrain);
                        }
                        k += 1;
                    }
                }
            }
            CommandOpcode::UseUnitAbility => {
                let actor_id = if hdr.primary_id != INVALID_ENTITY_ID {
                    hdr.primary_id
                } else if sel_len > 0 {
                    sel[0]
                } else {
                    return;
                };
                let Some(a_snap) = self.entities.get(actor_id).copied() else {
                    return;
                };
                if a_snap.owner_slot != slot {
                    return;
                }
                let ab_slot = (hdr.flags & 0x01) as u8;
                let actor_spec = self.traits.find_spec(a_snap.prototype_hash_id);
                if a_snap.hp_current > 0
                    && a_snap.emp_disabled_ticks == 0
                    && a_snap.ability_cooldown_ticks[ab_slot as usize] == 0
                    && let Some(spec) = actor_spec
                    && (spec.trait_mask & TraitBits::HOLO_DECOY) != 0
                {
                    let decoy_proto = prototype_hash_id_from_str("sub_eclipse_holo_decoy");
                    let count = spec.holo_decoy_count.clamp(1, 2);
                    let ttl = spec.holo_decoy_ttl_ticks.max(200);
                    let mut di: u8 = 0;
                    while di < count {
                        let ox = if di == 0 { -180 } else { 180 };
                        if let Some(did) = self.spawn_unit(
                            a_snap.owner_slot,
                            decoy_proto,
                            a_snap.pos_x_cm + ox,
                            a_snap.pos_y_cm + 90,
                            INVALID_ENTITY_ID,
                        ) {
                            self.traits.register_holo_decoy(did, ttl);
                        }
                        di += 1;
                    }
                    if let Some(a_mut) = self.entities.get_mut(actor_id) {
                        a_mut.ability_cooldown_ticks[ab_slot as usize] = 240;
                    }
                    return;
                }
                let ok = self.traits.execute_unit_ability(
                    actor_id,
                    ab_slot,
                    hdr.target_entity_id,
                    hdr.target_x_cm,
                    hdr.target_y_cm,
                    &self.terrain,
                    &self.balance,
                    &mut self.economy,
                    &mut self.entities,
                );
                if ok
                    && (self.entities.get(actor_id).is_none()
                        || self.entities.get(actor_id).is_some_and(|e| {
                            (e.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) != 0
                        }))
                {
                    let _ = self.rvo.remove_agent(actor_id);
                }
            }
            CommandOpcode::PlaceScaffold => {
                // Forward HFS Tunnel Bore outside normal build radius requires live `SensorMask::VISUAL`!
                if let Some(spec) = self.economy.find_structure_spec(hdr.primary_id)
                    && spec.is_hfs_tunnel_hub
                {
                    let tx0 = hdr.target_x_cm.div_euclid(TILE_SIZE_CM).max(0) as u16;
                    let ty0 = hdr.target_y_cm.div_euclid(TILE_SIZE_CM).max(0) as u16;
                    let cx = (tx0 as i32) * TILE_SIZE_CM
                        + ((spec.footprint_w as i32) * TILE_SIZE_CM) / 2;
                    let cy = (ty0 as i32) * TILE_SIZE_CM
                        + ((spec.footprint_h as i32) * TILE_SIZE_CM) / 2;
                    if !self
                        .economy
                        .is_within_player_build_radius(slot, cx, cy, &self.entities)
                    {
                        let tc = self.terrain.world_cm_to_clamped_tile(cx, cy);
                        if (self.sensors.tile_mask(slot, tc.x, tc.y) & SensorMask::VISUAL) == 0 {
                            return;
                        }
                    }
                }
                let prev_id = self.economy.next_entity_id;
                if self
                    .economy
                    .apply_command(
                        hdr,
                        self.tick,
                        &mut self.entities,
                        &mut self.terrain,
                        &self.sockets,
                    )
                    .is_ok()
                {
                    self.sync_spawned_entities_range(prev_id, self.economy.next_entity_id);
                }
            }
            CommandOpcode::CancelScaffold
            | CommandOpcode::SellStructure
            | CommandOpcode::EnqueueOrCancelUnit
            | CommandOpcode::PauseProduction
            | CommandOpcode::SetRallyPoint
            | CommandOpcode::BuyBuildingUpgrade
            | CommandOpcode::ResearchDoctrine
            | CommandOpcode::UnlockGeneralPower
            | CommandOpcode::ToggleOvercharge
            | CommandOpcode::DeployOrPackMcr
            | CommandOpcode::Surrender => {
                let prev_id = self.economy.next_entity_id;
                let primary_before = hdr.primary_id;
                if self
                    .economy
                    .apply_command(
                        hdr,
                        self.tick,
                        &mut self.entities,
                        &mut self.terrain,
                        &self.sockets,
                    )
                    .is_ok()
                {
                    if self.entities.get(primary_before).is_none()
                        || self.entities.get(primary_before).is_some_and(|e| {
                            (e.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) != 0
                        })
                    {
                        let _ = self.rvo.remove_agent(primary_before);
                    }
                    self.sync_spawned_entities_range(prev_id, self.economy.next_entity_id);
                    self.reconcile_completed_airfields();
                }
            }
            CommandOpcode::CastGeneralPower => {
                self.execute_cast_general_power(hdr);
            }
            CommandOpcode::LaunchSuperweapon => {
                self.execute_launch_superweapon(hdr);
            }
            CommandOpcode::TacticalPing => {
                self.push_ping(TacticalPingEvent {
                    ping_type: (hdr.flags & 0x07) as u8,
                    owner_slot: slot,
                    remaining_ticks: 200,
                    x_cm: hdr.target_x_cm,
                    y_cm: hdr.target_y_cm,
                });
            }
        }
    }

    fn execute_cast_general_power(&mut self, hdr: &CommandHeader) {
        let slot = hdr.player_slot;
        let power_idx = hdr.primary_id & 0x07;
        if power_idx >= 6 {
            return;
        }
        if (self.economy.players[slot as usize].unlocked_powers_mask & (1_u16 << power_idx)) == 0 {
            return;
        }
        if self.power_cooldown_ticks[slot as usize][power_idx as usize] > 0 {
            return;
        }
        let team_id = self.economy.players[slot as usize].team_id;
        match power_idx {
            0 => {
                // Tier 1: Recon Sweep (unobstructed live reveal)
                self.traits.spawn_recon_sweep(
                    slot,
                    team_id,
                    hdr.target_x_cm,
                    hdr.target_y_cm,
                    2_700,
                    240,
                );
                self.power_cooldown_ticks[slot as usize][0] = 1_200;
            }
            1 => {
                // Tier 1: Field Repair Drones
                let dense = self.entities.as_mut_slice();
                let len = dense.len() as u32;
                let mut i: u32 = 0;
                while i < len {
                    let e = &mut dense[i as usize];
                    if e.hp_current > 0 && e.owner_slot == slot {
                        let dx = (e.pos_x_cm - hdr.target_x_cm) as i64;
                        let dy = (e.pos_y_cm - hdr.target_y_cm) as i64;
                        if dx * dx + dy * dy <= 1_800 * 1_800 {
                            let heal = (e.hp_max_effective / 4).max(80);
                            e.hp_current = (e.hp_current + heal).min(e.hp_max_effective);
                            e.recompute_squad_alive();
                        }
                    }
                    i += 1;
                }
                self.power_cooldown_ticks[slot as usize][1] = 1_500;
            }
            2 | 3 => {
                // Tier 2: Precision Glide Strike / Tactical Strike
                let dmg_bps = self.economy.players[slot as usize].sub_commander.damage_bps;
                let raw_dmg = (((480_i64) * (dmg_bps as i64)) / (BPS_SCALE as i64)).max(1) as i32;
                self.traits.apply_radial_area_damage(
                    slot,
                    team_id,
                    hdr.target_x_cm,
                    hdr.target_y_cm,
                    600,
                    WeaponDamageType::ArtilleryHeSiege,
                    raw_dmg,
                    0,
                    2_500,
                    &self.terrain,
                    &self.balance,
                    &mut self.economy,
                    &mut self.entities,
                );
                self.power_cooldown_ticks[slot as usize][power_idx as usize] = 2_400;
            }
            _ => {
                // Tier 3: Airborne Drop / Ambush Pod (spawns infantry with `Bit5: DiscontinuousTeleport`!)
                let drop_proto = if hdr.target_entity_id != 0 {
                    hdr.target_entity_id
                } else {
                    self.default_airdrop_infantry_proto_by_slot[slot as usize]
                };
                if drop_proto != 0 {
                    let mut s_i: u32 = 0;
                    while s_i < 2 {
                        let ox = if s_i == 0 { -120 } else { 120 };
                        if let Some(uid) = self.spawn_unit(
                            slot,
                            drop_proto,
                            hdr.target_x_cm + ox,
                            hdr.target_y_cm,
                            INVALID_ENTITY_ID,
                        ) && let Some(u_mut) = self.entities.get_mut(uid)
                        {
                            u_mut.status_flags |= EntityStatusFlags::DISCONTINUOUS_TELEPORT;
                        }
                        s_i += 1;
                    }
                }
                let mut cd: u16 = 3_600;
                if self.economy.players[slot as usize].researched_doctrine_id
                    == prototype_hash_id_from_str("Rapid_Airlift")
                {
                    cd = ((cd as u32) * 8_000 / 10_000) as u16;
                }
                self.power_cooldown_ticks[slot as usize][power_idx as usize] = cd;
            }
        }
        self.push_vfx(SimVfxEvent {
            vfx_id: 10 + (power_idx as u16),
            owner_slot: slot,
            flags: 0,
            x0_cm: hdr.target_x_cm,
            y0_cm: hdr.target_y_cm,
            z0_cm: 900,
            x1_cm: hdr.target_x_cm,
            y1_cm: hdr.target_y_cm,
            z1_cm: 0,
        });
        self.push_audio(SimAudioEvent {
            cue_id: 50 + (power_idx as u16),
            bus_id: 2,
            priority: 200,
            x_cm: hdr.target_x_cm,
            y_cm: hdr.target_y_cm,
            source_entity_id: 0,
        });
    }

    fn execute_launch_superweapon(&mut self, hdr: &CommandHeader) {
        let slot = hdr.player_slot;
        if !self.economy.players[slot as usize].superweapon_ready {
            return;
        }
        let mut sw_proto: u32 = 0;
        let slice = self.entities.as_slice();
        let len = slice.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let e = &slice[i as usize];
            if e.hp_current > 0
                && e.owner_slot == slot
                && e.is_superweapon
                && e.is_completed_structure()
            {
                sw_proto = e.prototype_hash_id;
                break;
            }
            i += 1;
        }
        if sw_proto == 0 {
            return;
        }
        let team_id = self.economy.players[slot as usize].team_id;
        if self.traits.launch_superweapon_by_trait(
            sw_proto,
            slot,
            team_id,
            hdr.target_x_cm,
            hdr.target_y_cm,
        ) {
            self.economy.players[slot as usize].superweapon_ready = false;
            self.economy.players[slot as usize].superweapon_countdown_ticks = 4_800;
            self.push_ping(TacticalPingEvent {
                ping_type: 4, // Superweapon global ping
                owner_slot: slot,
                remaining_ticks: 300,
                x_cm: hdr.target_x_cm,
                y_cm: hdr.target_y_cm,
            });
            self.push_audio(SimAudioEvent {
                cue_id: 90,
                bus_id: 3,
                priority: 255,
                x_cm: hdr.target_x_cm,
                y_cm: hdr.target_y_cm,
                source_entity_id: 0,
            });
        }
    }

    fn sync_rvo_to_entities_and_cloak(&mut self) {
        // Pre-apply speed modifiers (`EMP_SLOW`, `Chameleon`, veterancy) onto RVO agents before stepping.
        let count = self.rvo.agent_count();
        let mut a_i: u32 = 0;
        while a_i < count {
            let eid = self.rvo.agents()[a_i as usize].entity_id;
            if let Some(ent) = self.entities.get(eid).copied()
                && let Some(ag_mut) = self.rvo.agent_by_id_mut(eid)
            {
                if ent.emp_disabled_ticks > 0 {
                    ag_mut.max_speed_cm_ps = 0;
                } else {
                    let mut spd = ent.base_speed_cm_per_sec as i64;
                    let vet_spd_bps = ent.veterancy_rank.speed_multiplier_bps() as i64;
                    spd = (spd * vet_spd_bps) / (BPS_SCALE as i64);
                    if ent.emp_slow_ticks > 0 && ent.emp_slow_bps > 0 {
                        spd = (spd * ((BPS_SCALE - (ent.emp_slow_bps as i32)).max(2_000) as i64))
                            / (BPS_SCALE as i64);
                    }
                    ag_mut.max_speed_cm_ps = spd.max(0) as i32;
                }
            }
            a_i += 1;
        }

        self.rvo
            .step_all(self.tick, &self.terrain, &mut self.flow_cache);

        // Copy kinematics back onto entities & evaluate `CloakRule` intrinsic cloak!
        let agents = self.rvo.agents();
        let ag_len = agents.len() as u32;
        let mut k: u32 = 0;
        while k < ag_len {
            let ag = &agents[k as usize];
            if let Some(e_mut) = self.entities.get_mut(ag.entity_id)
                && e_mut.hp_current > 0
                && (e_mut.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) == 0
                && !e_mut.is_harvester
            {
                e_mut.pos_x_cm = ag.pos_x_cm;
                e_mut.pos_y_cm = ag.pos_y_cm;
                e_mut.pos_z_cm = ag.pos_z_cm;
                e_mut.hull_yaw_cdeg = ag.hull_yaw_cdeg;
                let vx = ag.vel_x_cm_ps as i64;
                let vy = ag.vel_y_cm_ps as i64;
                e_mut.current_speed_cm_per_sec = ((vx * vx + vy * vy) as u64).isqrt() as i32;
            }
            k += 1;
        }

        // Update intrinsic `STEALTHED` bit across all entities (`StationaryOnly`, `Chameleon <= 50%`, `MobileCloak`).
        let dense = self.entities.as_mut_slice();
        let e_len = dense.len() as u32;
        let mut ei: u32 = 0;
        while ei < e_len {
            let ent = &mut dense[ei as usize];
            if ent.cloak_mode != CloakMode::None {
                if ent.satisfies_intrinsic_cloak() {
                    ent.status_flags |= EntityStatusFlags::STEALTHED;
                } else {
                    ent.status_flags &= !EntityStatusFlags::STEALTHED;
                }
            }
            ei += 1;
        }
    }

    fn step_weapons_and_ballistics(&mut self) {
        let mut power_tiers = [PowerGridTier::Normal; 8];
        let mut sub_cmd_dmg_bps = [BPS_SCALE; 8];
        let mut p: u32 = 0;
        while p < MAX_PLAYERS {
            power_tiers[p as usize] = self.economy.players[p as usize].power_tier;
            sub_cmd_dmg_bps[p as usize] = self.economy.players[p as usize].sub_commander.damage_bps;
            p += 1;
        }
        let docs = self.researched_doctrine_array();

        let mut report = BallisticsTickReport::default();
        let ent_count = self.entities.len();
        let mut idx: u32 = 0;
        while idx < ent_count {
            let shooter_id = self.entities.ids_slice()[idx as usize];
            let shooter = self.entities.as_slice()[idx as usize];
            if shooter.hp_current <= 0
                || shooter.is_scaffold
                || shooter.emp_disabled_ticks > 0
                || shooter.owner_slot == NEUTRAL_OWNER_SLOT
                || (shooter.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) != 0
            {
                idx += 1;
                continue;
            }
            // Grounded/taxiing/returning Strike Jets only fire while `AirborneSortie` or `OrphanLoiter`!
            if shooter.domain == NavDomain::Air && shooter.altitude_band == AltitudeBand::HighAlt {
                if shooter.ammo_current == 0 {
                    idx += 1;
                    continue;
                }
                if let Some(ac_rec) = self.airfields.aircraft_record(shooter_id)
                    && !matches!(
                        ac_rec.state,
                        AircraftFlightState::AirborneSortie | AircraftFlightState::OrphanLoiter
                    )
                {
                    idx += 1;
                    continue;
                }
            }

            let mut w_i: u32 = 0;
            while w_i < (shooter.native_weapon_count as u32) && w_i < 2 {
                let w = shooter.native_weapons[w_i as usize];
                if !w.active || w.cooldown_remaining_ticks > 0 || w.base_damage_hp <= 0 {
                    w_i += 1;
                    continue;
                }

                if shooter.attack_ground_active {
                    let fired = self.ballistics.fire_weapon_with_sub_commanders(
                        FireWeaponParams {
                            shooter_id,
                            weapon_slot_index: w_i as u8,
                            target_entity_id: INVALID_ENTITY_ID,
                            target_x_cm: shooter.attack_ground_x_cm,
                            target_y_cm: shooter.attack_ground_y_cm,
                            target_z_cm: 0,
                            is_attack_ground: true,
                            is_superweapon_or_self_detonate: false,
                        },
                        &power_tiers,
                        &self.terrain,
                        &self.sensors,
                        &self.balance,
                        Some(&mut self.traits),
                        Some(&docs),
                        Some(&sub_cmd_dmg_bps),
                        &mut self.entities,
                        &mut report,
                    );
                    if fired {
                        self.on_unit_weapon_fired(
                            shooter_id,
                            shooter.owner_slot,
                            shooter.pos_x_cm,
                            shooter.pos_y_cm,
                            shooter.attack_ground_x_cm,
                            shooter.attack_ground_y_cm,
                        );
                    }
                } else {
                    let target_opt = if shooter.explicit_target_entity_id != INVALID_ENTITY_ID {
                        Some(shooter.explicit_target_entity_id)
                    } else if shooter.stance != UnitStance::HoldFire
                        && (shooter.kind == EntityKind::Structure
                            || ((self.tick.wrapping_add(shooter_id)) & 3) == 0)
                    {
                        BallisticsArena384::select_autonomous_target_with_doctrines(
                            &shooter,
                            &w,
                            &self.terrain,
                            &self.sensors,
                            &self.balance,
                            Some(&docs),
                            &self.entities,
                        )
                    } else {
                        None
                    };

                    if let Some(tid) = target_opt
                        && let Some(t_snap) = self.entities.get(tid).copied()
                        && t_snap.hp_current > 0
                    {
                        let fired = self.ballistics.fire_weapon_with_sub_commanders(
                            FireWeaponParams {
                                shooter_id,
                                weapon_slot_index: w_i as u8,
                                target_entity_id: tid,
                                target_x_cm: t_snap.pos_x_cm,
                                target_y_cm: t_snap.pos_y_cm,
                                target_z_cm: t_snap.pos_z_cm,
                                is_attack_ground: false,
                                is_superweapon_or_self_detonate: false,
                            },
                            &power_tiers,
                            &self.terrain,
                            &self.sensors,
                            &self.balance,
                            Some(&mut self.traits),
                            Some(&docs),
                            Some(&sub_cmd_dmg_bps),
                            &mut self.entities,
                            &mut report,
                        );
                        if fired {
                            if let Some(s_mut) = self.entities.get_mut(shooter_id) {
                                s_mut.turret_yaw_cdeg = atan2_cm(
                                    t_snap.pos_y_cm - shooter.pos_y_cm,
                                    t_snap.pos_x_cm - shooter.pos_x_cm,
                                );
                            }
                            self.on_unit_weapon_fired(
                                shooter_id,
                                shooter.owner_slot,
                                shooter.pos_x_cm,
                                shooter.pos_y_cm,
                                t_snap.pos_x_cm,
                                t_snap.pos_y_cm,
                            );
                        }
                    }
                }
                w_i += 1;
            }
            idx += 1;
        }

        let step_rep = self.ballistics.step_tick_with_context(
            &power_tiers,
            &self.terrain,
            &self.balance,
            Some(&mut self.traits),
            Some(&docs),
            &mut self.entities,
        );
        if report.opposing_team_combat_damage_dealt || step_rep.opposing_team_combat_damage_dealt {
            self.economy.stalemate.reset_on_qualifying_activity();
        }
    }

    fn on_unit_weapon_fired(
        &mut self,
        shooter_id: u32,
        owner_slot: u8,
        x0_cm: i32,
        y0_cm: i32,
        x1_cm: i32,
        y1_cm: i32,
    ) {
        if let Some(s_mut) = self.entities.get_mut(shooter_id)
            && s_mut.domain == NavDomain::Air
            && s_mut.altitude_band == AltitudeBand::HighAlt
            && s_mut.ammo_current > 0
        {
            s_mut.ammo_current -= 1;
        }
        self.push_vfx(SimVfxEvent {
            vfx_id: 1,
            owner_slot,
            flags: 0,
            x0_cm,
            y0_cm,
            z0_cm: 80,
            x1_cm,
            y1_cm,
            z1_cm: 60,
        });
        self.push_audio(SimAudioEvent {
            cue_id: 1,
            bus_id: 1,
            priority: 64,
            x_cm: x0_cm,
            y_cm: y0_cm,
            source_entity_id: shooter_id,
        });
    }

    fn cleanup_destroyed_entities(&mut self) {
        let mut dead_ids = [INVALID_ENTITY_ID; 128];
        let mut dead_count: u32 = 0;
        {
            let slice = self.entities.as_slice();
            let len = slice.len() as u32;
            let mut i: u32 = 0;
            while i < len && dead_count < 128 {
                if slice[i as usize].hp_current <= 0 {
                    dead_ids[dead_count as usize] = slice[i as usize].entity_id;
                    dead_count += 1;
                }
                i += 1;
            }
        }
        if dead_count == 0 {
            return;
        }

        let mut d: u32 = 0;
        while d < dead_count {
            let eid = dead_ids[d as usize];
            if let Some(dead_snap) = self.entities.get(eid).copied() {
                if dead_snap.kind == EntityKind::Structure
                    && dead_snap.footprint_w > 0
                    && dead_snap.footprint_h > 0
                {
                    self.terrain.set_footprint_ground_blocked(
                        dead_snap.footprint_x0,
                        dead_snap.footprint_y0,
                        dead_snap.footprint_w as u16,
                        dead_snap.footprint_h as u16,
                        false,
                        PassabilityBits::GROUND | PassabilityBits::AMPHIBIOUS,
                        self.tick,
                    );
                }
                if dead_snap.fireport_proxy.occupied_count > 0 {
                    let mut out_ids = [INVALID_ENTITY_ID; 6];
                    let cnt = TraitRegistry::disembark_all_passengers(
                        eid,
                        &self.sockets,
                        &mut self.entities,
                        &mut out_ids,
                    );
                    let mut p_i: u32 = 0;
                    while p_i < (cnt as u32) {
                        if let Some(p_snap) = self.entities.get(out_ids[p_i as usize]).copied() {
                            let ag = Self::make_rvo_agent_for_entity(&p_snap);
                            let _ = self.rvo.spawn_or_replace(ag, &self.terrain);
                        }
                        p_i += 1;
                    }
                }
                let is_temp_sub = dead_snap.prototype_hash_id
                    == prototype_hash_id_from_str("sub_eclipse_holo_decoy")
                    || dead_snap.prototype_hash_id
                        == prototype_hash_id_from_str("sub_eclipse_loiter_warhead")
                    || dead_snap.prototype_hash_id
                        == prototype_hash_id_from_str("sub_pegasus_micro_drone");
                let is_ground_combat_vehicle = !is_temp_sub
                    && dead_snap.kind == EntityKind::Unit
                    && dead_snap.domain != NavDomain::Air
                    && matches!(
                        dead_snap.armor_class,
                        ArmorClass::LightVehicleDrone
                            | ArmorClass::HeavyArmor
                            | ArmorClass::NavalHull
                    );
                if !is_temp_sub
                    && (is_ground_combat_vehicle
                        || (self.traits.trait_mask_for(dead_snap.prototype_hash_id)
                            & TraitBits::SALVAGE_DROP)
                            != 0)
                {
                    let mut sc: u32 = 0;
                    while sc < 32 {
                        if !self.traits.salvage_crates[sc as usize].active {
                            self.traits.salvage_crates[sc as usize] = SalvageCrateRecord {
                                active: true,
                                x_cm: dead_snap.pos_x_cm,
                                y_cm: dead_snap.pos_y_cm,
                                credit_bonus: 150,
                                remaining_ticks: 600,
                            };
                            break;
                        }
                        sc += 1;
                    }
                }
                self.push_vfx(SimVfxEvent {
                    vfx_id: 2,
                    owner_slot: dead_snap.owner_slot,
                    flags: 0,
                    x0_cm: dead_snap.pos_x_cm,
                    y0_cm: dead_snap.pos_y_cm,
                    z0_cm: dead_snap.pos_z_cm,
                    x1_cm: dead_snap.pos_x_cm,
                    y1_cm: dead_snap.pos_y_cm,
                    z1_cm: dead_snap.pos_z_cm,
                });
                let _ = self.rvo.remove_agent(eid);
                let _ = self.entities.remove(eid);
            }
            d += 1;
        }
        self.economy
            .evaluate_elimination_and_victory(&self.entities);
    }

    fn write_uncompressed_state(&self, dst: &mut [u8]) -> Result<u32, SnapshotError> {
        let mut w = SnapshotWriter::new(dst);
        w.write_u32_le(self.tick)?;
        w.write_bytes(&self.prng.to_le_bytes())?;
        self.terrain.write_snapshot(&mut w)?;
        self.rvo.write_snapshot(&mut w)?;
        self.entities.write_snapshot(&mut w)?;
        self.economy.write_snapshot(&mut w)?;
        self.sensors.write_to_snapshot(&mut w)?;
        self.ghost_map.write_to_snapshot(&mut w)?;
        self.ballistics.write_to_snapshot(&mut w)?;
        self.airfields.write_to_snapshot(&mut w)?;
        self.traits.write_to_snapshot(&mut w)?;

        let mut p: u32 = 0;
        while p < 16 {
            let tp = &self.tactical_pings[p as usize];
            w.write_u8(tp.ping_type)?;
            w.write_u8(tp.owner_slot)?;
            w.write_u16_le(tp.remaining_ticks)?;
            w.write_i32_le(tp.x_cm)?;
            w.write_i32_le(tp.y_cm)?;
            p += 1;
        }
        let mut pl: u32 = 0;
        while pl < MAX_PLAYERS {
            let mut pw: u32 = 0;
            while pw < 6 {
                w.write_u16_le(self.power_cooldown_ticks[pl as usize][pw as usize])?;
                pw += 1;
            }
            pl += 1;
        }
        self.ai.write_to_snapshot(&mut w)?;
        self.scenario.write_snapshot(&mut w)?;
        Ok(w.position())
    }

    fn step_ai_players_for_tick(&mut self) {
        if !self.ai.has_any_enabled() || self.economy.match_end_reason != MatchEndReason::None {
            return;
        }
        let mut slot: u32 = 0;
        while slot < MAX_PLAYERS {
            let active_ai = self.ai.slots[slot as usize].enabled
                && self.economy.players[slot as usize].active
                && !self.economy.players[slot as usize].eliminated;
            if active_ai {
                self.ai.slots[slot as usize].evaluate_tick(
                    self.tick,
                    &self.terrain,
                    &self.sensors,
                    &self.ghost_map,
                    &self.economy,
                    &self.entities,
                    &self.ballistics,
                    &self.airfields,
                    &self.balance,
                    &self.sockets,
                    &self.power_cooldown_ticks[slot as usize],
                    &mut self.ai_cmd_scratch,
                );
                let cmd_cnt = self.ai_cmd_scratch.cmd_count;
                let mut ci: u8 = 0;
                while ci < cmd_cnt {
                    let hdr = self.ai_cmd_scratch.headers[ci as usize];
                    let desc = self.ai_cmd_scratch.slices[ci as usize];
                    let start = desc.offset as u32;
                    let len = (desc.len as u32).min(200);
                    let mut uid_copy = [0_u32; 200];
                    if len > 0 {
                        let end = start + len;
                        uid_copy[0..len as usize].copy_from_slice(
                            &self.ai_cmd_scratch.unit_ids_arena[start as usize..end as usize],
                        );
                    }
                    let view = LockstepCommandView {
                        hdr,
                        unit_ids: &uid_copy[0..len as usize],
                    };
                    self.process_player_command(&view);
                    ci += 1;
                }
            }
            slot += 1;
        }
    }

    fn step_scenario_for_tick(&mut self) {
        if !self.scenario.enabled {
            return;
        }
        let produced_len = (self.economy.produced_units_this_tick_count as u32)
            .min(crate::world::economy_production::MAX_PRODUCED_UNITS_PER_TICK);
        let mut p_i: u32 = 0;
        while p_i < produced_len {
            let (slot, proto_hash) = self.economy.produced_units_this_tick[p_i as usize];
            self.scenario.record_produced_unit(slot, proto_hash);
            p_i += 1;
        }
        self.economy.produced_units_this_tick_count = 0;

        self.scenario.tick_cooldowns();

        let mut fired_indices = [0_u8; 32];
        let mut fired_count: u32 = 0;
        let trig_len = (self.scenario.trigger_count as u32).min(32);
        let mut ti: u32 = 0;
        while ti < trig_len {
            if self.scenario.can_evaluate_trigger(ti)
                && self.scenario.evaluate_trigger_conditions(
                    &self.scenario.triggers[ti as usize],
                    self.tick,
                    &self.economy,
                    &self.entities,
                    &self.terrain,
                )
                && fired_count < 32
            {
                fired_indices[fired_count as usize] = ti as u8;
                fired_count += 1;
            }
            ti += 1;
        }

        let mut fi: u32 = 0;
        while fi < fired_count {
            let idx = fired_indices[fi as usize] as u32;
            let trig = self.scenario.triggers[idx as usize];
            self.scenario
                .mark_trigger_fired(idx, trig.once, trig.cooldown_ticks);
            let act_len = (trig.action_count as u32).min(6);
            let mut ai: u32 = 0;
            while ai < act_len {
                self.execute_scenario_action(trig.actions[ai as usize]);
                ai += 1;
            }
            fi += 1;
        }

        self.scenario.sync_to_hud(&mut self.scenario_hud);
    }

    fn execute_scenario_action(&mut self, act: CompiledScenarioAction) {
        match act.kind {
            ScenarioActionKind::SpawnUnits => {
                let hash = act.proto_or_obj_or_ctrl_hash;
                if self.economy.find_structure_spec(hash).is_some() {
                    if let Some(eid) =
                        self.spawn_starting_structure(act.player_slot, hash, act.tile_x, act.tile_y)
                        && let Some(e_mut) = self.entities.get_mut(eid)
                    {
                        e_mut.hull_yaw_cdeg = act.facing_cdeg;
                        e_mut.turret_yaw_cdeg = act.facing_cdeg;
                    }
                } else if self.economy.find_unit_spec(hash).is_some() {
                    let count = act.count.max(1);
                    let spread = if act.spread_cm > 0 {
                        act.spread_cm
                    } else {
                        TILE_SIZE_CM
                    };
                    let mut k: u8 = 0;
                    while k < count {
                        let ox = ((k % 3) as i32) * spread;
                        let oy = ((k / 3) as i32) * spread;
                        let px_cm = (act.tile_x as i32) * TILE_SIZE_CM + (TILE_SIZE_CM / 2) + ox;
                        let py_cm = (act.tile_y as i32) * TILE_SIZE_CM + (TILE_SIZE_CM / 2) + oy;
                        if let Some(eid) = self.spawn_unit(
                            act.player_slot,
                            hash,
                            px_cm,
                            py_cm,
                            crate::world::sparse_set::INVALID_ENTITY_ID,
                        ) && let Some(e_mut) = self.entities.get_mut(eid)
                        {
                            e_mut.hull_yaw_cdeg = act.facing_cdeg;
                            e_mut.turret_yaw_cdeg = act.facing_cdeg;
                            if act.discontinuous_teleport {
                                e_mut.status_flags |= EntityStatusFlags::DISCONTINUOUS_TELEPORT;
                            }
                        }
                        k += 1;
                    }
                }
            }
            ScenarioActionKind::RevealZone => {
                let slot = if (act.player_slot as u32) < MAX_PLAYERS {
                    act.player_slot
                } else {
                    0
                };
                let team_id = self.economy.players[slot as usize].team_id;
                let duration = if act.duration_ticks == 0 {
                    6_000
                } else {
                    act.duration_ticks
                };
                self.traits.spawn_recon_sweep(
                    slot,
                    team_id,
                    act.center_x_cm,
                    act.center_y_cm,
                    act.radius_cm,
                    duration,
                );
                self.refresh_sensors_now();
            }
            ScenarioActionKind::PlayTacComCue => {
                self.scenario.last_tac_com_cue_id = act.cue_id;
                self.scenario.last_tac_com_cue_hash = act.proto_or_obj_or_ctrl_hash;
                self.scenario.last_tac_com_cue_tick = self.tick;
                self.push_audio(SimAudioEvent {
                    cue_id: act.cue_id,
                    bus_id: act.bus_id,
                    priority: 255,
                    x_cm: act.center_x_cm,
                    y_cm: act.center_y_cm,
                    source_entity_id: 0,
                });
            }
            ScenarioActionKind::SetObjectiveState => {
                self.scenario.set_objective_state(
                    act.proto_or_obj_or_ctrl_hash,
                    act.objective_state,
                    act.progress_current_opt,
                    act.progress_target_opt,
                );
            }
            ScenarioActionKind::GrantGeneralPower => {
                let slot = if (act.player_slot as u32) < MAX_PLAYERS {
                    act.player_slot
                } else {
                    0
                };
                let p_idx = act.power_index.min(5);
                self.economy.players[slot as usize].unlocked_powers_mask |= 1_u16 << p_idx;
                if act.xp_bonus > 0 {
                    self.economy.players[slot as usize].commander_xp_points = self.economy.players
                        [slot as usize]
                        .commander_xp_points
                        .saturating_add(act.xp_bonus);
                }
                if act.reset_cooldown {
                    self.power_cooldown_ticks[slot as usize][p_idx as usize] = 0;
                }
            }
            ScenarioActionKind::HighlightHudControl => {
                self.scenario.highlight_control_hash = act.proto_or_obj_or_ctrl_hash;
            }
            ScenarioActionKind::SetAiProfile => {
                let slot = if (act.player_slot as u32) < MAX_PLAYERS {
                    act.player_slot
                } else {
                    1
                };
                let ai_slot = &mut self.ai.slots[slot as usize];
                ai_slot.config.difficulty = act.ai_difficulty;
                ai_slot.config.personality = act.ai_personality;
                match act.ai_enabled_override {
                    1 => ai_slot.enabled = false,
                    2 => ai_slot.enabled = true,
                    _ => {}
                }
            }
            ScenarioActionKind::TriggerDamOrBridgeEvent => match act.target_domain_kind {
                ScenarioTargetDomainKind::Bridge => {
                    let intact = matches!(act.bridge_event, ScenarioBridgeEventKind::RepairBridge);
                    if self
                        .terrain
                        .set_bridge_intact(act.target_id, intact, self.tick)
                    {
                        self.flow_cache.clear_all_cached_fields();
                        self.hpa.invalidate_all_chunks();
                        self.refresh_sensors_now();
                    }
                }
                ScenarioTargetDomainKind::Dam => {
                    if self.terrain.breach_hydro_dam(act.target_id, self.tick) {
                        self.flow_cache.clear_all_cached_fields();
                        self.hpa.invalidate_all_chunks();
                        self.refresh_sensors_now();
                    }
                }
            },
            ScenarioActionKind::EndMatch => {
                let slot = if (act.player_slot as u32) < MAX_PLAYERS {
                    act.player_slot
                } else {
                    0
                };
                self.scenario.match_ended_by_scenario = true;
                self.economy.match_end_reason = act.match_end_reason;
                let target_team = self.economy.players[slot as usize].team_id;
                match act.match_outcome {
                    MatchOutcome::Victory => {
                        self.economy.winning_team_id = target_team;
                        let mut k: u32 = 0;
                        while k < MAX_PLAYERS {
                            if self.economy.players[k as usize].active {
                                self.economy.match_outcome_by_slot[k as usize] =
                                    if self.economy.players[k as usize].team_id == target_team {
                                        MatchOutcome::Victory
                                    } else {
                                        MatchOutcome::Defeat
                                    };
                            }
                            k += 1;
                        }
                    }
                    MatchOutcome::Defeat => {
                        self.economy.winning_team_id = if target_team == 0 { 1 } else { 0 };
                        let mut k: u32 = 0;
                        while k < MAX_PLAYERS {
                            if self.economy.players[k as usize].active {
                                self.economy.match_outcome_by_slot[k as usize] =
                                    if self.economy.players[k as usize].team_id == target_team {
                                        MatchOutcome::Defeat
                                    } else {
                                        MatchOutcome::Victory
                                    };
                            }
                            k += 1;
                        }
                    }
                    other => {
                        self.economy.winning_team_id = 0xFF;
                        let mut k: u32 = 0;
                        while k < MAX_PLAYERS {
                            if self.economy.players[k as usize].active {
                                self.economy.match_outcome_by_slot[k as usize] = other;
                            }
                            k += 1;
                        }
                    }
                }
            }
        }
    }
}

impl SimulationWorld for SimWorld {
    fn current_tick(&self) -> u32 {
        self.tick
    }

    fn map_width(&self) -> u16 {
        self.terrain.width()
    }

    fn map_height(&self) -> u16 {
        self.terrain.height()
    }

    fn terrain_tiles(&self) -> &[TilePacked4B] {
        self.terrain.tiles()
    }

    fn bridge_spans(&self) -> &[BridgeSpanRecord] {
        self.terrain.bridge_spans()
    }

    fn dam_breach_states(&self) -> &[DamBreachState] {
        self.terrain.dam_breach_states()
    }

    fn chunk_terrain_version(&self, chunk_x: u16, chunk_y: u16) -> u32 {
        self.terrain.chunk_terrain_version(chunk_x, chunk_y)
    }

    fn copy_dirty_chunks(&self, out_chunk_coords: &mut [u32], since_tick: u32) -> u32 {
        self.terrain.copy_dirty_chunks(out_chunk_coords, since_tick)
    }

    fn step_tick(&mut self, turn_cmds: &[LockstepCommandView<'_>]) {
        self.vfx_count_this_tick = 0;
        self.audio_count_this_tick = 0;

        // Clear one-tick `DISCONTINUOUS_TELEPORT` (`Bit5`) from previous tick before executing new emergences.
        {
            let dense = self.entities.as_mut_slice();
            let len = dense.len() as u32;
            let mut i: u32 = 0;
            while i < len {
                dense[i as usize].status_flags &= !EntityStatusFlags::DISCONTINUOUS_TELEPORT;
                i += 1;
            }
        }

        // Tick down tactical pings & general-power cooldowns.
        let mut tp_i: u32 = 0;
        while tp_i < 16 {
            self.tactical_pings[tp_i as usize].remaining_ticks = self.tactical_pings[tp_i as usize]
                .remaining_ticks
                .saturating_sub(1);
            tp_i += 1;
        }
        let mut pl: u32 = 0;
        while pl < MAX_PLAYERS {
            let mut pw: u32 = 0;
            while pw < 6 {
                self.power_cooldown_ticks[pl as usize][pw as usize] =
                    self.power_cooldown_ticks[pl as usize][pw as usize].saturating_sub(1);
                pw += 1;
            }
            pl += 1;
        }

        // 1. Execute Lockstep commands in canonical turn order, then slot-staggered AI commands (`VisibilityCommandGate` enforced!).
        let cmd_len = turn_cmds.len() as u32;
        let mut c_i: u32 = 0;
        while c_i < cmd_len {
            self.process_player_command(&turn_cmds[c_i as usize]);
            c_i += 1;
        }
        self.step_ai_players_for_tick();

        // 2. Step Economy, 2-Tier Power, Harvesters, Tunnel Throttles, Production & Stalemate Detector.
        let prev_next_id = self.economy.next_entity_id;
        self.economy.step_tick(
            self.tick,
            &mut self.entities,
            &mut self.terrain,
            &self.sockets,
        );
        self.sync_spawned_entities_range(prev_next_id, self.economy.next_entity_id);
        self.sync_researched_doctrines_to_entities();
        self.reconcile_completed_airfields();

        // 3. Step RVO Non-Holonomic Locomotion & CloakRule intrinsic stealth.
        self.sync_rvo_to_entities_and_cloak();

        // 4. Step 4-Pad Tactical Airfield & Aircraft FSM.
        self.airfields
            .step_tick(&self.sockets.airfield, &mut self.entities);

        // 5. Step TraitRegistry (`HazmatZone`, `SuperweaponStrikes`, `SubterraneanBurrow` `Bit5`,
        //    `DroneBaySpawner`, `HoloDecoy`, `SpawnLoiterers`, `StaggeredSalvo`, `SalvageCrate`).
        let mut trait_out = TraitStepOutputs::default();
        self.traits.step_tick_with_outputs(
            self.tick,
            &self.terrain,
            &self.balance,
            &mut self.economy,
            &mut self.entities,
            &mut trait_out,
        );
        let mut em_i: u32 = 0;
        while em_i < trait_out.emerged_count {
            if let Some(e_snap) = self
                .entities
                .get(trait_out.emerged_entities[em_i as usize])
                .copied()
            {
                let ag = Self::make_rvo_agent_for_entity(&e_snap);
                let _ = self.rvo.spawn_or_replace(ag, &self.terrain);
            }
            em_i += 1;
        }
        let mut ss_i: u32 = 0;
        while ss_i < trait_out.salvo_shot_count {
            let shot = trait_out.salvo_shots[ss_i as usize];
            let _ = self.ballistics.spawn_superweapon_warhead(shot);
            ss_i += 1;
        }
        if trait_out.loiter_spawn_count > 0 {
            let loiter_proto = prototype_hash_id_from_str("sub_eclipse_loiter_warhead");
            let mut lw_i: u32 = 0;
            while lw_i < trait_out.loiter_spawn_count {
                let sp = trait_out.loiter_spawns[lw_i as usize];
                if let Some(eid) = self.spawn_unit(
                    sp.owner_slot,
                    loiter_proto,
                    sp.spawn_x_cm,
                    sp.spawn_y_cm,
                    INVALID_ENTITY_ID,
                ) {
                    let team_id = if (sp.owner_slot as u32) < MAX_PLAYERS {
                        self.economy.players[sp.owner_slot as usize].team_id
                    } else {
                        0
                    };
                    self.traits.register_loiter_warhead(LoiterWarheadRecord {
                        active: true,
                        strike_uid: sp.strike_uid,
                        entity_id: eid,
                        owner_slot: sp.owner_slot,
                        team_id,
                        target_x_cm: sp.target_x_cm,
                        target_y_cm: sp.target_y_cm,
                        fuse_ticks: 40,
                        damage_hp: sp.damage_hp,
                        emp_ticks: sp.emp_ticks,
                    });
                }
                lw_i += 1;
            }
        }
        if trait_out.drone_spawn_count > 0 {
            let drone_proto = prototype_hash_id_from_str("sub_pegasus_micro_drone");
            let mut dr_i: u32 = 0;
            while dr_i < trait_out.drone_spawn_count {
                let sp = trait_out.drone_spawns[dr_i as usize];
                if let Some(did) = self.spawn_unit(
                    sp.owner_slot,
                    drone_proto,
                    sp.spawn_x_cm,
                    sp.spawn_y_cm,
                    INVALID_ENTITY_ID,
                ) {
                    self.traits
                        .set_drone_bay_child(sp.bay_slot, sp.drone_slot, did);
                }
                dr_i += 1;
            }
        }

        // 6. Step Hydro-Dam flood BFS (`u16` wave steps).
        let _ = self.terrain.step_flood_waves(self.tick);

        // 7. Step 4Hz Sensor Grid, active ReconSweeps, Frozen Ghost Map, and Visibility Target Locks.
        let sensor_ctxs = self.build_sensor_contexts();
        let (player_teams, player_active) = self.build_player_team_and_active_arrays();
        let _ = self.sensors.step_tick(
            self.tick,
            false,
            &self.terrain,
            &mut self.entities,
            &sensor_ctxs,
        );
        self.apply_active_recon_sweeps(&sensor_ctxs);
        self.ghost_map.sync_visual_only(
            self.tick,
            &player_teams,
            &player_active,
            &self.sensors,
            &self.entities,
        );
        step_visibility_target_locks(&self.sensors, &self.ghost_map, &mut self.entities);

        // 8. Step Weapons, Overkill-Avoidance Autonomous Targeting, APS/CIWS/EMCON & Ballistics 384.
        self.step_weapons_and_ballistics();

        // 9. Reconcile destroyed entities, footprints, passenger evacuation (`Bit5`), and Victory/Defeat.
        self.cleanup_destroyed_entities();

        // 10. Evaluate deterministic ScenarioRunner triggers & HUD state (0 heap allocations).
        self.step_scenario_for_tick();

        // 11. Advance deterministic simulation tick.
        self.tick = self.tick.wrapping_add(1);
    }

    fn extract_render_state(
        &self,
        viewer_slot: u8,
        out: &mut RenderFrameBuffer<'_>,
        inspected_entity_id: u32,
    ) {
        let v_slot = if (viewer_slot as u32) < MAX_PLAYERS {
            viewer_slot
        } else {
            0
        };
        let viewer_team = self.economy.players[v_slot as usize].team_id;
        let viewer_power = self.economy.players[v_slot as usize].power_tier;
        let w = self.terrain.width();
        let h = self.terrain.height();
        out.tick = self.tick;
        out.fow_width = w;
        out.fow_height = h;

        // 1. Populate `fow_r8_grid` (`0` Unexplored, `128` Explored Shroud, `255` Live Visual/Thermal)
        let tile_total = ((w as u32) * (h as u32)).min(out.fow_r8_grid.len() as u32);
        let mut ti: u32 = 0;
        while ti < tile_total {
            let tx = (ti % (w as u32)) as u16;
            let ty = (ti / (w as u32)) as u16;
            let m = self.sensors.tile_mask(v_slot, tx, ty);
            out.fow_r8_grid[ti as usize] = if (m & (SensorMask::VISUAL | SensorMask::THERMAL)) != 0
            {
                FOW_R8_VISIBLE
            } else if (m & SensorMask::EXPLORED) != 0 {
                FOW_R8_SHROUD_EXPLORED
            } else {
                FOW_R8_UNEXPLORED
            };
            ti += 1;
        }

        // 2. Populate viewer-filtered `entities` (`<= 1024`), `radar_blips` (`<= 600`), and `waypoint_segments` (`<= 256`)
        let ent_cap = (out.entities.len() as u32).min(RENDER_ENTITY_CAPACITY);
        let blip_cap = (out.radar_blips.len() as u32).min(RENDER_RADAR_BLIP_CAPACITY);
        let wp_cap = (out.waypoint_segments.len() as u32).min(RENDER_WAYPOINT_SEGMENT_CAPACITY);
        let mut ent_out_len: u32 = 0;
        let mut blip_out_len: u32 = 0;
        let mut wp_out_len: u32 = 0;
        let mut own_entity_count: u16 = 0;
        let mut inspected_visible_live: Option<EntityState> = None;

        let slice = self.entities.as_slice();
        let live_len = slice.len() as u32;
        let mut i: u32 = 0;
        while i < live_len {
            let e = &slice[i as usize];
            if e.hp_current <= 0
                || (e.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED) != 0
            {
                i += 1;
                continue;
            }
            if e.owner_slot == v_slot && e.kind != EntityKind::NeutralSupplyNode {
                own_entity_count = own_entity_count.saturating_add(1);
            }

            let is_own_or_ally = e.owner_slot != NEUTRAL_OWNER_SLOT
                && (e.owner_slot == v_slot || e.team_id == viewer_team);
            let is_visible_live = if is_own_or_ally {
                true
            } else if e.owner_slot == NEUTRAL_OWNER_SLOT {
                let tc = self
                    .terrain
                    .world_cm_to_clamped_tile(e.pos_x_cm, e.pos_y_cm);
                (self.sensors.tile_mask(v_slot, tc.x, tc.y)
                    & (SensorMask::VISUAL | SensorMask::EXPLORED))
                    != 0
            } else {
                self.sensors
                    .is_entity_visible_visual_or_radar(v_slot, e.entity_id)
            };

            if is_visible_live {
                if e.entity_id == inspected_entity_id {
                    inspected_visible_live = Some(*e);
                }

                if ent_out_len < ent_cap {
                    let owner_pwr = if (e.owner_slot as u32) < MAX_PLAYERS {
                        self.economy.players[e.owner_slot as usize].power_tier
                    } else {
                        PowerGridTier::Normal
                    };
                    let mut rflags: u8 = RenderEntityFlags::NONE;
                    if is_own_or_ally && (e.status_flags & EntityStatusFlags::STEALTHED) != 0 {
                        rflags |= RenderEntityFlags::CLOAKED_FRIENDLY;
                    }
                    if e.emp_disabled_ticks > 0
                        || (e.status_flags & EntityStatusFlags::EMP_DISABLED) != 0
                    {
                        rflags |= RenderEntityFlags::EMP_DISABLED;
                    }
                    if e.kind == EntityKind::Structure && !e.is_scaffold {
                        match owner_pwr {
                            PowerGridTier::LowPower => {
                                // `Bit3` ONLY on Low Power — NEVER `Bit4: TotalBlackoutDroop`!
                                rflags |= RenderEntityFlags::LOW_POWER_DIM;
                            }
                            PowerGridTier::TotalBlackout => {
                                rflags |= RenderEntityFlags::TOTAL_BLACKOUT_DROOP;
                            }
                            PowerGridTier::Normal => {}
                        }
                    }
                    if (e.status_flags & EntityStatusFlags::DISCONTINUOUS_TELEPORT) != 0 {
                        rflags |= RenderEntityFlags::DISCONTINUOUS_TELEPORT;
                    }
                    if e.hit_flash_ticks > 0 {
                        rflags |= RenderEntityFlags::HIT_FLASH;
                    }
                    if e.target_mark_ticks > 0 {
                        rflags |= RenderEntityFlags::TARGET_MARKED;
                    }

                    let hp_ratio_bps = (((e.hp_current as i64) * 10_000)
                        / (e.hp_max_effective.max(1) as i64))
                        .clamp(0, 10_000) as u16;
                    let anim_clip: u8 = if e.recoil_ticks > 0 {
                        2 // Fire
                    } else if e.current_speed_cm_per_sec > 20 {
                        1 // Move / Sprint
                    } else {
                        0 // Idle
                    };
                    let anim_frame: u8 =
                        ((self.tick.wrapping_div(4).wrapping_add(e.entity_id)) & 3) as u8;
                    let ammo_tier: u8 = if e.ammo_max > 0 {
                        (((e.ammo_current as u32) * 3) / (e.ammo_max as u32)).min(3) as u8
                    } else if e.fireport_proxy.max_ports > 0 {
                        (((e.fireport_proxy.occupied_count as u32) * 3)
                            / (e.fireport_proxy.max_ports as u32))
                            .min(3) as u8
                    } else {
                        0
                    };
                    let custom_state = pack_render_custom_state(
                        e.stance as u8,
                        (e.status_flags & EntityStatusFlags::EMCON_ACTIVE) != 0,
                        (e.status_flags & EntityStatusFlags::OVERCHARGE_ACTIVE) != 0,
                        ammo_tier,
                        e.recoil_ticks > 0,
                        e.shield_current > 0 || self.traits.salvage_tier_for(e.entity_id) > 0,
                    );

                    out.entities[ent_out_len as usize] = RenderEntityPacked {
                        entity_id: e.entity_id,
                        archetype_bucket_id: e.archetype_id,
                        owner_slot: e.owner_slot,
                        flags: rflags,
                        pos_x_cm: e.pos_x_cm,
                        pos_y_cm: e.pos_y_cm,
                        pos_z_cm: e.pos_z_cm,
                        hull_yaw_cdeg: e.hull_yaw_cdeg,
                        turret_yaw_cdeg: e.turret_yaw_cdeg,
                        pitch_cdeg: 0,
                        roll_cdeg: 0,
                        hp_ratio_bps,
                        build_progress_bps: e.build_progress_bps,
                        squad_alive: e.squad_alive,
                        veterancy_rank: e.veterancy_rank as u8,
                        anim_clip,
                        anim_frame,
                        custom_state,
                        reserved: [0; 3],
                    };
                    ent_out_len += 1;
                }

                // Emit viewer's own unit waypoint segments (`<= 256`)
                if e.owner_slot == v_slot && e.kind == EntityKind::Unit && wp_out_len < wp_cap {
                    if e.explicit_target_entity_id != INVALID_ENTITY_ID
                        && let Some(t_ent) = self.entities.get(e.explicit_target_entity_id)
                        && self
                            .sensors
                            .is_entity_visible_visual_or_radar(v_slot, t_ent.entity_id)
                    {
                        out.waypoint_segments[wp_out_len as usize] = RenderWaypointSegment {
                            entity_id: e.entity_id,
                            order_type: 2, // AttackTarget
                            seq_index: 0,
                            reserved: 0,
                            x0_cm: e.pos_x_cm,
                            y0_cm: e.pos_y_cm,
                            x1_cm: t_ent.pos_x_cm,
                            y1_cm: t_ent.pos_y_cm,
                        };
                        wp_out_len += 1;
                    } else if e.ghost_target_entity_id != INVALID_ENTITY_ID {
                        out.waypoint_segments[wp_out_len as usize] = RenderWaypointSegment {
                            entity_id: e.entity_id,
                            order_type: 1, // AttackMove
                            seq_index: 0,
                            reserved: 0,
                            x0_cm: e.pos_x_cm,
                            y0_cm: e.pos_y_cm,
                            x1_cm: e.ghost_target_x_cm,
                            y1_cm: e.ghost_target_y_cm,
                        };
                        wp_out_len += 1;
                    } else if let Some(ag) = self.rvo.agent_by_id(e.entity_id)
                        && ag.has_move_goal != 0
                    {
                        out.waypoint_segments[wp_out_len as usize] = RenderWaypointSegment {
                            entity_id: e.entity_id,
                            order_type: if e.stance == UnitStance::Aggressive {
                                1
                            } else {
                                0
                            },
                            seq_index: 0,
                            reserved: 0,
                            x0_cm: e.pos_x_cm,
                            y0_cm: e.pos_y_cm,
                            x1_cm: ag.goal_x_cm,
                            y1_cm: ag.goal_y_cm,
                        };
                        wp_out_len += 1;
                    }
                }
            }

            // Emit `radar_blips` (`Visual-only` under LowPower/Blackout, full Radar+Superweapon+TbmDrill+RadarSpoof when Normal)
            let is_enemy_tbm_drill = !is_own_or_ally
                && e.is_scaffold
                && (self.traits.trait_mask_for(e.prototype_hash_id) & TraitBits::TUNNEL_NETWORK)
                    != 0;
            let show_on_minimap =
                if is_own_or_ally || (e.is_superweapon && e.is_completed_structure()) {
                    true
                } else if viewer_power.radar_and_domes_online() {
                    is_visible_live || is_enemy_tbm_drill
                } else {
                    self.sensors.is_entity_visually_seen(v_slot, e.entity_id)
                };

            if show_on_minimap && blip_out_len < blip_cap {
                let tc = self
                    .terrain
                    .world_cm_to_clamped_tile(e.pos_x_cm, e.pos_y_cm);
                let relation = if e.owner_slot == NEUTRAL_OWNER_SLOT {
                    RadarBlipRelation::Neutral
                } else if e.owner_slot == v_slot {
                    RadarBlipRelation::SelfOwned
                } else if is_own_or_ally {
                    RadarBlipRelation::Ally
                } else {
                    RadarBlipRelation::Enemy
                };
                let btype = if is_enemy_tbm_drill {
                    RadarBlipType::TbmDrill
                } else if e.is_superweapon {
                    RadarBlipType::Superweapon
                } else if e.kind == EntityKind::Structure {
                    RadarBlipType::Structure
                } else if e.is_harvester {
                    RadarBlipType::Harvester
                } else if e.domain == NavDomain::Naval {
                    RadarBlipType::Naval
                } else if e.domain == NavDomain::Air {
                    if e.altitude_band == AltitudeBand::HighAlt {
                        RadarBlipType::AirHigh
                    } else {
                        RadarBlipType::AirLow
                    }
                } else if e.armor_class == ArmorClass::HeavyArmor {
                    RadarBlipType::Heavy
                } else {
                    RadarBlipType::Ground
                };
                let stealth_det = (self.sensors.entity_vis_flags(v_slot, e.entity_id)
                    & ENTITY_VIS_STEALTH_REVEALED)
                    != 0;
                out.radar_blips[blip_out_len as usize] =
                    pack_radar_blip_u32(tc.x, tc.y, e.owner_slot, btype, relation, stealth_det);
                blip_out_len += 1;
            }

            if !is_own_or_ally
                && viewer_power.radar_and_domes_online()
                && e.emp_disabled_ticks == 0
                && (self.traits.trait_mask_for(e.prototype_hash_id) & TraitBits::RADAR_SPOOF) != 0
            {
                let tc = self
                    .terrain
                    .world_cm_to_clamped_tile(e.pos_x_cm, e.pos_y_cm);
                let offsets: [(i32, i32); 3] = [(4, -3), (-5, 4), (6, 5)];
                let max_x = self.terrain.width().saturating_sub(1) as i32;
                let max_y = self.terrain.height().saturating_sub(1) as i32;
                let mut sp_i: u32 = 0;
                while sp_i < 3 && blip_out_len < blip_cap {
                    let sx = ((tc.x as i32) + offsets[sp_i as usize].0).clamp(0, max_x) as u16;
                    let sy = ((tc.y as i32) + offsets[sp_i as usize].1).clamp(0, max_y) as u16;
                    out.radar_blips[blip_out_len as usize] = pack_radar_blip_u32(
                        sx,
                        sy,
                        e.owner_slot,
                        RadarBlipType::RadarSpoof,
                        RadarBlipRelation::Enemy,
                        false,
                    );
                    blip_out_len += 1;
                    sp_i += 1;
                }
            }

            i += 1;
        }

        // Append `Frozen Ghosts` from `PerPlayerGhostMap` when the tile is NOT currently under live `SensorMask::VISUAL`!
        let ghosts = self.ghost_map.ghosts_for_player(v_slot);
        let g_len = ghosts.len() as u32;
        let mut g_i: u32 = 0;
        while g_i < g_len && ent_out_len < ent_cap {
            let g = &ghosts[g_i as usize];
            if g.active {
                let tc = self
                    .terrain
                    .world_cm_to_clamped_tile(g.pos_x_cm, g.pos_y_cm);
                if (self.sensors.tile_mask(v_slot, tc.x, tc.y) & SensorMask::VISUAL) == 0 {
                    // Skip if already emitted via live Radar
                    let mut already_emitted = false;
                    let mut check_i: u32 = 0;
                    while check_i < ent_out_len {
                        if out.entities[check_i as usize].entity_id == g.entity_id {
                            already_emitted = true;
                            break;
                        }
                        check_i += 1;
                    }
                    if !already_emitted {
                        out.entities[ent_out_len as usize] = RenderEntityPacked {
                            entity_id: g.entity_id,
                            archetype_bucket_id: g.archetype_id,
                            owner_slot: g.owner_slot,
                            flags: RenderEntityFlags::FROZEN_GHOST,
                            pos_x_cm: g.pos_x_cm,
                            pos_y_cm: g.pos_y_cm,
                            pos_z_cm: g.pos_z_cm,
                            hull_yaw_cdeg: 9_000,
                            turret_yaw_cdeg: 9_000,
                            pitch_cdeg: 0,
                            roll_cdeg: 0,
                            hp_ratio_bps: g.last_seen_hp_bps,
                            build_progress_bps: if g.was_scaffold { 1_500 } else { 10_000 },
                            squad_alive: 1,
                            veterancy_rank: 0,
                            anim_clip: 0,
                            anim_frame: 0,
                            custom_state: 0,
                            reserved: [0; 3],
                        };
                        ent_out_len += 1;
                    }
                }
            }
            g_i += 1;
        }
        out.visible_entity_count = ent_out_len;
        out.radar_blip_count = blip_out_len;
        out.waypoint_segment_count = wp_out_len;

        // 3. Populate viewer-filtered `projectiles` (`<= 384` — NEVER leak hidden fog artillery origin/flight!)
        let proj_cap = (out.projectiles.len() as u32).min(RENDER_PROJECTILE_CAPACITY);
        let mut proj_out_len: u32 = 0;
        let p_slots = self.ballistics.slots();
        let mut ps_i: u32 = 0;
        while ps_i < MAX_ACTIVE_PROJECTILES && proj_out_len < proj_cap {
            let p = &p_slots[ps_i as usize];
            if p.active {
                let own_or_ally_proj =
                    p.shooter_owner_slot == v_slot || p.shooter_team_id == viewer_team;
                let tc = self
                    .terrain
                    .world_cm_to_clamped_tile(p.pos_x_cm, p.pos_y_cm);
                let tile_seen = (self.sensors.tile_mask(v_slot, tc.x, tc.y)
                    & (SensorMask::VISUAL | SensorMask::RADAR | SensorMask::THERMAL))
                    != 0;
                if own_or_ally_proj || tile_seen {
                    let mut pflags: u8 = RenderProjectileFlags::NONE;
                    if (p.flags & ProjectileFlags::HIGH_ALT_ORDNANCE) != 0 {
                        pflags |= RenderProjectileFlags::HIGH_ALT_ORDNANCE;
                    }
                    if (p.flags & ProjectileFlags::INTERCEPTABLE_ORDNANCE) != 0 {
                        pflags |= RenderProjectileFlags::INTERCEPTABLE;
                    }
                    if p.archetype == ProjectileArchetype::BallisticArc {
                        pflags |= RenderProjectileFlags::BALLISTIC_ARC;
                    }
                    let hp_bps = if p.intercept_hp_max > 0 {
                        (((p.intercept_hp_current as i64) * 10_000) / (p.intercept_hp_max as i64))
                            .clamp(0, 10_000) as u16
                    } else {
                        10_000
                    };
                    let yaw_cdeg = atan2_cm(p.goal_y_cm - p.pos_y_cm, p.goal_x_cm - p.pos_x_cm);
                    out.projectiles[proj_out_len as usize] = RenderProjectilePacked {
                        projectile_id: p.projectile_uid,
                        weapon_archetype_id: (p.damage_type as u16) + 1,
                        owner_slot: p.shooter_owner_slot,
                        flags: pflags,
                        pos_x_cm: p.pos_x_cm,
                        pos_y_cm: p.pos_y_cm,
                        pos_z_cm: p.pos_z_cm,
                        yaw_cdeg,
                        pitch_cdeg: 0,
                        intercept_hp_ratio_bps: hp_bps,
                        reserved: 0,
                    };
                    proj_out_len += 1;
                }
            }
            ps_i += 1;
        }
        out.projectile_count = proj_out_len;

        // 4. Populate viewer-filtered `vfx_events` (`<= 512`) & `audio_events` (`<= 128`)
        let vfx_cap = (out.vfx_events.len() as u32).min(RENDER_VFX_EVENT_CAPACITY);
        let mut vfx_out_len: u32 = 0;
        let mut v_i: u32 = 0;
        while v_i < self.vfx_count_this_tick && vfx_out_len < vfx_cap {
            let ev = self.vfx_ring[v_i as usize];
            let tc = self.terrain.world_cm_to_clamped_tile(ev.x0_cm, ev.y0_cm);
            if ev.owner_slot == v_slot
                || (self.sensors.tile_mask(v_slot, tc.x, tc.y) & SensorMask::VISUAL) != 0
            {
                out.vfx_events[vfx_out_len as usize] = ev;
                vfx_out_len += 1;
            }
            v_i += 1;
        }
        out.vfx_event_count = vfx_out_len;

        let aud_cap = (out.audio_events.len() as u32).min(RENDER_AUDIO_EVENT_CAPACITY);
        let mut aud_out_len: u32 = 0;
        let mut a_i: u32 = 0;
        while a_i < self.audio_count_this_tick && aud_out_len < aud_cap {
            let ev = self.audio_ring[a_i as usize];
            let tc = self.terrain.world_cm_to_clamped_tile(ev.x_cm, ev.y_cm);
            if ev.priority == 255
                || (self.sensors.tile_mask(v_slot, tc.x, tc.y) & SensorMask::VISUAL) != 0
            {
                out.audio_events[aud_out_len as usize] = ev;
                aud_out_len += 1;
            }
            a_i += 1;
        }
        out.audio_event_count = aud_out_len;

        // 5. Populate viewer's own `production_queues` (`<= 32`) & `rally_points` (`<= 32`)
        let pq_cap = (out.production_queues.len() as u32).min(RENDER_PRODUCTION_QUEUE_CAPACITY);
        let rp_cap = (out.rally_points.len() as u32).min(RENDER_RALLY_POINT_CAPACITY);
        let mut pq_out_len: u32 = 0;
        let mut rp_out_len: u32 = 0;

        let ps = &self.economy.players[v_slot as usize];
        let mut line: u32 = 0;
        while line < 2 && pq_out_len < pq_cap {
            let sc = &ps.scaffolds[line as usize];
            if sc.active {
                let prog = (((sc.work_done_bps_ticks as u64) * 10_000)
                    / (sc.total_work_bps_ticks.max(1) as u64))
                    .min(10_000) as u16;
                let rem_ticks = sc
                    .total_work_bps_ticks
                    .saturating_sub(sc.work_done_bps_ticks)
                    .div_ceil(10_000)
                    .min(u16::MAX as u32) as u16;
                out.production_queues[pq_out_len as usize] = ProductionQueueSlot {
                    producer_entity_id: sc.entity_id,
                    prototype_hash_id: sc.prototype_hash_id,
                    category: line as u8, // 0=Base, 1=Defense
                    queued_count: 1,
                    is_paused: u8::from(sc.paused),
                    reserved: 0,
                    progress_bps: prog,
                    remaining_ticks: rem_ticks,
                };
                pq_out_len += 1;
            }
            line += 1;
        }

        let mut q_i: u32 = 0;
        while q_i < self.economy.producer_queue_count {
            let pq = &self.economy.producer_queues[q_i as usize];
            if pq.active && pq.owner_slot == v_slot {
                let cat_u8 = (pq.category as u8) + 2; // 2=Infantry, 3=Vehicle, 4=Air, 5=Naval
                if pq.queue_len > 0 && pq_out_len < pq_cap {
                    let head = &pq.items[0];
                    let prog = (((head.work_done_bps_ticks as u64) * 10_000)
                        / (head.total_work_bps_ticks.max(1) as u64))
                        .min(10_000) as u16;
                    let rem = pq.total_remaining_ticks().min(u16::MAX as u32) as u16;
                    out.production_queues[pq_out_len as usize] = ProductionQueueSlot {
                        producer_entity_id: pq.producer_entity_id,
                        prototype_hash_id: head.unit_proto_hash,
                        category: cat_u8,
                        queued_count: pq.queue_len,
                        is_paused: u8::from(pq.paused),
                        reserved: 0,
                        progress_bps: prog,
                        remaining_ticks: rem,
                    };
                    pq_out_len += 1;
                }
                if rp_out_len < rp_cap
                    && let Some(prod_ent) = self.entities.get(pq.producer_entity_id)
                {
                    let (tx, ty) = if pq.has_custom_rally {
                        (pq.custom_rally_x_cm, pq.custom_rally_y_cm)
                    } else {
                        self.resolve_player_rally_for_category(
                            v_slot,
                            pq.category,
                            prod_ent.pos_x_cm,
                            prod_ent.pos_y_cm + 500,
                        )
                    };
                    out.rally_points[rp_out_len as usize] = RenderRallyPoint {
                        producer_entity_id: pq.producer_entity_id,
                        category: cat_u8,
                        is_per_building_override: u8::from(pq.has_custom_rally),
                        reserved: 0,
                        origin_x_cm: prod_ent.pos_x_cm,
                        origin_y_cm: prod_ent.pos_y_cm,
                        target_x_cm: tx,
                        target_y_cm: ty,
                    };
                    rp_out_len += 1;
                }
            }
            q_i += 1;
        }
        out.production_queue_count = pq_out_len;
        out.rally_point_count = rp_out_len;

        // 6. Populate viewer/allied + global superweapon `tactical_pings` (`<= 16`)
        let ping_cap = (out.tactical_pings.len() as u32).min(RENDER_TACTICAL_PING_CAPACITY);
        let mut ping_out_len: u32 = 0;
        let mut tp_idx: u32 = 0;
        while tp_idx < 16 && ping_out_len < ping_cap {
            let tp = self.tactical_pings[tp_idx as usize];
            if tp.remaining_ticks > 0 {
                let same_team = (tp.owner_slot as u32) < MAX_PLAYERS
                    && self.economy.players[tp.owner_slot as usize].team_id == viewer_team;
                if tp.ping_type == 4 || tp.owner_slot == v_slot || same_team {
                    out.tactical_pings[ping_out_len as usize] = tp;
                    ping_out_len += 1;
                }
            }
            tp_idx += 1;
        }
        out.tactical_ping_count = ping_out_len;

        // 7. Populate `PlayerHudTelemetry` (`148B`) including match-wide `superweapons[8]` and FoW-gated `selected_entity`
        let mut sw_views = [SuperweaponTimerView::default(); 8];
        let mut active_sw_count: u8 = 0;
        let mut k: u32 = 0;
        while k < live_len && (active_sw_count as u32) < 8 {
            let e = &slice[k as usize];
            if e.hp_current > 0
                && e.is_superweapon
                && e.is_completed_structure()
                && (e.owner_slot as u32) < MAX_PLAYERS
            {
                let p_econ = &self.economy.players[e.owner_slot as usize];
                let sw_state: u8 = if p_econ.superweapon_ready {
                    3
                } else if p_econ.power_tier != PowerGridTier::Normal {
                    2
                } else {
                    1
                };
                sw_views[active_sw_count as usize] = SuperweaponTimerView {
                    owner_slot: e.owner_slot,
                    state: sw_state,
                    archetype_id: e.archetype_id,
                    remaining_ticks: p_econ.superweapon_countdown_ticks as u32,
                };
                active_sw_count += 1;
            }
            k += 1;
        }

        // Strict FoW gate on `selected_entity`: NEVER leak hidden enemy telemetry!
        let selected_entity = if let Some(sel) = inspected_visible_live {
            let t_spec = self
                .traits
                .find_spec(sel.prototype_hash_id)
                .unwrap_or_default();
            SelectedEntityTelemetry {
                entity_id: sel.entity_id,
                archetype_id: sel.archetype_id,
                owner_slot: sel.owner_slot,
                armor_class: sel.armor_class as u8,
                hp_current: sel.hp_current,
                hp_max: sel.hp_max_effective,
                weapon0_id: if sel.native_weapons[0].active {
                    (sel.native_weapons[0].damage_type as u16) + 1
                } else {
                    0
                },
                weapon1_id: if sel.native_weapons[1].active {
                    (sel.native_weapons[1].damage_type as u16) + 1
                } else {
                    0
                },
                veterancy_rank: sel.veterancy_rank as u8,
                squad_alive: sel.squad_alive,
                squad_max: sel.squad_max,
                ammo_current: sel.ammo_current,
                ammo_max: sel.ammo_max,
                cargo_used: sel.fireport_proxy.occupied_count,
                cargo_cap: sel.fireport_proxy.max_ports,
                stance: sel.stance as u8,
                ability_count: t_spec.ability_count,
                flags: sel.status_flags,
                ability_cooldown_ticks: sel.ability_cooldown_ticks,
                reserved: 0,
            }
        } else {
            SelectedEntityTelemetry::default()
        };

        out.hud = PlayerHudTelemetry {
            cash: ps.credits,
            power_produced: ps.power_produced,
            power_consumed: ps.power_consumed,
            power_state: ps.power_tier as u8,
            commander_xp_points: ps.commander_xp_points,
            active_doctrine_id: (ps.researched_doctrine_id & 0xFF) as u8,
            unlocked_powers_mask: (ps.unlocked_powers_mask & 0x3F) as u8,
            xp_progress_pts: ps.commander_xp_credits_progress.max(0) as u32,
            entity_count: own_entity_count,
            entity_cap: PLAYER_ENTITY_CAP_DEFAULT,
            power_cooldown_ticks: self.power_cooldown_ticks[v_slot as usize],
            superweapon_remaining_ticks: ps.superweapon_countdown_ticks as u32,
            active_superweapon_count: active_sw_count,
            match_outcome: self.economy.match_outcome_by_slot[v_slot as usize] as u8,
            match_end_reason: self.economy.match_end_reason as u8,
            reserved: 0,
            anti_hide_reveal_ticks: ps.zero_structures_ticks,
            stalemate_warning_ticks: self.economy.stalemate.stalemate_warning_ticks,
            superweapons: sw_views,
            selected_entity,
        };
        out.scenario_hud = self.scenario_hud;
    }

    fn compute_hashes(&self) -> SplitSubHashes {
        let mut h = SplitSubHasher::new(self.tick);

        let slice = self.entities.as_slice();
        let len = slice.len() as u32;
        h.entities.write_u32_le(len);
        let mut i: u32 = 0;
        while i < len {
            slice[i as usize].hash_into(&mut h.entities);
            i += 1;
        }
        self.rvo.hash_into(&mut h.entities);

        self.economy.hash_into(&mut h.economy);
        self.traits.hash_into(&mut h.economy);
        let mut pl: u32 = 0;
        while pl < MAX_PLAYERS {
            let mut pw: u32 = 0;
            while pw < 6 {
                h.economy
                    .write_u16_le(self.power_cooldown_ticks[pl as usize][pw as usize]);
                pw += 1;
            }
            pl += 1;
        }
        self.ai.hash_into(&mut h.economy);
        self.scenario.hash_into(&mut h.economy);

        self.ballistics.hash_into(&mut h.projectiles);
        self.airfields.hash_into(&mut h.projectiles);

        self.sensors.hash_into(&mut h.sensors);
        self.ghost_map.hash_into(&mut h.sensors);

        h.prng.update(&self.prng.to_le_bytes());
        self.terrain.hash_into(&mut h.terrain);

        h.finish()
    }

    fn write_lz4_snapshot(&self, dst: &mut [u8]) -> u32 {
        let total_cap = dst.len() as u32;
        if total_cap <= LZ4_SNAPSHOT_HEADER_BYTES + 2_048 {
            return 0;
        }
        let mid = total_cap / 2;
        let split_len = dst[0..mid as usize].len();
        let (raw_scratch, comp_scratch) = dst.split_at_mut(split_len);
        let Ok(raw_len) = self.write_uncompressed_state(raw_scratch) else {
            return 0;
        };
        let world_hash = self.compute_hashes().world;
        let end_pos = raw_len.saturating_add(8);
        if end_pos > (raw_scratch.len() as u32) {
            return 0;
        }
        raw_scratch[raw_len as usize..end_pos as usize].copy_from_slice(&world_hash.to_le_bytes());
        let raw_payload = &raw_scratch[0..end_pos as usize];
        let Ok(packed_len) = pack_lz4_snapshot_into(self.tick, 0, raw_payload, comp_scratch) else {
            return 0;
        };
        if packed_len > (raw_scratch.len() as u32) {
            return 0;
        }
        raw_scratch[0..packed_len as usize].copy_from_slice(&comp_scratch[0..packed_len as usize]);
        packed_len
    }

    fn read_lz4_snapshot(&mut self, src: &[u8]) -> bool {
        let Ok(hdr) = unpack_lz4_snapshot_into(src, &mut self.snapshot_raw_scratch) else {
            return false;
        };
        let raw_len = hdr.uncompressed_len;
        if raw_len < 12 {
            return false;
        }
        let mut r = SnapshotReader::new(&self.snapshot_raw_scratch[0..raw_len as usize]);
        let Ok(loaded_tick) = r.read_u32_le() else {
            return false;
        };
        if loaded_tick != hdr.tick {
            return false;
        }
        let Ok(prng_raw) = r.read_exact(32) else {
            return false;
        };
        let mut prng_arr = [0_u8; 32];
        prng_arr.copy_from_slice(prng_raw);
        let Some(loaded_prng) = Xoshiro256StarStar::from_le_bytes(&prng_arr) else {
            return false;
        };
        if self.terrain.read_snapshot(&mut r).is_err() {
            return false;
        }
        if self.rvo.read_snapshot(&mut r).is_err() {
            return false;
        }
        if self.entities.read_snapshot(&mut r).is_err() {
            return false;
        }
        if self.economy.read_snapshot(&mut r).is_err() {
            return false;
        }
        if self.sensors.read_from_snapshot(&mut r).is_err() {
            return false;
        }
        if self.ghost_map.read_from_snapshot(&mut r).is_err() {
            return false;
        }
        if self.ballistics.read_from_snapshot(&mut r).is_err() {
            return false;
        }
        if self.airfields.read_from_snapshot(&mut r).is_err() {
            return false;
        }
        if self.traits.read_from_snapshot(&mut r).is_err() {
            return false;
        }

        let mut p: u32 = 0;
        while p < 16 {
            let Ok(pt) = r.read_u8() else { return false };
            let Ok(os) = r.read_u8() else { return false };
            let Ok(rt) = r.read_u16_le() else {
                return false;
            };
            let Ok(x) = r.read_i32_le() else { return false };
            let Ok(y) = r.read_i32_le() else { return false };
            self.tactical_pings[p as usize] = TacticalPingEvent {
                ping_type: pt,
                owner_slot: os,
                remaining_ticks: rt,
                x_cm: x,
                y_cm: y,
            };
            p += 1;
        }
        let mut pl: u32 = 0;
        while pl < MAX_PLAYERS {
            let mut pw: u32 = 0;
            while pw < 6 {
                let Ok(cd) = r.read_u16_le() else {
                    return false;
                };
                self.power_cooldown_ticks[pl as usize][pw as usize] = cd;
                pw += 1;
            }
            pl += 1;
        }
        if self.ai.read_from_snapshot(&mut r).is_err() {
            return false;
        }
        if self.scenario.read_snapshot(&mut r).is_err() {
            return false;
        }
        let Ok(expected_world_hash) = r.read_u64_le() else {
            return false;
        };
        if r.remaining() != 0 {
            return false;
        }

        self.tick = loaded_tick;
        self.prng = loaded_prng;
        self.vfx_count_this_tick = 0;
        self.audio_count_this_tick = 0;
        self.flow_cache.clear_all_cached_fields();
        self.hpa.invalidate_all_chunks();
        self.scenario.sync_to_hud(&mut self.scenario_hud);
        self.compute_hashes().world == expected_world_hash
    }
}
