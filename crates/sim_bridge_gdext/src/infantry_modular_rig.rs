use core_sim::{Fixed64, cos_cdeg, sin_cdeg};

use crate::multimesh_pools::FactionVisualSlot;

/// Reserved `.vox` palette indices `240..=247` (`SPEC.md` §3.1):
/// Rendered as neutral grayscale luminance in `Diffuse` and `Mask.R = 255` in `Lossless Mask`.
pub const TEAM_COLOR_PALETTE_MIN: u8 = 240;
pub const TEAM_COLOR_PALETTE_MAX: u8 = 247;

/// Emissive visor / optic / reactor palette range (`Mask.G = 255`).
pub const EMISSIVE_PALETTE_MIN: u8 = 224;
pub const EMISSIVE_PALETTE_MAX: u8 = 239;

/// Metallic weapon / trim palette range (`Mask.B = 220`).
pub const METALLIC_PALETTE_MIN: u8 = 200;
pub const METALLIC_PALETTE_MAX: u8 = 223;

#[inline]
pub const fn is_team_color_index(color_index: u8) -> bool {
    color_index >= TEAM_COLOR_PALETTE_MIN && color_index <= TEAM_COLOR_PALETTE_MAX
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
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

/// Clean-room `5`-Slot Modular Voxel Paper-Doll profile centered on `[0, 0, 0]`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct InfantryPaperDollProfile {
    pub faction: FactionVisualSlot,
    pub headgear_optics: HeadgearOpticsSlot,
    pub torso_armor: TorsoArmorSlot,
    pub legs_boots: LegsBootsSlot,
    pub backpack_kit: BackpackKitSlot,
    pub weapon_prop: WeaponPropSlot,
}

