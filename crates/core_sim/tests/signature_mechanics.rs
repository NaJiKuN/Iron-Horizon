#[path = "common/counting_alloc.rs"]
mod counting_alloc;

use std::collections::BTreeSet;
use std::path::PathBuf;

use counting_alloc::CountingAllocator;

use core_sim::data::pure_int_json::{PureIntJsonValue, parse_pure_int_json};
use core_sim::serialization::render_state_view::RadarBlipType;
use core_sim::world::economy_production::{
    EconomyCommandError, TunnelPlacementError, validate_hfs_tunnel_bore_placement,
};
use core_sim::{
    AiDifficulty, AiPlayerConfig, AircraftFlightState, BalanceMatrix, CommandHeader, CommandOpcode,
    EntityStatusFlags, FactionRegistry, INVALID_ENTITY_ID, LockstepCommandView, NavDomain,
    RenderFrameArena, SimWorld, SimulationWorld, SocketTables, TileCoord, TileCoverKind,
    TilePacked4B, UnitStance, WeaponDamageType, prototype_hash_id_from_str, unpack_radar_blip_u32,
};

#[global_allocator]
static SIG_ALLOC_GATE: CountingAllocator = CountingAllocator::new();

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn load_canonical_sockets() -> SocketTables {
    SocketTables::from_json_str(include_str!("../../../data/sockets_m02_tables.json"))
        .expect("canonical sockets_m02_tables.json must parse")
}

