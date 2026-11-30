#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum NavDomain {
    #[default]
    Ground = 0,
    Naval = 1,
    Amphibious = 2,
    Air = 3,
}

impl NavDomain {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Ground),
            1 => Some(Self::Naval),
            2 => Some(Self::Amphibious),
            3 => Some(Self::Air),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(C)]
pub struct TileCoord {
    pub x: u16,
    pub y: u16,
}

impl TileCoord {
    pub const fn new(x: u16, y: u16) -> Self {
        Self { x, y }
    }

    pub const fn center_x_cm(self) -> i32 {
        (self.x as i32) * 300 + 150
    }

    pub const fn center_y_cm(self) -> i32 {
        (self.y as i32) * 300 + 150
    }
}

pub struct PassabilityBits;

impl PassabilityBits {
    pub const NONE: u8 = 0;
    pub const GROUND: u8 = 0b0001;
    pub const NAVAL: u8 = 0b0010;
    pub const AMPHIBIOUS: u8 = 0b0100;
    pub const BUILDABLE: u8 = 0b1000;

    pub const DRY_BUILDABLE_LAND: u8 = Self::GROUND | Self::AMPHIBIOUS | Self::BUILDABLE;
    pub const DRY_ROUGH_LAND: u8 = Self::GROUND | Self::AMPHIBIOUS;
    pub const SHALLOW_AMPHIBIOUS: u8 = Self::AMPHIBIOUS;
    pub const DEEP_NAVAL: u8 = Self::NAVAL | Self::AMPHIBIOUS;
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TileSlopeKind {
    #[default]
    Flat = 0,
    Ramp = 1,
    Cliff = 2,
    BridgeDeck = 3,
}

impl TileSlopeKind {
    pub const fn from_u8(raw: u8) -> Self {
        match raw & 0b11 {
            0 => Self::Flat,
            1 => Self::Ramp,
            2 => Self::Cliff,
            _ => Self::BridgeDeck,
        }
    }
}

/// Canonical cardinal directions matching `core_sim` `Z-up` (`+X` East, `+Y` South, `-Y` North, `-X` West).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum CardinalDir {
    #[default]
    North = 0, // (0, -1) -> -9000 cdeg
    East = 1,  // (+1, 0) -> 0 cdeg
    South = 2, // (0, +1) -> +9000 cdeg
    West = 3,  // (-1, 0) -> +18000 cdeg
}

impl CardinalDir {
    pub const fn from_u8(raw: u8) -> Self {
        match raw & 0b11 {
            0 => Self::North,
            1 => Self::East,
            2 => Self::South,
            _ => Self::West,
        }
    }

