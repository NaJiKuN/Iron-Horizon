use crate::data::pure_int_json::{PureIntJsonError, PureIntJsonValue, parse_pure_int_json};

pub const BPS_SCALE: i32 = 10_000;
pub const CANONICAL_SCHEMA_VERSION: i32 = 4;
pub const CANONICAL_TILE_SIZE_CM: i32 = 300;
pub const CANONICAL_ELEVATION_STEP_CM: i32 = 300;
pub const MIN_CLAMP_BPS_DEFAULT: i32 = 2_500;
pub const MAX_CLAMP_BPS_DEFAULT: i32 = 22_500;
pub const EMP_DISABLE_MIN_TICKS_CANONICAL: u16 = 50;
pub const EMP_DISABLE_MAX_TICKS_CANONICAL: u16 = 80;
pub const EMP_GRACE_PERIOD_TICKS_CANONICAL: u16 = 180;

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ArmorClass {
    #[default]
    InfantryUnarmored = 0,
    LightVehicleDrone = 1,
    HeavyArmor = 2,
    AircraftLightAir = 3,
    NavalHull = 4,
    StructureLight = 5,
    StructureReinforced = 6,
}

impl ArmorClass {
    pub const COUNT: u32 = 7;

    pub const ALL: [Self; 7] = [
        Self::InfantryUnarmored,
        Self::LightVehicleDrone,
        Self::HeavyArmor,
        Self::AircraftLightAir,
        Self::NavalHull,
        Self::StructureLight,
        Self::StructureReinforced,
    ];

    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::InfantryUnarmored),
            1 => Some(Self::LightVehicleDrone),
            2 => Some(Self::HeavyArmor),
            3 => Some(Self::AircraftLightAir),
            4 => Some(Self::NavalHull),
            5 => Some(Self::StructureLight),
            6 => Some(Self::StructureReinforced),
            _ => None,
        }
    }

    pub fn from_canonical_str(name: &str) -> Option<Self> {
        match name {
            "Infantry_Unarmored" => Some(Self::InfantryUnarmored),
            "Light_Vehicle_Drone" => Some(Self::LightVehicleDrone),
            "Heavy_Armor" => Some(Self::HeavyArmor),
            "Aircraft_Light_Air" => Some(Self::AircraftLightAir),
            "Naval_Hull" => Some(Self::NavalHull),
            "Structure_Light" => Some(Self::StructureLight),
            "Structure_Reinforced" => Some(Self::StructureReinforced),
            _ => None,
        }
    }

    pub const fn canonical_str(self) -> &'static str {
        match self {
            Self::InfantryUnarmored => "Infantry_Unarmored",
            Self::LightVehicleDrone => "Light_Vehicle_Drone",
            Self::HeavyArmor => "Heavy_Armor",
            Self::AircraftLightAir => "Aircraft_Light_Air",
            Self::NavalHull => "Naval_Hull",
            Self::StructureLight => "Structure_Light",
            Self::StructureReinforced => "Structure_Reinforced",
        }
    }

    pub const fn is_structure_armor(self) -> bool {
        matches!(self, Self::StructureLight | Self::StructureReinforced)
    }

    pub const fn uses_directional_armor(self) -> bool {
        matches!(
            self,
            Self::LightVehicleDrone | Self::HeavyArmor | Self::NavalHull
        )
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WeaponDamageType {
    #[default]
    SmallArmsMg = 0,
    AutoCannonCiws = 1,
    AtKineticAp = 2,
    AtgmTopAttack = 3,
    FlakSamAa = 4,
    ArtilleryHeSiege = 5,
    ThermobaricHazmat = 6,
    HelionArcEnergy = 7,
}

impl WeaponDamageType {
    pub const COUNT: u32 = 8;

    pub const ALL: [Self; 8] = [
        Self::SmallArmsMg,
        Self::AutoCannonCiws,
        Self::AtKineticAp,
        Self::AtgmTopAttack,
        Self::FlakSamAa,
        Self::ArtilleryHeSiege,
        Self::ThermobaricHazmat,
        Self::HelionArcEnergy,
    ];

    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::SmallArmsMg),
            1 => Some(Self::AutoCannonCiws),
            2 => Some(Self::AtKineticAp),
            3 => Some(Self::AtgmTopAttack),
            4 => Some(Self::FlakSamAa),
            5 => Some(Self::ArtilleryHeSiege),
            6 => Some(Self::ThermobaricHazmat),
            7 => Some(Self::HelionArcEnergy),
            _ => None,
        }
    }

    pub fn from_canonical_str(name: &str) -> Option<Self> {
        match name {
            "SmallArms_MG" => Some(Self::SmallArmsMg),
            "AutoCannon_CIWS" => Some(Self::AutoCannonCiws),
            "AT_Kinetic_AP" => Some(Self::AtKineticAp),
            "ATGM_TopAttack" => Some(Self::AtgmTopAttack),
            "Flak_SAM_AA" => Some(Self::FlakSamAa),
            "Artillery_HE_Siege" => Some(Self::ArtilleryHeSiege),
            "Thermobaric_Hazmat" => Some(Self::ThermobaricHazmat),
            "Helion_Arc_Energy" => Some(Self::HelionArcEnergy),
            _ => None,
        }
    }

    pub const fn canonical_str(self) -> &'static str {
        match self {
            Self::SmallArmsMg => "SmallArms_MG",
            Self::AutoCannonCiws => "AutoCannon_CIWS",
            Self::AtKineticAp => "AT_Kinetic_AP",
            Self::AtgmTopAttack => "ATGM_TopAttack",
            Self::FlakSamAa => "Flak_SAM_AA",
            Self::ArtilleryHeSiege => "Artillery_HE_Siege",
            Self::ThermobaricHazmat => "Thermobaric_Hazmat",
            Self::HelionArcEnergy => "Helion_Arc_Energy",
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum ImpactArc {
    #[default]
    Front = 0,
    Side = 1,
    Rear = 2,
    TopAttack = 3,
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum CoverState {
    #[default]
    OpenGround = 0,
    Rubble = 1,
    Garrison = 2,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DirectionalArmorBps {
    pub front: i32,
    pub side: i32,
    pub rear: i32,
    pub top_attack: i32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CoverStateBps {
    pub rubble_dr: i32,
    pub garrison_dr: i32,
    pub clears_cover_active_only_bonus: i32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct EmpRulesTicks {
    pub disable_min_ticks: u16,
    pub disable_max_ticks: u16,
    pub grace_period_ticks: u16,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BalanceMatrixError {
    JsonParse(PureIntJsonError),
    UnsupportedSchemaVersion(i64),
    InvalidTileOrElevationScale,
    MissingOrInvalidClampRange,
    MissingOrInvalidDirectionalArmor,
    MissingOrInvalidCoverState,
    MissingOrInvalidEmpRules,
    InvalidArmorClassesOrder,
    MissingWeaponRow(WeaponDamageType),
    InvalidWeaponRowLength(WeaponDamageType),
    OutOfBoundsMultiplierBps {
        weapon: WeaponDamageType,
        armor: ArmorClass,
        value: i64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BalanceMatrix {
    pub schema_version: i32,
    pub tile_size_cm: i32,
    pub elevation_step_cm: i32,
    pub min_clamp_bps: i32,
    pub max_clamp_bps: i32,
    pub directional_armor_bps: DirectionalArmorBps,
    pub cover_state_bps: CoverStateBps,
    pub emp_rules_ticks: EmpRulesTicks,
    pub matrix_bps: [[i32; 7]; 8],
}

impl BalanceMatrix {
    /// Canonical built-in `v4.2` fallback/reference table matching `data/balance_matrix.json` bit-for-bit.
    pub const fn canonical_v42() -> Self {
        Self {
            schema_version: CANONICAL_SCHEMA_VERSION,
            tile_size_cm: CANONICAL_TILE_SIZE_CM,
            elevation_step_cm: CANONICAL_ELEVATION_STEP_CM,
            min_clamp_bps: MIN_CLAMP_BPS_DEFAULT,
            max_clamp_bps: MAX_CLAMP_BPS_DEFAULT,
            directional_armor_bps: DirectionalArmorBps {
                front: 10_000,
                side: 12_500,
                rear: 15_000,
                top_attack: 12_500,
            },
            cover_state_bps: CoverStateBps {
                rubble_dr: 3_500,
                garrison_dr: 5_000,
                clears_cover_active_only_bonus: 15_000,
            },
            emp_rules_ticks: EmpRulesTicks {
                disable_min_ticks: EMP_DISABLE_MIN_TICKS_CANONICAL,
                disable_max_ticks: EMP_DISABLE_MAX_TICKS_CANONICAL,
                grace_period_ticks: EMP_GRACE_PERIOD_TICKS_CANONICAL,
            },
            matrix_bps: [
                [15_000, 8_000, 3_000, 6_500, 3_000, 6_000, 3_000],
                [10_500, 14_500, 5_000, 11_500, 6_000, 8_000, 4_000],
                [5_500, 13_000, 15_500, 3_500, 12_500, 11_500, 9_500],
                [4_000, 12_000, 12_500, 5_000, 12_500, 10_500, 9_500],
                [4_500, 10_500, 3_500, 16_500, 4_500, 5_000, 3_500],
                [14_500, 10_500, 9_500, 3_000, 11_000, 16_000, 16_500],
                [16_500, 11_000, 7_000, 3_000, 8_000, 15_000, 13_000],
                [11_000, 7_500, 14_500, 6_000, 12_500, 13_000, 12_000],
            ],
        }
    }

    pub fn from_json_str(src: &str) -> Result<Self, BalanceMatrixError> {
        let doc = parse_pure_int_json(src).map_err(BalanceMatrixError::JsonParse)?;
        Self::from_json_value(&doc)
    }

    pub fn from_json_value(doc: &PureIntJsonValue) -> Result<Self, BalanceMatrixError> {
        let schema_v = doc
            .get_field("schema_version")
            .and_then(PureIntJsonValue::as_i64)
            .ok_or(BalanceMatrixError::UnsupportedSchemaVersion(-1))?;
        if schema_v != (CANONICAL_SCHEMA_VERSION as i64) {
            return Err(BalanceMatrixError::UnsupportedSchemaVersion(schema_v));
        }

        let tile_size_cm = doc
            .get_field("tile_size_cm")
            .and_then(PureIntJsonValue::as_i32)
            .ok_or(BalanceMatrixError::InvalidTileOrElevationScale)?;
        let elevation_step_cm = doc
            .get_field("elevation_step_cm")
            .and_then(PureIntJsonValue::as_i32)
            .ok_or(BalanceMatrixError::InvalidTileOrElevationScale)?;
        if tile_size_cm != CANONICAL_TILE_SIZE_CM
            || elevation_step_cm != CANONICAL_ELEVATION_STEP_CM
        {
            return Err(BalanceMatrixError::InvalidTileOrElevationScale);
        }

        let clamp_arr = doc
            .get_field("global_multiplier_clamp_bps")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(BalanceMatrixError::MissingOrInvalidClampRange)?;
        if (clamp_arr.len() as u32) != 2 {
            return Err(BalanceMatrixError::MissingOrInvalidClampRange);
        }
        let min_clamp_bps = clamp_arr[0]
            .as_i32()
            .ok_or(BalanceMatrixError::MissingOrInvalidClampRange)?;
        let max_clamp_bps = clamp_arr[1]
            .as_i32()
            .ok_or(BalanceMatrixError::MissingOrInvalidClampRange)?;
        if min_clamp_bps <= 0 || max_clamp_bps < min_clamp_bps {
            return Err(BalanceMatrixError::MissingOrInvalidClampRange);
        }

        let dir_obj = doc
            .get_field("directional_armor_bps")
            .ok_or(BalanceMatrixError::MissingOrInvalidDirectionalArmor)?;
        let directional_armor_bps = DirectionalArmorBps {
            front: dir_obj
                .get_field("front")
                .and_then(PureIntJsonValue::as_i32)
                .ok_or(BalanceMatrixError::MissingOrInvalidDirectionalArmor)?,
            side: dir_obj
                .get_field("side")
                .and_then(PureIntJsonValue::as_i32)
                .ok_or(BalanceMatrixError::MissingOrInvalidDirectionalArmor)?,
            rear: dir_obj
                .get_field("rear")
                .and_then(PureIntJsonValue::as_i32)
                .ok_or(BalanceMatrixError::MissingOrInvalidDirectionalArmor)?,
            top_attack: dir_obj
                .get_field("top_attack")
                .and_then(PureIntJsonValue::as_i32)
                .ok_or(BalanceMatrixError::MissingOrInvalidDirectionalArmor)?,
        };

        let cover_obj = doc
            .get_field("cover_state_bps")
            .ok_or(BalanceMatrixError::MissingOrInvalidCoverState)?;
        let cover_state_bps = CoverStateBps {
            rubble_dr: cover_obj
                .get_field("rubble_dr")
                .and_then(PureIntJsonValue::as_i32)
                .ok_or(BalanceMatrixError::MissingOrInvalidCoverState)?,
            garrison_dr: cover_obj
                .get_field("garrison_dr")
                .and_then(PureIntJsonValue::as_i32)
                .ok_or(BalanceMatrixError::MissingOrInvalidCoverState)?,
            clears_cover_active_only_bonus: cover_obj
                .get_field("clears_cover_active_only_bonus")
                .and_then(PureIntJsonValue::as_i32)
                .ok_or(BalanceMatrixError::MissingOrInvalidCoverState)?,
        };

        let emp_obj = doc
            .get_field("emp_rules_ticks")
            .ok_or(BalanceMatrixError::MissingOrInvalidEmpRules)?;
        let emp_min = emp_obj
            .get_field("disable_min_ticks")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|v| u16::try_from(v).ok())
            .ok_or(BalanceMatrixError::MissingOrInvalidEmpRules)?;
        let emp_max = emp_obj
            .get_field("disable_max_ticks")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|v| u16::try_from(v).ok())
            .ok_or(BalanceMatrixError::MissingOrInvalidEmpRules)?;
        let emp_grace = emp_obj
            .get_field("grace_period_ticks")
            .and_then(PureIntJsonValue::as_u32)
            .and_then(|v| u16::try_from(v).ok())
            .ok_or(BalanceMatrixError::MissingOrInvalidEmpRules)?;
        if emp_min != EMP_DISABLE_MIN_TICKS_CANONICAL
            || emp_max != EMP_DISABLE_MAX_TICKS_CANONICAL
            || emp_grace == 0
        {
            return Err(BalanceMatrixError::MissingOrInvalidEmpRules);
        }

        let armor_arr = doc
            .get_field("armor_classes")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(BalanceMatrixError::InvalidArmorClassesOrder)?;
        if (armor_arr.len() as u32) != ArmorClass::COUNT {
            return Err(BalanceMatrixError::InvalidArmorClassesOrder);
        }
        let mut a_idx: u32 = 0;
        while a_idx < ArmorClass::COUNT {
            let expected = ArmorClass::ALL[a_idx as usize].canonical_str();
            if armor_arr[a_idx as usize].as_str() != Some(expected) {
                return Err(BalanceMatrixError::InvalidArmorClassesOrder);
            }
            a_idx += 1;
        }

        let dmg_obj = doc
            .get_field("damage_matrix_bps")
            .and_then(PureIntJsonValue::as_object)
            .ok_or(BalanceMatrixError::MissingWeaponRow(
                WeaponDamageType::SmallArmsMg,
            ))?;
        if (dmg_obj.len() as u32) != WeaponDamageType::COUNT {
            return Err(BalanceMatrixError::MissingWeaponRow(
                WeaponDamageType::SmallArmsMg,
            ));
        }

        let mut matrix_bps = [[0_i32; 7]; 8];
        let mut w_idx: u32 = 0;
        while w_idx < WeaponDamageType::COUNT {
            let w_kind = WeaponDamageType::ALL[w_idx as usize];
            let row_arr = dmg_obj
                .get(w_kind.canonical_str())
                .and_then(PureIntJsonValue::as_array)
                .ok_or(BalanceMatrixError::MissingWeaponRow(w_kind))?;
            if (row_arr.len() as u32) != ArmorClass::COUNT {
                return Err(BalanceMatrixError::InvalidWeaponRowLength(w_kind));
            }
            let mut col: u32 = 0;
            while col < ArmorClass::COUNT {
                let armor = ArmorClass::ALL[col as usize];
                let raw_v = row_arr[col as usize].as_i64().ok_or(
                    BalanceMatrixError::OutOfBoundsMultiplierBps {
                        weapon: w_kind,
                        armor,
                        value: -1,
                    },
                )?;
                if raw_v < (min_clamp_bps as i64) || raw_v > (max_clamp_bps as i64) {
                    return Err(BalanceMatrixError::OutOfBoundsMultiplierBps {
                        weapon: w_kind,
                        armor,
                        value: raw_v,
                    });
                }
                matrix_bps[w_idx as usize][col as usize] = raw_v as i32;
                col += 1;
            }
            w_idx += 1;
        }

        Ok(Self {
            schema_version: CANONICAL_SCHEMA_VERSION,
            tile_size_cm,
            elevation_step_cm,
            min_clamp_bps,
            max_clamp_bps,
            directional_armor_bps,
            cover_state_bps,
            emp_rules_ticks: EmpRulesTicks {
                disable_min_ticks: emp_min,
                disable_max_ticks: emp_max,
                grace_period_ticks: emp_grace,
            },
            matrix_bps,
        })
    }

    pub const fn base_multiplier_bps(&self, weapon: WeaponDamageType, armor: ArmorClass) -> i32 {
        self.matrix_bps[weapon as usize][armor as usize]
    }

    /// Evaluates total combat multiplier in basis points (`10000 = 1.0x`), applying:
    /// 1) `7x8` weapon-vs-armor base multiplier,
    /// 2) directional hull/top-attack arc multiplier (for armored vehicles/ships or `ATGM_TopAttack`),
    /// 3) cover / garrison damage reduction OR `ClearsCover` active-cover `15000 bps` bonus (`0` bonus in open ground),
    /// 4) additional garrison fortification DR (`+1500 bps` from `Fortified_Masonry`),
    ///    clamped strictly within `[min_clamp_bps, max_clamp_bps]` (`[2500, 22500]`).
    pub fn compute_effective_multiplier_bps(
        &self,
        weapon: WeaponDamageType,
        armor: ArmorClass,
        impact_arc: ImpactArc,
        cover_state: CoverState,
        weapon_clears_cover: bool,
        extra_garrison_dr_bps: i32,
    ) -> i32 {
        let base_bps = self.base_multiplier_bps(weapon, armor) as i64;

        let dir_bps: i64 =
            if impact_arc == ImpactArc::TopAttack || weapon == WeaponDamageType::AtgmTopAttack {
                if armor.uses_directional_armor() {
                    self.directional_armor_bps.top_attack as i64
                } else {
                    BPS_SCALE as i64
                }
            } else if armor.uses_directional_armor() {
                match impact_arc {
                    ImpactArc::Front => self.directional_armor_bps.front as i64,
                    ImpactArc::Side => self.directional_armor_bps.side as i64,
                    ImpactArc::Rear => self.directional_armor_bps.rear as i64,
                    ImpactArc::TopAttack => self.directional_armor_bps.top_attack as i64,
                }
            } else {
                BPS_SCALE as i64
            };

        let cover_mult_bps: i64 = match cover_state {
            CoverState::OpenGround => BPS_SCALE as i64,
            CoverState::Rubble => {
                if weapon_clears_cover {
                    self.cover_state_bps.clears_cover_active_only_bonus as i64
                } else {
                    (BPS_SCALE - self.cover_state_bps.rubble_dr).max(0) as i64
                }
            }
            CoverState::Garrison => {
                if weapon_clears_cover {
                    self.cover_state_bps.clears_cover_active_only_bonus as i64
                } else {
                    let total_dr = self
                        .cover_state_bps
                        .garrison_dr
                        .saturating_add(extra_garrison_dr_bps.max(0))
                        .min(8_500);
                    (BPS_SCALE - total_dr).max(0) as i64
                }
            }
        };

        let after_dir = (base_bps * dir_bps) / (BPS_SCALE as i64);
        let combined = (after_dir * cover_mult_bps) / (BPS_SCALE as i64);
        let clamped = combined.clamp(self.min_clamp_bps as i64, self.max_clamp_bps as i64);
        clamped as i32
    }

    /// Computes final integer HP damage (`>= 1` whenever `raw_damage > 0`) from `raw_damage` and `effective_bps`.
    pub fn apply_multiplier_damage(raw_damage: i32, effective_bps: i32) -> i32 {
        if raw_damage <= 0 || effective_bps <= 0 {
            return 0;
        }
        let scaled = ((raw_damage as i64) * (effective_bps as i64)) / (BPS_SCALE as i64);
        (scaled.max(1)).min(i32::MAX as i64) as i32
    }

    pub const fn is_valid_emp_pulse_ticks(&self, ticks: u16) -> bool {
        ticks >= self.emp_rules_ticks.disable_min_ticks
            && ticks <= self.emp_rules_ticks.disable_max_ticks
    }
}