fn canonical_signature_factions_json() -> &'static str {
    r#"{
  "schema_version": 4,
  "factions": [
    {
      "faction_id": "atc",
      "display_name": "Alliance Tactical Command",
      "doctrines": [
        { "id": "Optic_Overdrive", "cost_credits": 1200, "research_ticks": 40, "effect_tags": ["HelionRange1500Bps", "HelionDps1000Bps", "BeamCascadePlus1"] },
        { "id": "Drone_Mesh_Link", "cost_credits": 1200, "research_ticks": 40, "effect_tags": ["DroneHp2000Bps", "DroneSight2Tiles"] },
        { "id": "Rapid_Airlift", "cost_credits": 1200, "research_ticks": 40, "effect_tags": ["AirborneDropCooldownMinus2000Bps"] }
      ],
      "sub_commanders": [],
      "structures": [
        {
          "id": "atc_command_hq",
          "build_line": "BaseAndTech",
          "footprint_tiles": [3, 3],
          "armor_class": "Structure_Reinforced",
          "max_hp": 3500,
          "cost_credits": 0,
          "build_ticks": 1,
          "power_output": 5,
          "power_draw": 0,
          "sight_radius_cm": 3000,
          "stealth_detect_radius_cm": 1500,
          "is_hq": true,
          "traits": ["McrDeploy"],
          "weapons": []
        },
        {
          "id": "atc_fusion_plant",
          "build_line": "BaseAndTech",
          "footprint_tiles": [2, 2],
          "armor_class": "Structure_Light",
          "max_hp": 900,
          "cost_credits": 500,
          "build_ticks": 20,
          "power_output": 20,
          "power_draw": 0,
          "sight_radius_cm": 1800,
          "stealth_detect_radius_cm": 0,
          "traits": [],
          "weapons": []
        },
        {
          "id": "atc_war_factory",
          "build_line": "BaseAndTech",
          "footprint_tiles": [3, 2],
          "armor_class": "Structure_Reinforced",
          "max_hp": 2200,
          "cost_credits": 1500,
          "build_ticks": 40,
          "power_output": 0,
          "power_draw": 3,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 0,
          "is_war_factory": true,
          "traits": [],
          "weapons": []
        },
        {
          "id": "atc_strategy_center",
          "build_line": "BaseAndTech",
          "footprint_tiles": [2, 2],
          "armor_class": "Structure_Reinforced",
          "max_hp": 1800,
          "cost_credits": 1800,
          "build_ticks": 40,
          "power_output": 0,
          "power_draw": 4,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 1800,
          "is_tech_center": true,
          "traits": [],
          "weapons": []
        },
        {
          "id": "atc_radar_uplink",
          "build_line": "BaseAndTech",
          "footprint_tiles": [2, 2],
          "armor_class": "Structure_Light",
          "max_hp": 1100,
          "cost_credits": 1000,
          "build_ticks": 30,
          "power_output": 0,
          "power_draw": 4,
          "sight_radius_cm": 3000,
          "stealth_detect_radius_cm": 2400,
          "is_radar": true,
          "traits": [],
          "weapons": []
        },
        {
          "id": "atc_tactical_dome",
          "build_line": "DefensesAndStrategic",
          "footprint_tiles": [2, 2],
          "armor_class": "Structure_Reinforced",
          "max_hp": 2000,
          "cost_credits": 2000,
          "build_ticks": 40,
          "power_output": 0,
          "power_draw": 4,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 0,
          "is_tactical_dome": true,
          "traits": [],
          "weapons": []
        },
        {
          "id": "atc_solaris_lance",
          "build_line": "DefensesAndStrategic",
          "footprint_tiles": [3, 3],
          "armor_class": "Structure_Reinforced",
          "max_hp": 3200,
          "cost_credits": 4500,
          "build_ticks": 100,
          "power_output": 0,
          "power_draw": 8,
          "sight_radius_cm": 3000,
          "stealth_detect_radius_cm": 0,
          "is_superweapon": true,
          "traits": ["SweepingBeam"],
          "weapons": []
        },
        {
          "id": "atc_laser_ciws_turret",
          "build_line": "DefensesAndStrategic",
          "footprint_tiles": [1, 1],
          "armor_class": "Structure_Light",
          "max_hp": 650,
          "cost_credits": 600,
          "build_ticks": 20,
          "power_output": 0,
          "power_draw": 2,
          "sight_radius_cm": 2700,
          "stealth_detect_radius_cm": 0,
          "is_energy_defense": true,
          "traits": ["InterceptOrdnance"],
          "weapons": [
            {
              "damage_type": "AutoCannon_CIWS",
              "damage_hp": 45,
              "cooldown_ticks": 4,
              "range_cm": 2700,
              "splash_radius_cm": 0,
              "can_target_ground": true,
              "can_target_low_alt": true,
              "can_target_high_alt": false,
              "is_ciws": true,
              "clears_cover": false,
              "emp_pulse_disable_ticks": 0
            }
          ]
        }
      ],
      "units": [
        {
          "id": "atc_sentinel_squad",
          "production_category": "Infantry",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Infantry_Unarmored",
          "max_hp": 220,
          "cost_credits": 250,
          "build_ticks": 20,
          "speed_cm_per_sec": 420,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 0,
          "squad_max": 4,
          "rvo_mass": 1,
          "clearance_tier": 1,
          "produced_by": ["atc_command_hq"],
          "traits": [],
          "weapons": [
            { "damage_type": "SmallArms_MG", "damage_hp": 24, "cooldown_ticks": 10, "range_cm": 1800, "splash_radius_cm": 0, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": false, "emp_pulse_disable_ticks": 0 }
          ]
        },
        {
          "id": "atc_cmdr_solis",
          "production_category": "Infantry",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Infantry_Unarmored",
          "max_hp": 520,
          "cost_credits": 1800,
          "build_ticks": 60,
          "speed_cm_per_sec": 480,
          "sight_radius_cm": 3000,
          "stealth_detect_radius_cm": 2400,
          "squad_max": 1,
          "rvo_mass": 1,
          "clearance_tier": 1,
          "is_commando": true,
          "produced_by": ["atc_command_hq"],
          "traits": ["OrbitalLaserDesignator", "TargetMark"],
          "weapons": [
            { "damage_type": "Helion_Arc_Energy", "damage_hp": 45, "cooldown_ticks": 10, "range_cm": 2100, "splash_radius_cm": 0, "can_target_ground": true, "can_target_low_alt": true, "can_target_high_alt": false, "is_ciws": false, "clears_cover": false, "emp_pulse_disable_ticks": 0 }
          ]
        },
        {
          "id": "atc_helion_beam_tank",
          "production_category": "Vehicles",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Light_Vehicle_Drone",
          "max_hp": 460,
          "cost_credits": 850,
          "build_ticks": 40,
          "speed_cm_per_sec": 600,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 0,
          "squad_max": 1,
          "rvo_mass": 2,
          "clearance_tier": 1,
          "produced_by": ["atc_war_factory"],
          "traits": ["BeamCascade:2,5000"],
          "weapons": [
            { "damage_type": "Helion_Arc_Energy", "damage_hp": 120, "cooldown_ticks": 20, "range_cm": 2400, "splash_radius_cm": 0, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": false, "emp_pulse_disable_ticks": 0 }
          ]
        },
        {
          "id": "atc_vanguard_prism_mbt",
          "production_category": "Vehicles",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Heavy_Armor",
          "max_hp": 720,
          "cost_credits": 1150,
          "build_ticks": 50,
          "speed_cm_per_sec": 540,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 0,
          "squad_max": 1,
          "rvo_mass": 3,
          "clearance_tier": 1,
          "produced_by": ["atc_war_factory"],
          "traits": ["BeamCascade:2,5000"],
          "weapons": [
            { "damage_type": "Helion_Arc_Energy", "damage_hp": 160, "cooldown_ticks": 25, "range_cm": 2400, "splash_radius_cm": 0, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": false, "emp_pulse_disable_ticks": 0 }
          ]
        },
        {
          "id": "atc_helios_citadel_tank",
          "production_category": "Vehicles",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Heavy_Armor",
          "max_hp": 1100,
          "cost_credits": 1800,
          "build_ticks": 80,
          "speed_cm_per_sec": 420,
          "sight_radius_cm": 2700,
          "stealth_detect_radius_cm": 0,
          "squad_max": 1,
          "rvo_mass": 4,
          "clearance_tier": 2,
          "produced_by": ["atc_war_factory"],
          "traits": ["BeamCascade:3,5000"],
          "weapons": [
            { "damage_type": "Helion_Arc_Energy", "damage_hp": 220, "cooldown_ticks": 30, "range_cm": 2700, "splash_radius_cm": 0, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": false, "emp_pulse_disable_ticks": 0 }
          ]
        },
        {
          "id": "atc_warden_shield_ifv",
          "production_category": "Vehicles",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Light_Vehicle_Drone",
          "max_hp": 520,
          "max_shield": 150,
          "cost_credits": 900,
          "build_ticks": 40,
          "speed_cm_per_sec": 660,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 0,
          "squad_max": 1,
          "rvo_mass": 2,
          "clearance_tier": 1,
          "produced_by": ["atc_war_factory"],
          "traits": ["ShieldAura"],
          "weapons": []
        },
        {
          "id": "atc_pegasus_drone_carrier",
          "production_category": "Vehicles",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Light_Vehicle_Drone",
          "max_hp": 600,
          "cost_credits": 1100,
          "build_ticks": 50,
          "speed_cm_per_sec": 540,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 2400,
          "squad_max": 1,
          "rvo_mass": 2,
          "clearance_tier": 1,
          "produced_by": ["atc_war_factory"],
          "traits": ["DroneBaySpawner:2,200"],
          "weapons": []
        },
        {
          "id": "atc_shadow_uav",
          "production_category": "Air",
          "domain": "Air",
          "altitude_band": "LowAlt",
          "armor_class": "Light_Vehicle_Drone",
          "max_hp": 200,
          "cost_credits": 500,
          "build_ticks": 30,
          "speed_cm_per_sec": 1200,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 2400,
          "squad_max": 1,
          "rvo_mass": 1,
          "clearance_tier": 1,
          "produced_by": ["atc_war_factory"],
          "traits": [],
          "weapons": []
        }
      ]
    },
    {
      "faction_id": "vid",
      "display_name": "Vanguard Iron Directorate",
      "doctrines": [
        { "id": "Grid_Overclock", "cost_credits": 1200, "research_ticks": 40, "effect_tags": ["ChainJumpPlus1", "OverchargeDoubleBonus"] },
        { "id": "Reactive_Glacis", "cost_credits": 1200, "research_ticks": 40, "effect_tags": ["HeavyArmorFrontalMinus1500Bps"] },
        { "id": "Siege_Calibration", "cost_credits": 1200, "research_ticks": 40, "effect_tags": ["ArtillerySplash1500Bps", "ArtilleryRange1000Bps"] }
      ],
      "sub_commanders": [],
      "structures": [
        {
          "id": "vid_command_hq",
          "build_line": "BaseAndTech",
          "footprint_tiles": [3, 3],
          "armor_class": "Structure_Reinforced",
          "max_hp": 3500,
          "cost_credits": 0,
          "build_ticks": 1,
          "power_output": 5,
          "power_draw": 0,
          "sight_radius_cm": 3000,
          "stealth_detect_radius_cm": 1500,
          "is_hq": true,
          "traits": ["McrDeploy"],
          "weapons": []
        },
        {
          "id": "vid_reactor_core",
          "build_line": "BaseAndTech",
          "footprint_tiles": [2, 2],
          "armor_class": "Structure_Light",
          "max_hp": 950,
          "cost_credits": 500,
          "build_ticks": 20,
          "power_output": 20,
          "power_draw": 0,
          "sight_radius_cm": 1800,
          "stealth_detect_radius_cm": 0,
          "traits": [],
          "weapons": []
        },
        {
          "id": "vid_war_foundry",
          "build_line": "BaseAndTech",
          "footprint_tiles": [3, 2],
          "armor_class": "Structure_Reinforced",
          "max_hp": 2300,
          "cost_credits": 1500,
          "build_ticks": 40,
          "power_output": 0,
          "power_draw": 3,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 0,
          "is_war_factory": true,
          "traits": [],
          "weapons": []
        },
        {
          "id": "vid_command_citadel",
          "build_line": "BaseAndTech",
          "footprint_tiles": [2, 2],
          "armor_class": "Structure_Reinforced",
          "max_hp": 1900,
          "cost_credits": 1800,
          "build_ticks": 40,
          "power_output": 0,
          "power_draw": 4,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 0,
          "is_tech_center": true,
          "traits": [],
          "weapons": []
        },
        {
          "id": "vid_tremor_siege_salvo",
          "build_line": "DefensesAndStrategic",
          "footprint_tiles": [3, 3],
          "armor_class": "Structure_Reinforced",
          "max_hp": 3200,
          "cost_credits": 4500,
          "build_ticks": 100,
          "power_output": 0,
          "power_draw": 8,
          "sight_radius_cm": 3000,
          "stealth_detect_radius_cm": 0,
          "is_superweapon": true,
          "traits": ["StaggeredSalvo"],
          "weapons": []
        },
        {
          "id": "vid_flak_ciws_bunker",
          "build_line": "DefensesAndStrategic",
          "footprint_tiles": [1, 1],
          "armor_class": "Structure_Light",
          "max_hp": 700,
          "cost_credits": 600,
          "build_ticks": 20,
          "power_output": 0,
          "power_draw": 2,
          "sight_radius_cm": 2700,
          "stealth_detect_radius_cm": 0,
          "traits": ["InterceptOrdnance"],
          "weapons": [
            {
              "damage_type": "AutoCannon_CIWS",
              "damage_hp": 50,
              "cooldown_ticks": 3,
              "range_cm": 3000,
              "splash_radius_cm": 0,
              "can_target_ground": true,
              "can_target_low_alt": true,
              "can_target_high_alt": false,
              "is_ciws": true,
              "clears_cover": false,
              "emp_pulse_disable_ticks": 0
            }
          ]
        }
      ],
      "units": [
        {
          "id": "vid_shock_guards",
          "production_category": "Infantry",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Infantry_Unarmored",
          "max_hp": 260,
          "cost_credits": 250,
          "build_ticks": 20,
          "speed_cm_per_sec": 390,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 0,
          "squad_max": 4,
          "rvo_mass": 1,
          "clearance_tier": 1,
          "produced_by": ["vid_command_hq"],
          "traits": [],
          "weapons": [
            { "damage_type": "SmallArms_MG", "damage_hp": 25, "cooldown_ticks": 10, "range_cm": 1800, "splash_radius_cm": 0, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": false, "emp_pulse_disable_ticks": 0 }
          ]
        },
        {
          "id": "vid_marshal_volkov",
          "production_category": "Infantry",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Infantry_Unarmored",
          "max_hp": 600,
          "cost_credits": 1800,
          "build_ticks": 60,
          "speed_cm_per_sec": 450,
          "sight_radius_cm": 2700,
          "stealth_detect_radius_cm": 2400,
          "squad_max": 1,
          "rvo_mass": 1,
          "clearance_tier": 1,
          "is_commando": true,
          "produced_by": ["vid_command_hq"],
          "traits": ["IronBastionStim"],
          "weapons": [
            { "damage_type": "SmallArms_MG", "damage_hp": 50, "cooldown_ticks": 10, "range_cm": 1800, "splash_radius_cm": 0, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": false, "emp_pulse_disable_ticks": 0 }
          ]
        },
        {
          "id": "vid_magnetar_arc_colossus",
          "production_category": "Vehicles",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Heavy_Armor",
          "max_hp": 1150,
          "cost_credits": 1800,
          "build_ticks": 80,
          "speed_cm_per_sec": 420,
          "sight_radius_cm": 2700,
          "stealth_detect_radius_cm": 0,
          "squad_max": 1,
          "rvo_mass": 4,
          "clearance_tier": 2,
          "produced_by": ["vid_war_foundry"],
          "traits": ["ChainJump:3,7500", "EmpShockwave:60"],
          "weapons": [
            { "damage_type": "Helion_Arc_Energy", "damage_hp": 200, "cooldown_ticks": 25, "range_cm": 2400, "splash_radius_cm": 0, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": false, "emp_pulse_disable_ticks": 0 }
          ]
        },
        {
          "id": "vid_wolfhound_emp_rover",
          "production_category": "Vehicles",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Light_Vehicle_Drone",
          "max_hp": 380,
          "cost_credits": 750,
          "build_ticks": 30,
          "speed_cm_per_sec": 780,
          "sight_radius_cm": 2700,
          "stealth_detect_radius_cm": 2400,
          "squad_max": 1,
          "rvo_mass": 2,
          "clearance_tier": 1,
          "produced_by": ["vid_war_foundry"],
          "traits": ["ChainJump:1,7500", "EmpPulse:50"],
          "weapons": [
            { "damage_type": "Helion_Arc_Energy", "damage_hp": 80, "cooldown_ticks": 25, "range_cm": 2100, "splash_radius_cm": 0, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": false, "emp_pulse_disable_ticks": 50 }
          ]
        },
        {
          "id": "vid_ursus_era_mbt",
          "production_category": "Vehicles",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Heavy_Armor",
          "max_hp": 760,
          "cost_credits": 950,
          "build_ticks": 45,
          "speed_cm_per_sec": 540,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 0,
          "squad_max": 1,
          "rvo_mass": 3,
          "clearance_tier": 1,
          "produced_by": ["vid_war_foundry"],
          "traits": ["ReactivePlating:100"],
          "weapons": [
            { "damage_type": "AT_Kinetic_AP", "damage_hp": 180, "cooldown_ticks": 30, "range_cm": 2100, "splash_radius_cm": 0, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": false, "emp_pulse_disable_ticks": 0 }
          ]
        },
        {
          "id": "vid_inferno_thermo_mlrs",
          "production_category": "Vehicles",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Light_Vehicle_Drone",
          "max_hp": 420,
          "cost_credits": 1100,
          "build_ticks": 45,
          "speed_cm_per_sec": 540,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 0,
          "squad_max": 1,
          "rvo_mass": 2,
          "clearance_tier": 1,
          "produced_by": ["vid_war_foundry"],
          "traits": ["HazmatZone:180"],
          "weapons": [
            { "damage_type": "Thermobaric_Hazmat", "damage_hp": 140, "cooldown_ticks": 40, "range_cm": 3000, "splash_radius_cm": 450, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": true, "emp_pulse_disable_ticks": 0 }
          ]
        },
        {
          "id": "vid_volcano_siege_howitzer",
          "production_category": "Vehicles",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Light_Vehicle_Drone",
          "max_hp": 480,
          "cost_credits": 1350,
          "build_ticks": 50,
          "speed_cm_per_sec": 420,
          "sight_radius_cm": 2700,
          "stealth_detect_radius_cm": 0,
          "squad_max": 1,
          "rvo_mass": 3,
          "clearance_tier": 1,
          "produced_by": ["vid_war_foundry"],
          "traits": ["HazmatZone:200"],
          "weapons": [
            { "damage_type": "Artillery_HE_Siege", "damage_hp": 220, "cooldown_ticks": 50, "range_cm": 3600, "splash_radius_cm": 500, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": true, "emp_pulse_disable_ticks": 0 }
          ]
        },
        {
          "id": "vid_korsar_air_cruiser",
          "production_category": "Air",
          "domain": "Air",
          "altitude_band": "LowAlt",
          "armor_class": "Aircraft_Light_Air",
          "max_hp": 1200,
          "cost_credits": 2200,
          "build_ticks": 75,
          "speed_cm_per_sec": 540,
          "sight_radius_cm": 3000,
          "stealth_detect_radius_cm": 0,
          "squad_max": 1,
          "rvo_mass": 4,
          "clearance_tier": 1,
          "produced_by": ["vid_war_foundry"],
          "traits": [],
          "weapons": [
            { "damage_type": "Artillery_HE_Siege", "damage_hp": 180, "cooldown_ticks": 30, "range_cm": 2400, "splash_radius_cm": 350, "can_target_ground": true, "can_target_low_alt": true, "can_target_high_alt": false, "is_ciws": false, "clears_cover": true, "emp_pulse_disable_ticks": 0 }
          ]
        }
      ]
    },
    {
      "faction_id": "hfs",
      "display_name": "Horizon Free Syndicate",
      "doctrines": [
        { "id": "Subterranean_Logistics", "cost_credits": 1200, "research_ticks": 40, "effect_tags": ["TunnelCap16", "TunnelExitThrottle8"] },
        { "id": "Scrap_Metallurgy", "cost_credits": 1200, "research_ticks": 40, "effect_tags": ["SalvageMax2", "SalvageCredits2500Bps"] },
        { "id": "Ghost_Frequency", "cost_credits": 1200, "research_ticks": 40, "effect_tags": ["StealthReveal40Ticks"] }
      ],
      "sub_commanders": [],
      "structures": [
        {
          "id": "hfs_command_hq",
          "build_line": "BaseAndTech",
          "footprint_tiles": [3, 3],
          "armor_class": "Structure_Reinforced",
          "max_hp": 3500,
          "cost_credits": 0,
          "build_ticks": 1,
          "power_output": 5,
          "power_draw": 0,
          "sight_radius_cm": 3000,
          "stealth_detect_radius_cm": 1500,
          "is_hq": true,
          "traits": ["McrDeploy"],
          "weapons": []
        },
        {
          "id": "hfs_generator",
          "build_line": "BaseAndTech",
          "footprint_tiles": [2, 2],
          "armor_class": "Structure_Light",
          "max_hp": 850,
          "cost_credits": 450,
          "build_ticks": 20,
          "power_output": 20,
          "power_draw": 0,
          "sight_radius_cm": 1800,
          "stealth_detect_radius_cm": 0,
          "traits": [],
          "weapons": []
        },
        {
          "id": "hfs_arms_dealer",
          "build_line": "BaseAndTech",
          "footprint_tiles": [3, 2],
          "armor_class": "Structure_Reinforced",
          "max_hp": 2100,
          "cost_credits": 1400,
          "build_ticks": 40,
          "power_output": 0,
          "power_draw": 2,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 0,
          "is_war_factory": true,
          "traits": [],
          "weapons": []
        },
        {
          "id": "hfs_black_market",
          "build_line": "BaseAndTech",
          "footprint_tiles": [2, 2],
          "armor_class": "Structure_Reinforced",
          "max_hp": 1700,
          "cost_credits": 1700,
          "build_ticks": 40,
          "power_output": 0,
          "power_draw": 3,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 2400,
          "is_tech_center": true,
          "traits": [],
          "weapons": []
        },
        {
          "id": "hfs_tbm_tunnel_hub",
          "build_line": "DefensesAndStrategic",
          "footprint_tiles": [2, 2],
          "armor_class": "Structure_Reinforced",
          "max_hp": 1400,
          "cost_credits": 800,
          "build_ticks": 280,
          "power_output": 0,
          "power_draw": 0,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 0,
          "traits": ["TunnelNetwork"],
          "weapons": []
        },
        {
          "id": "hfs_eclipse_swarm",
          "build_line": "DefensesAndStrategic",
          "footprint_tiles": [3, 3],
          "armor_class": "Structure_Reinforced",
          "max_hp": 3200,
          "cost_credits": 4500,
          "build_ticks": 100,
          "power_output": 0,
          "power_draw": 6,
          "sight_radius_cm": 3000,
          "stealth_detect_radius_cm": 0,
          "is_superweapon": true,
          "traits": ["SpawnLoiterers"],
          "weapons": []
        }
      ],
      "units": [
        {
          "id": "hfs_raider_cell",
          "production_category": "Infantry",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Infantry_Unarmored",
          "max_hp": 220,
          "cost_credits": 220,
          "build_ticks": 20,
          "speed_cm_per_sec": 450,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 0,
          "squad_max": 4,
          "rvo_mass": 1,
          "clearance_tier": 1,
          "produced_by": ["hfs_command_hq"],
          "traits": [],
          "weapons": [
            { "damage_type": "SmallArms_MG", "damage_hp": 22, "cooldown_ticks": 10, "range_cm": 1800, "splash_radius_cm": 0, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": false, "emp_pulse_disable_ticks": 0 }
          ]
        },
        {
          "id": "hfs_zero_trace",
          "production_category": "Infantry",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Infantry_Unarmored",
          "max_hp": 460,
          "cost_credits": 1800,
          "build_ticks": 60,
          "speed_cm_per_sec": 540,
          "sight_radius_cm": 3000,
          "stealth_detect_radius_cm": 2400,
          "squad_max": 1,
          "rvo_mass": 1,
          "clearance_tier": 1,
          "is_commando": true,
          "produced_by": ["hfs_command_hq"],
          "traits": ["PhaseCloakSabotage", "CloakStationary"],
          "weapons": [
            { "damage_type": "SmallArms_MG", "damage_hp": 60, "cooldown_ticks": 10, "range_cm": 1800, "splash_radius_cm": 0, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": false, "emp_pulse_disable_ticks": 0 }
          ]
        },
        {
          "id": "hfs_marauder_scrap_mbt",
          "production_category": "Vehicles",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Heavy_Armor",
          "max_hp": 650,
          "cost_credits": 850,
          "build_ticks": 40,
          "speed_cm_per_sec": 570,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 0,
          "squad_max": 1,
          "rvo_mass": 3,
          "clearance_tier": 1,
          "produced_by": ["hfs_arms_dealer"],
          "traits": ["Salvage"],
          "weapons": [
            { "damage_type": "AT_Kinetic_AP", "damage_hp": 160, "cooldown_ticks": 25, "range_cm": 2100, "splash_radius_cm": 0, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": false, "emp_pulse_disable_ticks": 0 }
          ]
        },
        {
          "id": "hfs_breacher_rover",
          "production_category": "Vehicles",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Light_Vehicle_Drone",
          "max_hp": 220,
          "cost_credits": 450,
          "build_ticks": 20,
          "speed_cm_per_sec": 900,
          "sight_radius_cm": 1800,
          "stealth_detect_radius_cm": 0,
          "squad_max": 1,
          "rvo_mass": 1,
          "clearance_tier": 1,
          "produced_by": ["hfs_arms_dealer"],
          "traits": ["SelfDetonate"],
          "weapons": []
        },
        {
          "id": "hfs_hazmat_breacher_rover",
          "production_category": "Vehicles",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Light_Vehicle_Drone",
          "max_hp": 240,
          "cost_credits": 550,
          "build_ticks": 22,
          "speed_cm_per_sec": 840,
          "sight_radius_cm": 1800,
          "stealth_detect_radius_cm": 0,
          "squad_max": 1,
          "rvo_mass": 1,
          "clearance_tier": 1,
          "produced_by": ["hfs_arms_dealer"],
          "traits": ["SelfDetonate", "HazmatZone:180"],
          "weapons": []
        },
        {
          "id": "hfs_hyena_ambush_tank",
          "production_category": "Vehicles",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Heavy_Armor",
          "max_hp": 580,
          "cost_credits": 1100,
          "build_ticks": 45,
          "speed_cm_per_sec": 600,
          "sight_radius_cm": 2400,
          "stealth_detect_radius_cm": 0,
          "squad_max": 1,
          "rvo_mass": 2,
          "clearance_tier": 1,
          "produced_by": ["hfs_arms_dealer"],
          "traits": ["CloakChameleon", "AmbushFirstStrike"],
          "weapons": [
            { "damage_type": "AT_Kinetic_AP", "damage_hp": 150, "cooldown_ticks": 30, "range_cm": 2400, "splash_radius_cm": 0, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": false, "emp_pulse_disable_ticks": 0 }
          ]
        },
        {
          "id": "hfs_eclipse_holo_tank",
          "production_category": "Vehicles",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Heavy_Armor",
          "max_hp": 680,
          "cost_credits": 1500,
          "build_ticks": 60,
          "speed_cm_per_sec": 540,
          "sight_radius_cm": 2700,
          "stealth_detect_radius_cm": 2400,
          "squad_max": 1,
          "rvo_mass": 3,
          "clearance_tier": 1,
          "produced_by": ["hfs_arms_dealer"],
          "traits": ["CloakChameleon", "HoloDecoy:2,200", "RadarSpoof"],
          "weapons": [
            { "damage_type": "AT_Kinetic_AP", "damage_hp": 140, "cooldown_ticks": 25, "range_cm": 2400, "splash_radius_cm": 0, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": false, "emp_pulse_disable_ticks": 0 }
          ]
        },
        {
          "id": "hfs_termite_assault_borer",
          "production_category": "Vehicles",
          "domain": "Ground",
          "altitude_band": "Surface",
          "armor_class": "Light_Vehicle_Drone",
          "max_hp": 520,
          "cost_credits": 1150,
          "build_ticks": 45,
          "speed_cm_per_sec": 540,
          "sight_radius_cm": 2100,
          "stealth_detect_radius_cm": 0,
          "squad_max": 1,
          "rvo_mass": 2,
          "clearance_tier": 1,
          "produced_by": ["hfs_arms_dealer"],
          "traits": ["SubterraneanBurrow"],
          "weapons": [
            { "damage_type": "Thermobaric_Hazmat", "damage_hp": 90, "cooldown_ticks": 30, "range_cm": 1500, "splash_radius_cm": 300, "can_target_ground": true, "can_target_low_alt": false, "can_target_high_alt": false, "is_ciws": false, "clears_cover": true, "emp_pulse_disable_ticks": 0 }
          ]
        }
      ]
    }
  ]
}"#
}

fn make_dry_world(w: u16, h: u16, p0_credits: i32, p1_credits: i32) -> SimWorld {
    let balance = BalanceMatrix::canonical_v42();
    let sockets = load_canonical_sockets();
    let mut world = SimWorld::new(w, h, 0x51A7_E7E5_u64, false, balance, sockets);
    let mut reg = FactionRegistry::new();
    reg.load_json_str(canonical_signature_factions_json(), false)
        .expect("canonical signature json");
    world.register_faction_registry(&reg).expect("register");
    world.economy.configure_player(
        0,
        0,
        p0_credits,
        prototype_hash_id_from_str("atc_command_hq"),
        0,
    );
    world.economy.configure_player(
        1,
        1,
        p1_credits,
        prototype_hash_id_from_str("vid_command_hq"),
        0,
    );
    world
}

fn step_world(world: &mut SimWorld, ticks: u32) {
    for _ in 0..ticks {
        world.step_tick(&[]);
    }
}

fn exec_cmd(world: &mut SimWorld, hdr: CommandHeader, ids: &[u32]) {
    let views = [LockstepCommandView { hdr, unit_ids: ids }];
    world.step_tick(&views);
}

#[test]
fn runtime_atc_beam_cascade_optic_overdrive_and_shield_aura() {
    let _guard = SIG_ALLOC_GATE.lock_test_window();
    let mut world = make_dry_world(64, 64, 10_000, 10_000);
    let _p0_hq = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 4, 4)
        .unwrap();
    let _p1_hq = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 54, 54)
        .unwrap();
    let _p0_pwr = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_fusion_plant"), 8, 4)
        .unwrap();
    let _p0_tech = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_strategy_center"), 11, 4)
        .unwrap();

    // Helion beam tank + 3 adjacent enemy targets within 600 cm of primary!
    let helion = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_helion_beam_tank"),
            3_000,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let t_pri = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_era_mbt"),
            4_800,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let t_sec1 = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_era_mbt"),
            5_000,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let t_sec2 = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_era_mbt"),
            4_800,
            3_200,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let t_sec3 = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_era_mbt"),
            4_800,
            2_750,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    for id in [t_pri, t_sec1, t_sec2, t_sec3] {
        world.entities.get_mut(id).unwrap().stance = UnitStance::HoldFire;
    }

    world.refresh_sensors_now();
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::AttackEntity,
            player_slot: 0,
            target_entity_id: t_pri,
            ..CommandHeader::default()
        },
        &[helion],
    );
    step_world(&mut world, 5);

    let pri_hp_after_base = world.entities.get(t_pri).unwrap().hp_current;
    let sec1_hp_after_base = world.entities.get(t_sec1).unwrap().hp_current;
    let sec2_hp_after_base = world.entities.get(t_sec2).unwrap().hp_current;
    let sec3_hp_after_base = world.entities.get(t_sec3).unwrap().hp_current;
    assert!(
        pri_hp_after_base < 760,
        "primary target must take Helion beam hit"
    );
    assert!(
        sec1_hp_after_base < 760,
        "1st cascade hop within 600 cm must be damaged"
    );
    assert!(
        sec2_hp_after_base < 760,
        "2nd cascade hop within 600 cm must be damaged"
    );
    assert_eq!(
        sec3_hp_after_base, 760,
        "base Helion splits to 2 cascade targets max, leaving 3rd untouched"
    );
    assert_eq!(world.entities.get(helion).unwrap().beam_cascade_stacks, 2);

    // Research Optic_Overdrive (+1500 bps Helion range, +1000 bps Helion DPS, +1 BeamCascade hop)!
    world.entities.get_mut(helion).unwrap().stance = UnitStance::HoldFire;
    for id in [t_pri, t_sec1, t_sec2, t_sec3] {
        world.entities.get_mut(id).unwrap().stance = UnitStance::HoldFire;
    }
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::Stop,
            player_slot: 0,
            ..CommandHeader::default()
        },
        &[helion],
    );
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::ResearchDoctrine,
            player_slot: 0,
            primary_id: prototype_hash_id_from_str("Optic_Overdrive"),
            ..CommandHeader::default()
        },
        &[],
    );
    step_world(&mut world, 610);
    world.entities.get_mut(helion).unwrap().stance = UnitStance::Aggressive;
    assert_eq!(
        world.economy.players[0].researched_doctrine_id,
        prototype_hash_id_from_str("Optic_Overdrive")
    );

    // Move targets out to 2600 cm (beyond base 2400 cm, inside 2760 cm Optic Overdrive range) with a forward spotter!
    let _spotter = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_sentinel_squad"),
            5_200,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.entities.get_mut(_spotter).unwrap().stance = UnitStance::HoldFire;
    for (id, x, y) in [
        (t_pri, 5_600, 3_000),
        (t_sec1, 5_800, 3_000),
        (t_sec2, 5_600, 3_200),
        (t_sec3, 5_600, 2_750),
    ] {
        if let Some(m) = world.entities.get_mut(id) {
            m.hp_current = m.hp_max_effective;
            m.pos_x_cm = x;
            m.pos_y_cm = y;
        }
    }
    world.refresh_sensors_now();
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::AttackEntity,
            player_slot: 0,
            target_entity_id: t_pri,
            ..CommandHeader::default()
        },
        &[helion],
    );
    step_world(&mut world, 5);
    assert!(
        world.entities.get(t_sec3).unwrap().hp_current < 760,
        "Optic_Overdrive must add +1 BeamCascade hop AND +1500 bps range"
    );
    assert_eq!(world.entities.get(helion).unwrap().beam_cascade_stacks, 3);

    // Verify ShieldAura -25% splash mitigation within 9m = 900 cm!
    let shielded_inf = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_sentinel_squad"),
            12_000,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let unshielded_inf = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_sentinel_squad"),
            14_500,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let _warden = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_warden_shield_ifv"),
            12_300,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.traits.apply_radial_area_damage(
        1,
        1,
        12_000,
        3_000,
        500,
        WeaponDamageType::ArtilleryHeSiege,
        100,
        0,
        0,
        &world.terrain,
        &world.balance,
        &mut world.economy,
        &mut world.entities,
    );
    world.traits.apply_radial_area_damage(
        1,
        1,
        14_500,
        3_000,
        500,
        WeaponDamageType::ArtilleryHeSiege,
        100,
        0,
        0,
        &world.terrain,
        &world.balance,
        &mut world.economy,
        &mut world.entities,
    );
    let dmg_shielded = 220 - world.entities.get(shielded_inf).unwrap().hp_current;
    let dmg_unshielded = 220 - world.entities.get(unshielded_inf).unwrap().hp_current;
    assert!(
        dmg_shielded < dmg_unshielded,
        "ShieldAura must mitigate incoming splash by -25% (got shielded={dmg_shielded}, unshielded={dmg_unshielded})"
    );
}

#[test]
fn runtime_atc_drone_bay_spawner_and_drone_mesh_link() {
    let _guard = SIG_ALLOC_GATE.lock_test_window();
    let mut world = make_dry_world(64, 64, 10_000, 10_000);
    let _p0_hq = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 4, 4)
        .unwrap();
    let _p1_hq = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 54, 54)
        .unwrap();
    let _p0_tech = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_strategy_center"), 11, 4)
        .unwrap();

    // Zero Airfields exist! Pegasus launches pad-free Low-Alt micro-drones automatically.
    let pegasus = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_pegasus_drone_carrier"),
            3_600,
            3_600,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let uav = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_shadow_uav"),
            3_600,
            4_200,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let base_uav_hp = world.entities.get(uav).unwrap().hp_max_effective;
    let base_uav_sight = world.entities.get(uav).unwrap().sight_radius_cm;

    step_world(&mut world, 2);
    let micro_hash = prototype_hash_id_from_str("sub_pegasus_micro_drone");
    let drones: Vec<u32> = world
        .entities
        .ids_slice()
        .iter()
        .copied()
        .filter(|&id| {
            world
                .entities
                .get(id)
                .is_some_and(|e| e.prototype_hash_id == micro_hash && e.hp_current > 0)
        })
        .collect();
    assert_eq!(
        drones.len(),
        2,
        "Pegasus must spawn 2 pad-free Low-Alt micro-drones"
    );
    let rec = world
        .airfields
        .aircraft_record(drones[0])
        .expect("micro-drone registered in AirfieldFsmArena");
    assert_eq!(rec.state, AircraftFlightState::LowAltFreeHover);
    assert!(world.entities.get(pegasus).is_some());

    // 1. Destroy 1 drone immediately while bay is on 200t cooldown -> must wait before replacing!
    let lost_id = drones[0];
    world.entities.get_mut(lost_id).unwrap().hp_current = 0;
    step_world(&mut world, 100);
    let alive_mid = world
        .entities
        .ids_slice()
        .iter()
        .filter(|&&id| {
            world
                .entities
                .get(id)
                .is_some_and(|e| e.prototype_hash_id == micro_hash && e.hp_current > 0)
        })
        .count();
    assert_eq!(alive_mid, 1, "destroyed drone must wait for bay recharge");
    step_world(&mut world, 110);
    let drones_recharged: Vec<u32> = world
        .entities
        .ids_slice()
        .iter()
        .copied()
        .filter(|&id| {
            world
                .entities
                .get(id)
                .is_some_and(|e| e.prototype_hash_id == micro_hash && e.hp_current > 0)
        })
        .collect();
    assert_eq!(
        drones_recharged.len(),
        2,
        "Pegasus must replace destroyed drone after 200t cooldown"
    );

    // 2. Research Drone_Mesh_Link -> UAV/FPV/micro-drones get +2000 bps HP & +600 cm (+2t) sight!
    let base_drone_hp = world
        .entities
        .get(drones_recharged[0])
        .unwrap()
        .hp_max_effective;
    let base_drone_sight = world
        .entities
        .get(drones_recharged[0])
        .unwrap()
        .sight_radius_cm;
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::ResearchDoctrine,
            player_slot: 0,
            primary_id: prototype_hash_id_from_str("Drone_Mesh_Link"),
            ..CommandHeader::default()
        },
        &[],
    );
    step_world(&mut world, 610);
    assert_eq!(
        world.entities.get(uav).unwrap().hp_max_effective,
        base_uav_hp + base_uav_hp / 5
    );
    assert_eq!(
        world.entities.get(uav).unwrap().sight_radius_cm,
        base_uav_sight + 600
    );
    assert_eq!(
        world
            .entities
            .get(drones_recharged[0])
            .unwrap()
            .hp_max_effective,
        base_drone_hp + base_drone_hp / 5
    );
    assert_eq!(
        world
            .entities
            .get(drones_recharged[0])
            .unwrap()
            .sight_radius_cm,
        base_drone_sight + 600
    );
}

