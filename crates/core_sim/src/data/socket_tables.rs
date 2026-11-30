use alloc::collections::BTreeMap;
use alloc::string::String;

use crate::data::pure_int_json::{PureIntJsonError, PureIntJsonValue, parse_pure_int_json};
use crate::math::fixed64::Fixed64;
use crate::math::lut_trig::{cos_cdeg, normalize_cdeg, sin_cdeg};

pub const CANONICAL_SOUTH_FACING_CDEG: i16 = 9_000;
pub const CANONICAL_VOXEL_SIZE_CM: i32 = 10;
pub const CANONICAL_TUNNEL_MAX_BORE_DIST_CM: i32 = 14_400;
pub const CANONICAL_TUNNEL_MIN_ENEMY_HQ_DIST_CM: i32 = 3_000;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct OffsetCm3 {
    pub x_cm: i32,
    pub y_cm: i32,
    pub z_cm: i32,
}

impl OffsetCm3 {
    pub const fn new(x_cm: i32, y_cm: i32, z_cm: i32) -> Self {
        Self { x_cm, y_cm, z_cm }
    }

    /// Rotates an Entity-Center `[0, 0, 0]` socket authored for canonical South forward
    /// (`+9000 cdeg = +Y`) into world `_cm` coordinates for an entity at `(origin_x_cm, origin_y_cm, origin_z_cm)`
    /// with heading `entity_yaw_cdeg`.
    pub fn to_world_cm(
        self,
        origin_x_cm: i32,
        origin_y_cm: i32,
        origin_z_cm: i32,
        entity_yaw_cdeg: i16,
    ) -> Self {
        let delta_cdeg =
            normalize_cdeg((entity_yaw_cdeg as i32) - (CANONICAL_SOUTH_FACING_CDEG as i32));
        if delta_cdeg == 0 {
            return Self {
                x_cm: origin_x_cm.saturating_add(self.x_cm),
                y_cm: origin_y_cm.saturating_add(self.y_cm),
                z_cm: origin_z_cm.saturating_add(self.z_cm),
            };
        }
        let c = cos_cdeg(delta_cdeg as i32);
        let s = sin_cdeg(delta_cdeg as i32);
        let lx = Fixed64::from_cm(self.x_cm);
        let ly = Fixed64::from_cm(self.y_cm);
        let rx = lx.mul(c).saturating_sub(ly.mul(s)).to_cm_trunc() as i32;
        let ry = lx.mul(s).saturating_add(ly.mul(c)).to_cm_trunc() as i32;
        Self {
            x_cm: origin_x_cm.saturating_add(rx),
            y_cm: origin_y_cm.saturating_add(ry),
            z_cm: origin_z_cm.saturating_add(self.z_cm),
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AabbCm3 {
    pub min_cm: OffsetCm3,
    pub max_cm: OffsetCm3,
}

impl AabbCm3 {
    pub const fn contains_local(&self, p: OffsetCm3) -> bool {
        p.x_cm >= self.min_cm.x_cm
            && p.x_cm <= self.max_cm.x_cm
            && p.y_cm >= self.min_cm.y_cm
            && p.y_cm <= self.max_cm.y_cm
            && p.z_cm >= self.min_cm.z_cm
            && p.z_cm <= self.max_cm.z_cm
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct RefineryBaySocket {
    pub bay_index: u8,
    pub queue_staging_cm: OffsetCm3,
    pub approach_cm: OffsetCm3,
    pub dock_slot_cm: OffsetCm3,
    pub exit_cm: OffsetCm3,
    pub crane_cm: OffsetCm3,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RefineryDockSpec {
    pub footprint_tiles: [u8; 2],
    pub facing_cdeg: i16,
    pub apron_rvo_zone_cm: AabbCm3,
    pub harvester_rvo_mass: u8,
    pub gather_chunk_credits: i32,
    pub gather_ticks: u16,
    pub rich_ore_bonus_bps: i32,
    pub unload_ticks: u16,
    pub bays: [RefineryBaySocket; 2],
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SupplySlotSocket {
    pub slot_index: u8,
    pub approach_cm: OffsetCm3,
    pub harvest_slot_cm: OffsetCm3,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SupplyNodeSocketSpec {
    pub footprint_tiles: [u8; 2],
    pub slots: [SupplySlotSocket; 3],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TunnelNodeSocketSpec {
    pub allowed_entity_id: String,
    pub footprint_tiles: [u8; 2],
    pub facing_cdeg: i16,
    pub portal_center_cm: OffsetCm3,
    pub emerge_clip_z_cm: i32,
    pub exit_primary_cm: OffsetCm3,
    pub exit_fallback_arc_cm: [OffsetCm3; 5],
    pub fireports_cm: [OffsetCm3; 4],
    pub pocket_cap: u8,
    pub exit_throttle_ticks: u16,
    pub forward_drill_ticks: u16,
    pub min_enemy_hq_dist_cm: i32,
    pub max_bore_dist_cm: i32,
    pub forbid_deep_naval_crossing: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GarrisonFireportsSpec {
    pub exit_primary_cm: OffsetCm3,
    pub exit_fallback_arc_cm: [OffsetCm3; 4],
    pub flag_socket_cm: OffsetCm3,
    pub base_2x2_ports_cm: [OffsetCm3; 6],
    pub civ_garrison_3x3_scale_bps: i32,
    pub scaled_3x3_ports_cm: [OffsetCm3; 6],
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TransportFireportsSpec {
    pub ifv_exit_primary_cm: OffsetCm3,
    pub ifv_exit_fallback_arc_cm: [OffsetCm3; 2],
    pub fireport_2_cm: [OffsetCm3; 2],
    pub fireport_1_cm: [OffsetCm3; 1],
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RolloutLaneSpec {
    pub footprint_tiles: [u8; 2],
    pub facing_cdeg: i16,
    pub rollout_origin_cm: OffsetCm3,
    pub exit_primary_cm: OffsetCm3,
    pub exit_fallback_arc_cm: [OffsetCm3; 3],
    pub repair_aura_radius_cm: i32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ProductionRolloutsSpec {
    pub war_factory: RolloutLaneSpec,
    pub barracks: RolloutLaneSpec,
    pub shipyard: RolloutLaneSpec,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AirfieldPadSocket {
    pub pad_index: u8,
    pub park_cm: OffsetCm3,
    pub rearm_cm: OffsetCm3,
    pub taxi_entry_cm: OffsetCm3,
    pub runway_start_cm: OffsetCm3,
    pub runway_end_cm: OffsetCm3,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TacticalAirfieldSocketSpec {
    pub footprint_tiles: [u8; 2],
    pub heading_cdeg: i16,
    pub sequential_takeoff_stagger_ticks: u16,
    pub orphan_loiter_radius_cm: i32,
    pub air_repair_aura_radius_cm: i32,
    pub low_alt_cruise_z_cm: i32,
    pub high_alt_cruise_z_cm: i32,
    pub radar_tower_cm: OffsetCm3,
    pub pads: [AirfieldPadSocket; 4],
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum SocketProfileKind {
    RefineryHarvesterDock = 0,
    SupplyNodeSlots = 1,
    TunnelNetworkNode = 2,
    GarrisonFireports2x2 = 3,
    GarrisonFireports3x3 = 4,
    TransportFireport2 = 5,
    TransportFireport1 = 6,
    WarFactoryRollout = 7,
    BarracksSpawn = 8,
    ShipyardSlipway = 9,
    TacticalAirfield4Pad = 10,
}

impl SocketProfileKind {
    pub fn from_canonical_str(s: &str) -> Option<Self> {
        match s {
            "refinery_harvester_dock" => Some(Self::RefineryHarvesterDock),
            "supply_node_slots" => Some(Self::SupplyNodeSlots),
            "tunnel_network_node" => Some(Self::TunnelNetworkNode),
            "garrison_fireports_2x2" => Some(Self::GarrisonFireports2x2),
            "garrison_fireports_3x3" => Some(Self::GarrisonFireports3x3),
            "transport_fireport_2" => Some(Self::TransportFireport2),
            "transport_fireport_1" => Some(Self::TransportFireport1),
            "war_factory_rollout" => Some(Self::WarFactoryRollout),
            "barracks_spawn" => Some(Self::BarracksSpawn),
            "shipyard_slipway" => Some(Self::ShipyardSlipway),
            "tactical_airfield_4pad" => Some(Self::TacticalAirfield4Pad),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SocketTablesError {
    JsonParse(PureIntJsonError),
    InvalidHeaderConstants,
    InvalidRefineryDock,
    InvalidSupplyNodeSlots,
    InvalidTunnelNodeSpec,
    InvalidGarrisonFireports,
    InvalidTransportFireports,
    InvalidProductionRollouts,
    InvalidTacticalAirfield,
    AirfieldPadBackwardTaxi { pad_index: u8 },
    InvalidEntitySocketBinding,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SocketTables {
    pub schema_version: i32,
    pub voxel_size_cm: i32,
    pub south_forward_cdeg: i16,
    pub refinery: RefineryDockSpec,
    pub supply_node: SupplyNodeSocketSpec,
    pub tunnel_node: TunnelNodeSocketSpec,
    pub garrison: GarrisonFireportsSpec,
    pub transport: TransportFireportsSpec,
    pub rollouts: ProductionRolloutsSpec,
    pub airfield: TacticalAirfieldSocketSpec,
    pub entity_bindings: BTreeMap<String, SocketProfileKind>,
}

fn parse_offset3(val: Option<&PureIntJsonValue>) -> Option<OffsetCm3> {
    let arr = val?.as_array()?;
    if (arr.len() as u32) != 3 {
        return None;
    }
    Some(OffsetCm3 {
        x_cm: arr[0].as_i32()?,
        y_cm: arr[1].as_i32()?,
        z_cm: arr[2].as_i32()?,
    })
}

fn parse_footprint2(val: Option<&PureIntJsonValue>) -> Option<[u8; 2]> {
    let arr = val?.as_array()?;
    if (arr.len() as u32) != 2 {
        return None;
    }
    let w = u8::try_from(arr[0].as_u32()?).ok()?;
    let h = u8::try_from(arr[1].as_u32()?).ok()?;
    if w == 0 || h == 0 {
        return None;
    }
    Some([w, h])
}

impl SocketTables {
    pub fn canonical_v42() -> Self {
        let mut entity_bindings = BTreeMap::new();
        for id in [
            "atc_supply_refinery",
            "vid_supply_refinery",
            "hfs_supply_refinery",
        ] {
            entity_bindings.insert(String::from(id), SocketProfileKind::RefineryHarvesterDock);
        }
        for id in ["neutral_ore_standard", "neutral_ore_rich"] {
            entity_bindings.insert(String::from(id), SocketProfileKind::SupplyNodeSlots);
        }
        entity_bindings.insert(
            String::from("hfs_tbm_tunnel_hub"),
            SocketProfileKind::TunnelNetworkNode,
        );
        for id in [
            "atc_garrison_bunker",
            "vid_garrison_bunker",
            "civ_garrison_2x2",
        ] {
            entity_bindings.insert(String::from(id), SocketProfileKind::GarrisonFireports2x2);
        }
        entity_bindings.insert(
            String::from("civ_garrison_3x3"),
            SocketProfileKind::GarrisonFireports3x3,
        );
        for id in [
            "atc_striker_ifv",
            "vid_bulwark_apc",
            "hfs_nomad_gun_rig",
            "vid_bulwark_mortar_apc",
            "hfs_nomad_rocket_rig",
        ] {
            entity_bindings.insert(String::from(id), SocketProfileKind::TransportFireport2);
        }
        for id in [
            "atc_striker_ciws_ifv",
            "atc_riptide_hover_ifv",
            "vid_kraken_amphib_apc",
            "hfs_barracuda_hover_skiff",
        ] {
            entity_bindings.insert(String::from(id), SocketProfileKind::TransportFireport1);
        }
        for id in ["atc_war_factory", "vid_war_factory", "hfs_war_factory"] {
            entity_bindings.insert(String::from(id), SocketProfileKind::WarFactoryRollout);
        }
        for id in [
            "atc_infantry_barracks",
            "vid_infantry_barracks",
            "hfs_infantry_barracks",
        ] {
            entity_bindings.insert(String::from(id), SocketProfileKind::BarracksSpawn);
        }
        for id in [
            "atc_naval_shipyard",
            "vid_naval_shipyard",
            "hfs_naval_shipyard",
        ] {
            entity_bindings.insert(String::from(id), SocketProfileKind::ShipyardSlipway);
        }
        for id in [
            "atc_tactical_airfield",
            "vid_tactical_airfield",
            "hfs_tactical_airfield",
        ] {
            entity_bindings.insert(String::from(id), SocketProfileKind::TacticalAirfield4Pad);
        }

        Self {
            schema_version: 4,
            voxel_size_cm: CANONICAL_VOXEL_SIZE_CM,
            south_forward_cdeg: CANONICAL_SOUTH_FACING_CDEG,
            refinery: RefineryDockSpec {
                footprint_tiles: [3, 3],
                facing_cdeg: CANONICAL_SOUTH_FACING_CDEG,
                apron_rvo_zone_cm: AabbCm3 {
                    min_cm: OffsetCm3::new(-450, 300, 0),
                    max_cm: OffsetCm3::new(450, 800, 0),
                },
                harvester_rvo_mass: 6,
                gather_chunk_credits: 600,
                gather_ticks: 80,
                rich_ore_bonus_bps: 12_500,
                unload_ticks: 30,
                bays: [
                    RefineryBaySocket {
                        bay_index: 0,
                        queue_staging_cm: OffsetCm3::new(-200, 670, 0),
                        approach_cm: OffsetCm3::new(-200, 490, 0),
                        dock_slot_cm: OffsetCm3::new(-200, 250, 20),
                        exit_cm: OffsetCm3::new(-310, 610, 0),
                        crane_cm: OffsetCm3::new(-200, 130, 340),
                    },
                    RefineryBaySocket {
                        bay_index: 1,
                        queue_staging_cm: OffsetCm3::new(200, 670, 0),
                        approach_cm: OffsetCm3::new(200, 490, 0),
                        dock_slot_cm: OffsetCm3::new(200, 250, 20),
                        exit_cm: OffsetCm3::new(310, 610, 0),
                        crane_cm: OffsetCm3::new(200, 130, 340),
                    },
                ],
            },
            supply_node: SupplyNodeSocketSpec {
                footprint_tiles: [1, 1],
                slots: [
                    SupplySlotSocket {
                        slot_index: 0,
                        approach_cm: OffsetCm3::new(0, 350, 0),
                        harvest_slot_cm: OffsetCm3::new(0, 210, 0),
                    },
                    SupplySlotSocket {
                        slot_index: 1,
                        approach_cm: OffsetCm3::new(350, 0, 0),
                        harvest_slot_cm: OffsetCm3::new(210, 0, 0),
                    },
                    SupplySlotSocket {
                        slot_index: 2,
                        approach_cm: OffsetCm3::new(-350, 0, 0),
                        harvest_slot_cm: OffsetCm3::new(-210, 0, 0),
                    },
                ],
            },
            tunnel_node: TunnelNodeSocketSpec {
                allowed_entity_id: String::from("hfs_tbm_tunnel_hub"),
                footprint_tiles: [2, 2],
                facing_cdeg: CANONICAL_SOUTH_FACING_CDEG,
                portal_center_cm: OffsetCm3::new(0, 0, 40),
                emerge_clip_z_cm: 40,
                exit_primary_cm: OffsetCm3::new(0, 380, 0),
                exit_fallback_arc_cm: [
                    OffsetCm3::new(-180, 360, 0),
                    OffsetCm3::new(180, 360, 0),
                    OffsetCm3::new(-380, 140, 0),
                    OffsetCm3::new(380, 140, 0),
                    OffsetCm3::new(0, -380, 0),
                ],
                fireports_cm: [
                    OffsetCm3::new(0, 240, 140),
                    OffsetCm3::new(240, 0, 140),
                    OffsetCm3::new(0, -240, 140),
                    OffsetCm3::new(-240, 0, 140),
                ],
                pocket_cap: 12,
                exit_throttle_ticks: 12,
                forward_drill_ticks: 280,
                min_enemy_hq_dist_cm: CANONICAL_TUNNEL_MIN_ENEMY_HQ_DIST_CM,
                max_bore_dist_cm: CANONICAL_TUNNEL_MAX_BORE_DIST_CM,
                forbid_deep_naval_crossing: true,
            },
            garrison: GarrisonFireportsSpec {
                exit_primary_cm: OffsetCm3::new(0, 380, 0),
                exit_fallback_arc_cm: [
                    OffsetCm3::new(-160, 380, 0),
                    OffsetCm3::new(160, 380, 0),
                    OffsetCm3::new(380, 0, 0),
                    OffsetCm3::new(-380, 0, 0),
                ],
                flag_socket_cm: OffsetCm3::new(0, 0, 360),
                base_2x2_ports_cm: [
                    OffsetCm3::new(0, 260, 180),
                    OffsetCm3::new(260, 0, 180),
                    OffsetCm3::new(0, -260, 180),
                    OffsetCm3::new(-260, 0, 180),
                    OffsetCm3::new(180, 180, 180),
                    OffsetCm3::new(-180, 180, 180),
                ],
                civ_garrison_3x3_scale_bps: 15_000,
                scaled_3x3_ports_cm: [
                    OffsetCm3::new(0, 390, 270),
                    OffsetCm3::new(390, 0, 270),
                    OffsetCm3::new(0, -390, 270),
                    OffsetCm3::new(-390, 0, 270),
                    OffsetCm3::new(270, 270, 270),
                    OffsetCm3::new(-270, 270, 270),
                ],
            },
            transport: TransportFireportsSpec {
                ifv_exit_primary_cm: OffsetCm3::new(0, -260, 0),
                ifv_exit_fallback_arc_cm: [
                    OffsetCm3::new(-180, -220, 0),
                    OffsetCm3::new(180, -220, 0),
                ],
                fireport_2_cm: [OffsetCm3::new(-100, 80, 140), OffsetCm3::new(100, 80, 140)],
                fireport_1_cm: [OffsetCm3::new(0, 80, 140)],
            },
            rollouts: ProductionRolloutsSpec {
                war_factory: RolloutLaneSpec {
                    footprint_tiles: [3, 3],
                    facing_cdeg: CANONICAL_SOUTH_FACING_CDEG,
                    rollout_origin_cm: OffsetCm3::new(0, 0, 20),
                    exit_primary_cm: OffsetCm3::new(0, 530, 0),
                    exit_fallback_arc_cm: [
                        OffsetCm3::new(-210, 530, 0),
                        OffsetCm3::new(210, 530, 0),
                        OffsetCm3::new(0, 690, 0),
                    ],
                    repair_aura_radius_cm: 900,
                },
                barracks: RolloutLaneSpec {
                    footprint_tiles: [2, 2],
                    facing_cdeg: CANONICAL_SOUTH_FACING_CDEG,
                    rollout_origin_cm: OffsetCm3::new(0, 0, 0),
                    exit_primary_cm: OffsetCm3::new(0, 380, 0),
                    exit_fallback_arc_cm: [
                        OffsetCm3::new(-160, 380, 0),
                        OffsetCm3::new(160, 380, 0),
                        OffsetCm3::new(0, 520, 0),
                    ],
                    repair_aura_radius_cm: 0,
                },
                shipyard: RolloutLaneSpec {
                    footprint_tiles: [4, 4],
                    facing_cdeg: CANONICAL_SOUTH_FACING_CDEG,
                    rollout_origin_cm: OffsetCm3::new(0, -40, 0),
                    exit_primary_cm: OffsetCm3::new(0, 680, 0),
                    exit_fallback_arc_cm: [
                        OffsetCm3::new(-240, 680, 0),
                        OffsetCm3::new(240, 680, 0),
                        OffsetCm3::new(0, 680, 0),
                    ],
                    repair_aura_radius_cm: 900,
                },
            },
            airfield: TacticalAirfieldSocketSpec {
                footprint_tiles: [4, 4],
                heading_cdeg: CANONICAL_SOUTH_FACING_CDEG,
                sequential_takeoff_stagger_ticks: 12,
                orphan_loiter_radius_cm: 1_350,
                air_repair_aura_radius_cm: 900,
                low_alt_cruise_z_cm: 450,
                high_alt_cruise_z_cm: 900,
                radar_tower_cm: OffsetCm3::new(0, -480, 460),
                pads: [
                    AirfieldPadSocket {
                        pad_index: 0,
                        park_cm: OffsetCm3::new(-440, -440, 40),
                        rearm_cm: OffsetCm3::new(-540, -440, 100),
                        taxi_entry_cm: OffsetCm3::new(-260, -340, 40),
                        runway_start_cm: OffsetCm3::new(-260, -340, 40),
                        runway_end_cm: OffsetCm3::new(-260, 540, 220),
                    },
                    AirfieldPadSocket {
                        pad_index: 1,
                        park_cm: OffsetCm3::new(440, -440, 40),
                        rearm_cm: OffsetCm3::new(540, -440, 100),
                        taxi_entry_cm: OffsetCm3::new(260, -340, 40),
                        runway_start_cm: OffsetCm3::new(260, -340, 40),
                        runway_end_cm: OffsetCm3::new(260, 540, 220),
                    },
                    AirfieldPadSocket {
                        pad_index: 2,
                        park_cm: OffsetCm3::new(-440, -160, 40),
                        rearm_cm: OffsetCm3::new(-540, -160, 100),
                        taxi_entry_cm: OffsetCm3::new(-260, -60, 40),
                        runway_start_cm: OffsetCm3::new(-260, -60, 40),
                        runway_end_cm: OffsetCm3::new(-260, 540, 220),
                    },
                    AirfieldPadSocket {
                        pad_index: 3,
                        park_cm: OffsetCm3::new(440, -160, 40),
                        rearm_cm: OffsetCm3::new(540, -160, 100),
                        taxi_entry_cm: OffsetCm3::new(260, -60, 40),
                        runway_start_cm: OffsetCm3::new(260, -60, 40),
                        runway_end_cm: OffsetCm3::new(260, 540, 220),
                    },
                ],
            },
            entity_bindings,
        }
    }

    pub fn from_json_str(src: &str) -> Result<Self, SocketTablesError> {
        let doc = parse_pure_int_json(src).map_err(SocketTablesError::JsonParse)?;
        Self::from_json_value(&doc)
    }

    pub fn from_json_value(doc: &PureIntJsonValue) -> Result<Self, SocketTablesError> {
        let schema_version = doc
            .get_field("schema_version")
            .and_then(PureIntJsonValue::as_i32)
            .ok_or(SocketTablesError::InvalidHeaderConstants)?;
        let voxel_size_cm = doc
            .get_field("voxel_size_cm")
            .and_then(PureIntJsonValue::as_i32)
            .ok_or(SocketTablesError::InvalidHeaderConstants)?;
        let south_forward_cdeg = doc
            .get_field("south_forward_cdeg")
            .and_then(PureIntJsonValue::as_i32)
            .and_then(|v| i16::try_from(v).ok())
            .ok_or(SocketTablesError::InvalidHeaderConstants)?;
        if schema_version != 4
            || voxel_size_cm != CANONICAL_VOXEL_SIZE_CM
            || south_forward_cdeg != CANONICAL_SOUTH_FACING_CDEG
        {
            return Err(SocketTablesError::InvalidHeaderConstants);
        }

        // 1. Refinery 2-bay dock
        let ref_obj = doc
            .get_field("refinery_harvester_dock")
            .ok_or(SocketTablesError::InvalidRefineryDock)?;
        let ref_fp = parse_footprint2(ref_obj.get_field("footprint_tiles"))
            .ok_or(SocketTablesError::InvalidRefineryDock)?;
        let ref_facing = ref_obj
            .get_field("facing_cdeg")
            .and_then(PureIntJsonValue::as_i32)
            .and_then(|v| i16::try_from(v).ok())
            .ok_or(SocketTablesError::InvalidRefineryDock)?;
        if ref_fp != [3, 3] || ref_facing != CANONICAL_SOUTH_FACING_CDEG {
            return Err(SocketTablesError::InvalidRefineryDock);
        }
        let apron_obj = ref_obj
            .get_field("apron_rvo_zone_cm")
            .ok_or(SocketTablesError::InvalidRefineryDock)?;
        let apron_min = parse_offset3(apron_obj.get_field("min_cm"))
            .ok_or(SocketTablesError::InvalidRefineryDock)?;
        let apron_max = parse_offset3(apron_obj.get_field("max_cm"))
            .ok_or(SocketTablesError::InvalidRefineryDock)?;
        let harvester_rvo_mass = ref_obj
            .get_field("harvester_rvo_mass")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|v| u8::try_from(v).ok())
            .ok_or(SocketTablesError::InvalidRefineryDock)?;
        let gather_chunk_credits = ref_obj
            .get_field("gather_chunk_credits")
            .and_then(PureIntJsonValue::as_i32)
            .ok_or(SocketTablesError::InvalidRefineryDock)?;
        let gather_ticks = ref_obj
            .get_field("gather_ticks")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|v| u16::try_from(v).ok())
            .ok_or(SocketTablesError::InvalidRefineryDock)?;
        let rich_ore_bonus_bps = ref_obj
            .get_field("rich_ore_bonus_bps")
            .and_then(PureIntJsonValue::as_i32)
            .ok_or(SocketTablesError::InvalidRefineryDock)?;
        let unload_ticks = ref_obj
            .get_field("unload_ticks")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|v| u16::try_from(v).ok())
            .ok_or(SocketTablesError::InvalidRefineryDock)?;
        if harvester_rvo_mass != 6 || gather_chunk_credits <= 0 || gather_ticks == 0 {
            return Err(SocketTablesError::InvalidRefineryDock);
        }
        let bays_arr = ref_obj
            .get_field("bays")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(SocketTablesError::InvalidRefineryDock)?;
        if (bays_arr.len() as u32) != 2 {
            return Err(SocketTablesError::InvalidRefineryDock);
        }
        let mut bays = [RefineryBaySocket::default(); 2];
        let mut b_idx: u32 = 0;
        while b_idx < 2 {
            let b_val = &bays_arr[b_idx as usize];
            let bay_index = b_val
                .get_field("bay_index")
                .and_then(PureIntJsonValue::as_u32)
                .and_then(|v| u8::try_from(v).ok())
                .ok_or(SocketTablesError::InvalidRefineryDock)?;
            if (bay_index as u32) != b_idx {
                return Err(SocketTablesError::InvalidRefineryDock);
            }
            let queue_staging_cm = parse_offset3(b_val.get_field("queue_staging_cm"))
                .ok_or(SocketTablesError::InvalidRefineryDock)?;
            let approach_cm = parse_offset3(b_val.get_field("approach_cm"))
                .ok_or(SocketTablesError::InvalidRefineryDock)?;
            let dock_slot_cm = parse_offset3(b_val.get_field("dock_slot_cm"))
                .ok_or(SocketTablesError::InvalidRefineryDock)?;
            let exit_cm = parse_offset3(b_val.get_field("exit_cm"))
                .ok_or(SocketTablesError::InvalidRefineryDock)?;
            let crane_cm = parse_offset3(b_val.get_field("crane_cm"))
                .ok_or(SocketTablesError::InvalidRefineryDock)?;
            if !(queue_staging_cm.y_cm > approach_cm.y_cm
                && approach_cm.y_cm > dock_slot_cm.y_cm
                && dock_slot_cm.y_cm > 0)
            {
                return Err(SocketTablesError::InvalidRefineryDock);
            }
            bays[b_idx as usize] = RefineryBaySocket {
                bay_index,
                queue_staging_cm,
                approach_cm,
                dock_slot_cm,
                exit_cm,
                crane_cm,
            };
            b_idx += 1;
        }

        // 2. Supply Node 3 slots (1x1)
        let sup_obj = doc
            .get_field("supply_node_slots")
            .ok_or(SocketTablesError::InvalidSupplyNodeSlots)?;
        let sup_fp = parse_footprint2(sup_obj.get_field("footprint_tiles"))
            .ok_or(SocketTablesError::InvalidSupplyNodeSlots)?;
        let sup_arr = sup_obj
            .get_field("slots")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(SocketTablesError::InvalidSupplyNodeSlots)?;
        if sup_fp != [1, 1] || (sup_arr.len() as u32) != 3 {
            return Err(SocketTablesError::InvalidSupplyNodeSlots);
        }
        let mut sup_slots = [SupplySlotSocket::default(); 3];
        let mut s_idx: u32 = 0;
        while s_idx < 3 {
            let s_val = &sup_arr[s_idx as usize];
            let slot_index = s_val
                .get_field("slot_index")
                .and_then(PureIntJsonValue::as_u32)
                .and_then(|v| u8::try_from(v).ok())
                .ok_or(SocketTablesError::InvalidSupplyNodeSlots)?;
            if (slot_index as u32) != s_idx {
                return Err(SocketTablesError::InvalidSupplyNodeSlots);
            }
            sup_slots[s_idx as usize] = SupplySlotSocket {
                slot_index,
                approach_cm: parse_offset3(s_val.get_field("approach_cm"))
                    .ok_or(SocketTablesError::InvalidSupplyNodeSlots)?,
                harvest_slot_cm: parse_offset3(s_val.get_field("harvest_slot_cm"))
                    .ok_or(SocketTablesError::InvalidSupplyNodeSlots)?,
            };
            s_idx += 1;
        }

        // 3. HFS 2x2 Tunnel Hub ONLY
        let tun_obj = doc
            .get_field("tunnel_network_node")
            .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?;
        let allowed_arr = tun_obj
            .get_field("allowed_entity_ids")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?;
        if (allowed_arr.len() as u32) != 1 || allowed_arr[0].as_str() != Some("hfs_tbm_tunnel_hub")
        {
            return Err(SocketTablesError::InvalidTunnelNodeSpec);
        }
        let tun_fp = parse_footprint2(tun_obj.get_field("footprint_tiles"))
            .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?;
        let tun_facing = tun_obj
            .get_field("facing_cdeg")
            .and_then(PureIntJsonValue::as_i32)
            .and_then(|v| i16::try_from(v).ok())
            .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?;
        let max_bore_dist_cm = tun_obj
            .get_field("max_bore_dist_cm")
            .and_then(PureIntJsonValue::as_i32)
            .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?;
        let min_enemy_hq_dist_cm = tun_obj
            .get_field("min_enemy_hq_dist_cm")
            .and_then(PureIntJsonValue::as_i32)
            .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?;
        let forbid_deep_naval_crossing = tun_obj
            .get_field("forbid_deep_naval_crossing")
            .and_then(PureIntJsonValue::as_bool)
            .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?;
        let pocket_cap = tun_obj
            .get_field("pocket_cap")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|v| u8::try_from(v).ok())
            .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?;
        let exit_throttle_ticks = tun_obj
            .get_field("exit_throttle_ticks")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|v| u16::try_from(v).ok())
            .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?;
        let forward_drill_ticks = tun_obj
            .get_field("forward_drill_ticks")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|v| u16::try_from(v).ok())
            .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?;
        if tun_fp != [2, 2]
            || tun_facing != CANONICAL_SOUTH_FACING_CDEG
            || max_bore_dist_cm != CANONICAL_TUNNEL_MAX_BORE_DIST_CM
            || min_enemy_hq_dist_cm != CANONICAL_TUNNEL_MIN_ENEMY_HQ_DIST_CM
            || !forbid_deep_naval_crossing
            || pocket_cap != 12
        {
            return Err(SocketTablesError::InvalidTunnelNodeSpec);
        }
        let fb_arr = tun_obj
            .get_field("exit_fallback_arc_cm")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?;
        let fp_arr = tun_obj
            .get_field("fireports_cm")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?;
        if (fb_arr.len() as u32) != 5 || (fp_arr.len() as u32) != 4 {
            return Err(SocketTablesError::InvalidTunnelNodeSpec);
        }
        let mut exit_fallback_arc_cm = [OffsetCm3::default(); 5];
        let mut k: u32 = 0;
        while k < 5 {
            exit_fallback_arc_cm[k as usize] = parse_offset3(Some(&fb_arr[k as usize]))
                .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?;
            k += 1;
        }
        let mut fireports_cm = [OffsetCm3::default(); 4];
        let mut m: u32 = 0;
        while m < 4 {
            fireports_cm[m as usize] = parse_offset3(Some(&fp_arr[m as usize]))
                .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?;
            m += 1;
        }
        let tunnel_node = TunnelNodeSocketSpec {
            allowed_entity_id: String::from("hfs_tbm_tunnel_hub"),
            footprint_tiles: tun_fp,
            facing_cdeg: tun_facing,
            portal_center_cm: parse_offset3(tun_obj.get_field("portal_center_cm"))
                .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?,
            emerge_clip_z_cm: tun_obj
                .get_field("emerge_clip_z_cm")
                .and_then(PureIntJsonValue::as_i32)
                .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?,
            exit_primary_cm: parse_offset3(tun_obj.get_field("exit_primary_cm"))
                .ok_or(SocketTablesError::InvalidTunnelNodeSpec)?,
            exit_fallback_arc_cm,
            fireports_cm,
            pocket_cap,
            exit_throttle_ticks,
            forward_drill_ticks,
            min_enemy_hq_dist_cm,
            max_bore_dist_cm,
            forbid_deep_naval_crossing,
        };

        // 4. Garrison 6-port 2x2 & 15000 bps 3x3
        let gar_obj = doc
            .get_field("garrison_fireports")
            .ok_or(SocketTablesError::InvalidGarrisonFireports)?;
        let gar_exit_primary = parse_offset3(gar_obj.get_field("exit_primary_cm"))
            .ok_or(SocketTablesError::InvalidGarrisonFireports)?;
        let gar_fb_arr = gar_obj
            .get_field("exit_fallback_arc_cm")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(SocketTablesError::InvalidGarrisonFireports)?;
        let flag_socket_cm = parse_offset3(gar_obj.get_field("flag_socket_cm"))
            .ok_or(SocketTablesError::InvalidGarrisonFireports)?;
        let g2_arr = gar_obj
            .get_field("base_2x2_ports_cm")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(SocketTablesError::InvalidGarrisonFireports)?;
        let g3_arr = gar_obj
            .get_field("scaled_3x3_ports_cm")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(SocketTablesError::InvalidGarrisonFireports)?;
        let scale_bps = gar_obj
            .get_field("civ_garrison_3x3_scale_bps")
            .and_then(PureIntJsonValue::as_i32)
            .ok_or(SocketTablesError::InvalidGarrisonFireports)?;
        if (gar_fb_arr.len() as u32) != 4
            || (g2_arr.len() as u32) != 6
            || (g3_arr.len() as u32) != 6
            || scale_bps != 15_000
        {
            return Err(SocketTablesError::InvalidGarrisonFireports);
        }
        let mut gar_fb = [OffsetCm3::default(); 4];
        let mut gf: u32 = 0;
        while gf < 4 {
            gar_fb[gf as usize] = parse_offset3(Some(&gar_fb_arr[gf as usize]))
                .ok_or(SocketTablesError::InvalidGarrisonFireports)?;
            gf += 1;
        }
        let mut base_2x2_ports_cm = [OffsetCm3::default(); 6];
        let mut scaled_3x3_ports_cm = [OffsetCm3::default(); 6];
        let mut g_idx: u32 = 0;
        while g_idx < 6 {
            let p2 = parse_offset3(Some(&g2_arr[g_idx as usize]))
                .ok_or(SocketTablesError::InvalidGarrisonFireports)?;
            let p3 = parse_offset3(Some(&g3_arr[g_idx as usize]))
                .ok_or(SocketTablesError::InvalidGarrisonFireports)?;
            if p3.x_cm != (p2.x_cm * scale_bps) / 10_000
                || p3.y_cm != (p2.y_cm * scale_bps) / 10_000
                || p3.z_cm != (p2.z_cm * scale_bps) / 10_000
            {
                return Err(SocketTablesError::InvalidGarrisonFireports);
            }
            base_2x2_ports_cm[g_idx as usize] = p2;
            scaled_3x3_ports_cm[g_idx as usize] = p3;
            g_idx += 1;
        }

        // 5. Transport fireports
        let tr_obj = doc
            .get_field("transport_fireports")
            .ok_or(SocketTablesError::InvalidTransportFireports)?;
        let ifv_exit_primary_cm = parse_offset3(tr_obj.get_field("ifv_exit_primary_cm"))
            .ok_or(SocketTablesError::InvalidTransportFireports)?;
        let ifv_fb_arr = tr_obj
            .get_field("ifv_exit_fallback_arc_cm")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(SocketTablesError::InvalidTransportFireports)?;
        let tr2_arr = tr_obj
            .get_field("transport_fireport_2_cm")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(SocketTablesError::InvalidTransportFireports)?;
        let tr1_arr = tr_obj
            .get_field("transport_fireport_1_cm")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(SocketTablesError::InvalidTransportFireports)?;
        if (ifv_fb_arr.len() as u32) != 2
            || (tr2_arr.len() as u32) != 2
            || (tr1_arr.len() as u32) != 1
        {
            return Err(SocketTablesError::InvalidTransportFireports);
        }
        let transport = TransportFireportsSpec {
            ifv_exit_primary_cm,
            ifv_exit_fallback_arc_cm: [
                parse_offset3(Some(&ifv_fb_arr[0]))
                    .ok_or(SocketTablesError::InvalidTransportFireports)?,
                parse_offset3(Some(&ifv_fb_arr[1]))
                    .ok_or(SocketTablesError::InvalidTransportFireports)?,
            ],
            fireport_2_cm: [
                parse_offset3(Some(&tr2_arr[0]))
                    .ok_or(SocketTablesError::InvalidTransportFireports)?,
                parse_offset3(Some(&tr2_arr[1]))
                    .ok_or(SocketTablesError::InvalidTransportFireports)?,
            ],
            fireport_1_cm: [parse_offset3(Some(&tr1_arr[0]))
                .ok_or(SocketTablesError::InvalidTransportFireports)?],
        };

        // 6. Production rollouts (South +9000 cdeg)
        let ro_obj = doc
            .get_field("production_rollouts")
            .ok_or(SocketTablesError::InvalidProductionRollouts)?;
        let parse_lane = |field: &str| -> Result<RolloutLaneSpec, SocketTablesError> {
            let sub = ro_obj
                .get_field(field)
                .ok_or(SocketTablesError::InvalidProductionRollouts)?;
            let fp = parse_footprint2(sub.get_field("footprint_tiles"))
                .ok_or(SocketTablesError::InvalidProductionRollouts)?;
            let facing = sub
                .get_field("facing_cdeg")
                .and_then(PureIntJsonValue::as_i32)
                .and_then(|v| i16::try_from(v).ok())
                .ok_or(SocketTablesError::InvalidProductionRollouts)?;
            let rollout_origin_cm = parse_offset3(sub.get_field("rollout_origin_cm"))
                .ok_or(SocketTablesError::InvalidProductionRollouts)?;
            let exit_primary_cm = parse_offset3(sub.get_field("exit_primary_cm"))
                .ok_or(SocketTablesError::InvalidProductionRollouts)?;
            let fb_arr = sub
                .get_field("exit_fallback_arc_cm")
                .and_then(PureIntJsonValue::as_array)
                .ok_or(SocketTablesError::InvalidProductionRollouts)?;
            let repair_aura_radius_cm = sub
                .get_field("repair_aura_radius_cm")
                .and_then(PureIntJsonValue::as_i32)
                .ok_or(SocketTablesError::InvalidProductionRollouts)?;
            if facing != CANONICAL_SOUTH_FACING_CDEG
                || exit_primary_cm.y_cm <= rollout_origin_cm.y_cm
                || (fb_arr.len() as u32) != 3
            {
                return Err(SocketTablesError::InvalidProductionRollouts);
            }
            Ok(RolloutLaneSpec {
                footprint_tiles: fp,
                facing_cdeg: facing,
                rollout_origin_cm,
                exit_primary_cm,
                exit_fallback_arc_cm: [
                    parse_offset3(Some(&fb_arr[0]))
                        .ok_or(SocketTablesError::InvalidProductionRollouts)?,
                    parse_offset3(Some(&fb_arr[1]))
                        .ok_or(SocketTablesError::InvalidProductionRollouts)?,
                    parse_offset3(Some(&fb_arr[2]))
                        .ok_or(SocketTablesError::InvalidProductionRollouts)?,
                ],
                repair_aura_radius_cm,
            })
        };
        let rollouts = ProductionRolloutsSpec {
            war_factory: parse_lane("war_factory_rollout")?,
            barracks: parse_lane("barracks_spawn")?,
            shipyard: parse_lane("shipyard_slipway")?,
        };

        // 7. 4-Pad Tactical Airfield (forward-only longitudinal runways at x = ±260, Δy = +100 cm taxi onto runway)
        let af_obj = doc
            .get_field("tactical_airfield_4pad")
            .ok_or(SocketTablesError::InvalidTacticalAirfield)?;
        let af_fp = parse_footprint2(af_obj.get_field("footprint_tiles"))
            .ok_or(SocketTablesError::InvalidTacticalAirfield)?;
        let af_heading = af_obj
            .get_field("heading_cdeg")
            .and_then(PureIntJsonValue::as_i32)
            .and_then(|v| i16::try_from(v).ok())
            .ok_or(SocketTablesError::InvalidTacticalAirfield)?;
        if af_fp != [4, 4] || af_heading != CANONICAL_SOUTH_FACING_CDEG {
            return Err(SocketTablesError::InvalidTacticalAirfield);
        }
        let stagger = af_obj
            .get_field("sequential_takeoff_stagger_ticks")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|v| u16::try_from(v).ok())
            .ok_or(SocketTablesError::InvalidTacticalAirfield)?;
        let loiter_r = af_obj
            .get_field("orphan_loiter_radius_cm")
            .and_then(PureIntJsonValue::as_i32)
            .ok_or(SocketTablesError::InvalidTacticalAirfield)?;
        let repair_r = af_obj
            .get_field("air_repair_aura_radius_cm")
            .and_then(PureIntJsonValue::as_i32)
            .ok_or(SocketTablesError::InvalidTacticalAirfield)?;
        let low_z = af_obj
            .get_field("low_alt_cruise_z_cm")
            .and_then(PureIntJsonValue::as_i32)
            .ok_or(SocketTablesError::InvalidTacticalAirfield)?;
        let high_z = af_obj
            .get_field("high_alt_cruise_z_cm")
            .and_then(PureIntJsonValue::as_i32)
            .ok_or(SocketTablesError::InvalidTacticalAirfield)?;
        let radar_tower_cm = parse_offset3(af_obj.get_field("radar_tower_cm"))
            .ok_or(SocketTablesError::InvalidTacticalAirfield)?;
        if stagger != 12 || low_z != 450 || high_z != 900 || loiter_r <= 0 || repair_r <= 0 {
            return Err(SocketTablesError::InvalidTacticalAirfield);
        }
        let pads_arr = af_obj
            .get_field("pads")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(SocketTablesError::InvalidTacticalAirfield)?;
        if (pads_arr.len() as u32) != 4 {
            return Err(SocketTablesError::InvalidTacticalAirfield);
        }
        let mut pads = [AirfieldPadSocket::default(); 4];
        let mut p_idx: u32 = 0;
        while p_idx < 4 {
            let p_val = &pads_arr[p_idx as usize];
            let pad_index = p_val
                .get_field("pad_index")
                .and_then(PureIntJsonValue::as_u32)
                .and_then(|v| u8::try_from(v).ok())
                .ok_or(SocketTablesError::InvalidTacticalAirfield)?;
            if (pad_index as u32) != p_idx {
                return Err(SocketTablesError::InvalidTacticalAirfield);
            }
            let park_cm = parse_offset3(p_val.get_field("park_cm"))
                .ok_or(SocketTablesError::InvalidTacticalAirfield)?;
            let rearm_cm = parse_offset3(p_val.get_field("rearm_cm"))
                .ok_or(SocketTablesError::InvalidTacticalAirfield)?;
            let taxi_entry_cm = parse_offset3(p_val.get_field("taxi_entry_cm"))
                .ok_or(SocketTablesError::InvalidTacticalAirfield)?;
            let runway_start_cm = parse_offset3(p_val.get_field("runway_start_cm"))
                .ok_or(SocketTablesError::InvalidTacticalAirfield)?;
            let runway_end_cm = parse_offset3(p_val.get_field("runway_end_cm"))
                .ok_or(SocketTablesError::InvalidTacticalAirfield)?;
            // Forward-only longitudinal taxi (`SPEC.md` §4.6.C):
            // `taxi_entry_cm.y - park_cm.y == +100 cm`, and `runway_start_cm` -> `runway_end_cm` runs straight along `x = ±260` toward `+Y` (`600..=880 cm` roll)
            let runway_roll_cm = runway_end_cm.y_cm - runway_start_cm.y_cm;
            if (taxi_entry_cm.y_cm - park_cm.y_cm) != 100
                || runway_start_cm != taxi_entry_cm
                || runway_end_cm.x_cm != runway_start_cm.x_cm
                || !(600..=880).contains(&runway_roll_cm)
            {
                return Err(SocketTablesError::AirfieldPadBackwardTaxi { pad_index });
            }
            pads[p_idx as usize] = AirfieldPadSocket {
                pad_index,
                park_cm,
                rearm_cm,
                taxi_entry_cm,
                runway_start_cm,
                runway_end_cm,
            };
            p_idx += 1;
        }

        // 8. Entity bindings
        let bind_obj = doc
            .get_field("entity_socket_bindings")
            .and_then(PureIntJsonValue::as_object)
            .ok_or(SocketTablesError::InvalidEntitySocketBinding)?;
        let mut entity_bindings = BTreeMap::new();
        for (eid, prof_val) in bind_obj {
            let prof_str = prof_val
                .as_str()
                .ok_or(SocketTablesError::InvalidEntitySocketBinding)?;
            let prof = SocketProfileKind::from_canonical_str(prof_str)
                .ok_or(SocketTablesError::InvalidEntitySocketBinding)?;
            if prof == SocketProfileKind::TunnelNetworkNode && eid != "hfs_tbm_tunnel_hub" {
                return Err(SocketTablesError::InvalidTunnelNodeSpec);
            }
            entity_bindings.insert(eid.clone(), prof);
        }

        Ok(Self {
            schema_version,
            voxel_size_cm,
            south_forward_cdeg,
            refinery: RefineryDockSpec {
                footprint_tiles: ref_fp,
                facing_cdeg: ref_facing,
                apron_rvo_zone_cm: AabbCm3 {
                    min_cm: apron_min,
                    max_cm: apron_max,
                },
                harvester_rvo_mass,
                gather_chunk_credits,
                gather_ticks,
                rich_ore_bonus_bps,
                unload_ticks,
                bays,
            },
            supply_node: SupplyNodeSocketSpec {
                footprint_tiles: sup_fp,
                slots: sup_slots,
            },
            tunnel_node,
            garrison: GarrisonFireportsSpec {
                exit_primary_cm: gar_exit_primary,
                exit_fallback_arc_cm: gar_fb,
                flag_socket_cm,
                base_2x2_ports_cm,
                civ_garrison_3x3_scale_bps: scale_bps,
                scaled_3x3_ports_cm,
            },
            transport,
            rollouts,
            airfield: TacticalAirfieldSocketSpec {
                footprint_tiles: af_fp,
                heading_cdeg: af_heading,
                sequential_takeoff_stagger_ticks: stagger,
                orphan_loiter_radius_cm: loiter_r,
                air_repair_aura_radius_cm: repair_r,
                low_alt_cruise_z_cm: low_z,
                high_alt_cruise_z_cm: high_z,
                radar_tower_cm,
                pads,
            },
            entity_bindings,
        })
    }

    pub fn profile_for_entity(&self, entity_id: &str) -> Option<SocketProfileKind> {
        self.entity_bindings.get(entity_id).copied()
    }
}