impl InfantryPaperDollProfile {
    pub fn from_prototype_id(prototype_id: &str, faction: FactionVisualSlot) -> Self {
        if prototype_id.contains("lancer")
            || prototype_id.contains("anvil")
            || prototype_id.contains("viper")
        {
            Self {
                faction,
                headgear_optics: match faction {
                    FactionVisualSlot::Atc => HeadgearOpticsSlot::CompositeVisor,
                    FactionVisualSlot::Vid => HeadgearOpticsSlot::SlopedAssaultHelm,
                    FactionVisualSlot::Hfs => HeadgearOpticsSlot::FrontierBreather,
                },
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

    const fn default_head(faction: FactionVisualSlot) -> HeadgearOpticsSlot {
        match faction {
            FactionVisualSlot::Atc => HeadgearOpticsSlot::CompositeVisor,
            FactionVisualSlot::Vid => HeadgearOpticsSlot::SlopedAssaultHelm,
            FactionVisualSlot::Hfs => HeadgearOpticsSlot::FrontierBreather,
        }
    }

    const fn default_torso(faction: FactionVisualSlot) -> TorsoArmorSlot {
        match faction {
            FactionVisualSlot::Atc => TorsoArmorSlot::CeramicPlate,
            FactionVisualSlot::Vid => TorsoArmorSlot::ReactiveCuirass,
            FactionVisualSlot::Hfs => TorsoArmorSlot::SalvageVest,
        }
    }

    const fn default_legs(faction: FactionVisualSlot) -> LegsBootsSlot {
        match faction {
            FactionVisualSlot::Atc => LegsBootsSlot::ExoGreaves,
            FactionVisualSlot::Vid => LegsBootsSlot::ArmoredJackboots,
            FactionVisualSlot::Hfs => LegsBootsSlot::AgileGaiters,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InfantryBakeError {
    InfantryFrameBoundsOverflow {
        clip_idx: u8,
        dir_8: u8,
        keyframe_idx: u8,
        span_u_px: i32,
        span_v_px: i32,
    },
}

/// Assembles the `5` modular equipment slots onto the `6` rigid articulated `.vox` parts around `[0, 0, 0]`.
pub fn assemble_modular_infantry_voxels(profile: &InfantryPaperDollProfile) -> Vec<RigMicroVoxel> {
    let mut out = Vec::with_capacity(280);

    let base_armor_idx: u8 = match profile.faction {
        FactionVisualSlot::Atc => 40,
        FactionVisualSlot::Vid => 72,
        FactionVisualSlot::Hfs => 104,
    };
    let dark_under_idx: u8 = base_armor_idx + 8;
    let optic_emit_idx: u8 = match profile.faction {
        FactionVisualSlot::Atc => 226,
        FactionVisualSlot::Vid => 230,
        FactionVisualSlot::Hfs => 234,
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
    let boot_w: i16 = match profile.legs_boots {
        LegsBootsSlot::ArmoredJackboots => 1,
        LegsBootsSlot::ExoGreaves | LegsBootsSlot::AgileGaiters => 1,
    };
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
    let shoulder_half_x: i16 = match profile.torso_armor {
        TorsoArmorSlot::CeramicPlate => 3,
        TorsoArmorSlot::ReactiveCuirass | TorsoArmorSlot::HeroHeavyPlate => 3,
        TorsoArmorSlot::SalvageVest => 2,
    };
    push_box(RigPartId::PelvisTorso, -2, 2, -1, 1, 5, 9, base_armor_idx);
    // TeamColor chest rig & pauldrons (`242` / `245` inside `240..=247`!)
    push_box(
        RigPartId::PelvisTorso,
        -shoulder_half_x,
        shoulder_half_x,
        -1,
        1,
        8,
        9,
        242,
    );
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

    // 5. Forearms + Weapon Prop (`arms_weapon`)
    // Forward direction is `+Y` (`+9000 cdeg` South); counter-balanced ATGM stays `<= 8` voxels forward!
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
            // Counter-balanced over-the-shoulder tube: rear exhaust `y = -4` to muzzle `y = +6` (`<= 8` vox!)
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

/// Pure-integer keyframe pose table (`_cdeg` & `_vox`) for all `4` mandatory clips:
/// `0 = Idle`, `1 = Sprint`, `2 = Fire`, `3 = KneelProne`, `keyframe_idx in 0..4`.
pub const fn sample_part_pose_int(
    part: RigPartId,
    clip_idx: u8,
    keyframe_idx: u8,
) -> PartPoseTransformInt {
    let kf = keyframe_idx & 3;
    match clip_idx & 3 {
        // Clip 0: Idle breathing & subtle scan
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
        // Clip 1: Sprint 4-phase stride around hip/shoulder pivots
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
        // Clip 2: Aimed Fire + deterministic recoil kickback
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
        // Clip 3: KneelProne low-profile braced firing stance (`-2` vox crouch, zero bounds overflow)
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

/// Evaluates `posed_vox = joint_pivot_vox + pose_delta_vox + R_pose(pitch, roll, yaw) * (rest_vox - joint_pivot_vox)`
/// followed by compass yaw `dir_yaw_cdeg` around `[0, 0, 0]` using `100%` integer `core_sim` LUT trig!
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

    // 1. Pitch around local X (`+Y` forward, `+Z` up)
    let (ly1, lz1) = rotate_2d_lut(ly, lz, pose.pitch_cdeg);
    // 2. Roll around local Y (`+X` right, `+Z` up)
    let (lx2, lz2) = rotate_2d_lut(lx, lz1, pose.roll_cdeg);
    // 3. Part yaw around local Z (`+X` right, `+Y` forward)
    let (lx3, ly3) = rotate_2d_lut(lx2, ly1, pose.yaw_cdeg);

    let px = (pivot[0] + pose.delta_vox[0]) as i64 + lx3;
    let py = (pivot[1] + pose.delta_vox[1]) as i64 + ly3;
    let pz = ((pivot[2] + pose.delta_vox[2]) as i64 + lz2).max(0);

    // Canonical 8 compass headings `[0, +4500, +9000, +13500, +18000, -13500, -9000, -4500 cdeg]`
    // Note: Rest pose faces `+Y` (`+9000 cdeg`), so world rotation from rest `+Y` to target `yaw_cdeg`
    // is `rot_cdeg = target_yaw_cdeg - 9000`!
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