#[test]
fn runtime_atc_solis_orbital_laser_designator_and_rapid_airlift() {
    let _guard = SIG_ALLOC_GATE.lock_test_window();
    let mut world = make_dry_world(64, 64, 10_000, 10_000);
    let _p0_hq = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 4, 4)
        .unwrap();
    let _p1_hq = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 54, 54)
        .unwrap();
    let _p0_tech = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_strategy_center"), 11, 4)
        .unwrap();

    let solis = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_cmdr_solis"),
            3_000,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let target = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_era_mbt"),
            5_400,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let far_target = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_era_mbt"),
            9_000,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();

    // Out-of-range (> 3000 cm = 10t) must reject cleanly without consuming CD
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::UseUnitAbility,
            player_slot: 0,
            primary_id: solis,
            target_entity_id: far_target,
            target_x_cm: 9_000,
            target_y_cm: 3_000,
            ..CommandHeader::default()
        },
        &[solis],
    );
    assert_eq!(world.entities.get(far_target).unwrap().hp_current, 760);
    assert_eq!(
        world.entities.get(solis).unwrap().ability_cooldown_ticks[0],
        0
    );

    // Within 3000 cm: pinpoint 450 Helion_Arc_Energy + 50t EMP + TargetMark + 240t CD!
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::UseUnitAbility,
            player_slot: 0,
            primary_id: solis,
            target_entity_id: target,
            target_x_cm: 5_400,
            target_y_cm: 3_000,
            ..CommandHeader::default()
        },
        &[solis],
    );
    let t_after = world.entities.get(target).unwrap();
    assert!(
        t_after.hp_current < 760,
        "Solis designator must deal Helion_Arc_Energy impact damage"
    );
    assert!(
        t_after.emp_disabled_ticks >= 49,
        "Solis designator must apply 50t EMP"
    );
    assert!(
        t_after.target_mark_ticks >= 199,
        "Solis designator must stamp TargetMark (+15% vuln)"
    );
    assert!(
        world.entities.get(solis).unwrap().ability_cooldown_ticks[0] >= 238,
        "Solis designator must trigger 240t CD"
    );

    // Rapid_Airlift (-2000 bps AirborneDrop cooldown: 3600 -> 2880 ticks)
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::ResearchDoctrine,
            player_slot: 0,
            primary_id: prototype_hash_id_from_str("Rapid_Airlift"),
            ..CommandHeader::default()
        },
        &[],
    );
    step_world(&mut world, 610);
    world.economy.players[0].commander_xp_points = 10;
    world.economy.players[0].unlocked_powers_mask = 1_u16 << 4;
    world.set_player_default_airdrop_infantry(0, prototype_hash_id_from_str("atc_sentinel_squad"));
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::CastGeneralPower,
            player_slot: 0,
            primary_id: 4,
            target_x_cm: 3_600,
            target_y_cm: 3_600,
            ..CommandHeader::default()
        },
        &[],
    );
    assert_eq!(world.power_cooldown_ticks[0][4], 2_880);
}

