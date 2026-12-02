#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use core_sim::data::pure_int_json::{PureIntJsonValue, parse_pure_int_json};
use core_sim::data::socket_tables::SocketTables;
use core_sim::{Fixed64, cos_cdeg, sin_cdeg};

use super::vox_format::{
    VoxFile, VoxGroupNode, VoxMaterial, VoxMatlType, VoxModel, VoxPoint, VoxSceneNode,
    VoxShapeModelRef, VoxShapeNode, VoxTransformNode, VoxTrnFrame, WorldVoxel,
};

pub const TEAM_COLOR_PALETTE_MIN: u8 = 240;
pub const TEAM_COLOR_PALETTE_MAX: u8 = 247;
pub const EMISSIVE_PALETTE_MIN: u8 = 224;
pub const EMISSIVE_PALETTE_MAX: u8 = 239;
pub const METALLIC_PALETTE_MIN: u8 = 200;
pub const METALLIC_PALETTE_MAX: u8 = 223;

#[inline]
pub const fn is_team_color_index(color_index: u8) -> bool {
    color_index >= TEAM_COLOR_PALETTE_MIN && color_index <= TEAM_COLOR_PALETTE_MAX
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum FactionSlot {
    Atc = 0,
    Vid = 1,
    Hfs = 2,
}

impl FactionSlot {
    pub fn from_entity_id(id: &str) -> Option<Self> {
        if id.starts_with("atc_")
            || id == "sub_pegasus_micro_drone"
            || id == "sub_airborne_dropship"
        {
            Some(Self::Atc)
        } else if id.starts_with("vid_") {
            Some(Self::Vid)
        } else if id.starts_with("hfs_")
            || id == "sub_eclipse_holo_decoy"
            || id == "sub_eclipse_loiter_warhead"
        {
            Some(Self::Hfs)
        } else {
            None
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum RigPartId {
    Head = 0,
    PelvisTorso = 1,
    LegL = 2,
    LegR = 3,
    BackKit = 4,
    ArmsWeapon = 5,
}

impl RigPartId {
    pub const ALL: [Self; 6] = [
        Self::Head,
        Self::PelvisTorso,
        Self::LegL,
        Self::LegR,
        Self::BackKit,
        Self::ArmsWeapon,
    ];

    pub const fn node_name(self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::PelvisTorso => "pelvis_torso",
            Self::LegL => "leg_l",
            Self::LegR => "leg_r",
            Self::BackKit => "back_kit",
            Self::ArmsWeapon => "arms_weapon",
        }
    }

    pub fn from_node_name(name: &str) -> Option<Self> {
        match name {
            "head" => Some(Self::Head),
            "pelvis_torso" => Some(Self::PelvisTorso),
            "leg_l" => Some(Self::LegL),
            "leg_r" => Some(Self::LegR),
            "back_kit" => Some(Self::BackKit),
            "arms_weapon" => Some(Self::ArmsWeapon),
            _ => None,
        }
    }

    /// Deterministic rest joint pivot `[x_vox, y_vox, z_vox]` relative to Entity Center `[0, 0, 0]`.
    pub const fn rest_joint_pivot_vox(self) -> [i16; 3] {
        match self {
            Self::Head => [0, 0, 11],
            Self::PelvisTorso => [0, 0, 6],
            Self::LegL => [-2, 0, 5],
            Self::LegR => [2, 0, 5],
            Self::BackKit => [0, -2, 8],
            Self::ArmsWeapon => [1, 1, 8],
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum HeadgearOpticsSlot {
    CompositeVisor,
    ReconNvg,
    SlopedAssaultHelm,
    SaboteurHood,
    FrontierBreather,
    HeroCrestVisor,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TorsoArmorSlot {
    CeramicPlate,
    ReactiveCuirass,
    SalvageVest,
    HeroHeavyPlate,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LegsBootsSlot {
    ExoGreaves,
    ArmoredJackboots,
    AgileGaiters,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BackpackKitSlot {
    CompactComms,
    AtgmCanisterRack,
    CloakSensorMast,
    PyroThermoTanks,
    PhaseCloakSpine,
    ServoWelder,
    HeroOrdnancePod,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WeaponPropSlot {
    AssaultRifle,
    MarksmanCarbine,
    CounterBalancedAtgmTube,
    ThermobaricProjector,
    SuppressedCarbine,
    PlasmaCutter,
    HeroHeavyCannon,
    /// Used exclusively in unit-test falsification probes to verify overflow rejection.
    OversizedTestBarrel {
        forward_reach_vox: i16,
    },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct InfantryPaperDollProfile {
    pub faction: FactionSlot,
    pub headgear_optics: HeadgearOpticsSlot,
    pub torso_armor: TorsoArmorSlot,
    pub legs_boots: LegsBootsSlot,
    pub backpack_kit: BackpackKitSlot,
    pub weapon_prop: WeaponPropSlot,
}

impl InfantryPaperDollProfile {
    pub fn from_prototype_id(prototype_id: &str, faction: FactionSlot) -> Self {
        if prototype_id.contains("lancer")
            || prototype_id.contains("anvil")
            || prototype_id.contains("viper")
        {
            Self {
                faction,
                headgear_optics: Self::default_head(faction),
                torso_armor: Self::default_torso(faction),
                legs_boots: Self::default_legs(faction),
                backpack_kit: BackpackKitSlot::AtgmCanisterRack,
                weapon_prop: WeaponPropSlot::CounterBalancedAtgmTube,
            }
        } else if prototype_id.contains("pathfinder") {
            Self {
                faction,
                headgear_optics: HeadgearOpticsSlot::ReconNvg,
                torso_armor: TorsoArmorSlot::CeramicPlate,
                legs_boots: LegsBootsSlot::ExoGreaves,
                backpack_kit: BackpackKitSlot::CloakSensorMast,
                weapon_prop: WeaponPropSlot::MarksmanCarbine,
            }
        } else if prototype_id.contains("pyro") {
            Self {
                faction,
                headgear_optics: HeadgearOpticsSlot::SlopedAssaultHelm,
                torso_armor: TorsoArmorSlot::ReactiveCuirass,
                legs_boots: LegsBootsSlot::ArmoredJackboots,
                backpack_kit: BackpackKitSlot::PyroThermoTanks,
                weapon_prop: WeaponPropSlot::ThermobaricProjector,
            }
        } else if prototype_id.contains("saboteur")
            || prototype_id.contains("specter")
            || prototype_id.contains("chameleon")
        {
            Self {
                faction,
                headgear_optics: HeadgearOpticsSlot::SaboteurHood,
                torso_armor: Self::default_torso(faction),
                legs_boots: LegsBootsSlot::AgileGaiters,
                backpack_kit: BackpackKitSlot::PhaseCloakSpine,
                weapon_prop: WeaponPropSlot::SuppressedCarbine,
            }
        } else if prototype_id.contains("sapper")
            || prototype_id.contains("pioneer")
            || prototype_id.contains("rigger")
        {
            Self {
                faction,
                headgear_optics: Self::default_head(faction),
                torso_armor: Self::default_torso(faction),
                legs_boots: Self::default_legs(faction),
                backpack_kit: BackpackKitSlot::ServoWelder,
                weapon_prop: WeaponPropSlot::PlasmaCutter,
            }
        } else if prototype_id.contains("solis")
            || prototype_id.contains("volkov")
            || prototype_id.contains("zero_trace")
        {
            Self {
                faction,
                headgear_optics: HeadgearOpticsSlot::HeroCrestVisor,
                torso_armor: TorsoArmorSlot::HeroHeavyPlate,
                legs_boots: Self::default_legs(faction),
                backpack_kit: BackpackKitSlot::HeroOrdnancePod,
                weapon_prop: WeaponPropSlot::HeroHeavyCannon,
            }
        } else {
            Self {
                faction,
                headgear_optics: Self::default_head(faction),
                torso_armor: Self::default_torso(faction),
                legs_boots: Self::default_legs(faction),
                backpack_kit: BackpackKitSlot::CompactComms,
                weapon_prop: WeaponPropSlot::AssaultRifle,
            }
        }
    }

    pub fn from_manifest_slots(
        prototype_id: &str,
        faction: FactionSlot,
        headgear: Option<&str>,
        torso: Option<&str>,
        legs: Option<&str>,
        backpack: Option<&str>,
        weapon: Option<&str>,
    ) -> Self {
        let base = Self::from_prototype_id(prototype_id, faction);
        Self {
            faction,
            headgear_optics: match headgear {
                Some("CompositeVisor") => HeadgearOpticsSlot::CompositeVisor,
                Some("ReconNvg") => HeadgearOpticsSlot::ReconNvg,
                Some("SlopedAssaultHelm") => HeadgearOpticsSlot::SlopedAssaultHelm,
                Some("SaboteurHood") => HeadgearOpticsSlot::SaboteurHood,
                Some("FrontierBreather") => HeadgearOpticsSlot::FrontierBreather,
                Some("HeroCrestVisor") => HeadgearOpticsSlot::HeroCrestVisor,
                _ => base.headgear_optics,
            },
            torso_armor: match torso {
                Some("CeramicPlate") => TorsoArmorSlot::CeramicPlate,
                Some("ReactiveCuirass") => TorsoArmorSlot::ReactiveCuirass,
                Some("SalvageVest") => TorsoArmorSlot::SalvageVest,
                Some("HeroHeavyPlate") => TorsoArmorSlot::HeroHeavyPlate,
                _ => base.torso_armor,
            },
            legs_boots: match legs {
                Some("ExoGreaves") => LegsBootsSlot::ExoGreaves,
                Some("ArmoredJackboots") => LegsBootsSlot::ArmoredJackboots,
                Some("AgileGaiters") => LegsBootsSlot::AgileGaiters,
                _ => base.legs_boots,
            },
            backpack_kit: match backpack {
                Some("CompactComms") => BackpackKitSlot::CompactComms,
                Some("AtgmCanisterRack") => BackpackKitSlot::AtgmCanisterRack,
                Some("CloakSensorMast") => BackpackKitSlot::CloakSensorMast,
                Some("PyroThermoTanks") => BackpackKitSlot::PyroThermoTanks,
                Some("PhaseCloakSpine") => BackpackKitSlot::PhaseCloakSpine,
                Some("ServoWelder") => BackpackKitSlot::ServoWelder,
                Some("HeroOrdnancePod") => BackpackKitSlot::HeroOrdnancePod,
                _ => base.backpack_kit,
            },
            weapon_prop: match weapon {
                Some("AssaultRifle") => WeaponPropSlot::AssaultRifle,
                Some("MarksmanCarbine") => WeaponPropSlot::MarksmanCarbine,
                Some("CounterBalancedAtgmTube") => WeaponPropSlot::CounterBalancedAtgmTube,
                Some("ThermobaricProjector") => WeaponPropSlot::ThermobaricProjector,
                Some("SuppressedCarbine") => WeaponPropSlot::SuppressedCarbine,
                Some("PlasmaCutter") => WeaponPropSlot::PlasmaCutter,
                Some("HeroHeavyCannon") => WeaponPropSlot::HeroHeavyCannon,
                _ => base.weapon_prop,
            },
        }
    }

    const fn default_head(faction: FactionSlot) -> HeadgearOpticsSlot {
        match faction {
            FactionSlot::Atc => HeadgearOpticsSlot::CompositeVisor,
            FactionSlot::Vid => HeadgearOpticsSlot::SlopedAssaultHelm,
            FactionSlot::Hfs => HeadgearOpticsSlot::FrontierBreather,
        }
    }

    const fn default_torso(faction: FactionSlot) -> TorsoArmorSlot {
        match faction {
            FactionSlot::Atc => TorsoArmorSlot::CeramicPlate,
            FactionSlot::Vid => TorsoArmorSlot::ReactiveCuirass,
            FactionSlot::Hfs => TorsoArmorSlot::SalvageVest,
        }
    }

    const fn default_legs(faction: FactionSlot) -> LegsBootsSlot {
        match faction {
            FactionSlot::Atc => LegsBootsSlot::ExoGreaves,
            FactionSlot::Vid => LegsBootsSlot::ArmoredJackboots,
            FactionSlot::Hfs => LegsBootsSlot::AgileGaiters,
        }
    }
}

#[derive(Copy, Clone, Debug)]
pub struct RigMicroVoxel {
    pub part: RigPartId,
    pub rest_vox: [i16; 3],
    pub color_index: u8,
}

#[derive(Copy, Clone, Debug)]
pub struct PartPoseTransformInt {
    pub pitch_cdeg: i16,
    pub roll_cdeg: i16,
    pub yaw_cdeg: i16,
    pub delta_vox: [i16; 3],
}

impl PartPoseTransformInt {
    pub const IDENTITY: Self = Self {
        pitch_cdeg: 0,
        roll_cdeg: 0,
        yaw_cdeg: 0,
        delta_vox: [0, 0, 0],
    };
}

#[derive(Clone, Debug)]
pub struct LoadedPalettes {
    pub palette_255: [[u8; 4]; 255],
    pub materials: BTreeMap<u8, VoxMaterial>,
}

impl LoadedPalettes {
    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let doc = parse_pure_int_json(raw).map_err(|e| {
            format!(
                "palettes_oklab.json parse error at {}: {:?}",
                e.byte_offset, e.kind
            )
        })?;

        let arr = doc
            .get_field("rgba_255")
            .and_then(PureIntJsonValue::as_array)
            .ok_or_else(|| "palettes_oklab.json missing rgba_255 array".to_string())?;
        if arr.len() != 255 {
            return Err(format!(
                "palettes_oklab.json rgba_255 must have 255 entries, found {}",
                arr.len()
            ));
        }

        let mut palette_255 = [[0_u8; 4]; 255];
        for (idx, item) in arr.iter().enumerate() {
            let comps = item
                .as_array()
                .ok_or_else(|| format!("rgba_255[{idx}] is not an array"))?;
            if comps.len() != 4 {
                return Err(format!("rgba_255[{idx}] must have 4 elements"));
            }
            for c in 0..4 {
                let v = comps[c]
                    .as_i64()
                    .ok_or_else(|| format!("rgba_255[{idx}][{c}] not int"))?;
                palette_255[idx][c] = v.clamp(0, 255) as u8;
            }
        }

        // Verify reserved TeamColor indices 240..=247 (`RGBA[239..=246]`) have neutral grayscale RGB!
        for color_index in TEAM_COLOR_PALETTE_MIN..=TEAM_COLOR_PALETTE_MAX {
            let rgba = palette_255[(color_index - 1) as usize];
            if rgba[0] != rgba[1] || rgba[1] != rgba[2] {
                return Err(format!(
                    "reserved TeamColor index {color_index} must be neutral grayscale in Diffuse, got {rgba:?}"
                ));
            }
        }

        let mut materials = BTreeMap::new();
        if let Some(matl_arr) = doc
            .get_field("matl_255")
            .and_then(PureIntJsonValue::as_array)
        {
            for (idx, item) in matl_arr.iter().enumerate() {
                let color_index = (idx + 1) as u8;
                let tag = item.as_str().unwrap_or("_diffuse");
                let mat = match tag {
                    "_metal" => VoxMaterial {
                        matl_type: VoxMatlType::Metal,
                        rough_milli: 320,
                        metal_milli: 850,
                        emit_milli: 0,
                        flux: 0,
                    },
                    "_emit" => VoxMaterial {
                        matl_type: VoxMatlType::Emit,
                        rough_milli: 200,
                        metal_milli: 0,
                        emit_milli: 1000,
                        flux: 2,
                    },
                    _ => VoxMaterial::default(),
                };
                if mat.matl_type != VoxMatlType::Diffuse {
                    materials.insert(color_index, mat);
                }
            }
        }

        Ok(Self {
            palette_255,
            materials,
        })
    }

    pub fn from_workspace(workspace_root: &Path) -> Result<Self, String> {
        let p = workspace_root.join("tools/pixel_bake_pipeline/palettes_oklab.json");
        let raw =
            fs::read_to_string(&p).map_err(|e| format!("failed to read {}: {e}", p.display()))?;
        Self::from_json_str(&raw)
    }
}

#[derive(Clone, Debug)]
pub struct BakeEntitySpec {
    pub entity_id: String,
    pub atlas_id: String,
    pub vox_source_rel: String,
    pub extends_visual_hull: Option<String>,
    pub is_structure: bool,
    pub is_strike_jet: bool,
    pub is_infantry: bool,
    pub hull_directions: u8,
    pub roll_bank_states: u8,
    pub turret_directions: u8,
    pub frame_size_px: [u16; 2],
    pub turret_frame_size_px: u16,
    pub turret_pivot_cm: [i32; 3],
    pub turret_pivot_vox: [i16; 3],
    pub hull_half_vox: [i16; 3],
    pub turret_half_vox: [i16; 3],
    pub barrel_len_vox: i16,
    pub infantry_profile: Option<InfantryPaperDollProfile>,
}

/// Validates `100%` Entity-Center `[0, 0, 0]` socket parity (`offset_cm == offset_vox * 10`)
/// between `data/sockets_m02_tables.json` and `tools/pixel_bake_pipeline/bake_manifest.json`.
pub fn verify_socket_parity(workspace_root: &Path) -> Result<u32, String> {
    let sockets_raw = fs::read_to_string(workspace_root.join("data/sockets_m02_tables.json"))
        .map_err(|e| format!("failed to read data/sockets_m02_tables.json: {e}"))?;
    let tables = SocketTables::from_json_str(&sockets_raw)
        .map_err(|e| format!("SocketTables parse error: {e:?}"))?;

    let bake_raw =
        fs::read_to_string(workspace_root.join("tools/pixel_bake_pipeline/bake_manifest.json"))
            .map_err(|e| {
                format!("failed to read tools/pixel_bake_pipeline/bake_manifest.json: {e}")
            })?;
    let bake_doc = parse_pure_int_json(&bake_raw).map_err(|e| {
        format!(
            "bake_manifest.json parse error at {}: {:?}",
            e.byte_offset, e.kind
        )
    })?;

    let st_vox = bake_doc
        .get_field("socket_tables_vox")
        .ok_or_else(|| "bake_manifest.json missing socket_tables_vox".to_string())?;

    let mut checked: u32 = 0;
    let mut check_triple =
        |label: &str, vox_val: Option<&PureIntJsonValue>, cm: [i32; 3]| -> Result<(), String> {
            let arr = vox_val
                .and_then(PureIntJsonValue::as_array)
                .ok_or_else(|| format!("missing vox triple for socket '{label}'"))?;
            if arr.len() != 3 {
                return Err(format!("socket '{label}' vox triple must have length 3"));
            }
            for i in 0..3 {
                let vx = arr[i]
                    .as_i64()
                    .ok_or_else(|| format!("socket '{label}'[{i}] not integer"))?;
                if vx * 10 != cm[i] as i64 {
                    return Err(format!(
                        "socket parity mismatch for '{label}'[{i}]: {} * 10 != {}",
                        vx, cm[i]
                    ));
                }
            }
            checked += 1;
            Ok(())
        };

    // 1. Refinery harvester dock bays
    let ref_bays = st_vox
        .get_field("refinery_harvester_dock")
        .and_then(|v| v.get_field("bays"))
        .and_then(PureIntJsonValue::as_array)
        .ok_or_else(|| "missing refinery_harvester_dock.bays".to_string())?;
    if ref_bays.len() != tables.refinery.bays.len() {
        return Err("refinery bay count mismatch".to_string());
    }
    for (i, bay) in tables.refinery.bays.iter().enumerate() {
        let bv = &ref_bays[i];
        check_triple(
            &format!("refinery.bay[{i}].queue_staging"),
            bv.get_field("queue_staging_vox"),
            [
                bay.queue_staging_cm.x_cm,
                bay.queue_staging_cm.y_cm,
                bay.queue_staging_cm.z_cm,
            ],
        )?;
        check_triple(
            &format!("refinery.bay[{i}].approach"),
            bv.get_field("approach_vox"),
            [
                bay.approach_cm.x_cm,
                bay.approach_cm.y_cm,
                bay.approach_cm.z_cm,
            ],
        )?;
        check_triple(
            &format!("refinery.bay[{i}].dock_slot"),
            bv.get_field("dock_slot_vox"),
            [
                bay.dock_slot_cm.x_cm,
                bay.dock_slot_cm.y_cm,
                bay.dock_slot_cm.z_cm,
            ],
        )?;
        check_triple(
            &format!("refinery.bay[{i}].exit"),
            bv.get_field("exit_vox"),
            [bay.exit_cm.x_cm, bay.exit_cm.y_cm, bay.exit_cm.z_cm],
        )?;
        check_triple(
            &format!("refinery.bay[{i}].crane"),
            bv.get_field("crane_vox"),
            [bay.crane_cm.x_cm, bay.crane_cm.y_cm, bay.crane_cm.z_cm],
        )?;
    }

    // 2. Supply node slots
    let sup_slots = st_vox
        .get_field("supply_node_slots")
        .and_then(|v| v.get_field("slots"))
        .and_then(PureIntJsonValue::as_array)
        .ok_or_else(|| "missing supply_node_slots.slots".to_string())?;
    for (i, slot) in tables.supply_node.slots.iter().enumerate() {
        let sv = &sup_slots[i];
        check_triple(
            &format!("supply_node.slot[{i}].approach"),
            sv.get_field("approach_vox"),
            [
                slot.approach_cm.x_cm,
                slot.approach_cm.y_cm,
                slot.approach_cm.z_cm,
            ],
        )?;
        check_triple(
            &format!("supply_node.slot[{i}].harvest_slot"),
            sv.get_field("harvest_slot_vox"),
            [
                slot.harvest_slot_cm.x_cm,
                slot.harvest_slot_cm.y_cm,
                slot.harvest_slot_cm.z_cm,
            ],
        )?;
    }

    // 3. TBM tunnel network node
    let tun_vox = st_vox
        .get_field("tunnel_network_node")
        .ok_or_else(|| "missing tunnel_network_node".to_string())?;
    check_triple(
        "tunnel.portal_center",
        tun_vox.get_field("portal_center_vox"),
        [
            tables.tunnel_node.portal_center_cm.x_cm,
            tables.tunnel_node.portal_center_cm.y_cm,
            tables.tunnel_node.portal_center_cm.z_cm,
        ],
    )?;
    check_triple(
        "tunnel.exit_primary",
        tun_vox.get_field("exit_primary_vox"),
        [
            tables.tunnel_node.exit_primary_cm.x_cm,
            tables.tunnel_node.exit_primary_cm.y_cm,
            tables.tunnel_node.exit_primary_cm.z_cm,
        ],
    )?;
    let tun_fp = tun_vox
        .get_field("fireports_vox")
        .and_then(PureIntJsonValue::as_array)
        .ok_or_else(|| "missing tunnel.fireports_vox".to_string())?;
    for (i, p) in tables.tunnel_node.fireports_cm.iter().enumerate() {
        check_triple(
            &format!("tunnel.fireport[{i}]"),
            tun_fp.get(i),
            [p.x_cm, p.y_cm, p.z_cm],
        )?;
    }

    // 4. Garrison fireports
    let gar_vox = st_vox
        .get_field("garrison_fireports")
        .ok_or_else(|| "missing garrison_fireports".to_string())?;
    check_triple(
        "garrison.exit_primary",
        gar_vox.get_field("exit_primary_vox"),
        [
            tables.garrison.exit_primary_cm.x_cm,
            tables.garrison.exit_primary_cm.y_cm,
            tables.garrison.exit_primary_cm.z_cm,
        ],
    )?;
    check_triple(
        "garrison.flag_socket",
        gar_vox.get_field("flag_socket_vox"),
        [
            tables.garrison.flag_socket_cm.x_cm,
            tables.garrison.flag_socket_cm.y_cm,
            tables.garrison.flag_socket_cm.z_cm,
        ],
    )?;
    let gar_2x2 = gar_vox
        .get_field("base_2x2_ports_vox")
        .and_then(PureIntJsonValue::as_array)
        .ok_or_else(|| "missing garrison.base_2x2_ports_vox".to_string())?;
    for (i, p) in tables.garrison.base_2x2_ports_cm.iter().enumerate() {
        check_triple(
            &format!("garrison.2x2_port[{i}]"),
            gar_2x2.get(i),
            [p.x_cm, p.y_cm, p.z_cm],
        )?;
    }
    let gar_3x3 = gar_vox
        .get_field("scaled_3x3_ports_vox")
        .and_then(PureIntJsonValue::as_array)
        .ok_or_else(|| "missing garrison.scaled_3x3_ports_vox".to_string())?;
    for (i, p) in tables.garrison.scaled_3x3_ports_cm.iter().enumerate() {
        check_triple(
            &format!("garrison.3x3_port[{i}]"),
            gar_3x3.get(i),
            [p.x_cm, p.y_cm, p.z_cm],
        )?;
    }

    // 5. Transport fireports
    let tr_vox = st_vox
        .get_field("transport_fireports")
        .ok_or_else(|| "missing transport_fireports".to_string())?;
    check_triple(
        "transport.ifv_exit_primary",
        tr_vox.get_field("ifv_exit_primary_vox"),
        [
            tables.transport.ifv_exit_primary_cm.x_cm,
            tables.transport.ifv_exit_primary_cm.y_cm,
            tables.transport.ifv_exit_primary_cm.z_cm,
        ],
    )?;
    let tr2 = tr_vox
        .get_field("transport_fireport_2_vox")
        .and_then(PureIntJsonValue::as_array)
        .ok_or_else(|| "missing transport_fireport_2_vox".to_string())?;
    for (i, p) in tables.transport.fireport_2_cm.iter().enumerate() {
        check_triple(
            &format!("transport.fireport2[{i}]"),
            tr2.get(i),
            [p.x_cm, p.y_cm, p.z_cm],
        )?;
    }
    let tr1 = tr_vox
        .get_field("transport_fireport_1_vox")
        .and_then(PureIntJsonValue::as_array)
        .ok_or_else(|| "missing transport_fireport_1_vox".to_string())?;
    for (i, p) in tables.transport.fireport_1_cm.iter().enumerate() {
        check_triple(
            &format!("transport.fireport1[{i}]"),
            tr1.get(i),
            [p.x_cm, p.y_cm, p.z_cm],
        )?;
    }

    // 6. Production rollouts
    let prod_vox = st_vox
        .get_field("production_rollouts")
        .ok_or_else(|| "missing production_rollouts".to_string())?;
    for (key, lane) in [
        ("war_factory_rollout", &tables.rollouts.war_factory),
        ("barracks_spawn", &tables.rollouts.barracks),
        ("shipyard_slipway", &tables.rollouts.shipyard),
    ] {
        let lv = prod_vox
            .get_field(key)
            .ok_or_else(|| format!("missing production_rollouts.{key}"))?;
        check_triple(
            &format!("{key}.rollout_origin"),
            lv.get_field("rollout_origin_vox"),
            [
                lane.rollout_origin_cm.x_cm,
                lane.rollout_origin_cm.y_cm,
                lane.rollout_origin_cm.z_cm,
            ],
        )?;
        check_triple(
            &format!("{key}.exit_primary"),
            lv.get_field("exit_primary_vox"),
            [
                lane.exit_primary_cm.x_cm,
                lane.exit_primary_cm.y_cm,
                lane.exit_primary_cm.z_cm,
            ],
        )?;
    }

    // 7. Tactical Airfield 4-Pad sockets
    let af_vox = st_vox
        .get_field("tactical_airfield_4pad")
        .ok_or_else(|| "missing tactical_airfield_4pad".to_string())?;
    check_triple(
        "airfield.radar_tower",
        af_vox.get_field("radar_tower_vox"),
        [
            tables.airfield.radar_tower_cm.x_cm,
            tables.airfield.radar_tower_cm.y_cm,
            tables.airfield.radar_tower_cm.z_cm,
        ],
    )?;
    let af_pads = af_vox
        .get_field("pads")
        .and_then(PureIntJsonValue::as_array)
        .ok_or_else(|| "missing tactical_airfield_4pad.pads".to_string())?;
    for (i, pad) in tables.airfield.pads.iter().enumerate() {
        let pv = &af_pads[i];
        check_triple(
            &format!("airfield.pad[{i}].park"),
            pv.get_field("park_vox"),
            [pad.park_cm.x_cm, pad.park_cm.y_cm, pad.park_cm.z_cm],
        )?;
        check_triple(
            &format!("airfield.pad[{i}].rearm"),
            pv.get_field("rearm_vox"),
            [pad.rearm_cm.x_cm, pad.rearm_cm.y_cm, pad.rearm_cm.z_cm],
        )?;
        check_triple(
            &format!("airfield.pad[{i}].taxi_entry"),
            pv.get_field("taxi_entry_vox"),
            [
                pad.taxi_entry_cm.x_cm,
                pad.taxi_entry_cm.y_cm,
                pad.taxi_entry_cm.z_cm,
            ],
        )?;
        check_triple(
            &format!("airfield.pad[{i}].runway_start"),
            pv.get_field("runway_start_vox"),
            [
                pad.runway_start_cm.x_cm,
                pad.runway_start_cm.y_cm,
                pad.runway_start_cm.z_cm,
            ],
        )?;
        check_triple(
            &format!("airfield.pad[{i}].runway_end"),
            pv.get_field("runway_end_vox"),
            [
                pad.runway_end_cm.x_cm,
                pad.runway_end_cm.y_cm,
                pad.runway_end_cm.z_cm,
            ],
        )?;
    }

    // 8. Verify 100% of entity_socket_bindings keys match
    let manifest_bindings = st_vox
        .get_field("entity_socket_bindings")
        .and_then(PureIntJsonValue::as_object)
        .ok_or_else(|| "missing entity_socket_bindings".to_string())?;
    for eid in tables.entity_bindings.keys() {
        if !manifest_bindings.contains_key(eid) {
            return Err(format!(
                "bake_manifest.json missing entity_socket_bindings entry '{eid}'"
            ));
        }
    }

    Ok(checked)
}

pub fn load_bake_entity_specs(
    workspace_root: &Path,
) -> Result<BTreeMap<String, BakeEntitySpec>, String> {
    let bake_raw =
        fs::read_to_string(workspace_root.join("tools/pixel_bake_pipeline/bake_manifest.json"))
            .map_err(|e| format!("failed to read bake_manifest.json: {e}"))?;
    let doc = parse_pure_int_json(&bake_raw)
        .map_err(|e| format!("bake_manifest.json parse error: {e:?}"))?;

    let ent_obj = doc
        .get_field("entities")
        .and_then(PureIntJsonValue::as_object)
        .ok_or_else(|| "bake_manifest.json missing entities".to_string())?;

    let mut out = BTreeMap::new();
    for (eid, val) in ent_obj {
        let atlas_id = val
            .get_field("atlas_id")
            .and_then(PureIntJsonValue::as_str)
            .unwrap_or("")
            .to_string();
        let vox_source_rel = val
            .get_field("vox_source_rel")
            .and_then(PureIntJsonValue::as_str)
            .unwrap_or("")
            .to_string();
        let extends_visual_hull = val
            .get_field("extends_visual_hull")
            .and_then(PureIntJsonValue::as_str)
            .map(String::from);
        let is_structure = val
            .get_field("is_structure")
            .and_then(PureIntJsonValue::as_bool)
            .unwrap_or(false);
        let is_strike_jet = val
            .get_field("is_strike_jet")
            .and_then(PureIntJsonValue::as_bool)
            .unwrap_or(false);
        let is_infantry = val
            .get_field("is_infantry")
            .and_then(PureIntJsonValue::as_bool)
            .unwrap_or(false);
        let hull_directions = val
            .get_field("hull_directions")
            .and_then(PureIntJsonValue::as_i64)
            .unwrap_or(16) as u8;
        let roll_bank_states = val
            .get_field("roll_bank_states")
            .and_then(PureIntJsonValue::as_i64)
            .unwrap_or(1) as u8;
        let turret_directions = val
            .get_field("turret_directions")
            .and_then(PureIntJsonValue::as_i64)
            .unwrap_or(0) as u8;
        let frame_size_px = parse_pair_u16(val.get_field("frame_size_px")).unwrap_or([48, 48]);
        let turret_frame_size_px = val
            .get_field("turret_frame_size_px")
            .and_then(PureIntJsonValue::as_i64)
            .unwrap_or(0) as u16;
        let turret_pivot_cm =
            parse_triple_i32(val.get_field("turret_pivot_cm")).unwrap_or([0, 0, 0]);
        let turret_pivot_vox =
            parse_triple_i16(val.get_field("turret_pivot_vox")).unwrap_or([0, 0, 0]);
        let hull_half_vox = parse_triple_i16(val.get_field("hull_half_vox")).unwrap_or([8, 10, 6]);
        let turret_half_vox =
            parse_triple_i16(val.get_field("turret_half_vox")).unwrap_or([4, 5, 4]);
        let barrel_len_vox = val
            .get_field("barrel_len_vox")
            .and_then(PureIntJsonValue::as_i64)
            .unwrap_or(0) as i16;

        let infantry_profile = if is_infantry {
            let faction = FactionSlot::from_entity_id(eid).unwrap_or(FactionSlot::Atc);
            let slots = val.get_field("slots");
            Some(InfantryPaperDollProfile::from_manifest_slots(
                eid,
                faction,
                slots
                    .and_then(|s| s.get_field("headgear_optics"))
                    .and_then(PureIntJsonValue::as_str),
                slots
                    .and_then(|s| s.get_field("torso_armor"))
                    .and_then(PureIntJsonValue::as_str),
                slots
                    .and_then(|s| s.get_field("legs_boots"))
                    .and_then(PureIntJsonValue::as_str),
                slots
                    .and_then(|s| s.get_field("backpack_kit"))
                    .and_then(PureIntJsonValue::as_str),
                slots
                    .and_then(|s| s.get_field("weapon_prop"))
                    .and_then(PureIntJsonValue::as_str),
            ))
        } else {
            None
        };

        out.insert(
            eid.clone(),
            BakeEntitySpec {
                entity_id: eid.clone(),
                atlas_id,
                vox_source_rel,
                extends_visual_hull,
                is_structure,
                is_strike_jet,
                is_infantry,
                hull_directions,
                roll_bank_states,
                turret_directions,
                frame_size_px,
                turret_frame_size_px,
                turret_pivot_cm,
                turret_pivot_vox,
                hull_half_vox,
                turret_half_vox,
                barrel_len_vox,
                infantry_profile,
            },
        );
    }

    Ok(out)
}

/// Loads an entity `.vox` from `assets_raw/voxels/` if present, OR deterministically synthesizes
/// a 100% original-IP multi-node `.vox` `VoxFile` at `1 Voxel = 10 cm` centered at `[0, 0, 0]`.
pub fn load_or_synthesize_entity_vox(
    workspace_root: &Path,
    spec: &BakeEntitySpec,
    all_specs: &BTreeMap<String, BakeEntitySpec>,
    palettes: &LoadedPalettes,
) -> Result<VoxFile, String> {
    let raw_path = workspace_root.join(&spec.vox_source_rel);
    if raw_path.is_file() {
        let bytes = fs::read(&raw_path)
            .map_err(|e| format!("failed to read {}: {e}", raw_path.display()))?;
        let vox = VoxFile::from_bytes(&bytes)
            .map_err(|e| format!("failed to parse {}: {e}", raw_path.display()))?;
        return Ok(vox);
    }

    if let Some(profile) = &spec.infantry_profile {
        return Ok(synthesize_infantry_vox_file(profile, palettes));
    }

    // For `extends_visual_hull` variants, reuse parent `hull` voxels + synthesize variant `turret`/trim!
    let hull_spec = spec
        .extends_visual_hull
        .as_deref()
        .and_then(|pid| all_specs.get(pid))
        .unwrap_or(spec);

    Ok(synthesize_vehicle_or_structure_vox_file(
        hull_spec, spec, palettes,
    ))
}

pub fn synthesize_infantry_vox_file(
    profile: &InfantryPaperDollProfile,
    palettes: &LoadedPalettes,
) -> VoxFile {
    let micro = assemble_modular_infantry_voxels(profile);
    let mut per_part: BTreeMap<RigPartId, Vec<WorldVoxel>> = BTreeMap::new();
    for p in RigPartId::ALL {
        per_part.insert(p, Vec::new());
    }
    for mv in micro {
        per_part.get_mut(&mv.part).unwrap().push(WorldVoxel {
            x: mv.rest_vox[0] as i32,
            y: mv.rest_vox[1] as i32,
            z: mv.rest_vox[2] as i32,
            color_index: mv.color_index,
            branch_name: Some(mv.part.node_name().to_string()),
        });
    }

    build_multi_node_vox_file(
        &per_part
            .into_iter()
            .map(|(part, voxels)| {
                let name = part.node_name().to_string();
                let pivot = part.rest_joint_pivot_vox();
                (
                    name,
                    [pivot[0] as i32, pivot[1] as i32, pivot[2] as i32],
                    voxels,
                )
            })
            .collect::<Vec<_>>(),
        palettes,
    )
}

pub fn synthesize_vehicle_or_structure_vox_file(
    hull_spec: &BakeEntitySpec,
    turret_and_variant_spec: &BakeEntitySpec,
    palettes: &LoadedPalettes,
) -> VoxFile {
    let hull_voxels = synthesize_hull_world_voxels(hull_spec, turret_and_variant_spec);
    let mut branches: Vec<(String, [i32; 3], Vec<WorldVoxel>)> =
        vec![("hull".to_string(), [0, 0, 0], hull_voxels)];

    if turret_and_variant_spec.turret_directions > 0 {
        let turret_voxels = synthesize_turret_world_voxels(turret_and_variant_spec);
        let p = turret_and_variant_spec.turret_pivot_vox;
        branches.push((
            "turret".to_string(),
            [p[0] as i32, p[1] as i32, p[2] as i32],
            turret_voxels,
        ));
    }

    build_multi_node_vox_file(&branches, palettes)
}

fn build_multi_node_vox_file(
    branches: &[(String, [i32; 3], Vec<WorldVoxel>)],
    palettes: &LoadedPalettes,
) -> VoxFile {
    let mut vox = VoxFile {
        version: 200,
        models: Vec::new(),
        palette: palettes.palette_255,
        materials: palettes.materials.clone(),
        scene_nodes: BTreeMap::new(),
    };

    // Node 0: root nTRN -> Node 1: root nGRP -> child nTRN branches
    let mut root_group_children = Vec::new();
    let mut next_node_id: u32 = 2;

    for (branch_name, pivot_vox, world_voxels) in branches {
        let (min_x, max_x, min_y, max_y, min_z, max_z) = if world_voxels.is_empty() {
            (0, 0, 0, 0, 0, 0)
        } else {
            let mut mn_x = i32::MAX;
            let mut mx_x = i32::MIN;
            let mut mn_y = i32::MAX;
            let mut mx_y = i32::MIN;
            let mut mn_z = i32::MAX;
            let mut mx_z = i32::MIN;
            for v in world_voxels {
                mn_x = mn_x.min(v.x);
                mx_x = mx_x.max(v.x);
                mn_y = mn_y.min(v.y);
                mx_y = mx_y.max(v.y);
                mn_z = mn_z.min(v.z);
                mx_z = mx_z.max(v.z);
            }
            (mn_x, mx_x, mn_y, mx_y, mn_z, mx_z)
        };

        let sx = (max_x - min_x + 1).clamp(1, 255) as u32;
        let sy = (max_y - min_y + 1).clamp(1, 255) as u32;
        let sz = (max_z - min_z + 1).clamp(1, 255) as u32;
        let hx = (sx / 2) as i32;
        let hy = (sy / 2) as i32;
        let hz = (sz / 2) as i32;

        // Deduplicate & pack local [0..sx, 0..sy, 0..sz]
        let mut dedup: BTreeMap<(u8, u8, u8), u8> = BTreeMap::new();
        for v in world_voxels {
            let lx = (v.x - min_x).clamp(0, 254) as u8;
            let ly = (v.y - min_y).clamp(0, 254) as u8;
            let lz = (v.z - min_z).clamp(0, 254) as u8;
            dedup.insert((lx, ly, lz), v.color_index);
        }
        let local_voxels: Vec<VoxPoint> = dedup
            .into_iter()
            .map(|((x, y, z), color_index)| VoxPoint {
                x,
                y,
                z,
                color_index,
            })
            .collect();

        let model_id = vox.models.len() as u32;
        vox.models.push(VoxModel {
            size: [sx, sy, sz],
            voxels: local_voxels,
        });

        // world_vox = (local - floor(size/2)) + trans_total
        // where local = world - min => world = (world - min - floor(size/2)) + trans_total
        // => trans_total = min + floor(size/2)
        let total_trans = [min_x + hx, min_y + hy, min_z + hz];

        // Branch pivot nTRN (named `branch_name`) -> inner offset nGRP -> leaf nTRN -> nSHP
        // This guarantees `branch_pivots_vox[branch_name] == pivot_vox` AND exact world reconstruction!
        let branch_trn_id = next_node_id;
        let branch_grp_id = next_node_id + 1;
        let inner_trn_id = next_node_id + 2;
        let shp_id = next_node_id + 3;
        next_node_id += 4;

        root_group_children.push(branch_trn_id);

        vox.scene_nodes.insert(
            branch_trn_id,
            VoxSceneNode::Transform(VoxTransformNode {
                node_id: branch_trn_id,
                name: Some(branch_name.clone()),
                attrs: BTreeMap::new(),
                child_node_id: branch_grp_id,
                reserved_id: -1,
                layer_id: 0,
                frames: vec![VoxTrnFrame {
                    translation: *pivot_vox,
                    rotation_byte: 4,
                    extra_attrs: BTreeMap::new(),
                }],
            }),
        );
        vox.scene_nodes.insert(
            branch_grp_id,
            VoxSceneNode::Group(VoxGroupNode {
                node_id: branch_grp_id,
                attrs: BTreeMap::new(),
                child_node_ids: vec![inner_trn_id],
            }),
        );
        vox.scene_nodes.insert(
            inner_trn_id,
            VoxSceneNode::Transform(VoxTransformNode {
                node_id: inner_trn_id,
                name: None,
                attrs: BTreeMap::new(),
                child_node_id: shp_id,
                reserved_id: -1,
                layer_id: 0,
                frames: vec![VoxTrnFrame {
                    translation: [
                        total_trans[0] - pivot_vox[0],
                        total_trans[1] - pivot_vox[1],
                        total_trans[2] - pivot_vox[2],
                    ],
                    rotation_byte: 4,
                    extra_attrs: BTreeMap::new(),
                }],
            }),
        );
        vox.scene_nodes.insert(
            shp_id,
            VoxSceneNode::Shape(VoxShapeNode {
                node_id: shp_id,
                attrs: BTreeMap::new(),
                models: vec![VoxShapeModelRef {
                    model_id,
                    attrs: BTreeMap::new(),
                }],
            }),
        );
    }

    vox.scene_nodes.insert(
        0,
        VoxSceneNode::Transform(VoxTransformNode {
            node_id: 0,
            name: None,
            attrs: BTreeMap::new(),
            child_node_id: 1,
            reserved_id: -1,
            layer_id: 0,
            frames: vec![VoxTrnFrame::default()],
        }),
    );
    vox.scene_nodes.insert(
        1,
        VoxSceneNode::Group(VoxGroupNode {
            node_id: 1,
            attrs: BTreeMap::new(),
            child_node_ids: root_group_children,
        }),
    );

    vox
}

pub fn synthesize_hull_world_voxels(
    hull_spec: &BakeEntitySpec,
    variant_spec: &BakeEntitySpec,
) -> Vec<WorldVoxel> {
    let mut out = Vec::new();
    let faction = FactionSlot::from_entity_id(&variant_spec.entity_id);
    let armor_col: u8 = match faction {
        Some(FactionSlot::Atc) => 38,
        Some(FactionSlot::Vid) => 70,
        Some(FactionSlot::Hfs) => 102,
        None => {
            if variant_spec.entity_id.contains("ore") {
                164
            } else {
                138
            }
        }
    };
    let dark_col: u8 = match faction {
        Some(_) => armor_col.saturating_add(12),
        None => 130,
    };
    let emit_col: u8 = match faction {
        Some(FactionSlot::Atc) => 225,
        Some(FactionSlot::Vid) => 229,
        Some(FactionSlot::Hfs) => 233,
        None => 235,
    };
    // Variant trim distinction when `extends_visual_hull` is active
    let trim_col: u8 = if variant_spec.extends_visual_hull.is_some() {
        244
    } else {
        243
    };

    let hx = hull_spec.hull_half_vox[0].max(3) as i32;
    let hy = hull_spec.hull_half_vox[1].max(3) as i32;
    let hz = hull_spec.hull_half_vox[2].max(2) as i32;

    let mut push = |x: i32, y: i32, z: i32, color_index: u8| {
        out.push(WorldVoxel {
            x,
            y,
            z,
            color_index,
            branch_name: Some("hull".to_string()),
        });
    };

    // Special iconic neutral / projectile / ore / dam / bridge silhouettes
    if variant_spec.entity_id == "neutral_ore_standard"
        || variant_spec.entity_id == "neutral_ore_rich"
    {
        let is_rich = variant_spec.entity_id == "neutral_ore_rich";
        for z in 0..=hz {
            let rad = (hx - z / 2 - 2).max(1);
            for y in -rad..=rad {
                for x in -rad..=rad {
                    if x.abs() + y.abs() <= rad + 1 {
                        let col = if is_rich && z >= 5 { 234 } else { 164 };
                        push(x, y, z, col);
                    }
                }
            }
        }
        return out;
    }

    if variant_spec.is_strike_jet {
        // Swept delta fuselage + 1-voxel-thick wings + twin vertical tail fins
        for y in -hy..=hy {
            let span = (((hy - y).max(1) * hx) / (hy * 2).max(1)).clamp(1, hx);
            for x in -span..=span {
                let col = if x.abs() >= span - 1 {
                    trim_col
                } else {
                    armor_col
                };
                push(x, y, 3, col);
            }
            if y.abs() <= hy / 2 {
                for z in 2..=5 {
                    let col = if y > 1 && z == 5 { emit_col } else { armor_col };
                    push(0, y, z, col);
                }
            }
            if y <= -hy + 3 {
                // Twin tail fins (`1`-voxel-thick vertical planes)
                for z in 4..=7 {
                    push(-2, y, z, trim_col);
                    push(2, y, z, trim_col);
                }
            }
            if y == -hy {
                push(-1, y, 3, emit_col);
                push(1, y, 3, emit_col);
            }
        }
        return out;
    }

    if variant_spec.entity_id == "neutral_hydro_dam" {
        // 4x2 Hydro Dam wall + twin spillway gates + upper crest walkway
        for z in 0..=hz {
            for y in -hy..=hy {
                for x in -hx..=hx {
                    let is_spillway = (x.abs() >= 10 && x.abs() <= 18) && z <= hz - 6 && y >= 0;
                    if is_spillway {
                        continue;
                    }
                    let on_shell = z == 0 || z == hz || x.abs() == hx || y.abs() == hy;
                    if on_shell {
                        let col = if z == hz && y.abs() == hy - 1 {
                            184 // hazard rail
                        } else if z <= 3 && y == hy {
                            236 // water foam/sluice glow
                        } else {
                            armor_col
                        };
                        push(x, y, z, col);
                    }
                }
            }
        }
        return out;
    }

    if variant_spec.entity_id == "neutral_bridge_span" {
        // Truss bridge deck (`z = 2..4`) + side guardrails + under-arch piers
        for y in -hy..=hy {
            for x in -hx..=hx {
                if x.abs() == hx || y.abs() == hy || (x + y).abs() % 4 == 0 {
                    push(x, y, 3, armor_col);
                }
                push(x, y, 2, dark_col);
                if x.abs() == hx {
                    push(x, y, 4, 206);
                    if y.abs() % 6 == 0 {
                        push(x, y, 5, 184);
                    }
                }
            }
        }
        return out;
    }

    // Standard hollow shell base
    for z in 0..=hz {
        for y in -hy..=hy {
            for x in -hx..=hx {
                let on_shell = z == 0 || z == hz || x.abs() == hx || y.abs() == hy;
                if !on_shell {
                    continue;
                }
                let col = if z <= 2 && !hull_spec.is_structure && x.abs() >= hx - 1 {
                    dark_col
                } else if z == hz && (x.abs() == hx - 2 || y == hy - 2) {
                    trim_col
                } else if y == hy && z == (hz / 2).max(1) && x.abs() <= 2 {
                    emit_col
                } else if z == hz - 1 && x.abs() == hx {
                    206
                } else {
                    armor_col
                };
                push(x, y, z, col);
            }
        }
    }

    // Distinct architectural superstructure for structures
    if hull_spec.is_structure {
        let eid = hull_spec.entity_id.as_str();
        if eid.ends_with("_supply_refinery") {
            // Match `sockets_m02_tables.json` cranes at `[-20, 13, 34]` & `[+20, 13, 34]`
            for &cx in &[-20_i32, 20_i32] {
                for z in hz..=34 {
                    push(cx, 13, z, 208);
                    push(cx + 1, 13, z, 208);
                }
                for y in 13..=25 {
                    push(cx, y, 34, trim_col);
                }
            }
        } else if eid.ends_with("_tactical_airfield") {
            // Match `sockets_m02_tables.json` radar tower `[0, -48, 46]` (`460 cm`) & twin runways
            for z in hz..=46 {
                for dx in -1..=1 {
                    push(dx, -48, z, 208);
                }
            }
            for dx in -4..=4 {
                push(dx, -48, 46, emit_col);
            }
            for &rx in &[-26_i32, 26_i32] {
                for y in -34..=42 {
                    push(rx - 2, y, hz, 184);
                    push(rx + 2, y, hz, 184);
                }
            }
        } else if eid == "hfs_tbm_tunnel_hub" {
            // Subterranean portal arch around `[0, 0, 4]` (`40 cm`)
            for z in 1..=10 {
                for x in -5_i32..=5 {
                    if x.abs() == 5 || z == 10 {
                        push(x, 6, z, 208);
                    }
                }
            }
        } else {
            let tower_h = hz + (hz / 2).max(4);
            for z in (hz + 1)..=tower_h {
                for y in (-hy / 2)..=(-hy / 4).max(-hy / 2) {
                    for x in (-hx / 3)..=(hx / 3) {
                        let on_shell = z == tower_h
                            || x == -hx / 3
                            || x == hx / 3
                            || y == -hy / 2
                            || y == (-hy / 4).max(-hy / 2);
                        if on_shell {
                            let col = if z == tower_h {
                                trim_col
                            } else if z == tower_h - 1 {
                                emit_col
                            } else {
                                armor_col
                            };
                            push(x, y, z, col);
                        }
                    }
                }
            }
        }
    }

    out
}

pub fn synthesize_turret_world_voxels(spec: &BakeEntitySpec) -> Vec<WorldVoxel> {
    let mut out = Vec::new();
    let faction = FactionSlot::from_entity_id(&spec.entity_id);
    let armor_col: u8 = match faction {
        Some(FactionSlot::Atc) => 36,
        Some(FactionSlot::Vid) => 68,
        Some(FactionSlot::Hfs) => 100,
        None => 136,
    };
    let emit_col: u8 = match faction {
        Some(FactionSlot::Atc) => 226,
        Some(FactionSlot::Vid) => 230,
        Some(FactionSlot::Hfs) => 234,
        None => 235,
    };

    let px = spec.turret_pivot_vox[0] as i32;
    let py = spec.turret_pivot_vox[1] as i32;
    let pz = spec.turret_pivot_vox[2] as i32;
    let tx = spec.turret_half_vox[0].max(2) as i32;
    let ty = spec.turret_half_vox[1].max(2) as i32;
    let tz = spec.turret_half_vox[2].max(2) as i32;

    for z in pz..=(pz + tz) {
        for y in (py - ty)..=(py + ty) {
            for x in (px - tx)..=(px + tx) {
                if z == pz || z == pz + tz || (x - px).abs() == tx || (y - py).abs() == ty {
                    let col = if z == pz + tz && (x - px).abs() <= 1 {
                        244
                    } else {
                        armor_col
                    };
                    out.push(WorldVoxel {
                        x,
                        y,
                        z,
                        color_index: col,
                        branch_name: Some("turret".to_string()),
                    });
                }
            }
        }
    }

    // Forward `+Y` barrel(s): twin cannons for Colossus/Heavy VID, single barrel otherwise
    let blen = spec.barrel_len_vox.max(5) as i32;
    let bz = pz + (tz / 2).max(1);
    let twin = spec.entity_id.contains("goliath")
        || spec.entity_id.contains("helios")
        || spec.entity_id.contains("twin")
        || spec.entity_id.contains("flak");

    if twin {
        for &bx in &[px - 2, px + 2] {
            for y in (py + ty)..=(py + ty + blen) {
                out.push(WorldVoxel {
                    x: bx,
                    y,
                    z: bz,
                    color_index: if y == py + ty + blen { emit_col } else { 212 },
                    branch_name: Some("turret".to_string()),
                });
            }
        }
    } else {
        for y in (py + ty)..=(py + ty + blen) {
            out.push(WorldVoxel {
                x: px,
                y,
                z: bz,
                color_index: if y == py + ty + blen { emit_col } else { 212 },
                branch_name: Some("turret".to_string()),
            });
        }
    }

    out
}

/// Assembles the `5` modular equipment slots onto the `6` rigid articulated `.vox` parts around `[0, 0, 0]`.
pub fn assemble_modular_infantry_voxels(profile: &InfantryPaperDollProfile) -> Vec<RigMicroVoxel> {
    let mut out = Vec::with_capacity(280);

    let base_armor_idx: u8 = match profile.faction {
        FactionSlot::Atc => 40,
        FactionSlot::Vid => 72,
        FactionSlot::Hfs => 104,
    };
    let dark_under_idx: u8 = base_armor_idx + 8;
    let optic_emit_idx: u8 = match profile.faction {
        FactionSlot::Atc => 226,
        FactionSlot::Vid => 230,
        FactionSlot::Hfs => 234,
    };

    let mut push_box =
        |part: RigPartId, x0: i16, x1: i16, y0: i16, y1: i16, z0: i16, z1: i16, col: u8| {
            for z in z0..=z1 {
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        out.push(RigMicroVoxel {
                            part,
                            rest_vox: [x, y, z],
                            color_index: col,
                        });
                    }
                }
            }
        };

    // 1. Legs & Boots (`leg_l`, `leg_r`) resting on `z_vox == 0`
    let boot_w: i16 = 1;
    push_box(
        RigPartId::LegL,
        -2,
        -2 + boot_w,
        -1,
        1,
        0,
        1,
        dark_under_idx,
    );
    push_box(RigPartId::LegL, -2, -1, -1, 0, 2, 5, base_armor_idx);
    push_box(RigPartId::LegR, 2 - boot_w, 2, -1, 1, 0, 1, dark_under_idx);
    push_box(RigPartId::LegR, 1, 2, -1, 0, 2, 5, base_armor_idx);

    // 2. Torso Armor (`pelvis_torso`) with reserved TeamColor indices `240..=247`
    let (shoulder_min_x, shoulder_max_x): (i16, i16) = match profile.torso_armor {
        TorsoArmorSlot::CeramicPlate
        | TorsoArmorSlot::ReactiveCuirass
        | TorsoArmorSlot::HeroHeavyPlate => (-3, 3),
        // Asymmetrical frontier salvage vest: heavy left pauldron (-3) + right shoulder strap (+3)
        TorsoArmorSlot::SalvageVest => (-3, 3),
    };
    push_box(RigPartId::PelvisTorso, -2, 2, -1, 1, 5, 9, base_armor_idx);
    push_box(
        RigPartId::PelvisTorso,
        shoulder_min_x,
        shoulder_max_x,
        -1,
        1,
        8,
        9,
        242,
    );
    // Rear shoulder harness straps flanking backpack so TeamColor stays readable across all 8 angles
    push_box(RigPartId::PelvisTorso, -3, -2, -2, -1, 7, 9, 243);
    push_box(RigPartId::PelvisTorso, 2, 3, -2, -1, 7, 9, 243);
    push_box(RigPartId::PelvisTorso, -1, 1, 1, 2, 6, 8, 245);

    // 3. Headgear & Optics (`head`)
    push_box(RigPartId::Head, -2, 2, -2, 1, 10, 13, base_armor_idx);
    push_box(RigPartId::Head, -1, 1, 2, 2, 11, 12, optic_emit_idx);
    match profile.headgear_optics {
        HeadgearOpticsSlot::CompositeVisor => {
            push_box(RigPartId::Head, -2, 2, -1, 1, 13, 14, 243);
        }
        HeadgearOpticsSlot::ReconNvg => {
            push_box(RigPartId::Head, -1, 1, 2, 3, 12, 12, optic_emit_idx);
        }
        HeadgearOpticsSlot::SlopedAssaultHelm => {
            push_box(RigPartId::Head, -2, 2, -2, 1, 13, 14, 204);
        }
        HeadgearOpticsSlot::SaboteurHood => {
            push_box(RigPartId::Head, -2, 2, -2, 1, 13, 13, dark_under_idx);
        }
        HeadgearOpticsSlot::FrontierBreather => {
            push_box(RigPartId::Head, -1, 1, 1, 2, 10, 11, 206);
        }
        HeadgearOpticsSlot::HeroCrestVisor => {
            push_box(RigPartId::Head, -1, 1, -1, 1, 14, 15, 246);
        }
    }

    // 4. Backpack Kit (`back_kit`)
    match profile.backpack_kit {
        BackpackKitSlot::CompactComms => {
            push_box(RigPartId::BackKit, -1, 1, -3, -2, 6, 9, dark_under_idx);
        }
        BackpackKitSlot::AtgmCanisterRack => {
            push_box(RigPartId::BackKit, -2, 2, -3, -2, 6, 10, 205);
        }
        BackpackKitSlot::CloakSensorMast => {
            push_box(RigPartId::BackKit, -1, 1, -3, -2, 6, 9, dark_under_idx);
            push_box(RigPartId::BackKit, 1, 1, -3, -3, 10, 13, optic_emit_idx);
        }
        BackpackKitSlot::PyroThermoTanks => {
            push_box(RigPartId::BackKit, -2, -1, -4, -2, 6, 10, 244);
            push_box(RigPartId::BackKit, 1, 2, -4, -2, 6, 10, 244);
        }
        BackpackKitSlot::PhaseCloakSpine => {
            push_box(RigPartId::BackKit, 0, 0, -3, -2, 6, 10, optic_emit_idx);
        }
        BackpackKitSlot::ServoWelder => {
            push_box(RigPartId::BackKit, -2, 2, -3, -2, 6, 9, 208);
        }
        BackpackKitSlot::HeroOrdnancePod => {
            push_box(RigPartId::BackKit, -2, 2, -4, -2, 7, 11, 245);
            push_box(RigPartId::BackKit, -1, 1, -3, -2, 12, 13, 210);
        }
    }

    // 5. Forearms + Weapon Prop (`arms_weapon`), counter-balanced `<= 8` voxels forward reach (`+Y`)
    push_box(RigPartId::ArmsWeapon, 1, 2, 0, 3, 7, 8, base_armor_idx);
    match profile.weapon_prop {
        WeaponPropSlot::AssaultRifle => {
            push_box(RigPartId::ArmsWeapon, 1, 2, 2, 6, 7, 8, 210);
        }
        WeaponPropSlot::MarksmanCarbine => {
            push_box(RigPartId::ArmsWeapon, 1, 1, 2, 7, 7, 8, 212);
            push_box(RigPartId::ArmsWeapon, 1, 1, 3, 5, 9, 9, optic_emit_idx);
        }
        WeaponPropSlot::CounterBalancedAtgmTube => {
            push_box(RigPartId::ArmsWeapon, 2, 3, -4, 6, 9, 10, 214);
            push_box(RigPartId::ArmsWeapon, 2, 3, 6, 6, 9, 10, optic_emit_idx);
        }
        WeaponPropSlot::ThermobaricProjector => {
            push_box(RigPartId::ArmsWeapon, 1, 2, 1, 6, 6, 8, 212);
            push_box(RigPartId::ArmsWeapon, 1, 2, 6, 6, 7, 7, optic_emit_idx);
        }
        WeaponPropSlot::SuppressedCarbine => {
            push_box(RigPartId::ArmsWeapon, 1, 1, 2, 6, 7, 7, 206);
        }
        WeaponPropSlot::PlasmaCutter => {
            push_box(RigPartId::ArmsWeapon, 1, 2, 1, 5, 7, 8, 210);
            push_box(RigPartId::ArmsWeapon, 1, 2, 5, 5, 7, 8, optic_emit_idx);
        }
        WeaponPropSlot::HeroHeavyCannon => {
            push_box(RigPartId::ArmsWeapon, 1, 3, 1, 6, 6, 8, 215);
            push_box(RigPartId::ArmsWeapon, 2, 2, 6, 7, 7, 7, optic_emit_idx);
        }
        WeaponPropSlot::OversizedTestBarrel { forward_reach_vox } => {
            push_box(RigPartId::ArmsWeapon, 1, 2, 0, forward_reach_vox, 7, 8, 210);
        }
    }

    out
}

pub fn extract_infantry_rig_voxels_from_vox(vox: &VoxFile) -> Result<Vec<RigMicroVoxel>, String> {
    let flat = vox
        .flatten_scene_to_world_voxels()
        .map_err(|e| format!("failed to flatten infantry .vox: {e}"))?;
    let mut out = Vec::with_capacity(flat.voxels.len());
    for wv in flat.voxels {
        let part = wv
            .branch_name
            .as_deref()
            .and_then(RigPartId::from_node_name)
            .unwrap_or(RigPartId::PelvisTorso);
        out.push(RigMicroVoxel {
            part,
            rest_vox: [wv.x as i16, wv.y as i16, wv.z as i16],
            color_index: wv.color_index,
        });
    }
    Ok(out)
}

pub const fn sample_part_pose_int(
    part: RigPartId,
    clip_idx: u8,
    keyframe_idx: u8,
) -> PartPoseTransformInt {
    let kf = keyframe_idx & 3;
    match clip_idx & 3 {
        // Clip 0: Idle
        0 => {
            let scan_yaw: i16 = match kf {
                1 => 400,
                3 => -400,
                _ => 0,
            };
            match part {
                RigPartId::Head => PartPoseTransformInt {
                    pitch_cdeg: 0,
                    roll_cdeg: 0,
                    yaw_cdeg: scan_yaw,
                    delta_vox: [0, 0, 0],
                },
                RigPartId::ArmsWeapon => PartPoseTransformInt {
                    pitch_cdeg: if kf == 2 { -250 } else { 0 },
                    roll_cdeg: 0,
                    yaw_cdeg: scan_yaw / 2,
                    delta_vox: [0, 0, 0],
                },
                _ => PartPoseTransformInt::IDENTITY,
            }
        }
        // Clip 1: Sprint
        1 => {
            let stride: i16 = match kf {
                0 => 2200,
                1 => 0,
                2 => -2200,
                _ => 0,
            };
            let bob: i16 = if kf == 1 || kf == 3 { 1 } else { 0 };
            match part {
                RigPartId::LegL => PartPoseTransformInt {
                    pitch_cdeg: stride,
                    roll_cdeg: 0,
                    yaw_cdeg: 0,
                    delta_vox: [0, 0, bob],
                },
                RigPartId::LegR => PartPoseTransformInt {
                    pitch_cdeg: -stride,
                    roll_cdeg: 0,
                    yaw_cdeg: 0,
                    delta_vox: [0, 0, bob],
                },
                RigPartId::PelvisTorso | RigPartId::BackKit => PartPoseTransformInt {
                    pitch_cdeg: 600,
                    roll_cdeg: 0,
                    yaw_cdeg: 0,
                    delta_vox: [0, 0, bob],
                },
                RigPartId::Head => PartPoseTransformInt {
                    pitch_cdeg: 300,
                    roll_cdeg: 0,
                    yaw_cdeg: 0,
                    delta_vox: [0, 0, bob],
                },
                RigPartId::ArmsWeapon => PartPoseTransformInt {
                    pitch_cdeg: -stride / 3,
                    roll_cdeg: 0,
                    yaw_cdeg: -600,
                    delta_vox: [0, 0, bob],
                },
            }
        }
        // Clip 2: Fire
        2 => {
            let recoil_y: i16 = if kf == 1 { -1 } else { 0 };
            let recoil_pitch: i16 = if kf == 1 { -700 } else { -200 };
            match part {
                RigPartId::ArmsWeapon => PartPoseTransformInt {
                    pitch_cdeg: recoil_pitch,
                    roll_cdeg: 0,
                    yaw_cdeg: 0,
                    delta_vox: [0, recoil_y, 0],
                },
                RigPartId::PelvisTorso | RigPartId::BackKit => PartPoseTransformInt {
                    pitch_cdeg: 300,
                    roll_cdeg: 0,
                    yaw_cdeg: 400,
                    delta_vox: [0, 0, 0],
                },
                RigPartId::LegR => PartPoseTransformInt {
                    pitch_cdeg: -900,
                    roll_cdeg: 0,
                    yaw_cdeg: 0,
                    delta_vox: [0, -1, 0],
                },
                _ => PartPoseTransformInt::IDENTITY,
            }
        }
        // Clip 3: KneelProne
        _ => {
            let recoil_y: i16 = if kf == 2 { -1 } else { 0 };
            match part {
                RigPartId::LegL => PartPoseTransformInt {
                    pitch_cdeg: 1800,
                    roll_cdeg: 0,
                    yaw_cdeg: 0,
                    delta_vox: [0, 1, -2],
                },
                RigPartId::LegR => PartPoseTransformInt {
                    pitch_cdeg: -2400,
                    roll_cdeg: 0,
                    yaw_cdeg: 0,
                    delta_vox: [0, -1, -2],
                },
                RigPartId::PelvisTorso | RigPartId::BackKit => PartPoseTransformInt {
                    pitch_cdeg: 900,
                    roll_cdeg: 0,
                    yaw_cdeg: 0,
                    delta_vox: [0, 0, -2],
                },
                RigPartId::Head => PartPoseTransformInt {
                    pitch_cdeg: 400,
                    roll_cdeg: 0,
                    yaw_cdeg: 0,
                    delta_vox: [0, 0, -2],
                },
                RigPartId::ArmsWeapon => PartPoseTransformInt {
                    pitch_cdeg: -300,
                    roll_cdeg: 0,
                    yaw_cdeg: 0,
                    delta_vox: [0, recoil_y, -2],
                },
            }
        }
    }
}

pub fn evaluate_posed_voxel_int(
    mv: &RigMicroVoxel,
    clip_idx: u8,
    dir_8: u8,
    keyframe_idx: u8,
) -> [i32; 3] {
    let pivot = mv.part.rest_joint_pivot_vox();
    let pose = sample_part_pose_int(mv.part, clip_idx, keyframe_idx);

    let lx = (mv.rest_vox[0] - pivot[0]) as i64;
    let ly = (mv.rest_vox[1] - pivot[1]) as i64;
    let lz = (mv.rest_vox[2] - pivot[2]) as i64;

    let (ly1, lz1) = rotate_2d_lut(ly, lz, pose.pitch_cdeg);
    let (lx2, lz2) = rotate_2d_lut(lx, lz1, pose.roll_cdeg);
    let (lx3, ly3) = rotate_2d_lut(lx2, ly1, pose.yaw_cdeg);

    let px = (pivot[0] + pose.delta_vox[0]) as i64 + lx3;
    let py = (pivot[1] + pose.delta_vox[1]) as i64 + ly3;
    let pz = ((pivot[2] + pose.delta_vox[2]) as i64 + lz2).max(0);

    const TARGET_YAW_CDEG_8: [i16; 8] = [0, 4500, 9000, 13500, 18000, -13500, -9000, -4500];
    let target_yaw = TARGET_YAW_CDEG_8[(dir_8 & 7) as usize];
    let rot_from_rest = wrap_cdeg_i16((target_yaw as i32) - 9000);
    let (wx, wy) = rotate_2d_lut(px, py, rot_from_rest);

    [wx as i32, wy as i32, pz as i32]
}

#[inline]
pub fn rotate_2d_lut(a: i64, b: i64, angle_cdeg: i16) -> (i64, i64) {
    if angle_cdeg == 0 {
        return (a, b);
    }
    let s = sin_cdeg(i32::from(angle_cdeg)).raw as i128;
    let c = cos_cdeg(i32::from(angle_cdeg)).raw as i128;
    let scale = Fixed64::ONE.raw as i128;
    let half = scale / 2;
    let ra_num = (a as i128) * c - (b as i128) * s;
    let rb_num = (a as i128) * s + (b as i128) * c;
    let ra = if ra_num >= 0 {
        ((ra_num + half) / scale) as i64
    } else {
        ((ra_num - half) / scale) as i64
    };
    let rb = if rb_num >= 0 {
        ((rb_num + half) / scale) as i64
    } else {
        ((rb_num - half) / scale) as i64
    };
    (ra, rb)
}

#[inline]
pub const fn wrap_cdeg_i16(mut deg: i32) -> i16 {
    while deg <= -18_000 {
        deg += 36_000;
    }
    while deg > 18_000 {
        deg -= 36_000;
    }
    deg as i16
}

pub fn verify_18_canonical_infantry_ids(specs: &BTreeMap<String, BakeEntitySpec>) -> Vec<String> {
    let mut ids: Vec<String> = specs
        .values()
        .filter(|s| s.is_infantry)
        .map(|s| s.entity_id.clone())
        .collect();
    ids.sort();
    let unique: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
    assert_eq!(unique.len(), ids.len());
    ids
}

fn parse_pair_u16(val: Option<&PureIntJsonValue>) -> Option<[u16; 2]> {
    let arr = val?.as_array()?;
    if arr.len() != 2 {
        return None;
    }
    Some([arr[0].as_i64()? as u16, arr[1].as_i64()? as u16])
}

fn parse_triple_i32(val: Option<&PureIntJsonValue>) -> Option<[i32; 3]> {
    let arr = val?.as_array()?;
    if arr.len() != 3 {
        return None;
    }
    Some([
        arr[0].as_i64()? as i32,
        arr[1].as_i64()? as i32,
        arr[2].as_i64()? as i32,
    ])
}

fn parse_triple_i16(val: Option<&PureIntJsonValue>) -> Option<[i16; 3]> {
    let arr = val?.as_array()?;
    if arr.len() != 3 {
        return None;
    }
    Some([
        arr[0].as_i64()? as i16,
        arr[1].as_i64()? as i16,
        arr[2].as_i64()? as i16,
    ])
}