    pub const fn step_delta(self) -> (i32, i32) {
        match self {
            Self::North => (0, -1),
            Self::East => (1, 0),
            Self::South => (0, 1),
            Self::West => (-1, 0),
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum BridgeAxis {
    #[default]
    NorthSouth = 0, // Deck runs along +/-Y; water flows along +/-X (or +/-Y)
    EastWest = 1, // Deck runs along +/-X; water flows along +/-Y (or +/-X)
}

impl BridgeAxis {
    pub const fn from_bit(bit: u8) -> Self {
        if (bit & 1) == 0 {
            Self::NorthSouth
        } else {
            Self::EastWest
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TileCoverKind {
    #[default]
    None = 0,
    Rubble = 1,
    Bunker = 2,
    Civilian = 3,
}

impl TileCoverKind {
    pub const fn from_u8(raw: u8) -> Self {
        match raw & 0b11 {
            0 => Self::None,
            1 => Self::Rubble,
            2 => Self::Bunker,
            _ => Self::Civilian,
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TileResourceKind {
    #[default]
    None = 0,
    StandardOre = 1,
    RichOre = 2,
    TechStructure = 3,
}

impl TileResourceKind {
    pub const fn from_u8(raw: u8) -> Self {
        match raw & 0b11 {
            0 => Self::None,
            1 => Self::StandardOre,
            2 => Self::RichOre,
            _ => Self::TechStructure,
        }
    }
}

/// Normative 4-Byte Packed Tile Layout (`docs/SPEC.md` §8.2).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TilePacked4B {
    /// `[0..1]` `base_elev(0..3)`, `[2..5]` `passability(G/N/A/Build)`,
    /// `[6..7]` `deck_elev` (if `has_bridge`) else `ground_clear_hint(0..2)`
    pub nav_elev: u8,
    /// `[0..2]` `biome_splat(0..7)`, `[3..4]` `slope(0=Flat,1=Ramp,2=Cliff,3=BridgeDeck)`,
    /// `[5..7]` `orient_or_var` (Ramp: `[5..6]` N/E/S/W + `[7]` var; Bridge: `[5]` N-S/E-W + `[6..7]` deck_delta; Flat/Cliff: var `0..7`)
    pub biome_slope: u8,
    /// `[0..1]` `cover(None/Rubble/Bunker/Civ)`, `[2]` `flood_basin`, `[3]` `flooded`, `[4..7]` `visual_wave_step_clamped(0..15)`
    pub cover_flood: u8,
    /// `[0..1]` `res_type(None/Std/Rich/Tech)`, `[2]` `has_bridge`, `[3]` `intact`, `[4..7]` `bridge_or_struct_id(0..15)`
    pub res_bridge: u8,
}
const _: () = assert!(core::mem::size_of::<TilePacked4B>() == 4);

impl TilePacked4B {
    pub const fn flat_dry_land(elevation: u8, biome: u8) -> Self {
        let elev = elevation & 0x03;
        let pass = PassabilityBits::DRY_BUILDABLE_LAND;
        Self {
            nav_elev: elev | (pass << 2),
            biome_slope: biome & 0x07,
            cover_flood: 0,
            res_bridge: 0,
        }
    }

    pub const fn deep_naval_water(elevation: u8, biome: u8) -> Self {
        let elev = elevation & 0x03;
        let pass = PassabilityBits::DEEP_NAVAL;
        Self {
            nav_elev: elev | (pass << 2),
            biome_slope: biome & 0x07,
            cover_flood: 0,
            res_bridge: 0,
        }
    }

    pub const fn shallow_amphib_water(elevation: u8, biome: u8) -> Self {
        let elev = elevation & 0x03;
        let pass = PassabilityBits::SHALLOW_AMPHIBIOUS;
        Self {
            nav_elev: elev | (pass << 2),
            biome_slope: biome & 0x07,
            cover_flood: 0,
            res_bridge: 0,
        }
    }

    pub const fn impassable_cliff(elevation: u8, biome: u8) -> Self {
        let elev = elevation & 0x03;
        Self {
            nav_elev: elev,
            biome_slope: (biome & 0x07) | ((TileSlopeKind::Cliff as u8) << 3),
            cover_flood: 0,
            res_bridge: 0,
        }
    }

    pub const fn ramp(base_elevation: u8, climb_dir: CardinalDir, biome: u8) -> Self {
        let elev = base_elevation & 0x03;
        let pass = PassabilityBits::DRY_ROUGH_LAND;
        let slope_bits = (TileSlopeKind::Ramp as u8) << 3;
        let orient_bits = (climb_dir as u8) << 5;
        Self {
            nav_elev: elev | (pass << 2),
            biome_slope: (biome & 0x07) | slope_bits | orient_bits,
            cover_flood: 0,
            res_bridge: 0,
        }
    }

    pub const fn base_elevation(self) -> u8 {
        self.nav_elev & 0x03
    }

    pub fn set_base_elevation(&mut self, elev: u8) {
        self.nav_elev = (self.nav_elev & !0x03) | (elev & 0x03);
    }

    pub const fn passability_mask(self) -> u8 {
        (self.nav_elev >> 2) & 0x0F
    }

    pub fn set_passability_mask(&mut self, mask: u8) {
        self.nav_elev = (self.nav_elev & !(0x0F << 2)) | ((mask & 0x0F) << 2);
    }

    pub const fn upper_nav_bits(self) -> u8 {
        (self.nav_elev >> 6) & 0x03
    }

    pub fn set_upper_nav_bits(&mut self, val: u8) {
        self.nav_elev = (self.nav_elev & !(0x03 << 6)) | ((val & 0x03) << 6);
    }

    pub const fn deck_elevation_or_clearance_hint(self) -> u8 {
        self.upper_nav_bits()
    }

    pub const fn biome_splat(self) -> u8 {
        self.biome_slope & 0x07
    }

    pub fn set_biome_splat(&mut self, biome: u8) {
        self.biome_slope = (self.biome_slope & !0x07) | (biome & 0x07);
    }

    pub const fn slope_kind(self) -> TileSlopeKind {
        TileSlopeKind::from_u8((self.biome_slope >> 3) & 0x03)
    }

    pub fn set_slope_kind(&mut self, slope: TileSlopeKind) {
        self.biome_slope = (self.biome_slope & !(0x03 << 3)) | (((slope as u8) & 0x03) << 3);
    }

    pub const fn orient_or_var_bits(self) -> u8 {
        (self.biome_slope >> 5) & 0x07
    }

    pub fn set_orient_or_var_bits(&mut self, bits: u8) {
        self.biome_slope = (self.biome_slope & !(0x07 << 5)) | ((bits & 0x07) << 5);
    }

    pub const fn ramp_climb_dir(self) -> CardinalDir {
        CardinalDir::from_u8((self.biome_slope >> 5) & 0x03)
    }

    pub fn set_ramp_orientation(&mut self, climb_dir: CardinalDir, variant_bit: u8) {
        let orient = ((climb_dir as u8) & 0x03) | ((variant_bit & 0x01) << 2);
        self.set_slope_kind(TileSlopeKind::Ramp);
        self.set_orient_or_var_bits(orient);
    }

    pub const fn bridge_axis(self) -> BridgeAxis {
        BridgeAxis::from_bit((self.biome_slope >> 5) & 0x01)
    }

    pub const fn bridge_deck_delta(self) -> u8 {
        (self.biome_slope >> 6) & 0x03
    }

    pub fn set_bridge_slope_encoding(&mut self, axis: BridgeAxis, deck_delta: u8) {
        let orient = ((axis as u8) & 0x01) | ((deck_delta & 0x03) << 1);
        self.set_slope_kind(TileSlopeKind::BridgeDeck);
        self.set_orient_or_var_bits(orient);
    }

    pub const fn cover_kind(self) -> TileCoverKind {
        TileCoverKind::from_u8(self.cover_flood & 0x03)
    }

    pub fn set_cover_kind(&mut self, cover: TileCoverKind) {
        self.cover_flood = (self.cover_flood & !0x03) | ((cover as u8) & 0x03);
    }

    pub const fn is_flood_basin(self) -> bool {
        (self.cover_flood & 0x04) != 0
    }

    pub fn set_is_flood_basin(&mut self, flag: bool) {
        if flag {
            self.cover_flood |= 0x04;
        } else {
            self.cover_flood &= !0x04;
        }
    }

    pub const fn is_flooded(self) -> bool {
        (self.cover_flood & 0x08) != 0
    }

    pub fn set_is_flooded(&mut self, flag: bool) {
        if flag {
            self.cover_flood |= 0x08;
        } else {
            self.cover_flood &= !0x08;
        }
    }

    pub const fn visual_wave_step_clamped(self) -> u8 {
        (self.cover_flood >> 4) & 0x0F
    }

    pub fn set_visual_wave_step_clamped(&mut self, step: u8) {
        let clamped = if step > 15 { 15 } else { step };
        self.cover_flood = (self.cover_flood & 0x0F) | (clamped << 4);
    }

    pub const fn resource_kind(self) -> TileResourceKind {
        TileResourceKind::from_u8(self.res_bridge & 0x03)
    }

    pub fn set_resource_kind(&mut self, res: TileResourceKind) {
        self.res_bridge = (self.res_bridge & !0x03) | ((res as u8) & 0x03);
    }

    pub const fn has_bridge(self) -> bool {
        (self.res_bridge & 0x04) != 0
    }

    pub fn set_has_bridge(&mut self, flag: bool) {
        if flag {
            self.res_bridge |= 0x04;
        } else {
            self.res_bridge &= !0x04;
        }
    }

    pub const fn is_intact(self) -> bool {
        (self.res_bridge & 0x08) != 0
    }

    pub fn set_is_intact(&mut self, flag: bool) {
        if flag {
            self.res_bridge |= 0x08;
        } else {
            self.res_bridge &= !0x08;
        }
    }

    pub const fn bridge_or_struct_id(self) -> u8 {
        (self.res_bridge >> 4) & 0x0F
    }

    pub fn set_bridge_or_struct_id(&mut self, id: u8) {
        self.res_bridge = (self.res_bridge & 0x0F) | ((id & 0x0F) << 4);
    }

    pub const fn is_deep_naval_only(self) -> bool {
        let mask = self.passability_mask();
        let has_naval = (mask & PassabilityBits::NAVAL) != 0;
        let has_ground = (mask & PassabilityBits::GROUND) != 0;
        has_naval && !has_ground && !(self.has_bridge() && self.is_intact())
    }

    pub const fn to_le_bytes(self) -> [u8; 4] {
        [
            self.nav_elev,
            self.biome_slope,
            self.cover_flood,
            self.res_bridge,
        ]
    }

    pub const fn from_le_bytes(bytes: [u8; 4]) -> Self {
        Self {
            nav_elev: bytes[0],
            biome_slope: bytes[1],
            cover_flood: bytes[2],
            res_bridge: bytes[3],
        }
    }
}

/// Normative 8-Byte Dual-Layer Bridge Span Record (`docs/SPEC.md` §8.2).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct BridgeSpanRecord {
    pub bridge_id: u8,       // 0..15 matching TilePacked4B::res_bridge[4..7]
    pub deck_elevation: u8,  // 1..3 (ground deck layer)
    pub water_elevation: u8, // 0..2 (navigable water layer underneath)
    pub axis_and_flags: u8, // Bit0: axis (0=N-S, 1=E-W), Bit1: intact, Bit2: water_navigable_under, Bit3: configured
    pub span_entity_id: u32, // Linked neutral_bridge_span EntityId
}
const _: () = assert!(core::mem::size_of::<BridgeSpanRecord>() == 8);

impl BridgeSpanRecord {
    pub const FLAG_AXIS_EW: u8 = 1 << 0;
    pub const FLAG_INTACT: u8 = 1 << 1;
    pub const FLAG_WATER_NAVIGABLE_UNDER: u8 = 1 << 2;
    pub const FLAG_CONFIGURED: u8 = 1 << 3;

    pub const fn new(
        bridge_id: u8,
        deck_elevation: u8,
        water_elevation: u8,
        axis: BridgeAxis,
        intact: bool,
        water_navigable_under: bool,
        span_entity_id: u32,
    ) -> Self {
        let mut flags = Self::FLAG_CONFIGURED;
        if matches!(axis, BridgeAxis::EastWest) {
            flags |= Self::FLAG_AXIS_EW;
        }
        if intact {
            flags |= Self::FLAG_INTACT;
        }
        if water_navigable_under {
            flags |= Self::FLAG_WATER_NAVIGABLE_UNDER;
        }
        Self {
            bridge_id: bridge_id & 0x0F,
            deck_elevation: deck_elevation & 0x03,
            water_elevation: water_elevation & 0x03,
            axis_and_flags: flags,
            span_entity_id,
        }
    }

    pub const fn is_configured(self) -> bool {
        (self.axis_and_flags & Self::FLAG_CONFIGURED) != 0
    }

    pub const fn axis(self) -> BridgeAxis {
        BridgeAxis::from_bit(self.axis_and_flags & Self::FLAG_AXIS_EW)
    }

    pub const fn is_intact(self) -> bool {
        (self.axis_and_flags & Self::FLAG_INTACT) != 0
    }

    pub fn set_intact(&mut self, intact: bool) {
        if intact {
            self.axis_and_flags |= Self::FLAG_INTACT;
        } else {
            self.axis_and_flags &= !Self::FLAG_INTACT;
        }
    }

    pub const fn is_water_navigable_under(self) -> bool {
        (self.axis_and_flags & Self::FLAG_WATER_NAVIGABLE_UNDER) != 0
    }

    pub fn to_le_bytes(self) -> [u8; 8] {
        let mut out = [0_u8; 8];
        out[0] = self.bridge_id;
        out[1] = self.deck_elevation;
        out[2] = self.water_elevation;
        out[3] = self.axis_and_flags;
        out[4..8].copy_from_slice(&self.span_entity_id.to_le_bytes());
        out
    }

    pub fn from_le_bytes(buf: [u8; 8]) -> Self {
        Self {
            bridge_id: buf[0],
            deck_elevation: buf[1],
            water_elevation: buf[2],
            axis_and_flags: buf[3],
            span_entity_id: u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]),
        }
    }
}

/// Normative 12-Byte Multi-Dam Breach State (`docs/SPEC.md` §8.2).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct DamBreachState {
    pub dam_id: u8,         // 0..3 (supports up to 4 independent dams)
    pub is_breached: u8,    // 0=Intact, 1=Breached
    pub max_wave_step: u16, // Full u16 BFS depth (zero 4-bit overflow)
    pub breached_tick: u32, // Tick when breached (0 if intact)
    pub dam_entity_id: u32, // Linked neutral_hydro_dam EntityId
}
const _: () = assert!(core::mem::size_of::<DamBreachState>() == 12);

impl DamBreachState {
    pub fn to_le_bytes(self) -> [u8; 12] {
        let mut out = [0_u8; 12];
        out[0] = self.dam_id;
        out[1] = self.is_breached;
        out[2..4].copy_from_slice(&self.max_wave_step.to_le_bytes());
        out[4..8].copy_from_slice(&self.breached_tick.to_le_bytes());
        out[8..12].copy_from_slice(&self.dam_entity_id.to_le_bytes());
        out
    }

    pub fn from_le_bytes(buf: [u8; 12]) -> Self {
        Self {
            dam_id: buf[0],
            is_breached: buf[1],
            max_wave_step: u16::from_le_bytes([buf[2], buf[3]]),
            breached_tick: u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]),
            dam_entity_id: u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]),
        }
    }
}