#[test]
fn runtime_atc_solaris_orbital_lance_sweeping_beam_and_dome_mitigation() {
    let _guard = SIG_ALLOC_GATE.lock_test_window();
    let mut world = make_dry_world(64, 64, 20_000, 20_000);
    let _p0_hq = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 4, 4)
        .unwrap();
    let _p1_hq = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 54, 54)
        .unwrap();
    let _p0_pwr = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_fusion_plant"), 8, 4)
        .unwrap();
    let _p0_sw = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_solaris_lance"), 12, 4)
        .unwrap();
    world.economy.players[0].superweapon_ready = true;

    let p1_hq_undomed = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 20, 20)
        .unwrap();
    let p1_line_tank = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_era_mbt"),
            20 * 300 + 900,
            20 * 300 + 300,
            INVALID_ENTITY_ID,
        )
        .unwrap();

    let cx = world.entities.get(p1_hq_undomed).unwrap().pos_x_cm;
    let cy = world.entities.get(p1_hq_undomed).unwrap().pos_y_cm;
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::LaunchSuperweapon,
            player_slot: 0,
            target_x_cm: cx,
            target_y_cm: cy,
            ..CommandHeader::default()
        },
        &[],
    );
    step_world(&mut world, 65);

    let hq_hp_undomed = world.entities.get(p1_hq_undomed).unwrap().hp_current;
    assert!(
        hq_hp_undomed > 0 && hq_hp_undomed < 3500,
        "Solaris Lance must NOT one-shot full-HP 3500 HQ (remaining={hq_hp_undomed})"
    );
    assert!(
        world
            .entities
            .get(p1_line_tank)
            .is_none_or(|e| e.hp_current < 760),
        "SweepingBeam must sweep across 6t line and hit off-center tank"
    );
    let undomed_dmg = 3500 - hq_hp_undomed;

    // Now test against a Tactical Dome (`Shroud/Bastion` -40% mitigation)
    let mut domed_world = make_dry_world(64, 64, 20_000, 20_000);
    let _hq0 = domed_world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 4, 4)
        .unwrap();
    let _sw0 = domed_world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_solaris_lance"), 12, 4)
        .unwrap();
    domed_world.economy.players[0].superweapon_ready = true;
    let _p1_pwr = domed_world
        .spawn_starting_structure(1, prototype_hash_id_from_str("atc_fusion_plant"), 16, 20)
        .unwrap();
    let _p1_dome = domed_world
        .spawn_starting_structure(1, prototype_hash_id_from_str("atc_tactical_dome"), 19, 20)
        .unwrap();
    let p1_sw_domed = domed_world
        .spawn_starting_structure(
            1,
            prototype_hash_id_from_str("vid_tremor_siege_salvo"),
            22,
            20,
        )
        .unwrap();
    let dcx = domed_world.entities.get(p1_sw_domed).unwrap().pos_x_cm;
    let dcy = domed_world.entities.get(p1_sw_domed).unwrap().pos_y_cm;
    exec_cmd(
        &mut domed_world,
        CommandHeader {
            opcode: CommandOpcode::LaunchSuperweapon,
            player_slot: 0,
            target_x_cm: dcx,
            target_y_cm: dcy,
            ..CommandHeader::default()
        },
        &[],
    );
    step_world(&mut domed_world, 65);
    let sw_hp_domed = domed_world.entities.get(p1_sw_domed).unwrap().hp_current;
    let domed_dmg = 3200 - sw_hp_domed;
    assert!(sw_hp_domed > 0, "domed SW must survive Solaris Lance");
    assert!(
        domed_dmg < undomed_dmg,
        "Tactical Dome must mitigate Solaris Lance by -40% (domed={domed_dmg}, undomed={undomed_dmg})"
    );
}

#[test]
fn runtime_vid_chain_jump_grid_overclock_and_emp_shockwave() {
    let _guard = SIG_ALLOC_GATE.lock_test_window();
    let mut world = make_dry_world(64, 64, 10_000, 10_000);
    let _hq0 = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("vid_command_hq"), 4, 4)
        .unwrap();
    let _hq1 = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("atc_command_hq"), 54, 54)
        .unwrap();
    let _tech0 = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("vid_command_citadel"), 10, 4)
        .unwrap();

    // Magnetar Arc Colossus (ChainJump:3,7500) + chain of 5 targets spaced 450 cm apart
    let magnetar = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("vid_magnetar_arc_colossus"),
            3_000,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let mut chain = Vec::new();
    for k in 0..5_i32 {
        chain.push(
            world
                .spawn_unit(
                    1,
                    prototype_hash_id_from_str("atc_vanguard_prism_mbt"),
                    4_800 + k * 450,
                    3_000,
                    INVALID_ENTITY_ID,
                )
                .unwrap(),
        );
    }

    world.refresh_sensors_now();
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::AttackEntity,
            player_slot: 0,
            target_entity_id: chain[0],
            ..CommandHeader::default()
        },
        &[magnetar],
    );
    step_world(&mut world, 4);

    for (idx, &id) in chain.iter().enumerate() {
        let hp = world.entities.get(id).unwrap().hp_current;
        if idx <= 3 {
            assert!(
                hp < 720,
                "Magnetar base ChainJump(3) must hit primary + jump #{idx}"
            );
        } else {
            assert_eq!(
                hp, 720,
                "4th jump target must remain untouched before Grid_Overclock"
            );
        }
    }

    // Research Grid_Overclock -> +1 ChainJump (hits chain[4]!), + check Wolfhound EMP chain!
    world.entities.get_mut(magnetar).unwrap().stance = UnitStance::HoldFire;
    for &id in &chain {
        world.entities.get_mut(id).unwrap().stance = UnitStance::HoldFire;
    }
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::Stop,
            player_slot: 0,
            ..CommandHeader::default()
        },
        &[magnetar],
    );
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::ResearchDoctrine,
            player_slot: 0,
            primary_id: prototype_hash_id_from_str("Grid_Overclock"),
            ..CommandHeader::default()
        },
        &[],
    );
    step_world(&mut world, 610);
    world.entities.get_mut(magnetar).unwrap().stance = UnitStance::Aggressive;
    for &id in &chain {
        world.entities.get_mut(id).unwrap().hp_current = 720;
    }
    world.refresh_sensors_now();
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::AttackEntity,
            player_slot: 0,
            target_entity_id: chain[0],
            ..CommandHeader::default()
        },
        &[magnetar],
    );
    step_world(&mut world, 5);
    assert!(
        world.entities.get(chain[4]).unwrap().hp_current < 720,
        "Grid_Overclock must grant +1 ChainJump hop hitting the 5th target"
    );

    // Wolfhound EMP propagation along ChainJump
    let wolf = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("vid_wolfhound_emp_rover"),
            12_000,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let e0 = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("atc_vanguard_prism_mbt"),
            13_500,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let e1 = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("atc_vanguard_prism_mbt"),
            13_950,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.refresh_sensors_now();
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::AttackEntity,
            player_slot: 0,
            target_entity_id: e0,
            ..CommandHeader::default()
        },
        &[wolf],
    );
    step_world(&mut world, 4);
    assert!(world.entities.get(e0).unwrap().emp_disabled_ticks >= 44);
    assert!(world.entities.get(e1).unwrap().emp_disabled_ticks >= 44);

    // Magnetar EmpShockwave active ability (60t radial EMP burst)
    let shock_target = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("atc_helios_citadel_tank"),
            3_350,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::UseUnitAbility,
            player_slot: 0,
            primary_id: magnetar,
            ..CommandHeader::default()
        },
        &[magnetar],
    );
    assert!(world.entities.get(shock_target).unwrap().emp_disabled_ticks >= 50);
}

#[test]
fn runtime_vid_reactive_plating_and_reactive_glacis() {
    let _guard = SIG_ALLOC_GATE.lock_test_window();
    let mut world = make_dry_world(64, 64, 10_000, 10_000);
    let _hq1 = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 4, 4)
        .unwrap();
    let _hq0 = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 54, 54)
        .unwrap();
    let _tech1 = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_citadel"), 10, 4)
        .unwrap();

    // 1. Both Ursus spawn facing South (+9000 cdeg = +Y). Shoot Front from South (+Y), Rear from North (-Y)!
    let ursus_front = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_era_mbt"),
            6_000,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let ursus_rear = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_era_mbt"),
            6_000,
            9_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();

    let shooter_front = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_vanguard_prism_mbt"),
            6_000,
            4_800,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let shooter_rear = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_vanguard_prism_mbt"),
            6_000,
            7_200,
            INVALID_ENTITY_ID,
        )
        .unwrap();

    world.refresh_sensors_now();
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::AttackEntity,
            player_slot: 0,
            target_entity_id: ursus_front,
            ..CommandHeader::default()
        },
        &[shooter_front],
    );
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::AttackEntity,
            player_slot: 0,
            target_entity_id: ursus_rear,
            ..CommandHeader::default()
        },
        &[shooter_rear],
    );
    step_world(&mut world, 5);

    let dmg_front = 760 - world.entities.get(ursus_front).unwrap().hp_current;
    let dmg_rear = 760 - world.entities.get(ursus_rear).unwrap().hp_current;
    assert!(
        dmg_front > 0 && dmg_rear >= dmg_front * 2,
        "Ursus ReactivePlating frontal ERA must dramatically outperform rear armor (front={dmg_front}, rear={dmg_rear})"
    );
    assert!(
        world
            .entities
            .get(ursus_front)
            .unwrap()
            .aps_cooldown_remaining_ticks
            > 0,
        "Frontal hit must trigger ReactivePlating ERA cooldown"
    );

    // Research Reactive_Glacis (-1500 bps frontal dmg taken on Heavy_Armor) -> even lower frontal damage!
    for id in [shooter_front, shooter_rear, ursus_front, ursus_rear] {
        world.entities.get_mut(id).unwrap().stance = UnitStance::HoldFire;
    }
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::Stop,
            player_slot: 0,
            ..CommandHeader::default()
        },
        &[shooter_front, shooter_rear],
    );
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::Stop,
            player_slot: 1,
            ..CommandHeader::default()
        },
        &[ursus_front, ursus_rear],
    );
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::ResearchDoctrine,
            player_slot: 1,
            primary_id: prototype_hash_id_from_str("Reactive_Glacis"),
            ..CommandHeader::default()
        },
        &[],
    );
    step_world(&mut world, 610);
    world.entities.get_mut(shooter_front).unwrap().stance = UnitStance::Aggressive;
    let u_glacis = world.entities.get_mut(ursus_front).unwrap();
    u_glacis.hp_current = 760;
    u_glacis.aps_cooldown_remaining_ticks = 0;
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::AttackEntity,
            player_slot: 0,
            target_entity_id: ursus_front,
            ..CommandHeader::default()
        },
        &[shooter_front],
    );
    step_world(&mut world, 5);
    let dmg_front_glacis = 760 - world.entities.get(ursus_front).unwrap().hp_current;
    assert!(
        dmg_front_glacis < dmg_front,
        "Reactive_Glacis must stack -1500 bps frontal mitigation on Heavy_Armor (base={dmg_front}, glacis={dmg_front_glacis})"
    );
}

#[test]
fn runtime_vid_hazmat_zone_clears_cover_and_siege_calibration() {
    let _guard = SIG_ALLOC_GATE.lock_test_window();
    let mut world = make_dry_world(64, 64, 10_000, 10_000);
    let _hq0 = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("vid_command_hq"), 4, 4)
        .unwrap();
    let _hq1 = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("atc_command_hq"), 54, 54)
        .unwrap();
    let _tech0 = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("vid_command_citadel"), 10, 4)
        .unwrap();

    // Place infantry on Rubble tile -> Inferno bypasses cover DR + spawns HazmatZone!
    let target_tile = TileCoord { x: 20, y: 12 };
    let mut r_tile = world.terrain.tile_at(target_tile.x, target_tile.y);
    r_tile.set_cover_kind(TileCoverKind::Rubble);
    world
        .terrain
        .set_tile(target_tile.x, target_tile.y, r_tile, 1);

    let inf = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("atc_sentinel_squad"),
            target_tile.center_x_cm(),
            target_tile.center_y_cm(),
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let inferno = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("vid_inferno_thermo_mlrs"),
            4_200,
            target_tile.center_y_cm(),
            INVALID_ENTITY_ID,
        )
        .unwrap();

    world.refresh_sensors_now();
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::AttackEntity,
            player_slot: 0,
            target_entity_id: inf,
            ..CommandHeader::default()
        },
        &[inferno],
    );
    step_world(&mut world, 25);

    let inf_after_impact = world.entities.get(inf).map_or(0, |e| e.hp_current);
    assert!(
        inf_after_impact < 220,
        "Inferno ClearsCover Thermobaric must damage rubble-covered infantry"
    );
    assert!(
        world.traits.hazmat_zones.iter().any(|z| z.active),
        "Inferno must leave an active HazmatZone upon impact"
    );
    step_world(&mut world, 45);
    assert!(
        world
            .entities
            .get(inf)
            .is_none_or(|e| e.hp_current < inf_after_impact),
        "Lingering HazmatZone DoT must continue burning infantry at 1 Hz"
    );

    // Verify Siege_Calibration extends Volcano range (+1000 bps) & splash (+1500 bps)!
    let volcano = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("vid_volcano_siege_howitzer"),
            3_000,
            9_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let long_target = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("atc_vanguard_prism_mbt"),
            6_800,
            9_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let _spotter = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("vid_shock_guards"),
            6_200,
            9_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.entities.get_mut(_spotter).unwrap().stance = UnitStance::HoldFire;
    world.entities.get_mut(long_target).unwrap().stance = UnitStance::HoldFire;
    world.refresh_sensors_now();
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::AttackEntity,
            player_slot: 0,
            target_entity_id: long_target,
            ..CommandHeader::default()
        },
        &[volcano],
    );
    step_world(&mut world, 35);
    assert_eq!(
        world.entities.get(long_target).unwrap().hp_current,
        720,
        "Volcano cannot hit 3800 cm target before Siege_Calibration"
    );

    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::ResearchDoctrine,
            player_slot: 0,
            primary_id: prototype_hash_id_from_str("Siege_Calibration"),
            ..CommandHeader::default()
        },
        &[],
    );
    step_world(&mut world, 610);
    world.refresh_sensors_now();
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::AttackEntity,
            player_slot: 0,
            target_entity_id: long_target,
            ..CommandHeader::default()
        },
        &[volcano],
    );
    step_world(&mut world, 45);
    assert!(
        world
            .entities
            .get(long_target)
            .is_none_or(|e| e.hp_current < 720),
        "Siege_Calibration must boost Artillery_HE_Siege range by +1000 bps to hit 3800 cm target"
    );
}

#[test]
fn runtime_vid_korsar_low_alt_pad_free_and_volkov_iron_bastion_stim() {
    let _guard = SIG_ALLOC_GATE.lock_test_window();
    let mut world = make_dry_world(64, 64, 10_000, 10_000);
    let _hq0 = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("vid_command_hq"), 4, 4)
        .unwrap();
    let _hq1 = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("atc_command_hq"), 54, 54)
        .unwrap();
    // Zero Airfields! Korsar operates pad-free Low-Alt
    let korsar = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("vid_korsar_air_cruiser"),
            3_000,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let ac = world.airfields.aircraft_record(korsar).unwrap();
    assert_eq!(ac.state, AircraftFlightState::LowAltFreeHover);
    assert_eq!(ac.home_airfield_id, INVALID_ENTITY_ID);

    let enemy = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("atc_sentinel_squad"),
            4_800,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.refresh_sensors_now();
    step_world(&mut world, 25);
    assert!(
        world.entities.get(enemy).is_none_or(|e| e.hp_current < 220),
        "Korsar Low-Alt dreadnought must fire autonomously without an Airfield"
    );

    // Volkov IronBastionStim (240t CD, 120t 6t=1800cm aura: -3500 bps dmg taken & +2000 bps RoF)
    let volkov = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("vid_marshal_volkov"),
            9_000,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let buff_inf = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("vid_shock_guards"),
            9_900,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let out_inf = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("vid_shock_guards"),
            12_000,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();

    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::UseUnitAbility,
            player_slot: 0,
            primary_id: volkov,
            ..CommandHeader::default()
        },
        &[volkov],
    );
    assert_eq!(
        world.entities.get(volkov).unwrap().ability_cooldown_ticks[0],
        239
    );
    assert!(
        world
            .traits
            .is_unit_under_iron_bastion_stim(world.entities.get(volkov).unwrap())
    );
    assert!(
        world
            .traits
            .is_unit_under_iron_bastion_stim(world.entities.get(buff_inf).unwrap())
    );
    assert!(
        !world
            .traits
            .is_unit_under_iron_bastion_stim(world.entities.get(out_inf).unwrap())
    );

    let dummy_target = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("atc_vanguard_prism_mbt"),
            10_200,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.refresh_sensors_now();
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::AttackEntity,
            player_slot: 0,
            target_entity_id: dummy_target,
            ..CommandHeader::default()
        },
        &[buff_inf],
    );
    let inf_cd = world.entities.get(buff_inf).unwrap().native_weapons[0].cooldown_remaining_ticks;
    assert!(
        inf_cd < 10,
        "IronBastionStim +2000 bps RoF must shorten weapon cooldown ({inf_cd} < 10)"
    );

    world.traits.apply_radial_area_damage(
        1,
        1,
        9_900,
        3_000,
        300,
        WeaponDamageType::ArtilleryHeSiege,
        100,
        0,
        0,
        &world.terrain,
        &world.balance,
        &mut world.economy,
        &mut world.entities,
    );
    world.traits.apply_radial_area_damage(
        1,
        1,
        12_000,
        3_000,
        300,
        WeaponDamageType::ArtilleryHeSiege,
        100,
        0,
        0,
        &world.terrain,
        &world.balance,
        &mut world.economy,
        &mut world.entities,
    );
    let dmg_stimmed = 260 - world.entities.get(buff_inf).unwrap().hp_current;
    let dmg_plain = 260 - world.entities.get(out_inf).unwrap().hp_current;
    assert!(
        dmg_stimmed < dmg_plain,
        "IronBastionStim must reduce incoming damage by -3500 bps (stim={dmg_stimmed}, plain={dmg_plain})"
    );
}

#[test]
fn runtime_vid_tremor_cruise_salvo_ciws_interception_and_hq_survival() {
    let _guard = SIG_ALLOC_GATE.lock_test_window();
    // 1. Unmitigated Tremor Cruise Salvo (3 x 550 = 1,650 + 240t HazmatZone capped <= 300) vs full-HP 3500 HQ
    let mut world = make_dry_world(64, 64, 20_000, 20_000);
    let _p0_hq = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("vid_command_hq"), 4, 4)
        .unwrap();
    let _p0_sw = world
        .spawn_starting_structure(
            0,
            prototype_hash_id_from_str("vid_tremor_siege_salvo"),
            12,
            4,
        )
        .unwrap();
    world.economy.players[0].superweapon_ready = true;
    let target_hq = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("atc_command_hq"), 24, 24)
        .unwrap();
    let cx = world.entities.get(target_hq).unwrap().pos_x_cm;
    let cy = world.entities.get(target_hq).unwrap().pos_y_cm;

    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::LaunchSuperweapon,
            player_slot: 0,
            target_x_cm: cx,
            target_y_cm: cy,
            ..CommandHeader::default()
        },
        &[],
    );
    step_world(&mut world, 280);
    let hq_hp_unmitigated = world.entities.get(target_hq).unwrap().hp_current;
    let dmg_unmitigated = 3500 - hq_hp_unmitigated;
    assert!(
        hq_hp_unmitigated > 0,
        "Tremor Cruise Salvo (1,650 + capped hazmat) must NEVER one-shot full-HP 3500 HQ (hp={hq_hp_unmitigated})"
    );
    assert!(dmg_unmitigated >= 1_000);

    // 2. With enemy Flak CIWS turret -> intercepts 1 of 3 cruise missiles (-33% reduction!)
    let mut ciws_world = make_dry_world(64, 64, 20_000, 20_000);
    let _hq0 = ciws_world
        .spawn_starting_structure(0, prototype_hash_id_from_str("vid_command_hq"), 4, 4)
        .unwrap();
    let _sw0 = ciws_world
        .spawn_starting_structure(
            0,
            prototype_hash_id_from_str("vid_tremor_siege_salvo"),
            12,
            4,
        )
        .unwrap();
    ciws_world.economy.players[0].superweapon_ready = true;
    let target_hq2 = ciws_world
        .spawn_starting_structure(1, prototype_hash_id_from_str("atc_command_hq"), 24, 24)
        .unwrap();
    let _ciws = ciws_world
        .spawn_starting_structure(
            1,
            prototype_hash_id_from_str("vid_flak_ciws_bunker"),
            20,
            21,
        )
        .unwrap();
    let cx2 = ciws_world.entities.get(target_hq2).unwrap().pos_x_cm;
    let cy2 = ciws_world.entities.get(target_hq2).unwrap().pos_y_cm;
    exec_cmd(
        &mut ciws_world,
        CommandHeader {
            opcode: CommandOpcode::LaunchSuperweapon,
            player_slot: 0,
            target_x_cm: cx2,
            target_y_cm: cy2,
            ..CommandHeader::default()
        },
        &[],
    );
    step_world(&mut ciws_world, 280);
    let hq_hp_ciws = ciws_world.entities.get(target_hq2).unwrap().hp_current;
    let dmg_ciws = 3500 - hq_hp_ciws;
    assert!(
        dmg_ciws < dmg_unmitigated,
        "CIWS must intercept 1/3 Tremor warhead (~ -33%) reducing damage (ciws={dmg_ciws}, unmitigated={dmg_unmitigated})"
    );
}

#[test]
fn runtime_hfs_forward_tbm_tunnel_island_check_12_slot_cap_and_exit_throttle() {
    let _guard = SIG_ALLOC_GATE.lock_test_window();
    // 64x64 map with Deep_Naval river splitting West island (x < 30) from East island (x >= 34)
    let mut world = make_dry_world(64, 64, 20_000, 20_000);
    for y in 0..64_u16 {
        for x in 30..34_u16 {
            world
                .terrain
                .set_tile(x, y, TilePacked4B::deep_naval_water(0, 0), 1);
        }
    }
    world.economy.configure_player(
        0,
        0,
        20_000,
        prototype_hash_id_from_str("hfs_command_hq"),
        0,
    );
    world.economy.configure_player(
        1,
        1,
        20_000,
        prototype_hash_id_from_str("atc_command_hq"),
        0,
    );

    let hq = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("hfs_command_hq"), 4, 10)
        .unwrap();
    let _pwr = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("hfs_generator"), 8, 10)
        .unwrap();
    let _tech = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("hfs_black_market"), 11, 10)
        .unwrap();
    let _p1_hq = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("atc_command_hq"), 50, 50)
        .unwrap();
    let _p1_radar = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("atc_radar_uplink"), 40, 40)
        .unwrap();
    let _p1_pwr = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("atc_fusion_plant"), 43, 40)
        .unwrap();

    let origin_hub = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("hfs_tbm_tunnel_hub"), 14, 10)
        .unwrap();
    let _scout = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("hfs_raider_cell"),
            24 * 300,
            24 * 300,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.refresh_sensors_now();

    let hub_hash = prototype_hash_id_from_str("hfs_tbm_tunnel_hub");

    // 1. Disconnected island beyond river MUST be rejected by domain_island_id!
    let err_island = validate_hfs_tunnel_bore_placement(
        0,
        0,
        36,
        10,
        hub_hash,
        &world.entities,
        &world.terrain,
        &world.sockets,
    );
    assert_eq!(
        err_island,
        Err(TunnelPlacementError::DisconnectedLandmassOrDeepNavalCrossing)
    );

    // 2. Beyond max_bore_dist_cm (14400 cm = 48t) MUST be rejected!
    let _scout_far = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("hfs_raider_cell"),
            10 * 300,
            61 * 300,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.refresh_sensors_now();
    let err_far = validate_hfs_tunnel_bore_placement(
        0,
        0,
        4,
        61,
        hub_hash,
        &world.entities,
        &world.terrain,
        &world.sockets,
    );
    assert_eq!(err_far, Err(TunnelPlacementError::ExceedsMaxBoreDistance));

    // 3. Valid forward TBM bore at (24, 20) outside normal build radius but with live Visual LOS!
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::PlaceScaffold,
            player_slot: 0,
            primary_id: hub_hash,
            target_x_cm: 24 * 300,
            target_y_cm: 20 * 300,
            ..CommandHeader::default()
        },
        &[],
    );
    // While drilling (280t), enemy radar detects RadarBlipType::TbmDrill!
    let mut arena = RenderFrameArena::new(64, 64);
    let mut saw_tbm_blip = false;
    arena.with_buffer(|buf| {
        world.extract_render_state(1, buf, INVALID_ENTITY_ID);
        saw_tbm_blip = (0..buf.radar_blip_count as usize).any(|i| {
            unpack_radar_blip_u32(buf.radar_blips[i]).blip_type == (RadarBlipType::TbmDrill as u8)
        });
    });
    assert!(
        saw_tbm_blip,
        "enemy live radar must detect drilling TBM scaffold as TbmDrill blip"
    );

    step_world(&mut world, 285);
    let exit_hub = world
        .entities
        .ids_slice()
        .iter()
        .copied()
        .find(|&id| {
            id != origin_hub
                && id != hq
                && world
                    .entities
                    .get(id)
                    .is_some_and(|e| e.prototype_hash_id == hub_hash && e.is_completed_structure())
        })
        .expect("forward TBM hub must complete after 14s (280t)");

    // 4. Test 12-slot pocket cap & 12t exit throttle (using weight-1 infantry raiders)!
    for k in 0..13_i32 {
        let raider = world
            .spawn_unit(
                0,
                prototype_hash_id_from_str("hfs_raider_cell"),
                14 * 300 + 300,
                10 * 300 + 300 + (k % 2) * 30,
                INVALID_ENTITY_ID,
            )
            .unwrap();
        let ok = world.traits.enter_tunnel_hub(
            raider,
            origin_hub,
            &world.sockets,
            &mut world.economy,
            &mut world.entities,
        );
        if k < 12 {
            assert!(ok, "slot #{k} must enter 12-slot tunnel pocket");
        } else {
            assert!(
                !ok,
                "13th unit must be rejected by 12-slot cap before doctrine"
            );
        }
    }

    let out1 = world
        .traits
        .exit_tunnel_hub(
            0,
            exit_hub,
            &world.sockets,
            &mut world.economy,
            &mut world.entities,
        )
        .unwrap();
    assert_ne!(
        world.entities.get(out1).unwrap().status_flags & EntityStatusFlags::DISCONTINUOUS_TELEPORT,
        0,
        "emerging unit from tunnel hub must stamp Bit5: DiscontinuousTeleport"
    );
    // Immediate 2nd exit before 12t throttle elapses must return None
    assert!(
        world
            .traits
            .exit_tunnel_hub(
                0,
                exit_hub,
                &world.sockets,
                &mut world.economy,
                &mut world.entities
            )
            .is_none()
    );
    step_world(&mut world, 12);
    assert!(
        world
            .traits
            .exit_tunnel_hub(
                0,
                exit_hub,
                &world.sockets,
                &mut world.economy,
                &mut world.entities
            )
            .is_some(),
        "after 12t exit throttle, next unit must emerge cleanly"
    );
}

#[test]
fn runtime_hfs_self_detonate_hazmat_and_salvage_metallurgy() {
    let _guard = SIG_ALLOC_GATE.lock_test_window();
    let mut world = make_dry_world(64, 64, 10_000, 10_000);
    let _hq0 = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("hfs_command_hq"), 4, 4)
        .unwrap();
    let _hq1 = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("atc_command_hq"), 54, 54)
        .unwrap();
    let _tech0 = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("hfs_black_market"), 10, 4)
        .unwrap();

    // 1. SelfDetonate Hazmat Breacher Rover leaves HazmatZone + clears target
    let haz_rover = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("hfs_hazmat_breacher_rover"),
            6_000,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let target_inf = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("atc_sentinel_squad"),
            6_150,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::UseUnitAbility,
            player_slot: 0,
            primary_id: haz_rover,
            ..CommandHeader::default()
        },
        &[haz_rover],
    );
    assert!(
        world.entities.get(haz_rover).is_none(),
        "SelfDetonate must consume rover"
    );
    assert!(
        world
            .entities
            .get(target_inf)
            .is_none_or(|e| e.hp_current < 220)
    );
    assert!(
        world.traits.hazmat_zones.iter().any(|z| z.active),
        "Hazmat Breacher Rover must spawn a lingering HazmatZone on detonation"
    );

    // 2. Salvage drop on enemy vehicle kill -> collector picks up crate for +150 cash & Tier 1 plating (+10% HP)
    let marauder = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("hfs_marauder_scrap_mbt"),
            9_000,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let victim_veh = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("atc_helion_beam_tank"),
            9_200,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let credits_before = world.economy.players[0].credits;
    let base_hp = world.entities.get(marauder).unwrap().hp_max_base;
    world.entities.get_mut(victim_veh).unwrap().hp_current = 0;
    step_world(&mut world, 2);

    assert_eq!(world.economy.players[0].credits, credits_before + 150);
    assert_eq!(world.traits.salvage_tier_for(marauder), 1);
    assert!(world.entities.get(marauder).unwrap().hp_max_effective > base_hp);

    // Drop a 2nd crate -> capped at Tier 1 BEFORE Scrap_Metallurgy!
    let victim2 = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("atc_helion_beam_tank"),
            9_200,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.entities.get_mut(victim2).unwrap().hp_current = 0;
    step_world(&mut world, 2);
    assert_eq!(world.traits.salvage_tier_for(marauder), 1);

    // Research Scrap_Metallurgy -> 3rd crate gives Tier 2 plating + +25% bonus credits (187)!
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::ResearchDoctrine,
            player_slot: 0,
            primary_id: prototype_hash_id_from_str("Scrap_Metallurgy"),
            ..CommandHeader::default()
        },
        &[],
    );
    step_world(&mut world, 610);
    let credits_before_scrap = world.economy.players[0].credits;
    let victim3 = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("atc_helion_beam_tank"),
            9_200,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    world.entities.get_mut(victim3).unwrap().hp_current = 0;
    step_world(&mut world, 2);
    assert_eq!(world.traits.salvage_tier_for(marauder), 2);
    assert_eq!(world.economy.players[0].credits, credits_before_scrap + 187);
}

#[test]
fn runtime_hfs_chameleon_holo_decoy_radar_spoof_burrow_phase_cloak_and_eclipse_swarm() {
    let _guard = SIG_ALLOC_GATE.lock_test_window();
    let mut world = make_dry_world(64, 64, 20_000, 20_000);
    let _hq0 = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("hfs_command_hq"), 4, 4)
        .unwrap();
    let _sw0 = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("hfs_eclipse_swarm"), 12, 4)
        .unwrap();
    world.economy.players[0].superweapon_ready = true;
    let _p1_hq = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("atc_command_hq"), 50, 50)
        .unwrap();
    let _p1_radar = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("atc_radar_uplink"), 40, 40)
        .unwrap();
    let _p1_pwr = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("atc_fusion_plant"), 43, 40)
        .unwrap();

    // 1. Chameleon <= 50% speed cloak + HoloDecoy (2 decoys) + RadarSpoof (3 enemy RadarSpoof blips)
    let hyena = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("hfs_hyena_ambush_tank"),
            3_000,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let eclipse_tank = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("hfs_eclipse_holo_tank"),
            6_000,
            6_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    assert_ne!(
        world.entities.get(hyena).unwrap().status_flags & EntityStatusFlags::STEALTHED,
        0
    );
    world
        .entities
        .get_mut(hyena)
        .unwrap()
        .current_speed_cm_per_sec = 500;
    assert!(
        !world
            .entities
            .get(hyena)
            .unwrap()
            .satisfies_intrinsic_cloak()
    );
    world
        .entities
        .get_mut(hyena)
        .unwrap()
        .current_speed_cm_per_sec = 250;
    assert!(
        world
            .entities
            .get(hyena)
            .unwrap()
            .satisfies_intrinsic_cloak()
    );

    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::UseUnitAbility,
            player_slot: 0,
            primary_id: eclipse_tank,
            ..CommandHeader::default()
        },
        &[eclipse_tank],
    );
    let decoy_hash = prototype_hash_id_from_str("sub_eclipse_holo_decoy");
    let decoy_cnt = world
        .entities
        .ids_slice()
        .iter()
        .filter(|&&id| {
            world
                .entities
                .get(id)
                .is_some_and(|e| e.prototype_hash_id == decoy_hash && e.hp_current > 0)
        })
        .count();
    assert_eq!(decoy_cnt, 2, "HoloDecoy must spawn 2 targetable decoys");

    let mut arena = RenderFrameArena::new(64, 64);
    let mut spoof_cnt = 0_usize;
    arena.with_buffer(|buf| {
        world.extract_render_state(1, buf, INVALID_ENTITY_ID);
        spoof_cnt = (0..buf.radar_blip_count as usize)
            .filter(|&i| {
                unpack_radar_blip_u32(buf.radar_blips[i]).blip_type
                    == (RadarBlipType::RadarSpoof as u8)
            })
            .count();
    });
    assert_eq!(
        spoof_cnt, 3,
        "RadarSpoof must emit 3 fake RadarSpoof blips on enemy radar"
    );

    // 2. SubterraneanBurrow (<= 18t = 5400 cm range, 80t telegraph -> emergence with Bit5: DiscontinuousTeleport)
    let termite = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("hfs_termite_assault_borer"),
            3_000,
            9_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::UseUnitAbility,
            player_slot: 0,
            primary_id: termite,
            target_x_cm: 9_600,
            target_y_cm: 9_000,
            ..CommandHeader::default()
        },
        &[termite],
    );
    assert_eq!(
        world.entities.get(termite).unwrap().status_flags
            & EntityStatusFlags::GARRISONED_OR_EMBARKED,
        0
    );
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::UseUnitAbility,
            player_slot: 0,
            primary_id: termite,
            target_x_cm: 6_600,
            target_y_cm: 9_000,
            ..CommandHeader::default()
        },
        &[termite],
    );
    assert_ne!(
        world.entities.get(termite).unwrap().status_flags
            & EntityStatusFlags::GARRISONED_OR_EMBARKED,
        0
    );
    step_world(&mut world, 79);
    let t_emerged = world.entities.get(termite).unwrap();
    assert_eq!(
        t_emerged.status_flags & EntityStatusFlags::GARRISONED_OR_EMBARKED,
        0
    );
    assert_ne!(
        t_emerged.status_flags & EntityStatusFlags::DISCONTINUOUS_TELEPORT,
        0
    );

    // 3. Zero-Trace PhaseCloakSabotage (mobile cloak in field + 240t CD)
    let zt = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("hfs_zero_trace"),
            3_000,
            12_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::UseUnitAbility,
            player_slot: 0,
            primary_id: zt,
            ..CommandHeader::default()
        },
        &[zt],
    );
    assert_ne!(
        world.entities.get(zt).unwrap().status_flags & EntityStatusFlags::STEALTHED,
        0
    );
    assert_eq!(
        world.entities.get(zt).unwrap().ability_cooldown_ticks[0],
        239
    );

    // 4. Eclipse Tectonic Swarm (12 loiter warheads, CIWS/EMP mitigation capped <= 5/12 = 41.7% <= 45%, non-one-shot vs 3500 HQ!)
    let enemy_hq = world
        .spawn_starting_structure(1, prototype_hash_id_from_str("atc_command_hq"), 32, 32)
        .unwrap();
    for (tx, ty) in [(30, 30), (36, 30), (30, 36), (36, 36)] {
        let _ = world
            .spawn_starting_structure(
                1,
                prototype_hash_id_from_str("atc_laser_ciws_turret"),
                tx,
                ty,
            )
            .unwrap();
    }
    let hcx = world.entities.get(enemy_hq).unwrap().pos_x_cm;
    let hcy = world.entities.get(enemy_hq).unwrap().pos_y_cm;
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::LaunchSuperweapon,
            player_slot: 0,
            target_x_cm: hcx,
            target_y_cm: hcy,
            ..CommandHeader::default()
        },
        &[],
    );
    step_world(&mut world, 2);
    let loiter_hash = prototype_hash_id_from_str("sub_eclipse_loiter_warhead");
    let spawned_warheads = world
        .entities
        .ids_slice()
        .iter()
        .filter(|&&id| {
            world
                .entities
                .get(id)
                .is_some_and(|e| e.prototype_hash_id == loiter_hash && e.hp_current > 0)
        })
        .count();
    assert_eq!(
        spawned_warheads, 12,
        "Eclipse Swarm must spawn 12 targetable Low-Alt loiter warheads"
    );

    world.refresh_sensors_now();
    step_world(&mut world, 45);
    let hq_hp_after_swarm = world.entities.get(enemy_hq).unwrap().hp_current;
    let total_hq_dmg = 3500 - hq_hp_after_swarm;
    assert!(
        hq_hp_after_swarm > 0,
        "Eclipse Swarm must NOT one-shot full-HP 3500 HQ"
    );
    assert!(
        total_hq_dmg >= 600,
        "At least 7/12 warheads (<= 45% CIWS mitigation cap) must penetrate and damage HQ (dmg={total_hq_dmg})"
    );
}

#[test]
fn runtime_signature_mechanics_zero_alloc_and_lz4_snapshot_bit_identity() {
    let _guard = SIG_ALLOC_GATE.lock_test_window();
    let mut world = make_dry_world(64, 64, 20_000, 20_000);
    let _hq0 = world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 4, 4)
        .unwrap();
    let pegasus = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("atc_pegasus_drone_carrier"),
            3_000,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let volkov = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("vid_marshal_volkov"),
            3_600,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let eclipse = world
        .spawn_unit(
            0,
            prototype_hash_id_from_str("hfs_eclipse_holo_tank"),
            4_200,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();
    let _target = world
        .spawn_unit(
            1,
            prototype_hash_id_from_str("vid_ursus_era_mbt"),
            4_500,
            3_000,
            INVALID_ENTITY_ID,
        )
        .unwrap();

    world.refresh_sensors_now();
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::UseUnitAbility,
            player_slot: 0,
            primary_id: volkov,
            ..CommandHeader::default()
        },
        &[volkov],
    );
    exec_cmd(
        &mut world,
        CommandHeader {
            opcode: CommandOpcode::UseUnitAbility,
            player_slot: 0,
            primary_id: eclipse,
            ..CommandHeader::default()
        },
        &[eclipse],
    );
    step_world(&mut world, 5);
    assert!(world.entities.get(pegasus).is_some());

    // 1. Prove 0 mid-tick heap allocations across active signature mechanics
    SIG_ALLOC_GATE.reset();
    step_world(&mut world, 15);
    assert_eq!(
        SIG_ALLOC_GATE.total_alloc_ops(),
        0,
        "SimWorld::step_tick with active Pegasus DroneBay, IronBastionStim, and HoloDecoys must perform 0 heap allocations"
    );

    // 2. Prove Lz4Snapshot save/reload preserves bit-identical SplitSubHashes across 40 ticks
    let mut lz4_buf = vec![0_u8; 2_097_152];
    let written = world.write_lz4_snapshot(&mut lz4_buf);
    assert!(written > 0);
    let mut world_reloaded = make_dry_world(64, 64, 0, 0);
    assert!(world_reloaded.read_lz4_snapshot(&lz4_buf[..written as usize]));

    assert_eq!(world.compute_hashes(), world_reloaded.compute_hashes());
    step_world(&mut world, 40);
    step_world(&mut world_reloaded, 40);
    assert_eq!(
        world.compute_hashes(),
        world_reloaded.compute_hashes(),
        "Lz4Snapshot reload must stay bit-identical over active signature mechanic timers"
    );
}

fn contains_legacy_trademark(lower_text: &str) -> Option<&'static str> {
    const BANNED_LEGACY_WORDS: &[&str] = &[
        "paladin",
        "overlord",
        "comanche",
        "aurora",
        "humvee",
        "tomahawk",
        "scud",
        "kirov",
        "chronosphere",
        "command & conquer",
        "command and conquer",
        "red alert",
        "zero hour",
        "red guard",
        "jarmen kell",
        "black lotus",
        "particle cannon",
        "liberatedpixelcup",
        "universal-lpc",
    ];
    for term in BANNED_LEGACY_WORDS {
        if term.contains(' ') || term.contains('-') || term.contains('&') {
            if lower_text.contains(term) {
                return Some(term);
            }
            continue;
        }
        for tok in lower_text.split(|c: char| !c.is_ascii_alphanumeric()) {
            if tok == *term {
                return Some(term);
            }
        }
    }
    None
}

#[test]
fn audit_full_149_roster_ip_schema_and_five_pillars() {
    let root = repo_root();
    let data_dir = root.join("data");

    let atc_src = std::fs::read_to_string(data_dir.join("factions/atc.json"))
        .expect("data/factions/atc.json must exist for full 149-entity audit");
    let vid_src = std::fs::read_to_string(data_dir.join("factions/vid.json"))
        .expect("data/factions/vid.json must exist for full 149-entity audit");
    let hfs_src = std::fs::read_to_string(data_dir.join("factions/hfs.json"))
        .expect("data/factions/hfs.json must exist for full 149-entity audit");
    let neutral_src = std::fs::read_to_string(data_dir.join("neutral_and_sub_entities.json"))
        .expect("data/neutral_and_sub_entities.json must exist");
    let powers_src = std::fs::read_to_string(data_dir.join("general_powers.json"))
        .expect("data/general_powers.json must exist");
    let manifest_src = std::fs::read_to_string(data_dir.join("asset_manifest.json"))
        .expect("data/asset_manifest.json must exist");

    for (label, src) in [
        ("atc.json", &atc_src),
        ("vid.json", &vid_src),
        ("hfs.json", &hfs_src),
        ("neutral_and_sub_entities.json", &neutral_src),
        ("general_powers.json", &powers_src),
        ("asset_manifest.json", &manifest_src),
    ] {
        parse_pure_int_json(src)
            .unwrap_or_else(|e| panic!("{label} must be strictly pure-integer JSON: {e:?}"));
        let lower = src.to_ascii_lowercase();
        if let Some(hit) = contains_legacy_trademark(&lower) {
            panic!("legacy trademark term '{hit}' detected in {label}");
        }
    }

    let mut reg = FactionRegistry::new();
    for src in [&atc_src, &vid_src, &hfs_src] {
        reg.load_json_str(src, true)
            .expect("faction json must parse cleanly and pass 5 pillars");
    }
    reg.validate_full_roster_counts()
        .expect("48 armor-classified structures + 87 units across ATC/VID/HFS");
    assert_eq!(reg.factions.len(), 3);

    let manifest_doc = parse_pure_int_json(&manifest_src).expect("manifest parse");
    let manifest_entities = manifest_doc
        .get_field("entities")
        .and_then(PureIntJsonValue::as_object)
        .expect("asset_manifest.entities object");

    let mut total_doctrines: u32 = 0;
    let mut total_sub_cmdrs: u32 = 0;
    let mut total_hqs: u32 = 0;
    let mut total_sws: u32 = 0;
    let mut total_commandos: u32 = 0;
    let mut infantry_extends_frames: BTreeSet<i64> = BTreeSet::new();

    for (fid, fb) in &reg.factions {
        fb.validate_five_counter_pillars().unwrap_or_else(|e| {
            panic!("faction '{fid}' failed 5 Baseline Counter Floor audit: {e:?}")
        });
        assert_eq!(
            fb.doctrines.len(),
            3,
            "faction '{fid}' must define 3 Doctrines"
        );
        total_doctrines += fb.doctrines.len() as u32;
        assert_eq!(
            fb.sub_commanders.len(),
            3,
            "faction '{fid}' must define 3 Sub-Commanders"
        );
        total_sub_cmdrs += fb.sub_commanders.len() as u32;

        for sc in &fb.sub_commanders {
            for (k, v) in [
                ("cost_bps", sc.cost_bps),
                ("hp_bps", sc.hp_bps),
                ("damage_bps", sc.damage_bps),
                ("speed_bps", sc.speed_bps),
                ("build_time_bps", sc.build_time_bps),
            ] {
                assert!(
                    (8_500..=11_500).contains(&v),
                    "Sub-Commander '{}' field '{k}' {v} out of [8500, 11500]",
                    sc.id
                );
            }
            for (ck, &cv) in &sc.category_modifiers_bps {
                assert!(
                    (8_500..=11_500).contains(&cv),
                    "Sub-Commander '{}' modifier '{ck}' {cv} out of [8500, 11500]",
                    sc.id
                );
            }
        }

        assert_eq!(
            fb.structures.len(),
            16,
            "faction '{fid}' must have 16 structures"
        );
        let hq_count = fb.structures.values().filter(|s| s.is_hq).count();
        let sw_count = fb.structures.values().filter(|s| s.is_superweapon).count();
        assert_eq!(hq_count, 1);
        assert_eq!(sw_count, 1);
        total_hqs += hq_count as u32;
        total_sws += sw_count as u32;

        for s in fb.structures.values() {
            assert!(
                manifest_entities.contains_key(&s.id),
                "structure '{}' missing from asset_manifest.json",
                s.id
            );
            for w in &s.weapons {
                if w.emp_pulse_disable_ticks > 0 {
                    assert!((50..=80).contains(&w.emp_pulse_disable_ticks));
                }
            }
        }

        assert_eq!(fb.units.len(), 29, "faction '{fid}' must have 29 units");
        let amphib_count = fb
            .units
            .values()
            .filter(|u| u.domain == NavDomain::Amphibious)
            .count();
        assert!(
            amphib_count >= 1,
            "faction '{fid}' must include #18 Amphibious unit"
        );

        for u in fb.units.values() {
            assert!(
                !u.produced_by.is_empty(),
                "unit '{}' must declare non-empty produced_by[]",
                u.id
            );
            for prod in &u.produced_by {
                assert!(
                    fb.structures.contains_key(prod),
                    "unit '{}' produced_by '{}' missing from faction '{}' structures",
                    u.id,
                    prod,
                    fid
                );
            }
            for w in &u.weapons {
                if w.emp_pulse_disable_ticks > 0 {
                    assert!(
                        (50..=80).contains(&w.emp_pulse_disable_ticks),
                        "unit '{}' EmpPulse {} out of [50, 80]",
                        u.id,
                        w.emp_pulse_disable_ticks
                    );
                }
            }
            if u.is_commando {
                total_commandos += 1;
            }
            let me = manifest_entities
                .get(&u.id)
                .unwrap_or_else(|| panic!("unit '{}' missing from asset_manifest.json", u.id));
            if u.domain == NavDomain::Amphibious {
                let atlas_id = me
                    .get_field("atlas_id")
                    .and_then(PureIntJsonValue::as_str)
                    .unwrap_or("");
                assert_eq!(
                    atlas_id,
                    format!("{fid}_units_atlas"),
                    "Amphibious #18 '{}' must live in '{fid}_units_atlas'",
                    u.id
                );
            }
        }
    }

    let mut extends_count: u32 = 0;
    let mut base_or_excl_count: u32 = 0;
    for src in [&atc_src, &vid_src, &hfs_src] {
        let doc = parse_pure_int_json(src).unwrap();
        let units = doc
            .get_field("factions")
            .and_then(PureIntJsonValue::as_array)
            .unwrap()[0]
            .get_field("units")
            .and_then(PureIntJsonValue::as_array)
            .unwrap();
        for u in units {
            let uid = u
                .get_field("id")
                .and_then(PureIntJsonValue::as_str)
                .unwrap();
            let has_ext = u.get_field("extends").is_some();
            if has_ext {
                extends_count += 1;
            } else {
                base_or_excl_count += 1;
            }
            if matches!(
                uid,
                "atc_pathfinder_squad" | "vid_pyro_assault_guards" | "hfs_sapper_raider_cell"
            ) {
                assert!(has_ext, "infantry variant '{uid}' must use 'extends'");
                let bfi = manifest_entities
                    .get(uid)
                    .and_then(|v| v.get_field("base_frame_idx"))
                    .and_then(PureIntJsonValue::as_i64)
                    .expect("base_frame_idx on infantry extends");
                assert!(
                    infantry_extends_frames.insert(bfi),
                    "infantry extends '{uid}' must have a distinct 128-frame base_frame_idx"
                );
            }
        }
    }
    assert_eq!(
        extends_count, 18,
        "18 Sub-Commander extends units (6 per faction)"
    );
    assert_eq!(
        base_or_excl_count, 69,
        "60 base + 9 Sub-Commander exclusives = 69"
    );
    assert_eq!(total_doctrines, 9);
    assert_eq!(total_sub_cmdrs, 9);
    assert_eq!(total_hqs, 3);
    assert_eq!(total_sws, 3);
    assert_eq!(total_commandos, 3);
    assert_eq!(infantry_extends_frames.len(), 3);

    let neutral_doc = parse_pure_int_json(&neutral_src).unwrap();
    let mut neutral_total: u32 = 0;
    for k in ["neutral_entities", "sub_entities", "entities"] {
        if let Some(arr) = neutral_doc
            .get_field(k)
            .and_then(PureIntJsonValue::as_array)
        {
            neutral_total += arr.len() as u32;
            for item in arr {
                let id = item
                    .get_field("id")
                    .and_then(PureIntJsonValue::as_str)
                    .unwrap();
                assert!(
                    manifest_entities.contains_key(id),
                    "neutral/sub-entity '{id}' missing from asset_manifest.json"
                );
            }
        }
    }
    assert_eq!(
        neutral_total, 14,
        "14 neutral & sub-entities => 149/149 total"
    );

    let powers_doc = parse_pure_int_json(&powers_src).unwrap();
    assert!(
        powers_doc.as_object().is_some(),
        "general_powers.json must be valid pure-int JSON object"
    );

    let mut world = SimWorld::new(
        64,
        64,
        1,
        false,
        BalanceMatrix::canonical_v42(),
        load_canonical_sockets(),
    );
    world
        .register_faction_registry(&reg)
        .expect("full 135 faction entities register cleanly");
    let sub_cnt = world
        .register_neutral_and_sub_entities_json(&neutral_src)
        .expect("14 neutral/sub-entities register cleanly");
    assert_eq!(sub_cnt, 14);
}

#[test]
fn m07b_sub_commander_runtime_modifiers_exclusives_zero_alloc_and_lz4_snapshot() {
    let _guard = SIG_ALLOC_GATE.lock_test_window();

    let atc_src = include_str!("../../../data/factions/atc.json");
    let vid_src = include_str!("../../../data/factions/vid.json");
    let hfs_src = include_str!("../../../data/factions/hfs.json");
    let neutral_src = include_str!("../../../data/neutral_and_sub_entities.json");
    let powers_src = include_str!("../../../data/general_powers.json");

    let mut reg = FactionRegistry::new();
    reg.load_full_canonical_bundle(atc_src, vid_src, hfs_src, neutral_src, powers_src)
        .expect("full 149-entity bundle loads cleanly");

    let expected_exclusives: [(&str, &str, &str); 9] = [
        ("atc", "atc_vance_air_drone", "atc_pegasus_drone_carrier"),
        ("atc", "atc_sterling_helion_def", "atc_helios_citadel_tank"),
        ("atc", "atc_kael_specops", "atc_vortex_stealth_gunship"),
        ("vid", "vid_kozlov_heavy_air", "vid_korsar_air_cruiser"),
        (
            "vid",
            "vid_morozova_thermo_siege",
            "vid_volcano_siege_howitzer",
        ),
        ("vid", "vid_chen_arc_emp", "vid_magnetar_arc_colossus"),
        ("hfs", "hfs_rook_tunnel_swarm", "hfs_termite_assault_borer"),
        ("hfs", "hfs_nyx_ew_chameleon", "hfs_eclipse_holo_tank"),
        (
            "hfs",
            "hfs_kestrel_breach_hazmat",
            "hfs_scourge_rocket_crawler",
        ),
    ];

    for (fid, sc_id, excl_id) in expected_exclusives {
        let fb = &reg.factions[fid];
        let sc = fb
            .find_sub_commander(sc_id)
            .unwrap_or_else(|| panic!("missing sub_commander {sc_id}"));
        assert_eq!(
            sc.exclusive_prototype.as_deref(),
            Some(excl_id),
            "SubCommanderBlueprint '{sc_id}' must expose exclusive_prototype '{excl_id}'"
        );
        assert_eq!(
            fb.units[excl_id].required_sub_commander.as_deref(),
            Some(sc_id),
            "UnitBlueprint '{excl_id}' must cross-link required_sub_commander '{sc_id}'"
        );
    }

    let sockets = load_canonical_sockets();
    let balance = BalanceMatrix::canonical_v42();

    // 1. Verify all 9 Sub-Commanders apply exact cost_bps, hp_bps, damage_bps, speed_bps,
    //    build_time_bps, category_modifiers_bps, and exclusive_prototype ownership.
    for (fid, sc_id, excl_id) in expected_exclusives {
        let fb = &reg.factions[fid];
        let sc = fb.find_sub_commander(sc_id).unwrap();
        let hq_id = format!("{fid}_command_hq");
        let mcr_id = format!("{fid}_command_mcr");
        let pp_id = match fid {
            "atc" => "atc_fusion_plant",
            "vid" => "vid_reactor_core",
            "hfs" => "hfs_modular_generator",
            _ => unreachable!(),
        };
        let wf_id = format!("{fid}_war_factory");
        let af_id = format!("{fid}_tactical_airfield");
        let sc_struct_id = format!("{fid}_strategy_center");
        let mbt_id = match fid {
            "atc" => "atc_vanguard_mbt",
            "vid" => "vid_ursus_mbt",
            "hfs" => "hfs_hyena_salvage_tank",
            _ => unreachable!(),
        };
        let base_inf_id = match fid {
            "atc" => "atc_sentinel_squad",
            "vid" => "vid_shock_guards",
            "hfs" => "hfs_raider_cell",
            _ => unreachable!(),
        };

        let mut world = SimWorld::new(64, 64, 42, false, balance.clone(), sockets.clone());
        world
            .register_faction_registry(&reg)
            .expect("register full registry");
        world.economy.configure_player(
            0,
            0,
            50_000,
            prototype_hash_id_from_str(&hq_id),
            prototype_hash_id_from_str(&mcr_id),
        );
        world.economy.configure_player(
            1,
            1,
            50_000,
            prototype_hash_id_from_str("vid_command_hq"),
            prototype_hash_id_from_str("vid_command_mcr"),
        );

        assert!(world.configure_player_sub_commander(0, &reg, fid, Some(sc_id)));
        assert!(world.configure_ai_player_from_registry(
            0,
            &reg,
            Some(fid),
            AiPlayerConfig {
                difficulty: AiDifficulty::Standard,
                ..AiPlayerConfig::default()
            }
        ));
        assert!(world.configure_player_sub_commander(1, &reg, "vid", None));

        // Verify AiCatalog inherited slot 0's sub-commander and strictly filters exclusive prototypes
        let ai0 = world.ai_slot(0).unwrap();
        assert_eq!(
            ai0.config.sub_commander_hash,
            prototype_hash_id_from_str(sc_id)
        );
        for (_, other_sc_id, other_excl_id) in expected_exclusives {
            if let Some(u_entry) = ai0
                .catalog
                .find_unit(prototype_hash_id_from_str(other_excl_id))
            {
                if other_sc_id == sc_id {
                    assert!(
                        !u_entry.is_disabled_by_subcmd,
                        "Owning Sub-Commander '{sc_id}' AI catalog must allow '{other_excl_id}'"
                    );
                } else {
                    assert!(
                        u_entry.is_disabled_by_subcmd,
                        "Sub-Commander '{sc_id}' AI catalog must exclude '{other_excl_id}'"
                    );
                }
            }
        }
        // Disable AI after verifying AiCatalog so manual command assertions are isolated from AI production
        world.disable_ai_player(0);

        world
            .spawn_starting_structure(0, prototype_hash_id_from_str(&hq_id), 4, 4)
            .unwrap();
        world
            .spawn_starting_structure(0, prototype_hash_id_from_str(&wf_id), 10, 4)
            .unwrap();
        world
            .spawn_starting_structure(0, prototype_hash_id_from_str(&af_id), 16, 4)
            .unwrap();
        world
            .spawn_starting_structure(0, prototype_hash_id_from_str(&sc_struct_id), 22, 4)
            .unwrap();
        let target_bp = &reg.factions["vid"].structures["vid_command_hq"];
        let target_hq = world
            .spawn_starting_structure(1, prototype_hash_id_from_str("vid_command_hq"), 40, 40)
            .unwrap();

        // Check cost_bps & build_time_bps & hp_bps on PlaceScaffold
        let pp_hash = prototype_hash_id_from_str(pp_id);
        let pp_bp = &fb.structures[pp_id];
        let expected_pp_cost =
            (((pp_bp.cost_credits as i64) * (sc.cost_bps as i64)) / 10_000).max(1) as i32;
        let expected_pp_ticks =
            (((pp_bp.build_ticks as i64) * (sc.build_time_bps as i64)) / 10_000).max(1) as u32;
        let expected_pp_hp = (((pp_bp.max_hp as i64) * (sc.hp_bps as i64)) / 10_000).max(1) as i32;

        exec_cmd(
            &mut world,
            CommandHeader {
                opcode: CommandOpcode::PlaceScaffold,
                player_slot: 0,
                primary_id: pp_hash,
                target_x_cm: 6 * 300,
                target_y_cm: 10 * 300,
                ..CommandHeader::default()
            },
            &[],
        );
        let sc0 = world.economy.players[0].scaffolds[0];
        assert!(sc0.active, "{sc_id} scaffold must place");
        assert_eq!(
            sc0.total_cost_credits, expected_pp_cost,
            "{sc_id} scaffold cost_bps mismatch"
        );
        assert_eq!(
            sc0.total_work_bps_ticks,
            expected_pp_ticks * 10_000,
            "{sc_id} scaffold build_time_bps mismatch"
        );
        let sc_ent = world.entities.get(sc0.entity_id).unwrap();
        assert_eq!(
            sc_ent.hp_max_effective, expected_pp_hp,
            "{sc_id} structure hp_bps mismatch"
        );

        // Check cost_bps + category_modifiers_bps + build_time_bps + exclusive_prototype on EnqueueOrCancelUnit
        let excl_hash = prototype_hash_id_from_str(excl_id);
        let excl_bp = &fb.units[excl_id];
        let cat_key = match excl_bp.production_category {
            core_sim::ProductionCategory::Infantry => "Infantry",
            core_sim::ProductionCategory::Vehicles => "Vehicles",
            core_sim::ProductionCategory::Air => "Air",
            core_sim::ProductionCategory::Naval => "Naval",
        };
        let cat_mod = sc
            .category_modifiers_bps
            .get(cat_key)
            .copied()
            .unwrap_or(10_000);
        let expected_excl_cost = ((((excl_bp.cost_credits as i64) * (cat_mod as i64)) / 10_000)
            * (sc.cost_bps as i64)
            / 10_000)
            .max(1) as i32;
        let expected_excl_ticks =
            (((excl_bp.build_ticks as i64) * (sc.build_time_bps as i64)) / 10_000).max(1) as u32;

        exec_cmd(
            &mut world,
            CommandHeader {
                opcode: CommandOpcode::EnqueueOrCancelUnit,
                player_slot: 0,
                primary_id: excl_hash,
                ..CommandHeader::default()
            },
            &[],
        );
        let mut found_q = None;
        let mut qi: u32 = 0;
        while qi < world.economy.producer_queue_count {
            let pq = &world.economy.producer_queues[qi as usize];
            if pq.active && pq.owner_slot == 0 {
                let mut k: u32 = 0;
                while k < (pq.queue_len as u32) {
                    if pq.items[k as usize].unit_proto_hash == excl_hash {
                        found_q = Some(pq.items[k as usize]);
                        break;
                    }
                    k += 1;
                }
            }
            if found_q.is_some() {
                break;
            }
            qi += 1;
        }
        let queued = found_q.unwrap_or_else(|| {
            panic!("Owning Sub-Commander '{sc_id}' must be able to enqueue '{excl_id}'")
        });
        assert_eq!(queued.unit_proto_hash, excl_hash);
        assert_eq!(
            queued.total_cost_credits, expected_excl_cost,
            "{sc_id} unit cost_bps + category_modifiers_bps mismatch"
        );
        assert_eq!(
            queued.total_work_bps_ticks,
            expected_excl_ticks * 10_000,
            "{sc_id} unit build_time_bps mismatch"
        );

        // Verify OTHER Sub-Commanders of the SAME faction AND Base Faction (None) are REJECTED for `excl_id`
        for (_, other_sc_id, _) in expected_exclusives {
            if other_sc_id != sc_id && fb.find_sub_commander(other_sc_id).is_some() {
                assert!(world.configure_player_sub_commander(0, &reg, fid, Some(other_sc_id)));
                let err = world
                    .economy
                    .apply_command(
                        &CommandHeader {
                            opcode: CommandOpcode::EnqueueOrCancelUnit,
                            player_slot: 0,
                            primary_id: excl_hash,
                            ..CommandHeader::default()
                        },
                        world.tick,
                        &mut world.entities,
                        &mut world.terrain,
                        &world.sockets,
                    )
                    .unwrap_err();
                assert_eq!(
                    err,
                    EconomyCommandError::PrototypeRestrictedBySubCommander(excl_hash),
                    "Sub-Commander '{other_sc_id}' must NOT be able to produce '{excl_id}'"
                );
            }
        }
        assert!(world.configure_player_sub_commander(0, &reg, fid, None));
        let base_err = world
            .economy
            .apply_command(
                &CommandHeader {
                    opcode: CommandOpcode::EnqueueOrCancelUnit,
                    player_slot: 0,
                    primary_id: excl_hash,
                    ..CommandHeader::default()
                },
                world.tick,
                &mut world.entities,
                &mut world.terrain,
                &world.sockets,
            )
            .unwrap_err();
        assert_eq!(
            base_err,
            EconomyCommandError::PrototypeRestrictedBySubCommander(excl_hash),
            "Base faction '{fid}' must NOT be able to produce exclusive '{excl_id}'"
        );

        // Re-apply sc_id and verify hp_bps, speed_bps, and damage_bps on spawned units
        assert!(world.configure_player_sub_commander(0, &reg, fid, Some(sc_id)));
        let mbt_hash = prototype_hash_id_from_str(mbt_id);
        let mbt_bp = &fb.units[mbt_id];
        let expected_mbt_hp =
            (((mbt_bp.max_hp as i64) * (sc.hp_bps as i64)) / 10_000).max(1) as i32;
        let expected_mbt_spd =
            (((mbt_bp.speed_cm_per_sec as i64) * (sc.speed_bps as i64)) / 10_000).max(1) as i32;

        let u0 = world
            .spawn_unit(0, mbt_hash, 6_000, 6_000, INVALID_ENTITY_ID)
            .unwrap();
        let u0_snap = world.entities.get(u0).unwrap();
        assert_eq!(
            u0_snap.hp_max_effective, expected_mbt_hp,
            "{sc_id} unit hp_bps mismatch"
        );
        assert_eq!(u0_snap.hp_current, expected_mbt_hp);
        assert_eq!(
            u0_snap.base_speed_cm_per_sec, expected_mbt_spd,
            "{sc_id} unit speed_bps mismatch"
        );
        assert_eq!(u0_snap.effective_speed_cm_per_sec(), expected_mbt_spd);
        assert_eq!(
            world.rvo.agent_by_id(u0).unwrap().max_speed_cm_ps,
            expected_mbt_spd.max(100)
        );

        // Verify damage_bps in live combat vs an un-buffed Slot 1 target
        let target_pos = world
            .entities
            .get(target_hq)
            .map(|e| (e.pos_x_cm, e.pos_y_cm))
            .unwrap();
        let shooter_inf = world
            .spawn_unit(
                0,
                prototype_hash_id_from_str(base_inf_id),
                target_pos.0 - 900,
                target_pos.1,
                INVALID_ENTITY_ID,
            )
            .unwrap();
        let inf_bp = &fb.units[base_inf_id];
        let w0 = &inf_bp.weapons[0];
        let scaled_raw_dmg =
            (((w0.damage_hp as i64) * (sc.damage_bps as i64)) / 10_000).max(1) as i32;
        let expected_single_hit_dmg = BalanceMatrix::apply_multiplier_damage(
            scaled_raw_dmg,
            balance.base_multiplier_bps(w0.damage_type, target_bp.armor_class),
        );

        // Disable AI on slot 0 for deterministic single-shot measurement
        world.disable_ai_player(0);
        world.refresh_sensors_now();
        exec_cmd(
            &mut world,
            CommandHeader {
                opcode: CommandOpcode::AttackEntity,
                player_slot: 0,
                target_entity_id: target_hq,
                ..CommandHeader::default()
            },
            &[shooter_inf],
        );
        let hp_before = world.entities.get(target_hq).unwrap().hp_current;
        let mut dmg_dealt = 0;
        for _ in 0..25 {
            world.step_tick(&[]);
            let hp_now = world.entities.get(target_hq).unwrap().hp_current;
            if hp_now < hp_before {
                dmg_dealt = hp_before - hp_now;
                break;
            }
        }
        assert!(
            dmg_dealt >= expected_single_hit_dmg,
            "{sc_id} damage_bps={} must scale weapon impact damage (expected >= {expected_single_hit_dmg}, got {dmg_dealt})",
            sc.damage_bps
        );
    }

    // 2. Zero-Allocation step_tick + Bit-Exact Lz4Snapshot Save/Reload with active Sub-Commanders
    let mut world = SimWorld::new(64, 64, 98765, false, balance, sockets);
    world.register_faction_registry(&reg).unwrap();
    world.economy.configure_player(
        0,
        0,
        15_000,
        prototype_hash_id_from_str("vid_command_hq"),
        prototype_hash_id_from_str("vid_command_mcr"),
    );
    world.economy.configure_player(
        1,
        1,
        15_000,
        prototype_hash_id_from_str("hfs_command_hq"),
        prototype_hash_id_from_str("hfs_command_mcr"),
    );
    assert!(world.configure_ai_player_with_sub_commander(
        0,
        &reg,
        Some("vid"),
        Some("vid_morozova_thermo_siege"),
        AiPlayerConfig {
            difficulty: AiDifficulty::Adaptive,
            ..AiPlayerConfig::default()
        }
    ));
    assert!(world.configure_ai_player_with_sub_commander(
        1,
        &reg,
        Some("hfs"),
        Some("hfs_nyx_ew_chameleon"),
        AiPlayerConfig {
            difficulty: AiDifficulty::Adaptive,
            ..AiPlayerConfig::default()
        }
    ));
    world
        .spawn_starting_structure(0, prototype_hash_id_from_str("vid_command_hq"), 6, 6)
        .unwrap();
    world
        .spawn_starting_structure(1, prototype_hash_id_from_str("hfs_command_hq"), 52, 52)
        .unwrap();
    world.spawn_supply_node(4, 10, 36_000, false).unwrap();
    world.spawn_supply_node(54, 48, 36_000, false).unwrap();
    world.refresh_sensors_now();

    step_world(&mut world, 20);

    SIG_ALLOC_GATE.reset();
    step_world(&mut world, 30);
    assert_eq!(
        SIG_ALLOC_GATE.total_alloc_ops(),
        0,
        "SimWorld::step_tick with active Sub-Commanders & AI must perform 0 heap allocations"
    );

    let mut snap_buf = vec![0_u8; 2_097_152];
    let snap_len = world.write_lz4_snapshot(&mut snap_buf);
    assert!(snap_len > 0);

    let mut reloaded = SimWorld::new(
        64,
        64,
        0,
        false,
        BalanceMatrix::canonical_v42(),
        load_canonical_sockets(),
    );
    reloaded.register_faction_registry(&reg).unwrap();
    assert!(reloaded.read_lz4_snapshot(&snap_buf[..snap_len as usize]));
    assert_eq!(world.compute_hashes(), reloaded.compute_hashes());
    assert_eq!(
        reloaded.economy.players[0].sub_commander,
        world.economy.players[0].sub_commander
    );
    assert_eq!(
        reloaded.economy.players[1].sub_commander,
        world.economy.players[1].sub_commander
    );

    // Confirm exclusive prototype enforcement survives Lz4Snapshot reload!
    let other_excl = prototype_hash_id_from_str("vid_korsar_air_cruiser");
    assert_eq!(
        reloaded.economy.apply_command(
            &CommandHeader {
                opcode: CommandOpcode::EnqueueOrCancelUnit,
                player_slot: 0,
                primary_id: other_excl,
                ..CommandHeader::default()
            },
            reloaded.tick,
            &mut reloaded.entities,
            &mut reloaded.terrain,
            &reloaded.sockets,
        ),
        Err(EconomyCommandError::PrototypeRestrictedBySubCommander(
            other_excl
        ))
    );

    step_world(&mut world, 40);
    step_world(&mut reloaded, 40);
    assert_eq!(
        world.compute_hashes(),
        reloaded.compute_hashes(),
        "Lz4Snapshot save/reload with active Sub-Commanders must remain bit-identical across 40 ticks"
    );
}

#[test]
fn m07b_sub_commander_disabled_units_and_ai_catalog_filtering() {
    let _guard = SIG_ALLOC_GATE.lock_test_window();

    let json_with_disabled = r#"{
      "faction_id": "atc",
      "structures": [
        { "id": "atc_command_hq", "armor_class": "Structure_Reinforced", "is_hq": true, "stealth_detect_radius_cm": 3000 },
        { "id": "atc_war_factory", "armor_class": "Structure_Reinforced", "is_war_factory": true }
      ],
      "units": [
        {
          "id": "atc_sentinel_squad",
          "armor_class": "Infantry_Unarmored",
          "cost_credits": 250,
          "build_ticks": 20,
          "speed_cm_per_sec": 420,
          "stealth_detect_radius_cm": 2400,
          "produced_by": ["atc_command_hq"],
          "weapons": [{ "damage_type": "SmallArms_MG", "damage_hp": 25, "can_target_ground": true }]
        },
        {
          "id": "atc_vanguard_mbt",
          "armor_class": "Heavy_Armor",
          "cost_credits": 1000,
          "build_ticks": 100,
          "speed_cm_per_sec": 550,
          "produced_by": ["atc_war_factory"],
          "weapons": [
            { "damage_type": "AT_Kinetic_AP", "damage_hp": 120, "clears_cover": true, "can_target_ground": true },
            { "damage_type": "Flak_SAM_AA", "damage_hp": 60, "can_target_ground": false, "can_target_low_alt": true, "can_target_high_alt": true }
          ]
        },
        {
          "id": "atc_disabled_tank",
          "armor_class": "Heavy_Armor",
          "cost_credits": 900,
          "build_ticks": 80,
          "speed_cm_per_sec": 600,
          "produced_by": ["atc_war_factory"],
          "weapons": [{ "damage_type": "AT_Kinetic_AP", "damage_hp": 100, "can_target_ground": true }]
        },
        {
          "id": "atc_exclusive_tank",
          "armor_class": "Heavy_Armor",
          "cost_credits": 1500,
          "build_ticks": 120,
          "speed_cm_per_sec": 500,
          "produced_by": ["atc_war_factory"],
          "required_sub_commander": "atc_test_cmdr",
          "weapons": [{ "damage_type": "Helion_Arc_Energy", "damage_hp": 180, "can_target_ground": true }]
        }
      ],
      "sub_commanders": [
        {
          "id": "atc_test_cmdr",
          "cost_bps": 9000,
          "hp_bps": 11000,
          "damage_bps": 11500,
          "speed_bps": 10500,
          "build_time_bps": 8500,
          "disabled_units": ["atc_disabled_tank"]
        }
      ]
    }"#;

    let mut reg = FactionRegistry::new();
    reg.load_json_str(json_with_disabled, true)
        .expect("synthetic faction with disabled_units & required_sub_commander must pass");
    assert_eq!(
        reg.factions["atc"].sub_commanders[0]
            .exclusive_prototype
            .as_deref(),
        Some("atc_exclusive_tank")
    );

    let mut world = SimWorld::new(
        64,
        64,
        77,
        false,
        BalanceMatrix::canonical_v42(),
        load_canonical_sockets(),
    );
    world.register_faction_registry(&reg).unwrap();
    world.economy.configure_player(
        0,
        0,
        10_000,
        prototype_hash_id_from_str("atc_command_hq"),
        prototype_hash_id_from_str("atc_command_hq"),
    );
    world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_command_hq"), 4, 4)
        .unwrap();
    world
        .spawn_starting_structure(0, prototype_hash_id_from_str("atc_war_factory"), 10, 4)
        .unwrap();

    assert!(world.configure_ai_player_with_sub_commander(
        0,
        &reg,
        Some("atc"),
        Some("atc_test_cmdr"),
        AiPlayerConfig::default()
    ));

    let disabled_hash = prototype_hash_id_from_str("atc_disabled_tank");
    let excl_hash = prototype_hash_id_from_str("atc_exclusive_tank");

    // Disabled unit rejected at runtime & excluded from AiCatalog
    assert_eq!(
        world.economy.apply_command(
            &CommandHeader {
                opcode: CommandOpcode::EnqueueOrCancelUnit,
                player_slot: 0,
                primary_id: disabled_hash,
                ..CommandHeader::default()
            },
            world.tick,
            &mut world.entities,
            &mut world.terrain,
            &world.sockets,
        ),
        Err(EconomyCommandError::PrototypeRestrictedBySubCommander(
            disabled_hash
        ))
    );
    let ai0 = world.ai_slot(0).unwrap();
    assert!(
        ai0.catalog
            .find_unit(disabled_hash)
            .unwrap()
            .is_disabled_by_subcmd
    );
    assert!(
        !ai0.catalog
            .find_unit(excl_hash)
            .unwrap()
            .is_disabled_by_subcmd
    );

    // Owning Sub-Commander can queue its exclusive prototype
    assert!(
        world
            .economy
            .apply_command(
                &CommandHeader {
                    opcode: CommandOpcode::EnqueueOrCancelUnit,
                    player_slot: 0,
                    primary_id: excl_hash,
                    ..CommandHeader::default()
                },
                world.tick,
                &mut world.entities,
                &mut world.terrain,
                &world.sockets,
            )
            .is_ok()
    );
}
