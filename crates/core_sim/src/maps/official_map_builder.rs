use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::data::balance_matrix::{ArmorClass, BalanceMatrix};
use crate::data::canonical_map_hasher::{
    CanonicalMapHasher, base64_decode, base64_encode, sha256_hex_lowercase,
};
use crate::data::faction_registry::{
    AltitudeBand, FactionRegistry, ProductionCategory, prototype_hash_id_from_str,
};
use crate::data::pure_int_json::{PureIntJsonError, PureIntJsonValue, parse_pure_int_json};
use crate::data::socket_tables::{CANONICAL_SOUTH_FACING_CDEG, SocketTables};
use crate::pathfinding::terrain_grid::{
    ELEVATION_STEP_CM, MAX_BRIDGE_SPANS, MAX_HYDRO_DAMS, TILE_SIZE_CM, TerrainGrid,
};
use crate::pathfinding::tile_packed::{
    BridgeAxis, CardinalDir, DamBreachState, NavDomain, PassabilityBits, TileCoord, TileCoverKind,
    TilePacked4B, TileResourceKind,
};
use crate::serialization::codec::{
    CodecError, lz4_compress_framed_into, lz4_decompress_framed_into,
    lz4_max_compressed_bytes_for_slice,
};
use crate::world::entity::{EntityKind, EntityState, FireportProxyState, NEUTRAL_OWNER_SLOT};
use crate::world::sim_world::{SimWorld, SimulationWorld};

pub const OFFICIAL_MAP_SCHEMA_VERSION: u32 = 1;
pub const MAX_ALLOWED_PATH_DELTA_TILES: u32 = 2;
pub const MAX_ALLOWED_RESOURCE_DELTA_BPS: u32 = 500;
pub const DEFAULT_MAP_STARTING_CREDITS: i32 = 5_000;

pub const HOME_SUPPLY_CREDITS: i32 = 36_000;
pub const NATURAL_SUPPLY_CREDITS: i32 = 30_000;
pub const CONTESTED_RICH_SUPPLY_CREDITS: i32 = 45_000;
pub const TECH_OIL_STRATEGIC_VALUE: u64 = 12_000;

const DIR8_DX: [i32; 8] = [1, 1, 0, -1, -1, -1, 0, 1];
const DIR8_DY: [i32; 8] = [0, 1, 1, 1, 0, -1, -1, -1];

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum OfficialMapId {
    MetroCrossing = 0,
    ScorchedWadi = 1,
    HighlandHydroDam = 2,
    ArchipelagoStrait = 3,
}

impl OfficialMapId {
    pub const fn all() -> [Self; 4] {
        [
            Self::MetroCrossing,
            Self::ScorchedWadi,
            Self::HighlandHydroDam,
            Self::ArchipelagoStrait,
        ]
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::MetroCrossing => "official_metro_crossing",
            Self::ScorchedWadi => "official_scorched_wadi",
            Self::HighlandHydroDam => "official_highland_hydro_dam",
            Self::ArchipelagoStrait => "official_archipelago_strait",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::MetroCrossing => "River Metropolis",
            Self::ScorchedWadi => "Arid Canyon",
            Self::HighlandHydroDam => "Alpine Dam",
            Self::ArchipelagoStrait => "Coastal Strait",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug {
            "official_metro_crossing" => Some(Self::MetroCrossing),
            "official_scorched_wadi" => Some(Self::ScorchedWadi),
            "official_highland_hydro_dam" => Some(Self::HighlandHydroDam),
            "official_archipelago_strait" => Some(Self::ArchipelagoStrait),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MapResourceNodeKind {
    HomeSupply = 0,
    NaturalSupply = 1,
    ContestedRichSupply = 2,
    TechOilDerrick = 3,
    NeutralGarrison = 4,
}

impl MapResourceNodeKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::HomeSupply => "HomeSupply",
            Self::NaturalSupply => "NaturalSupply",
            Self::ContestedRichSupply => "ContestedRichSupply",
            Self::TechOilDerrick => "TechOilDerrick",
            Self::NeutralGarrison => "NeutralGarrison",
        }
    }

    pub fn from_str_tag(s: &str) -> Option<Self> {
        match s {
            "HomeSupply" => Some(Self::HomeSupply),
            "NaturalSupply" => Some(Self::NaturalSupply),
            "ContestedRichSupply" => Some(Self::ContestedRichSupply),
            "TechOilDerrick" => Some(Self::TechOilDerrick),
            "NeutralGarrison" => Some(Self::NeutralGarrison),
            _ => None,
        }
    }

    pub const fn fairness_value(self, credits_pool: i32) -> u64 {
        match self {
            Self::HomeSupply | Self::NaturalSupply | Self::ContestedRichSupply => {
                if credits_pool > 0 {
                    credits_pool as u64
                } else {
                    0
                }
            }
            Self::TechOilDerrick => TECH_OIL_STRATEGIC_VALUE,
            Self::NeutralGarrison => 0,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MapResourceNode {
    pub kind: MapResourceNodeKind,
    pub tile_x: u16,
    pub tile_y: u16,
    pub credits_pool: i32,
    pub is_rich: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MapBridgeSpec {
    pub bridge_id: u8,
    pub x0: u16,
    pub y0: u16,
    pub w: u16,
    pub h: u16,
    pub deck_elevation: u8,
    pub water_elevation: u8,
    pub axis: BridgeAxis,
    pub intact: bool,
    pub water_navigable_under: bool,
    pub span_entity_id: u32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MapDamSpec {
    pub dam_id: u8,
    pub seed_x: u16,
    pub seed_y: u16,
    pub dam_entity_id: u32,
    pub state: DamBreachState,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MapFloodBasinRect {
    pub x0: u16,
    pub y0: u16,
    pub w: u16,
    pub h: u16,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MapSpawnSlot {
    pub slot_index: u8,
    pub team_id: u8,
    pub hq_tile_x: u16,
    pub hq_tile_y: u16,
    pub starting_credits: i32,
    pub facing_cdeg: i16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapSpawnPreset {
    pub preset_id: String,
    pub team_count: u8,
    pub players_per_team: u8,
    pub spawns: Vec<MapSpawnSlot>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfficialMapData {
    pub schema_version: u32,
    pub map_id: String,
    pub display_name: String,
    pub width: u16,
    pub height: u16,
    pub biome_id: u8,
    pub has_navigable_water: bool,
    pub tiles: Vec<TilePacked4B>,
    pub bridges: Vec<MapBridgeSpec>,
    pub dams: Vec<MapDamSpec>,
    pub flood_basin_rects: Vec<MapFloodBasinRect>,
    pub resource_nodes: Vec<MapResourceNode>,
    pub spawn_presets: Vec<MapSpawnPreset>,
    pub canonical_hash_bytes: [u8; 32],
    pub canonical_hash_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OfficialMapError {
    InvalidDimensions {
        width: u16,
        height: u16,
    },
    DimensionMismatch {
        expected_w: u16,
        expected_h: u16,
        actual_w: u16,
        actual_h: u16,
    },
    TileCountMismatch {
        expected: u32,
        actual: u32,
    },
    Codec(CodecError),
    Base64DecodeFailed,
    JsonParse(PureIntJsonError),
    MissingOrInvalidField(&'static str),
    CanonicalHashMismatch {
        expected: String,
        actual: String,
    },
    UnknownSpawnPreset(String),
    InvalidPlayerFactions,
    UnknownFaction(String),
    MissingFactionHq(String),
    WorldRegistrationFailed,
    SpawnPlacementFailed {
        slot_index: u8,
        x: u16,
        y: u16,
    },
    FairnessViolation(String),
}

impl OfficialMapData {
    pub fn find_preset(&self, preset_id: &str) -> Option<&MapSpawnPreset> {
        let len = self.spawn_presets.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            if self.spawn_presets[i as usize].preset_id == preset_id {
                return Some(&self.spawn_presets[i as usize]);
            }
            i += 1;
        }
        None
    }

    pub fn compute_canonical_hash_bytes(&self) -> [u8; 32] {
        let mut hasher = CanonicalMapHasher::new();
        hasher.hash_header(
            self.schema_version,
            &self.map_id,
            &self.display_name,
            self.width,
            self.height,
            self.biome_id,
            self.has_navigable_water,
        );
        hasher.hash_tiles(&self.tiles);

        let bridge_len = self.bridges.len() as u32;
        hasher.begin_bridges(bridge_len);
        let mut bi: u32 = 0;
        while bi < bridge_len {
            let b = &self.bridges[bi as usize];
            hasher.hash_bridge_span(
                b.bridge_id,
                b.x0,
                b.y0,
                b.w,
                b.h,
                b.deck_elevation,
                b.water_elevation,
                b.axis,
                b.intact,
                b.water_navigable_under,
                b.span_entity_id,
            );
            bi += 1;
        }

        let dam_len = self.dams.len() as u32;
        hasher.begin_dams(dam_len);
        let mut di: u32 = 0;
        while di < dam_len {
            let d = &self.dams[di as usize];
            hasher.hash_dam_state(
                d.dam_id,
                d.seed_x,
                d.seed_y,
                d.state.is_breached,
                d.state.max_wave_step,
                d.state.breached_tick,
                d.dam_entity_id,
            );
            di += 1;
        }

        let basin_len = self.flood_basin_rects.len() as u32;
        hasher.begin_flood_basin_rects(basin_len);
        let mut fi: u32 = 0;
        while fi < basin_len {
            let r = &self.flood_basin_rects[fi as usize];
            hasher.hash_flood_basin_rect(r.x0, r.y0, r.w, r.h);
            fi += 1;
        }

        let res_len = self.resource_nodes.len() as u32;
        hasher.begin_resource_nodes(res_len);
        let mut ri: u32 = 0;
        while ri < res_len {
            let rn = &self.resource_nodes[ri as usize];
            hasher.hash_resource_node(
                rn.kind as u8,
                rn.tile_x,
                rn.tile_y,
                rn.credits_pool,
                rn.is_rich,
            );
            ri += 1;
        }

        let preset_len = self.spawn_presets.len() as u32;
        hasher.begin_spawn_presets(preset_len);
        let mut pi: u32 = 0;
        while pi < preset_len {
            let p = &self.spawn_presets[pi as usize];
            let slot_len = p.spawns.len() as u32;
            hasher.hash_spawn_preset_header(
                &p.preset_id,
                p.team_count,
                p.players_per_team,
                slot_len,
            );
            let mut si: u32 = 0;
            while si < slot_len {
                let s = &p.spawns[si as usize];
                hasher.hash_spawn_slot(
                    s.slot_index,
                    s.team_id,
                    s.hq_tile_x,
                    s.hq_tile_y,
                    s.starting_credits,
                    s.facing_cdeg,
                );
                si += 1;
            }
            pi += 1;
        }

        hasher.finish_bytes()
    }

    pub fn recompute_canonical_hash(&mut self) {
        self.canonical_hash_bytes = self.compute_canonical_hash_bytes();
        self.canonical_hash_sha256 = sha256_hex_lowercase(&self.canonical_hash_bytes);
    }

    pub fn encode_tiles_lz4_base64(&self) -> Result<(String, u32, u32), OfficialMapError> {
        let expected_tiles = (self.width as u32) * (self.height as u32);
        let actual_tiles = self.tiles.len() as u32;
        if actual_tiles != expected_tiles {
            return Err(OfficialMapError::TileCountMismatch {
                expected: expected_tiles,
                actual: actual_tiles,
            });
        }

        let raw_len = expected_tiles * 4;
        let mut raw_bytes = vec![0_u8; raw_len as usize];
        let mut i: u32 = 0;
        while i < expected_tiles {
            let le = self.tiles[i as usize].to_le_bytes();
            let base = i * 4;
            raw_bytes[base as usize..(base + 4) as usize].copy_from_slice(&le);
            i += 1;
        }

        let max_comp =
            lz4_max_compressed_bytes_for_slice(&raw_bytes).map_err(OfficialMapError::Codec)?;
        let mut comp_buf = vec![0_u8; (max_comp + 4) as usize];
        let comp_len =
            lz4_compress_framed_into(&raw_bytes, &mut comp_buf).map_err(OfficialMapError::Codec)?;
        let b64 = base64_encode(&comp_buf[0..comp_len as usize]);
        Ok((b64, raw_len, comp_len))
    }

    pub fn decode_tiles_lz4_base64(
        b64: &str,
        width: u16,
        height: u16,
    ) -> Result<Vec<TilePacked4B>, OfficialMapError> {
        validate_map_dimensions(width, height)?;
        let compressed = base64_decode(b64).map_err(|_| OfficialMapError::Base64DecodeFailed)?;
        let tile_count = (width as u32) * (height as u32);
        let expected_raw_len = tile_count * 4;
        let mut raw_bytes = vec![0_u8; expected_raw_len as usize];
        let actual_raw_len = lz4_decompress_framed_into(&compressed, &mut raw_bytes)
            .map_err(OfficialMapError::Codec)?;
        if actual_raw_len != expected_raw_len {
            return Err(OfficialMapError::TileCountMismatch {
                expected: expected_raw_len,
                actual: actual_raw_len,
            });
        }

        let mut tiles = vec![TilePacked4B::default(); tile_count as usize];
        let mut i: u32 = 0;
        while i < tile_count {
            let base = i * 4;
            tiles[i as usize] = TilePacked4B::from_le_bytes([
                raw_bytes[base as usize],
                raw_bytes[(base + 1) as usize],
                raw_bytes[(base + 2) as usize],
                raw_bytes[(base + 3) as usize],
            ]);
            i += 1;
        }
        Ok(tiles)
    }

    pub fn to_pure_int_json_string(&self) -> Result<String, OfficialMapError> {
        let mut clone_self = self.clone();
        clone_self.recompute_canonical_hash();
        let (tiles_b64, raw_bytes, lz4_bytes) = clone_self.encode_tiles_lz4_base64()?;
        let tile_count = (clone_self.width as u32) * (clone_self.height as u32);

        let mut out = String::new();
        out.push_str("{\n");
        out.push_str(&format!(
            "  \"schema_version\": {},\n",
            clone_self.schema_version
        ));
        out.push_str("  \"map_id\": ");
        push_json_escaped_str(&mut out, &clone_self.map_id);
        out.push_str(",\n");
        out.push_str("  \"display_name\": ");
        push_json_escaped_str(&mut out, &clone_self.display_name);
        out.push_str(",\n");
        out.push_str(&format!("  \"width\": {},\n", clone_self.width));
        out.push_str(&format!("  \"height\": {},\n", clone_self.height));
        out.push_str(&format!("  \"biome_id\": {},\n", clone_self.biome_id));
        out.push_str(&format!(
            "  \"has_navigable_water\": {},\n",
            clone_self.has_navigable_water
        ));
        out.push_str("  \"canonical_map_hash_sha256\": ");
        push_json_escaped_str(&mut out, &clone_self.canonical_hash_sha256);
        out.push_str(",\n");
        out.push_str(&format!("  \"tile_count\": {tile_count},\n"));
        out.push_str(&format!("  \"tiles_uncompressed_bytes\": {raw_bytes},\n"));
        out.push_str(&format!("  \"tiles_lz4_bytes\": {lz4_bytes},\n"));
        out.push_str("  \"tiles_lz4_b64\": ");
        push_json_escaped_str(&mut out, &tiles_b64);
        out.push_str(",\n");

        // bridges
        out.push_str("  \"bridges\": [");
        let b_len = clone_self.bridges.len() as u32;
        let mut bi: u32 = 0;
        while bi < b_len {
            let b = &clone_self.bridges[bi as usize];
            if bi > 0 {
                out.push(',');
            }
            let axis_str = match b.axis {
                BridgeAxis::NorthSouth => "NorthSouth",
                BridgeAxis::EastWest => "EastWest",
            };
            out.push_str(&format!(
                "\n    {{\"bridge_id\": {}, \"x0\": {}, \"y0\": {}, \"w\": {}, \"h\": {}, \"deck_elevation\": {}, \"water_elevation\": {}, \"axis\": \"{axis_str}\", \"intact\": {}, \"water_navigable_under\": {}, \"span_entity_id\": {}}}",
                b.bridge_id,
                b.x0,
                b.y0,
                b.w,
                b.h,
                b.deck_elevation,
                b.water_elevation,
                b.intact,
                b.water_navigable_under,
                b.span_entity_id
            ));
            bi += 1;
        }
        if b_len > 0 {
            out.push_str("\n  ");
        }
        out.push_str("],\n");

        // dams
        out.push_str("  \"dams\": [");
        let d_len = clone_self.dams.len() as u32;
        let mut di: u32 = 0;
        while di < d_len {
            let d = &clone_self.dams[di as usize];
            if di > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "\n    {{\"dam_id\": {}, \"seed_x\": {}, \"seed_y\": {}, \"is_breached\": {}, \"max_wave_step\": {}, \"breached_tick\": {}, \"dam_entity_id\": {}}}",
                d.dam_id,
                d.seed_x,
                d.seed_y,
                d.state.is_breached,
                d.state.max_wave_step,
                d.state.breached_tick,
                d.dam_entity_id
            ));
            di += 1;
        }
        if d_len > 0 {
            out.push_str("\n  ");
        }
        out.push_str("],\n");

        // flood_basin_rects
        out.push_str("  \"flood_basin_rects\": [");
        let f_len = clone_self.flood_basin_rects.len() as u32;
        let mut fi: u32 = 0;
        while fi < f_len {
            let r = &clone_self.flood_basin_rects[fi as usize];
            if fi > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "\n    {{\"x0\": {}, \"y0\": {}, \"w\": {}, \"h\": {}}}",
                r.x0, r.y0, r.w, r.h
            ));
            fi += 1;
        }
        if f_len > 0 {
            out.push_str("\n  ");
        }
        out.push_str("],\n");

        // resource_nodes
        out.push_str("  \"resource_nodes\": [");
        let r_len = clone_self.resource_nodes.len() as u32;
        let mut ri: u32 = 0;
        while ri < r_len {
            let rn = &clone_self.resource_nodes[ri as usize];
            if ri > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "\n    {{\"kind\": \"{}\", \"tile_x\": {}, \"tile_y\": {}, \"credits_pool\": {}, \"is_rich\": {}}}",
                rn.kind.as_str(),
                rn.tile_x,
                rn.tile_y,
                rn.credits_pool,
                rn.is_rich
            ));
            ri += 1;
        }
        if r_len > 0 {
            out.push_str("\n  ");
        }
        out.push_str("],\n");

        // spawn_presets
        out.push_str("  \"spawn_presets\": [");
        let p_len = clone_self.spawn_presets.len() as u32;
        let mut pi: u32 = 0;
        while pi < p_len {
            let p = &clone_self.spawn_presets[pi as usize];
            if pi > 0 {
                out.push(',');
            }
            out.push_str("\n    {\n      \"preset_id\": ");
            push_json_escaped_str(&mut out, &p.preset_id);
            out.push_str(",\n");
            out.push_str(&format!("      \"team_count\": {},\n", p.team_count));
            out.push_str(&format!(
                "      \"players_per_team\": {},\n",
                p.players_per_team
            ));
            out.push_str("      \"spawns\": [");
            let s_len = p.spawns.len() as u32;
            let mut si: u32 = 0;
            while si < s_len {
                let s = &p.spawns[si as usize];
                if si > 0 {
                    out.push(',');
                }
                out.push_str(&format!(
                    "\n        {{\"slot_index\": {}, \"team_id\": {}, \"hq_tile_x\": {}, \"hq_tile_y\": {}, \"starting_credits\": {}, \"facing_cdeg\": {}}}",
                    s.slot_index,
                    s.team_id,
                    s.hq_tile_x,
                    s.hq_tile_y,
                    s.starting_credits,
                    s.facing_cdeg
                ));
                si += 1;
            }
            if s_len > 0 {
                out.push_str("\n      ");
            }
            out.push_str("]\n    }");
            pi += 1;
        }
        if p_len > 0 {
            out.push_str("\n  ");
        }
        out.push_str("]\n");
        out.push_str("}\n");

        Ok(out)
    }

    pub fn from_json_str(raw: &str) -> Result<Self, OfficialMapError> {
        let doc = parse_pure_int_json(raw).map_err(OfficialMapError::JsonParse)?;
        Self::from_json_value(&doc)
    }

    pub fn from_json_value(doc: &PureIntJsonValue) -> Result<Self, OfficialMapError> {
        let schema_version = doc
            .get_field("schema_version")
            .and_then(PureIntJsonValue::as_u32)
            .ok_or(OfficialMapError::MissingOrInvalidField("schema_version"))?;
        let map_id = doc
            .get_field("map_id")
            .and_then(PureIntJsonValue::as_str)
            .ok_or(OfficialMapError::MissingOrInvalidField("map_id"))?;
        let display_name = doc
            .get_field("display_name")
            .and_then(PureIntJsonValue::as_str)
            .ok_or(OfficialMapError::MissingOrInvalidField("display_name"))?;
        let width_u32 = doc
            .get_field("width")
            .and_then(PureIntJsonValue::as_u32)
            .ok_or(OfficialMapError::MissingOrInvalidField("width"))?;
        let height_u32 = doc
            .get_field("height")
            .and_then(PureIntJsonValue::as_u32)
            .ok_or(OfficialMapError::MissingOrInvalidField("height"))?;
        let width = u16::try_from(width_u32)
            .map_err(|_| OfficialMapError::MissingOrInvalidField("width"))?;
        let height = u16::try_from(height_u32)
            .map_err(|_| OfficialMapError::MissingOrInvalidField("height"))?;
        validate_map_dimensions(width, height)?;

        let biome_id_u32 = doc
            .get_field("biome_id")
            .and_then(PureIntJsonValue::as_u32)
            .ok_or(OfficialMapError::MissingOrInvalidField("biome_id"))?;
        let biome_id = u8::try_from(biome_id_u32)
            .map_err(|_| OfficialMapError::MissingOrInvalidField("biome_id"))?;
        let has_navigable_water = doc
            .get_field("has_navigable_water")
            .and_then(PureIntJsonValue::as_bool)
            .ok_or(OfficialMapError::MissingOrInvalidField(
                "has_navigable_water",
            ))?;
        let expected_hash = doc
            .get_field("canonical_map_hash_sha256")
            .and_then(PureIntJsonValue::as_str)
            .ok_or(OfficialMapError::MissingOrInvalidField(
                "canonical_map_hash_sha256",
            ))?;
        let tiles_b64 = doc
            .get_field("tiles_lz4_b64")
            .and_then(PureIntJsonValue::as_str)
            .ok_or(OfficialMapError::MissingOrInvalidField("tiles_lz4_b64"))?;
        let tiles = Self::decode_tiles_lz4_base64(tiles_b64, width, height)?;

        let bridges_arr = doc
            .get_field("bridges")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(OfficialMapError::MissingOrInvalidField("bridges"))?;
        let mut bridges = Vec::new();
        let b_len = bridges_arr.len() as u32;
        let mut bi: u32 = 0;
        while bi < b_len {
            let bv = &bridges_arr[bi as usize];
            let bridge_id = parse_u8_field(bv, "bridge_id")?;
            let x0 = parse_u16_field(bv, "x0")?;
            let y0 = parse_u16_field(bv, "y0")?;
            let w = parse_u16_field(bv, "w")?;
            let h = parse_u16_field(bv, "h")?;
            let deck_elevation = parse_u8_field(bv, "deck_elevation")?;
            let water_elevation = parse_u8_field(bv, "water_elevation")?;
            let axis_str = bv
                .get_field("axis")
                .and_then(PureIntJsonValue::as_str)
                .ok_or(OfficialMapError::MissingOrInvalidField("bridges.axis"))?;
            let axis = match axis_str {
                "NorthSouth" => BridgeAxis::NorthSouth,
                "EastWest" => BridgeAxis::EastWest,
                _ => return Err(OfficialMapError::MissingOrInvalidField("bridges.axis")),
            };
            let intact = bv
                .get_field("intact")
                .and_then(PureIntJsonValue::as_bool)
                .ok_or(OfficialMapError::MissingOrInvalidField("bridges.intact"))?;
            let water_navigable_under = bv
                .get_field("water_navigable_under")
                .and_then(PureIntJsonValue::as_bool)
                .ok_or(OfficialMapError::MissingOrInvalidField(
                    "bridges.water_navigable_under",
                ))?;
            let span_entity_id = bv
                .get_field("span_entity_id")
                .and_then(PureIntJsonValue::as_u32)
                .ok_or(OfficialMapError::MissingOrInvalidField(
                    "bridges.span_entity_id",
                ))?;
            bridges.push(MapBridgeSpec {
                bridge_id,
                x0,
                y0,
                w,
                h,
                deck_elevation,
                water_elevation,
                axis,
                intact,
                water_navigable_under,
                span_entity_id,
            });
            bi += 1;
        }

        let dams_arr = doc
            .get_field("dams")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(OfficialMapError::MissingOrInvalidField("dams"))?;
        let mut dams = Vec::new();
        let d_len = dams_arr.len() as u32;
        let mut di: u32 = 0;
        while di < d_len {
            let dv = &dams_arr[di as usize];
            let dam_id = parse_u8_field(dv, "dam_id")?;
            let seed_x = parse_u16_field(dv, "seed_x")?;
            let seed_y = parse_u16_field(dv, "seed_y")?;
            let is_breached = parse_u8_field(dv, "is_breached")?;
            let max_wave_step = parse_u16_field(dv, "max_wave_step")?;
            let breached_tick = dv
                .get_field("breached_tick")
                .and_then(PureIntJsonValue::as_u32)
                .ok_or(OfficialMapError::MissingOrInvalidField(
                    "dams.breached_tick",
                ))?;
            let dam_entity_id = dv
                .get_field("dam_entity_id")
                .and_then(PureIntJsonValue::as_u32)
                .ok_or(OfficialMapError::MissingOrInvalidField(
                    "dams.dam_entity_id",
                ))?;
            dams.push(MapDamSpec {
                dam_id,
                seed_x,
                seed_y,
                dam_entity_id,
                state: DamBreachState {
                    dam_id,
                    is_breached,
                    max_wave_step,
                    breached_tick,
                    dam_entity_id,
                },
            });
            di += 1;
        }

        let basins_arr = doc
            .get_field("flood_basin_rects")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(OfficialMapError::MissingOrInvalidField("flood_basin_rects"))?;
        let mut flood_basin_rects = Vec::new();
        let f_len = basins_arr.len() as u32;
        let mut fi: u32 = 0;
        while fi < f_len {
            let fv = &basins_arr[fi as usize];
            flood_basin_rects.push(MapFloodBasinRect {
                x0: parse_u16_field(fv, "x0")?,
                y0: parse_u16_field(fv, "y0")?,
                w: parse_u16_field(fv, "w")?,
                h: parse_u16_field(fv, "h")?,
            });
            fi += 1;
        }

        let res_arr = doc
            .get_field("resource_nodes")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(OfficialMapError::MissingOrInvalidField("resource_nodes"))?;
        let mut resource_nodes = Vec::new();
        let r_len = res_arr.len() as u32;
        let mut ri: u32 = 0;
        while ri < r_len {
            let rv = &res_arr[ri as usize];
            let kind_str = rv
                .get_field("kind")
                .and_then(PureIntJsonValue::as_str)
                .ok_or(OfficialMapError::MissingOrInvalidField(
                    "resource_nodes.kind",
                ))?;
            let kind = MapResourceNodeKind::from_str_tag(kind_str).ok_or(
                OfficialMapError::MissingOrInvalidField("resource_nodes.kind"),
            )?;
            let tile_x = parse_u16_field(rv, "tile_x")?;
            let tile_y = parse_u16_field(rv, "tile_y")?;
            let credits_pool = rv
                .get_field("credits_pool")
                .and_then(PureIntJsonValue::as_i32)
                .ok_or(OfficialMapError::MissingOrInvalidField(
                    "resource_nodes.credits_pool",
                ))?;
            let is_rich = rv
                .get_field("is_rich")
                .and_then(PureIntJsonValue::as_bool)
                .ok_or(OfficialMapError::MissingOrInvalidField(
                    "resource_nodes.is_rich",
                ))?;
            resource_nodes.push(MapResourceNode {
                kind,
                tile_x,
                tile_y,
                credits_pool,
                is_rich,
            });
            ri += 1;
        }

        let presets_arr = doc
            .get_field("spawn_presets")
            .and_then(PureIntJsonValue::as_array)
            .ok_or(OfficialMapError::MissingOrInvalidField("spawn_presets"))?;
        let mut spawn_presets = Vec::new();
        let p_len = presets_arr.len() as u32;
        let mut pi: u32 = 0;
        while pi < p_len {
            let pv = &presets_arr[pi as usize];
            let preset_id = pv
                .get_field("preset_id")
                .and_then(PureIntJsonValue::as_str)
                .ok_or(OfficialMapError::MissingOrInvalidField(
                    "spawn_presets.preset_id",
                ))?;
            let team_count = parse_u8_field(pv, "team_count")?;
            let players_per_team = parse_u8_field(pv, "players_per_team")?;
            let spawns_arr = pv
                .get_field("spawns")
                .and_then(PureIntJsonValue::as_array)
                .ok_or(OfficialMapError::MissingOrInvalidField(
                    "spawn_presets.spawns",
                ))?;
            let mut spawns = Vec::new();
            let s_len = spawns_arr.len() as u32;
            let mut si: u32 = 0;
            while si < s_len {
                let sv = &spawns_arr[si as usize];
                let facing_i32 = sv
                    .get_field("facing_cdeg")
                    .and_then(PureIntJsonValue::as_i32)
                    .ok_or(OfficialMapError::MissingOrInvalidField(
                        "spawns.facing_cdeg",
                    ))?;
                let facing_cdeg = i16::try_from(facing_i32)
                    .map_err(|_| OfficialMapError::MissingOrInvalidField("spawns.facing_cdeg"))?;
                spawns.push(MapSpawnSlot {
                    slot_index: parse_u8_field(sv, "slot_index")?,
                    team_id: parse_u8_field(sv, "team_id")?,
                    hq_tile_x: parse_u16_field(sv, "hq_tile_x")?,
                    hq_tile_y: parse_u16_field(sv, "hq_tile_y")?,
                    starting_credits: sv
                        .get_field("starting_credits")
                        .and_then(PureIntJsonValue::as_i32)
                        .ok_or(OfficialMapError::MissingOrInvalidField(
                            "spawns.starting_credits",
                        ))?,
                    facing_cdeg,
                });
                si += 1;
            }
            spawn_presets.push(MapSpawnPreset {
                preset_id: String::from(preset_id),
                team_count,
                players_per_team,
                spawns,
            });
            pi += 1;
        }

        let mut map = Self {
            schema_version,
            map_id: String::from(map_id),
            display_name: String::from(display_name),
            width,
            height,
            biome_id,
            has_navigable_water,
            tiles,
            bridges,
            dams,
            flood_basin_rects,
            resource_nodes,
            spawn_presets,
            canonical_hash_bytes: [0_u8; 32],
            canonical_hash_sha256: String::new(),
        };
        map.recompute_canonical_hash();
        if map.canonical_hash_sha256 != expected_hash {
            return Err(OfficialMapError::CanonicalHashMismatch {
                expected: String::from(expected_hash),
                actual: map.canonical_hash_sha256,
            });
        }
        Ok(map)
    }
}

fn validate_map_dimensions(width: u16, height: u16) -> Result<(), OfficialMapError> {
    if !(16..=512).contains(&width)
        || !(16..=512).contains(&height)
        || !width.is_multiple_of(16)
        || !height.is_multiple_of(16)
    {
        return Err(OfficialMapError::InvalidDimensions { width, height });
    }
    Ok(())
}

fn parse_u8_field(v: &PureIntJsonValue, field: &'static str) -> Result<u8, OfficialMapError> {
    let raw = v
        .get_field(field)
        .and_then(PureIntJsonValue::as_u32)
        .ok_or(OfficialMapError::MissingOrInvalidField(field))?;
    u8::try_from(raw).map_err(|_| OfficialMapError::MissingOrInvalidField(field))
}

fn parse_u16_field(v: &PureIntJsonValue, field: &'static str) -> Result<u16, OfficialMapError> {
    let raw = v
        .get_field(field)
        .and_then(PureIntJsonValue::as_u32)
        .ok_or(OfficialMapError::MissingOrInvalidField(field))?;
    u16::try_from(raw).map_err(|_| OfficialMapError::MissingOrInvalidField(field))
}

fn push_json_escaped_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Applies `OfficialMapData` tiles, dual-layer bridges, flood basins, and hydro dams
/// onto an existing `TerrainGrid` (`width` & `height` must match).
pub fn apply_official_map_to_terrain(
    map: &OfficialMapData,
    terrain: &mut TerrainGrid,
) -> Result<(), OfficialMapError> {
    if terrain.width() != map.width || terrain.height() != map.height {
        return Err(OfficialMapError::DimensionMismatch {
            expected_w: map.width,
            expected_h: map.height,
            actual_w: terrain.width(),
            actual_h: terrain.height(),
        });
    }
    let expected_tiles = (map.width as u32) * (map.height as u32);
    let actual_tiles = map.tiles.len() as u32;
    if actual_tiles != expected_tiles {
        return Err(OfficialMapError::TileCountMismatch {
            expected: expected_tiles,
            actual: actual_tiles,
        });
    }

    terrain.begin_mutation_batch();
    let mut ty: u16 = 0;
    while ty < map.height {
        let mut tx: u16 = 0;
        while tx < map.width {
            let idx = (ty as u32) * (map.width as u32) + (tx as u32);
            terrain.set_tile(tx, ty, map.tiles[idx as usize], 0);
            tx += 1;
        }
        ty += 1;
    }

    let b_len = (map.bridges.len() as u32).min(MAX_BRIDGE_SPANS);
    let mut bi: u32 = 0;
    while bi < b_len {
        let b = &map.bridges[bi as usize];
        terrain.configure_bridge_span(
            b.bridge_id,
            b.x0,
            b.y0,
            b.w,
            b.h,
            b.deck_elevation,
            b.water_elevation,
            b.axis,
            b.intact,
            b.water_navigable_under,
            b.span_entity_id,
            0,
        );
        bi += 1;
    }

    let f_len = map.flood_basin_rects.len() as u32;
    let mut fi: u32 = 0;
    while fi < f_len {
        let r = &map.flood_basin_rects[fi as usize];
        terrain.mark_flood_basin_rect(r.x0, r.y0, r.w, r.h, 0);
        fi += 1;
    }

    let d_len = (map.dams.len() as u32).min(MAX_HYDRO_DAMS);
    let mut di: u32 = 0;
    while di < d_len {
        let d = &map.dams[di as usize];
        let _ = terrain.configure_hydro_dam(
            d.dam_id,
            TileCoord::new(d.seed_x, d.seed_y),
            d.dam_entity_id,
        );
        di += 1;
    }
    terrain.end_mutation_batch();
    Ok(())
}

pub fn build_terrain_grid_for_official_map(
    map: &OfficialMapData,
) -> Result<TerrainGrid, OfficialMapError> {
    validate_map_dimensions(map.width, map.height)?;
    let mut grid = TerrainGrid::new_flat_dry(map.width, map.height, 0, map.biome_id);
    apply_official_map_to_terrain(map, &mut grid)?;
    Ok(grid)
}

/// Applies only the static terrain and neutral resource nodes / garrisons / derricks
/// of an `OfficialMapData` onto `world` (without spawning preset HQs), used by
/// custom scenario setups that place player forces explicitly.
pub fn apply_official_map_environment_to_world(
    map: &OfficialMapData,
    world: &mut SimWorld,
) -> Result<(), OfficialMapError> {
    if world.map_width() != map.width || world.map_height() != map.height {
        return Err(OfficialMapError::DimensionMismatch {
            expected_w: map.width,
            expected_h: map.height,
            actual_w: world.map_width(),
            actual_h: world.map_height(),
        });
    }
    apply_official_map_to_terrain(map, &mut world.terrain)?;
    apply_map_resource_nodes_to_world(map, world);
    world.refresh_sensors_now();
    Ok(())
}

/// Applies an `OfficialMapData` and one of its `spawn_presets` onto a `SimWorld`
/// (already initialized with matching dimensions and registered `FactionRegistry`).
pub fn apply_official_map_to_world(
    map: &OfficialMapData,
    world: &mut SimWorld,
    preset_id: &str,
    faction_registry: &FactionRegistry,
    player_factions: &[&str],
) -> Result<(), OfficialMapError> {
    if world.map_width() != map.width || world.map_height() != map.height {
        return Err(OfficialMapError::DimensionMismatch {
            expected_w: map.width,
            expected_h: map.height,
            actual_w: world.map_width(),
            actual_h: world.map_height(),
        });
    }
    if player_factions.is_empty() {
        return Err(OfficialMapError::InvalidPlayerFactions);
    }
    let preset = map
        .find_preset(preset_id)
        .ok_or_else(|| OfficialMapError::UnknownSpawnPreset(String::from(preset_id)))?;

    apply_official_map_to_terrain(map, &mut world.terrain)?;

    let pf_len = player_factions.len() as u32;
    let spawn_len = preset.spawns.len() as u32;
    let mut si: u32 = 0;
    while si < spawn_len {
        let spawn = &preset.spawns[si as usize];
        let faction_id = player_factions[(si % pf_len) as usize];
        let fb = faction_registry
            .factions
            .get(faction_id)
            .ok_or_else(|| OfficialMapError::UnknownFaction(String::from(faction_id)))?;

        let mut hq_hash: u32 = 0;
        for s in fb.structures.values() {
            if s.is_hq {
                hq_hash = s.prototype_hash_id;
                break;
            }
        }
        if hq_hash == 0 {
            return Err(OfficialMapError::MissingFactionHq(String::from(faction_id)));
        }

        let mut mcr_hash: u32 = 0;
        let mut airdrop_infantry_hash: u32 = 0;
        for u in fb.units.values() {
            if u.is_mcr && mcr_hash == 0 {
                mcr_hash = u.prototype_hash_id;
            }
            if airdrop_infantry_hash == 0
                && u.production_category == ProductionCategory::Infantry
                && !u.is_engineer
                && !u.is_commando
            {
                airdrop_infantry_hash = u.prototype_hash_id;
            }
        }

        if airdrop_infantry_hash != 0 {
            world.set_player_default_airdrop_infantry(spawn.slot_index, airdrop_infantry_hash);
        }
        world.economy.configure_player(
            spawn.slot_index,
            spawn.team_id,
            spawn.starting_credits,
            hq_hash,
            mcr_hash,
        );
        let hq_id = world
            .spawn_starting_structure(spawn.slot_index, hq_hash, spawn.hq_tile_x, spawn.hq_tile_y)
            .ok_or(OfficialMapError::SpawnPlacementFailed {
                slot_index: spawn.slot_index,
                x: spawn.hq_tile_x,
                y: spawn.hq_tile_y,
            })?;
        if let Some(hq_mut) = world.entities.get_mut(hq_id) {
            hq_mut.hull_yaw_cdeg = spawn.facing_cdeg;
            hq_mut.turret_yaw_cdeg = spawn.facing_cdeg;
        }
        si += 1;
    }

    apply_map_resource_nodes_to_world(map, world);
    world.refresh_sensors_now();
    Ok(())
}

fn apply_map_resource_nodes_to_world(map: &OfficialMapData, world: &mut SimWorld) {
    let res_len = map.resource_nodes.len() as u32;
    let mut ri: u32 = 0;
    while ri < res_len {
        let node = &map.resource_nodes[ri as usize];
        match node.kind {
            MapResourceNodeKind::HomeSupply
            | MapResourceNodeKind::NaturalSupply
            | MapResourceNodeKind::ContestedRichSupply => {
                let _ = world.spawn_supply_node(
                    node.tile_x,
                    node.tile_y,
                    node.credits_pool,
                    node.is_rich,
                );
            }
            MapResourceNodeKind::TechOilDerrick => {
                let eid = world.economy.allocate_entity_id();
                let cx = (node.tile_x as i32) * TILE_SIZE_CM + TILE_SIZE_CM;
                let cy = (node.tile_y as i32) * TILE_SIZE_CM + TILE_SIZE_CM;
                let cz = (world
                    .terrain
                    .tile_at(node.tile_x, node.tile_y)
                    .base_elevation() as i32)
                    * ELEVATION_STEP_CM;
                let ent = EntityState {
                    entity_id: eid,
                    prototype_hash_id: prototype_hash_id_from_str("neutral_tech_oil_derrick"),
                    owner_slot: NEUTRAL_OWNER_SLOT,
                    team_id: NEUTRAL_OWNER_SLOT,
                    kind: EntityKind::NeutralTechOilDerrick,
                    domain: NavDomain::Ground,
                    altitude_band: AltitudeBand::Surface,
                    armor_class: ArmorClass::StructureReinforced,
                    pos_x_cm: cx,
                    pos_y_cm: cy,
                    pos_z_cm: cz,
                    footprint_x0: node.tile_x,
                    footprint_y0: node.tile_y,
                    footprint_w: 2,
                    footprint_h: 2,
                    hull_yaw_cdeg: CANONICAL_SOUTH_FACING_CDEG,
                    turret_yaw_cdeg: CANONICAL_SOUTH_FACING_CDEG,
                    hp_current: 2_500,
                    hp_max_base: 2_500,
                    hp_max_effective: 2_500,
                    build_progress_bps: 10_000,
                    squad_alive: 1,
                    squad_max: 1,
                    sight_radius_cm: 1_800,
                    ..EntityState::default()
                };
                if world.entities.insert(eid, ent).is_ok() {
                    world.terrain.set_footprint_ground_blocked(
                        node.tile_x,
                        node.tile_y,
                        2,
                        2,
                        true,
                        PassabilityBits::NONE,
                        world.tick,
                    );
                }
            }
            MapResourceNodeKind::NeutralGarrison => {
                let eid = world.economy.allocate_entity_id();
                let cx = (node.tile_x as i32) * TILE_SIZE_CM + TILE_SIZE_CM;
                let cy = (node.tile_y as i32) * TILE_SIZE_CM + TILE_SIZE_CM;
                let cz = (world
                    .terrain
                    .tile_at(node.tile_x, node.tile_y)
                    .base_elevation() as i32)
                    * ELEVATION_STEP_CM;
                let ent = EntityState {
                    entity_id: eid,
                    prototype_hash_id: prototype_hash_id_from_str("civ_garrison_2x2"),
                    owner_slot: NEUTRAL_OWNER_SLOT,
                    team_id: NEUTRAL_OWNER_SLOT,
                    kind: EntityKind::NeutralGarrison,
                    domain: NavDomain::Ground,
                    altitude_band: AltitudeBand::Surface,
                    armor_class: ArmorClass::StructureReinforced,
                    pos_x_cm: cx,
                    pos_y_cm: cy,
                    pos_z_cm: cz,
                    footprint_x0: node.tile_x,
                    footprint_y0: node.tile_y,
                    footprint_w: 2,
                    footprint_h: 2,
                    hull_yaw_cdeg: CANONICAL_SOUTH_FACING_CDEG,
                    turret_yaw_cdeg: CANONICAL_SOUTH_FACING_CDEG,
                    hp_current: 2_400,
                    hp_max_base: 2_400,
                    hp_max_effective: 2_400,
                    build_progress_bps: 10_000,
                    squad_alive: 1,
                    squad_max: 1,
                    sight_radius_cm: 2_100,
                    fireport_proxy: FireportProxyState::with_capacity(4),
                    ..EntityState::default()
                };
                if world.entities.insert(eid, ent).is_ok() {
                    world.terrain.set_footprint_ground_blocked(
                        node.tile_x,
                        node.tile_y,
                        2,
                        2,
                        true,
                        PassabilityBits::NONE,
                        world.tick,
                    );
                }
            }
        }
        ri += 1;
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_world_for_official_map(
    map: &OfficialMapData,
    preset_id: &str,
    seed: u64,
    enable_stalemate_detector: bool,
    balance: BalanceMatrix,
    sockets: SocketTables,
    faction_registry: &FactionRegistry,
    player_factions: &[&str],
) -> Result<SimWorld, OfficialMapError> {
    let mut world = SimWorld::new(
        map.width,
        map.height,
        seed,
        enable_stalemate_detector,
        balance,
        sockets,
    );
    world
        .register_faction_registry(faction_registry)
        .map_err(|_| OfficialMapError::WorldRegistrationFailed)?;
    apply_official_map_to_world(
        map,
        &mut world,
        preset_id,
        faction_registry,
        player_factions,
    )?;
    Ok(world)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnFairnessMetrics {
    pub slot_index: u8,
    pub team_id: u8,
    pub nearest_home_tiles: u32,
    pub nearest_natural_tiles: u32,
    pub nearest_contested_tiles: u32,
    pub nearest_enemy_spawn_tiles: u32,
    pub nearest_center_tiles: u32,
    pub voronoi_resource_value: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetFairnessReport {
    pub preset_id: String,
    pub spawn_count: u32,
    pub home_path_delta_tiles: u32,
    pub natural_path_delta_tiles: u32,
    pub contested_path_delta_tiles: u32,
    pub enemy_path_delta_tiles: u32,
    pub center_path_delta_tiles: u32,
    pub max_path_delta_tiles: u32,
    pub min_resource_value: u64,
    pub max_resource_value: u64,
    pub resource_value_delta_bps: u32,
    pub per_spawn_metrics: Vec<SpawnFairnessMetrics>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapFairnessReport {
    pub map_id: String,
    pub preset_reports: Vec<PresetFairnessReport>,
    pub max_path_delta_tiles: u32,
    pub max_resource_value_delta_bps: u32,
}

pub struct BfsMapFairnessValidator;

impl BfsMapFairnessValidator {
    pub fn validate(map: &OfficialMapData) -> Result<MapFairnessReport, OfficialMapError> {
        let grid = build_terrain_grid_for_official_map(map)?;
        let w = map.width;
        let h = map.height;
        let tile_count = (w as u32) * (h as u32);

        // Validate water / naval invariants
        let mut naval_tile_count: u32 = 0;
        let mut ti: u32 = 0;
        while ti < tile_count {
            let tx = (ti % (w as u32)) as u16;
            let ty = (ti / (w as u32)) as u16;
            if grid.is_tile_passable_for(tx, ty, NavDomain::Naval, 1) {
                naval_tile_count += 1;
            }
            ti += 1;
        }
        if map.has_navigable_water && naval_tile_count == 0 {
            return Err(OfficialMapError::FairnessViolation(format!(
                "map '{}' declares has_navigable_water=true but has 0 Tier-1 Naval tiles",
                map.map_id
            )));
        }
        if !map.has_navigable_water && naval_tile_count > 0 {
            return Err(OfficialMapError::FairnessViolation(format!(
                "dry map '{}' has {} Naval-passable tiles",
                map.map_id, naval_tile_count
            )));
        }

        // Validate configured bridge spans and dam flood seeds
        let b_len = map.bridges.len() as u32;
        let mut bi: u32 = 0;
        while bi < b_len {
            let b = &map.bridges[bi as usize];
            let rec = grid.bridge_spans()[b.bridge_id as usize];
            if !rec.is_configured() {
                return Err(OfficialMapError::FairnessViolation(format!(
                    "bridge {} is not configured on TerrainGrid",
                    b.bridge_id
                )));
            }
            let mut by = b.y0;
            while by < b.y0 + b.h {
                let mut bx = b.x0;
                while bx < b.x0 + b.w {
                    let t = grid.tile_at(bx, by);
                    if !t.has_bridge() || t.bridge_or_struct_id() != (b.bridge_id & 0x0F) {
                        return Err(OfficialMapError::FairnessViolation(format!(
                            "bridge {} tile ({bx},{by}) missing bridge flag",
                            b.bridge_id
                        )));
                    }
                    if b.water_navigable_under
                        && !grid.is_tile_passable_for(bx, by, NavDomain::Naval, 0)
                    {
                        return Err(OfficialMapError::FairnessViolation(format!(
                            "bridge {} tile ({bx},{by}) blocks Naval under-deck passage",
                            b.bridge_id
                        )));
                    }
                    bx += 1;
                }
                by += 1;
            }
            bi += 1;
        }

        let d_len = map.dams.len() as u32;
        let mut di: u32 = 0;
        while di < d_len {
            let d = &map.dams[di as usize];
            if d.seed_x >= w || d.seed_y >= h || !grid.tile_at(d.seed_x, d.seed_y).is_flood_basin()
            {
                return Err(OfficialMapError::FairnessViolation(format!(
                    "dam {} seed ({},{}) is out of bounds or not marked flood_basin",
                    d.dam_id, d.seed_x, d.seed_y
                )));
            }
            di += 1;
        }

        if map.spawn_presets.is_empty() {
            return Err(OfficialMapError::FairnessViolation(String::from(
                "map has 0 spawn_presets",
            )));
        }

        let mut preset_reports = Vec::new();
        let mut global_max_path_delta: u32 = 0;
        let mut global_max_res_delta: u32 = 0;

        let p_len = map.spawn_presets.len() as u32;
        let mut pi: u32 = 0;
        while pi < p_len {
            let preset = &map.spawn_presets[pi as usize];
            let report = Self::validate_preset(map, &grid, preset)?;
            if report.max_path_delta_tiles > global_max_path_delta {
                global_max_path_delta = report.max_path_delta_tiles;
            }
            if report.resource_value_delta_bps > global_max_res_delta {
                global_max_res_delta = report.resource_value_delta_bps;
            }
            preset_reports.push(report);
            pi += 1;
        }

        Ok(MapFairnessReport {
            map_id: map.map_id.clone(),
            preset_reports,
            max_path_delta_tiles: global_max_path_delta,
            max_resource_value_delta_bps: global_max_res_delta,
        })
    }

    fn validate_preset(
        map: &OfficialMapData,
        grid: &TerrainGrid,
        preset: &MapSpawnPreset,
    ) -> Result<PresetFairnessReport, OfficialMapError> {
        let spawn_len = preset.spawns.len() as u32;
        if spawn_len < 2 {
            return Err(OfficialMapError::FairnessViolation(format!(
                "preset '{}' has < 2 spawns",
                preset.preset_id
            )));
        }

        let w = map.width;
        let h = map.height;
        let tile_count = (w as u32) * (h as u32);

        // Verify all 4x4 HQ footprints are valid buildable ground and non-overlapping
        let mut si: u32 = 0;
        while si < spawn_len {
            let s = &preset.spawns[si as usize];
            if s.hq_tile_x + 4 > w || s.hq_tile_y + 4 > h {
                return Err(OfficialMapError::FairnessViolation(format!(
                    "preset '{}' slot {} HQ out of bounds",
                    preset.preset_id, s.slot_index
                )));
            }
            let mut dy: u16 = 0;
            while dy < 4 {
                let mut dx: u16 = 0;
                while dx < 4 {
                    let tx = s.hq_tile_x + dx;
                    let ty = s.hq_tile_y + dy;
                    let t = grid.tile_at(tx, ty);
                    if (t.passability_mask() & PassabilityBits::BUILDABLE) == 0
                        || !grid.is_tile_passable_for(tx, ty, NavDomain::Ground, 1)
                    {
                        return Err(OfficialMapError::FairnessViolation(format!(
                            "preset '{}' slot {} HQ tile ({tx},{ty}) is not buildable ground",
                            preset.preset_id, s.slot_index
                        )));
                    }
                    dx += 1;
                }
                dy += 1;
            }
            si += 1;
        }

        // Compute full Ground Tier-1 BFS distance field per spawn
        let mut bfs_dists: Vec<Vec<u32>> = Vec::new();
        let mut queue = vec![0_u32; tile_count as usize];
        let mut s_i: u32 = 0;
        while s_i < spawn_len {
            let s = &preset.spawns[s_i as usize];
            let mut dist = vec![u32::MAX; tile_count as usize];
            let mut q_head: u32 = 0;
            let mut q_tail: u32 = 0;

            let mut dy: u16 = 0;
            while dy < 4 {
                let mut dx: u16 = 0;
                while dx < 4 {
                    let tx = s.hq_tile_x + dx;
                    let ty = s.hq_tile_y + dy;
                    let idx = (ty as u32) * (w as u32) + (tx as u32);
                    dist[idx as usize] = 0;
                    queue[q_tail as usize] = idx;
                    q_tail += 1;
                    dx += 1;
                }
                dy += 1;
            }

            while q_head < q_tail {
                let cur = queue[q_head as usize];
                q_head += 1;
                let cur_d = dist[cur as usize];
                let cx = (cur % (w as u32)) as u16;
                let cy = (cur / (w as u32)) as u16;
                let next_d = cur_d + 1;

                let mut k: u32 = 0;
                while k < 8 {
                    let nx_i32 = (cx as i32) + DIR8_DX[k as usize];
                    let ny_i32 = (cy as i32) + DIR8_DY[k as usize];
                    if nx_i32 >= 0 && ny_i32 >= 0 && nx_i32 < (w as i32) && ny_i32 < (h as i32) {
                        let nx = nx_i32 as u16;
                        let ny = ny_i32 as u16;
                        let nidx = (ny as u32) * (w as u32) + (nx as u32);
                        if dist[nidx as usize] == u32::MAX
                            && grid.can_step_domain(cx, cy, nx, ny, NavDomain::Ground, 1)
                        {
                            dist[nidx as usize] = next_d;
                            queue[q_tail as usize] = nidx;
                            q_tail += 1;
                        }
                    }
                    k += 1;
                }
            }
            bfs_dists.push(dist);
            s_i += 1;
        }

        // Voronoi resource assignment across spawns (scaled by 100 for exact integer tie splitting)
        let mut voronoi_x100 = vec![0_u64; spawn_len as usize];
        let res_len = map.resource_nodes.len() as u32;
        let mut ri: u32 = 0;
        while ri < res_len {
            let rn = &map.resource_nodes[ri as usize];
            let val = rn.kind.fairness_value(rn.credits_pool);
            if val == 0 {
                ri += 1;
                continue;
            }
            let r_idx = (rn.tile_y as u32) * (w as u32) + (rn.tile_x as u32);
            let mut min_d = u32::MAX;
            let mut k: u32 = 0;
            while k < spawn_len {
                let d = bfs_dists[k as usize][r_idx as usize];
                if d < min_d {
                    min_d = d;
                }
                k += 1;
            }
            if min_d != u32::MAX {
                let mut tied_cnt: u64 = 0;
                let mut k2: u32 = 0;
                while k2 < spawn_len {
                    if bfs_dists[k2 as usize][r_idx as usize] == min_d {
                        tied_cnt += 1;
                    }
                    k2 += 1;
                }
                if let Some(share) = (val * 100).checked_div(tied_cnt) {
                    let mut k3: u32 = 0;
                    while k3 < spawn_len {
                        if bfs_dists[k3 as usize][r_idx as usize] == min_d {
                            voronoi_x100[k3 as usize] += share;
                        }
                        k3 += 1;
                    }
                }
            }
            ri += 1;
        }

        let mut per_spawn_metrics = Vec::new();
        let mut min_home = u32::MAX;
        let mut max_home: u32 = 0;
        let mut min_nat = u32::MAX;
        let mut max_nat: u32 = 0;
        let mut min_cont = u32::MAX;
        let mut max_cont: u32 = 0;
        let mut min_enemy = u32::MAX;
        let mut max_enemy: u32 = 0;
        let mut min_center = u32::MAX;
        let mut max_center: u32 = 0;
        let mut min_res = u64::MAX;
        let mut max_res: u64 = 0;

        let mut sp: u32 = 0;
        while sp < spawn_len {
            let me = &preset.spawns[sp as usize];
            let my_dist = &bfs_dists[sp as usize];

            let mut near_home = u32::MAX;
            let mut near_nat = u32::MAX;
            let mut near_cont = u32::MAX;
            let mut near_center = u32::MAX;

            let mut rn_i: u32 = 0;
            while rn_i < res_len {
                let rn = &map.resource_nodes[rn_i as usize];
                let idx = (rn.tile_y as u32) * (w as u32) + (rn.tile_x as u32);
                let d = my_dist[idx as usize];
                match rn.kind {
                    MapResourceNodeKind::HomeSupply => {
                        if d < near_home {
                            near_home = d;
                        }
                    }
                    MapResourceNodeKind::NaturalSupply => {
                        if d < near_nat {
                            near_nat = d;
                        }
                    }
                    MapResourceNodeKind::ContestedRichSupply => {
                        if d < near_cont {
                            near_cont = d;
                        }
                        if d < near_center {
                            near_center = d;
                        }
                    }
                    MapResourceNodeKind::TechOilDerrick => {
                        if d < near_center {
                            near_center = d;
                        }
                    }
                    MapResourceNodeKind::NeutralGarrison => {}
                }
                rn_i += 1;
            }

            let mut near_enemy = u32::MAX;
            let mut opp: u32 = 0;
            while opp < spawn_len {
                let other = &preset.spawns[opp as usize];
                if other.team_id != me.team_id {
                    let mut dy: u16 = 0;
                    while dy < 4 {
                        let mut dx: u16 = 0;
                        while dx < 4 {
                            let idx = ((other.hq_tile_y + dy) as u32) * (w as u32)
                                + ((other.hq_tile_x + dx) as u32);
                            let d = my_dist[idx as usize];
                            if d < near_enemy {
                                near_enemy = d;
                            }
                            dx += 1;
                        }
                        dy += 1;
                    }
                }
                opp += 1;
            }

            if near_home == u32::MAX
                || near_nat == u32::MAX
                || near_cont == u32::MAX
                || near_enemy == u32::MAX
                || near_center == u32::MAX
            {
                return Err(OfficialMapError::FairnessViolation(format!(
                    "preset '{}' slot {} has unreachable node/enemy (home={near_home}, nat={near_nat}, cont={near_cont}, enemy={near_enemy}, center={near_center})",
                    preset.preset_id, me.slot_index
                )));
            }

            let voronoi_val = voronoi_x100[sp as usize] / 100;
            if near_home < min_home {
                min_home = near_home;
            }
            if near_home > max_home {
                max_home = near_home;
            }
            if near_nat < min_nat {
                min_nat = near_nat;
            }
            if near_nat > max_nat {
                max_nat = near_nat;
            }
            if near_cont < min_cont {
                min_cont = near_cont;
            }
            if near_cont > max_cont {
                max_cont = near_cont;
            }
            if near_enemy < min_enemy {
                min_enemy = near_enemy;
            }
            if near_enemy > max_enemy {
                max_enemy = near_enemy;
            }
            if near_center < min_center {
                min_center = near_center;
            }
            if near_center > max_center {
                max_center = near_center;
            }
            if voronoi_val < min_res {
                min_res = voronoi_val;
            }
            if voronoi_val > max_res {
                max_res = voronoi_val;
            }

            per_spawn_metrics.push(SpawnFairnessMetrics {
                slot_index: me.slot_index,
                team_id: me.team_id,
                nearest_home_tiles: near_home,
                nearest_natural_tiles: near_nat,
                nearest_contested_tiles: near_cont,
                nearest_enemy_spawn_tiles: near_enemy,
                nearest_center_tiles: near_center,
                voronoi_resource_value: voronoi_val,
            });
            sp += 1;
        }

        let home_delta = max_home - min_home;
        let nat_delta = max_nat - min_nat;
        let cont_delta = max_cont - min_cont;
        let enemy_delta = max_enemy - min_enemy;
        let center_delta = max_center - min_center;
        let max_path_delta = home_delta
            .max(nat_delta)
            .max(cont_delta)
            .max(enemy_delta)
            .max(center_delta);

        let res_delta_bps = ((max_res - min_res) * 10_000)
            .checked_div(max_res)
            .unwrap_or(0) as u32;

        if max_path_delta > MAX_ALLOWED_PATH_DELTA_TILES {
            return Err(OfficialMapError::FairnessViolation(format!(
                "map '{}' preset '{}' path_delta={} exceeds limit {} (home={}, nat={}, cont={}, enemy={}, center={})",
                map.map_id,
                preset.preset_id,
                max_path_delta,
                MAX_ALLOWED_PATH_DELTA_TILES,
                home_delta,
                nat_delta,
                cont_delta,
                enemy_delta,
                center_delta
            )));
        }

        if res_delta_bps > MAX_ALLOWED_RESOURCE_DELTA_BPS {
            return Err(OfficialMapError::FairnessViolation(format!(
                "map '{}' preset '{}' resource_value_delta_bps={} exceeds limit {} (min={}, max={})",
                map.map_id,
                preset.preset_id,
                res_delta_bps,
                MAX_ALLOWED_RESOURCE_DELTA_BPS,
                min_res,
                max_res
            )));
        }

        Ok(PresetFairnessReport {
            preset_id: preset.preset_id.clone(),
            spawn_count: spawn_len,
            home_path_delta_tiles: home_delta,
            natural_path_delta_tiles: nat_delta,
            contested_path_delta_tiles: cont_delta,
            enemy_path_delta_tiles: enemy_delta,
            center_path_delta_tiles: center_delta,
            max_path_delta_tiles: max_path_delta,
            min_resource_value: min_res,
            max_resource_value: max_res,
            resource_value_delta_bps: res_delta_bps,
            per_spawn_metrics,
        })
    }
}

pub struct OfficialMapBuilder;

impl OfficialMapBuilder {
    pub fn build(id: OfficialMapId) -> OfficialMapData {
        match id {
            OfficialMapId::MetroCrossing => Self::build_metro_crossing(),
            OfficialMapId::ScorchedWadi => Self::build_scorched_wadi(),
            OfficialMapId::HighlandHydroDam => Self::build_highland_hydro_dam(),
            OfficialMapId::ArchipelagoStrait => Self::build_archipelago_strait(),
        }
    }

    pub fn build_all() -> [OfficialMapData; 4] {
        [
            Self::build_metro_crossing(),
            Self::build_scorched_wadi(),
            Self::build_highland_hydro_dam(),
            Self::build_archipelago_strait(),
        ]
    }

    fn fill_rect(
        tiles: &mut [TilePacked4B],
        w: u16,
        x0: u16,
        y0: u16,
        rw: u16,
        rh: u16,
        tile: TilePacked4B,
    ) {
        let mut ty = y0;
        while ty < y0 + rh {
            let mut tx = x0;
            while tx < x0 + rw {
                let idx = (ty as u32) * (w as u32) + (tx as u32);
                tiles[idx as usize] = tile;
                tx += 1;
            }
            ty += 1;
        }
    }

    fn set_tile_checked(tiles: &mut [TilePacked4B], w: u16, x: u16, y: u16, tile: TilePacked4B) {
        let idx = (y as u32) * (w as u32) + (x as u32);
        tiles[idx as usize] = tile;
    }

    fn stamp_ramp_line(
        tiles: &mut [TilePacked4B],
        w: u16,
        start: TileCoord,
        step: (u16, u16),
        len: u16,
        tile: TilePacked4B,
    ) {
        let mut i: u16 = 0;
        while i < len {
            let x = start.x + step.0 * i;
            let y = start.y + step.1 * i;
            Self::set_tile_checked(tiles, w, x, y, tile);
            i += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn stamp_ramp_line_h(
        tiles: &mut [TilePacked4B],
        w: u16,
        x0: u16,
        y: u16,
        len: u16,
        base_elev: u8,
        climb_dir: CardinalDir,
        biome: u8,
    ) {
        Self::stamp_ramp_line(
            tiles,
            w,
            TileCoord::new(x0, y),
            (1, 0),
            len,
            TilePacked4B::ramp(base_elev, climb_dir, biome),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn stamp_ramp_line_v(
        tiles: &mut [TilePacked4B],
        w: u16,
        x: u16,
        y0: u16,
        len: u16,
        base_elev: u8,
        climb_dir: CardinalDir,
        biome: u8,
    ) {
        Self::stamp_ramp_line(
            tiles,
            w,
            TileCoord::new(x, y0),
            (0, 1),
            len,
            TilePacked4B::ramp(base_elev, climb_dir, biome),
        );
    }

    fn stamp_resource_markers(tiles: &mut [TilePacked4B], w: u16, nodes: &[MapResourceNode]) {
        let len = nodes.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let n = &nodes[i as usize];
            match n.kind {
                MapResourceNodeKind::HomeSupply | MapResourceNodeKind::NaturalSupply => {
                    let idx = (n.tile_y as u32) * (w as u32) + (n.tile_x as u32);
                    tiles[idx as usize].set_resource_kind(TileResourceKind::StandardOre);
                }
                MapResourceNodeKind::ContestedRichSupply => {
                    let idx = (n.tile_y as u32) * (w as u32) + (n.tile_x as u32);
                    tiles[idx as usize].set_resource_kind(TileResourceKind::RichOre);
                }
                MapResourceNodeKind::TechOilDerrick => {
                    let mut dy: u16 = 0;
                    while dy < 2 {
                        let mut dx: u16 = 0;
                        while dx < 2 {
                            let idx =
                                ((n.tile_y + dy) as u32) * (w as u32) + ((n.tile_x + dx) as u32);
                            tiles[idx as usize].set_resource_kind(TileResourceKind::TechStructure);
                            dx += 1;
                        }
                        dy += 1;
                    }
                }
                MapResourceNodeKind::NeutralGarrison => {
                    let mut dy: u16 = 0;
                    while dy < 2 {
                        let mut dx: u16 = 0;
                        while dx < 2 {
                            let idx =
                                ((n.tile_y + dy) as u32) * (w as u32) + ((n.tile_x + dx) as u32);
                            tiles[idx as usize].set_cover_kind(TileCoverKind::Bunker);
                            dx += 1;
                        }
                        dy += 1;
                    }
                }
            }
            i += 1;
        }
    }

    fn stamp_bridges_on_tiles(tiles: &mut [TilePacked4B], w: u16, bridges: &[MapBridgeSpec]) {
        let len = bridges.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let b = &bridges[i as usize];
            let deck_delta = b.deck_elevation.saturating_sub(b.water_elevation) & 0x03;
            let mut ty = b.y0;
            while ty < b.y0 + b.h {
                let mut tx = b.x0;
                while tx < b.x0 + b.w {
                    let idx = (ty as u32) * (w as u32) + (tx as u32);
                    let mut t = tiles[idx as usize];
                    t.set_base_elevation(b.water_elevation & 0x03);
                    t.set_upper_nav_bits(b.deck_elevation & 0x03);
                    t.set_bridge_slope_encoding(b.axis, deck_delta);
                    t.set_has_bridge(true);
                    t.set_is_intact(b.intact);
                    t.set_bridge_or_struct_id(b.bridge_id & 0x0F);
                    let mut pass = PassabilityBits::NONE;
                    if b.intact {
                        pass |= PassabilityBits::GROUND | PassabilityBits::AMPHIBIOUS;
                    }
                    if b.water_navigable_under {
                        pass |= PassabilityBits::NAVAL | PassabilityBits::AMPHIBIOUS;
                    }
                    t.set_passability_mask(pass);
                    tiles[idx as usize] = t;
                    tx += 1;
                }
                ty += 1;
            }
            i += 1;
        }
    }

    fn stamp_flood_basins_on_tiles(
        tiles: &mut [TilePacked4B],
        w: u16,
        basins: &[MapFloodBasinRect],
    ) {
        let len = basins.len() as u32;
        let mut i: u32 = 0;
        while i < len {
            let r = &basins[i as usize];
            let mut ty = r.y0;
            while ty < r.y0 + r.h {
                let mut tx = r.x0;
                while tx < r.x0 + r.w {
                    let idx = (ty as u32) * (w as u32) + (tx as u32);
                    tiles[idx as usize].set_is_flood_basin(true);
                    tx += 1;
                }
                ty += 1;
            }
            i += 1;
        }
    }

    /// 1. `official_metro_crossing` ("River Metropolis", `192x192`, `1v1` & `2v2`, navigable river + dual repairable dual-layer bridges)
    fn build_metro_crossing() -> OfficialMapData {
        let w: u16 = 192;
        let h: u16 = 192;
        let biome_grass: u8 = 0;
        let biome_urban: u8 = 2;
        let mut tiles =
            vec![TilePacked4B::flat_dry_land(1, biome_grass); (w as u32 * h as u32) as usize];

        // Urban avenues & central plazas
        Self::fill_rect(
            &mut tiles,
            w,
            40,
            20,
            112,
            152,
            TilePacked4B::flat_dry_land(1, biome_urban),
        );
        // Re-park flanking green belts
        Self::fill_rect(
            &mut tiles,
            w,
            60,
            24,
            72,
            28,
            TilePacked4B::flat_dry_land(1, biome_grass),
        );
        Self::fill_rect(
            &mut tiles,
            w,
            60,
            140,
            72,
            28,
            TilePacked4B::flat_dry_land(1, biome_grass),
        );

        // Elevated urban overwatch plazas (elevation 2) symmetric across X and Y
        for (px, py) in [(76_u16, 54_u16), (104, 54), (76, 126), (104, 126)] {
            Self::fill_rect(
                &mut tiles,
                w,
                px,
                py,
                12,
                12,
                TilePacked4B::impassable_cliff(2, biome_urban),
            );
            Self::fill_rect(
                &mut tiles,
                w,
                px + 1,
                py + 1,
                10,
                10,
                TilePacked4B::flat_dry_land(2, biome_urban),
            );
        }
        // Ramps into the 4 elevated plazas
        Self::stamp_ramp_line_h(&mut tiles, w, 79, 54, 6, 1, CardinalDir::South, biome_urban);
        Self::stamp_ramp_line_h(
            &mut tiles,
            w,
            107,
            54,
            6,
            1,
            CardinalDir::South,
            biome_urban,
        );
        Self::stamp_ramp_line_h(
            &mut tiles,
            w,
            79,
            137,
            6,
            1,
            CardinalDir::North,
            biome_urban,
        );
        Self::stamp_ramp_line_h(
            &mut tiles,
            w,
            107,
            137,
            6,
            1,
            CardinalDir::North,
            biome_urban,
        );

        // Navigable East-West River (`y = 91..101`, 10 tiles wide, water_elevation = 0)
        Self::fill_rect(
            &mut tiles,
            w,
            0,
            91,
            w,
            10,
            TilePacked4B::deep_naval_water(0, biome_urban),
        );

        // Central Amphibious Crossing Cove (`x = 90..102`) with shallow ford + beach landing + ramps
        Self::fill_rect(
            &mut tiles,
            w,
            90,
            90,
            12,
            1,
            TilePacked4B::flat_dry_land(0, biome_urban),
        );
        Self::fill_rect(
            &mut tiles,
            w,
            90,
            101,
            12,
            1,
            TilePacked4B::flat_dry_land(0, biome_urban),
        );
        Self::stamp_ramp_line_h(&mut tiles, w, 92, 89, 8, 0, CardinalDir::North, biome_urban);
        Self::stamp_ramp_line_h(
            &mut tiles,
            w,
            92,
            102,
            8,
            0,
            CardinalDir::South,
            biome_urban,
        );

        // Urban rubble cover blocks near bridgeheads
        for (rx, ry) in [(42_u16, 84_u16), (148, 84), (42, 106), (148, 106)] {
            Self::fill_rect(&mut tiles, w, rx, ry, 2, 2, {
                let mut t = TilePacked4B::flat_dry_land(1, biome_urban);
                t.set_cover_kind(TileCoverKind::Rubble);
                t
            });
        }

        // Dual repairable dual-layer bridges (`bridge_id = 0` West, `bridge_id = 1` East)
        let bridges = vec![
            MapBridgeSpec {
                bridge_id: 0,
                x0: 46,
                y0: 91,
                w: 4,
                h: 10,
                deck_elevation: 1,
                water_elevation: 0,
                axis: BridgeAxis::NorthSouth,
                intact: true,
                water_navigable_under: true,
                span_entity_id: 9_000,
            },
            MapBridgeSpec {
                bridge_id: 1,
                x0: 142,
                y0: 91,
                w: 4,
                h: 10,
                deck_elevation: 1,
                water_elevation: 0,
                axis: BridgeAxis::NorthSouth,
                intact: true,
                water_navigable_under: true,
                span_entity_id: 9_001,
            },
        ];
        Self::stamp_bridges_on_tiles(&mut tiles, w, &bridges);

        // 3-Ring Supply Nodes + Oil + Garrisons (4-quadrant symmetric around (96, 96))
        let resource_nodes = vec![
            // Ring 1: Home $36,000
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 15,
                tile_y: 23,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 176,
                tile_y: 23,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 15,
                tile_y: 168,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 176,
                tile_y: 168,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            // Ring 2: Natural $30,000
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 34,
                tile_y: 52,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 157,
                tile_y: 52,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 34,
                tile_y: 139,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 157,
                tile_y: 139,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            // Ring 3: Contested Rich $45,000
            MapResourceNode {
                kind: MapResourceNodeKind::ContestedRichSupply,
                tile_x: 72,
                tile_y: 80,
                credits_pool: CONTESTED_RICH_SUPPLY_CREDITS,
                is_rich: true,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::ContestedRichSupply,
                tile_x: 119,
                tile_y: 80,
                credits_pool: CONTESTED_RICH_SUPPLY_CREDITS,
                is_rich: true,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::ContestedRichSupply,
                tile_x: 72,
                tile_y: 111,
                credits_pool: CONTESTED_RICH_SUPPLY_CREDITS,
                is_rich: true,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::ContestedRichSupply,
                tile_x: 119,
                tile_y: 111,
                credits_pool: CONTESTED_RICH_SUPPLY_CREDITS,
                is_rich: true,
            },
            // Tech Oil Derricks (2x2 symmetric)
            MapResourceNode {
                kind: MapResourceNodeKind::TechOilDerrick,
                tile_x: 24,
                tile_y: 81,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::TechOilDerrick,
                tile_x: 166,
                tile_y: 81,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::TechOilDerrick,
                tile_x: 24,
                tile_y: 109,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::TechOilDerrick,
                tile_x: 166,
                tile_y: 109,
                credits_pool: 0,
                is_rich: false,
            },
            // Neutral Civilian Garrisons (2x2 near bridge approaches)
            MapResourceNode {
                kind: MapResourceNodeKind::NeutralGarrison,
                tile_x: 52,
                tile_y: 84,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NeutralGarrison,
                tile_x: 138,
                tile_y: 84,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NeutralGarrison,
                tile_x: 52,
                tile_y: 106,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NeutralGarrison,
                tile_x: 138,
                tile_y: 106,
                credits_pool: 0,
                is_rich: false,
            },
        ];
        Self::stamp_resource_markers(&mut tiles, w, &resource_nodes);

        let spawn_presets = vec![
            MapSpawnPreset {
                preset_id: String::from("1v1"),
                team_count: 2,
                players_per_team: 1,
                spawns: vec![
                    MapSpawnSlot {
                        slot_index: 0,
                        team_id: 0,
                        hq_tile_x: 22,
                        hq_tile_y: 22,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: 9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 1,
                        team_id: 1,
                        hq_tile_x: 166,
                        hq_tile_y: 166,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: -9_000,
                    },
                ],
            },
            MapSpawnPreset {
                preset_id: String::from("2v2"),
                team_count: 2,
                players_per_team: 2,
                spawns: vec![
                    MapSpawnSlot {
                        slot_index: 0,
                        team_id: 0,
                        hq_tile_x: 22,
                        hq_tile_y: 22,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: 9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 1,
                        team_id: 0,
                        hq_tile_x: 166,
                        hq_tile_y: 22,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: 9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 2,
                        team_id: 1,
                        hq_tile_x: 22,
                        hq_tile_y: 166,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: -9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 3,
                        team_id: 1,
                        hq_tile_x: 166,
                        hq_tile_y: 166,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: -9_000,
                    },
                ],
            },
        ];

        let mut map = OfficialMapData {
            schema_version: OFFICIAL_MAP_SCHEMA_VERSION,
            map_id: String::from(OfficialMapId::MetroCrossing.slug()),
            display_name: String::from(OfficialMapId::MetroCrossing.display_name()),
            width: w,
            height: h,
            biome_id: biome_grass,
            has_navigable_water: true,
            tiles,
            bridges,
            dams: Vec::new(),
            flood_basin_rects: Vec::new(),
            resource_nodes,
            spawn_presets,
            canonical_hash_bytes: [0_u8; 32],
            canonical_hash_sha256: String::new(),
        };
        map.recompute_canonical_hash();
        map
    }

    /// 2. `official_scorched_wadi` ("Arid Canyon", `128x128`, `1v1`, dry map — `has_navigable_water = false`)
    fn build_scorched_wadi() -> OfficialMapData {
        let w: u16 = 128;
        let h: u16 = 128;
        let biome_sand: u8 = 1;
        let biome_rock: u8 = 5;
        let mut tiles =
            vec![TilePacked4B::flat_dry_land(0, biome_sand); (w as u32 * h as u32) as usize];

        // NW & SE spawn plateaus (`elevation = 1`) with cliff borders and 2 wide ramps each
        Self::fill_rect(
            &mut tiles,
            w,
            0,
            0,
            38,
            38,
            TilePacked4B::flat_dry_land(1, biome_sand),
        );
        Self::fill_rect(
            &mut tiles,
            w,
            0,
            37,
            38,
            1,
            TilePacked4B::impassable_cliff(1, biome_rock),
        );
        Self::fill_rect(
            &mut tiles,
            w,
            37,
            0,
            1,
            38,
            TilePacked4B::impassable_cliff(1, biome_rock),
        );
        Self::stamp_ramp_line_h(&mut tiles, w, 16, 37, 8, 0, CardinalDir::North, biome_sand);
        Self::stamp_ramp_line_v(&mut tiles, w, 37, 16, 8, 0, CardinalDir::West, biome_sand);

        Self::fill_rect(
            &mut tiles,
            w,
            90,
            90,
            38,
            38,
            TilePacked4B::flat_dry_land(1, biome_sand),
        );
        Self::fill_rect(
            &mut tiles,
            w,
            90,
            90,
            38,
            1,
            TilePacked4B::impassable_cliff(1, biome_rock),
        );
        Self::fill_rect(
            &mut tiles,
            w,
            90,
            90,
            1,
            38,
            TilePacked4B::impassable_cliff(1, biome_rock),
        );
        Self::stamp_ramp_line_h(&mut tiles, w, 104, 90, 8, 0, CardinalDir::South, biome_sand);
        Self::stamp_ramp_line_v(&mut tiles, w, 90, 104, 8, 0, CardinalDir::East, biome_sand);

        // Canyon rock spire walls shaping 3 distinct lanes (center wadi + NE flank + SW flank)
        // Outer canyon cliffs (`elevation = 2`)
        Self::fill_rect(
            &mut tiles,
            w,
            46,
            42,
            8,
            14,
            TilePacked4B::impassable_cliff(2, biome_rock),
        );
        Self::fill_rect(
            &mut tiles,
            w,
            74,
            72,
            8,
            14,
            TilePacked4B::impassable_cliff(2, biome_rock),
        );
        // Secondary mesas (`elevation = 1` with ramps onto tactical high ground)
        Self::fill_rect(
            &mut tiles,
            w,
            20,
            74,
            16,
            12,
            TilePacked4B::impassable_cliff(1, biome_rock),
        );
        Self::fill_rect(
            &mut tiles,
            w,
            21,
            75,
            14,
            10,
            TilePacked4B::flat_dry_land(1, biome_sand),
        );
        Self::stamp_ramp_line_h(&mut tiles, w, 24, 74, 8, 0, CardinalDir::South, biome_sand);

        Self::fill_rect(
            &mut tiles,
            w,
            92,
            42,
            16,
            12,
            TilePacked4B::impassable_cliff(1, biome_rock),
        );
        Self::fill_rect(
            &mut tiles,
            w,
            93,
            43,
            14,
            10,
            TilePacked4B::flat_dry_land(1, biome_sand),
        );
        Self::stamp_ramp_line_h(&mut tiles, w, 96, 53, 8, 0, CardinalDir::North, biome_sand);

        // Rubble cover along central canyon choke (180-degree symmetric)
        for (rx, ry) in [(54_u16, 58_u16), (72, 68)] {
            Self::fill_rect(&mut tiles, w, rx, ry, 2, 2, {
                let mut t = TilePacked4B::flat_dry_land(0, biome_rock);
                t.set_cover_kind(TileCoverKind::Rubble);
                t
            });
        }

        // 180-degree symmetric 3-Ring Supply Nodes (`(x, y) <-> (127-x, 127-y)`)
        let resource_nodes = vec![
            // Ring 1: Home $36,000
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 10,
                tile_y: 22,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 117,
                tile_y: 105,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            // Ring 2: Natural $30,000
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 48,
                tile_y: 22,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 79,
                tile_y: 105,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            // Ring 3: Contested Rich $45,000 (flanks + center canyon)
            MapResourceNode {
                kind: MapResourceNodeKind::ContestedRichSupply,
                tile_x: 24,
                tile_y: 98,
                credits_pool: CONTESTED_RICH_SUPPLY_CREDITS,
                is_rich: true,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::ContestedRichSupply,
                tile_x: 103,
                tile_y: 29,
                credits_pool: CONTESTED_RICH_SUPPLY_CREDITS,
                is_rich: true,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::ContestedRichSupply,
                tile_x: 61,
                tile_y: 63,
                credits_pool: CONTESTED_RICH_SUPPLY_CREDITS,
                is_rich: true,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::ContestedRichSupply,
                tile_x: 66,
                tile_y: 64,
                credits_pool: CONTESTED_RICH_SUPPLY_CREDITS,
                is_rich: true,
            },
            // Tech Oil Derricks (2x2 symmetric)
            MapResourceNode {
                kind: MapResourceNodeKind::TechOilDerrick,
                tile_x: 16,
                tile_y: 60,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::TechOilDerrick,
                tile_x: 110,
                tile_y: 66,
                credits_pool: 0,
                is_rich: false,
            },
            // Neutral Garrisons (2x2 symmetric)
            MapResourceNode {
                kind: MapResourceNodeKind::NeutralGarrison,
                tile_x: 56,
                tile_y: 48,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NeutralGarrison,
                tile_x: 70,
                tile_y: 78,
                credits_pool: 0,
                is_rich: false,
            },
        ];
        Self::stamp_resource_markers(&mut tiles, w, &resource_nodes);

        let spawn_presets = vec![MapSpawnPreset {
            preset_id: String::from("1v1"),
            team_count: 2,
            players_per_team: 1,
            spawns: vec![
                MapSpawnSlot {
                    slot_index: 0,
                    team_id: 0,
                    hq_tile_x: 14,
                    hq_tile_y: 14,
                    starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                    facing_cdeg: 9_000,
                },
                MapSpawnSlot {
                    slot_index: 1,
                    team_id: 1,
                    hq_tile_x: 110,
                    hq_tile_y: 110,
                    starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                    facing_cdeg: -9_000,
                },
            ],
        }];

        let mut map = OfficialMapData {
            schema_version: OFFICIAL_MAP_SCHEMA_VERSION,
            map_id: String::from(OfficialMapId::ScorchedWadi.slug()),
            display_name: String::from(OfficialMapId::ScorchedWadi.display_name()),
            width: w,
            height: h,
            biome_id: biome_sand,
            has_navigable_water: false,
            tiles,
            bridges: Vec::new(),
            dams: Vec::new(),
            flood_basin_rects: Vec::new(),
            resource_nodes,
            spawn_presets,
            canonical_hash_bytes: [0_u8; 32],
            canonical_hash_sha256: String::new(),
        };
        map.recompute_canonical_hash();
        map
    }

    /// 3. `official_highland_hydro_dam` ("Alpine Dam", `192x192`, `1v1` & `2v2`, breachable hydro dam + `u16` BFS flood basin + high-ground ridges)
    fn build_highland_hydro_dam() -> OfficialMapData {
        let w: u16 = 192;
        let h: u16 = 192;
        let biome_alpine: u8 = 3;
        let biome_riverbed: u8 = 5;
        let mut tiles =
            vec![TilePacked4B::flat_dry_land(1, biome_alpine); (w as u32 * h as u32) as usize];

        // Central dry spillway flood basin (`x = 18..174`, `y = 86..106`, `elevation = 0`)
        Self::fill_rect(
            &mut tiles,
            w,
            18,
            86,
            156,
            20,
            TilePacked4B::flat_dry_land(0, biome_riverbed),
        );

        // Steep canyon walls along basin rim (`y = 85` and `y = 106` at `x = 18..174`)
        Self::fill_rect(
            &mut tiles,
            w,
            18,
            85,
            156,
            1,
            TilePacked4B::impassable_cliff(1, biome_alpine),
        );
        Self::fill_rect(
            &mut tiles,
            w,
            18,
            106,
            156,
            1,
            TilePacked4B::impassable_cliff(1, biome_alpine),
        );
        // End-cap dam retaining walls (`x = 17` and `x = 174`)
        Self::fill_rect(
            &mut tiles,
            w,
            17,
            85,
            1,
            22,
            TilePacked4B::impassable_cliff(1, biome_alpine),
        );
        Self::fill_rect(
            &mut tiles,
            w,
            174,
            85,
            1,
            22,
            TilePacked4B::impassable_cliff(1, biome_alpine),
        );

        // Open dry-valley ramps on West (`x = 24..32`) and East (`x = 160..168`)
        Self::stamp_ramp_line_h(
            &mut tiles,
            w,
            24,
            85,
            8,
            0,
            CardinalDir::North,
            biome_riverbed,
        );
        Self::stamp_ramp_line_h(
            &mut tiles,
            w,
            160,
            85,
            8,
            0,
            CardinalDir::North,
            biome_riverbed,
        );
        Self::stamp_ramp_line_h(
            &mut tiles,
            w,
            24,
            106,
            8,
            0,
            CardinalDir::South,
            biome_riverbed,
        );
        Self::stamp_ramp_line_h(
            &mut tiles,
            w,
            160,
            106,
            8,
            0,
            CardinalDir::South,
            biome_riverbed,
        );

        // High-ground alpine ridges (`elevation = 2`) overlooking the valley (`y = 56..68` and `y = 124..136`)
        for (rx, ry) in [(72_u16, 56_u16), (108, 56), (72, 124), (108, 124)] {
            Self::fill_rect(
                &mut tiles,
                w,
                rx,
                ry,
                12,
                12,
                TilePacked4B::impassable_cliff(2, biome_alpine),
            );
            Self::fill_rect(
                &mut tiles,
                w,
                rx + 1,
                ry + 1,
                10,
                10,
                TilePacked4B::flat_dry_land(2, biome_alpine),
            );
        }
        Self::stamp_ramp_line_h(
            &mut tiles,
            w,
            75,
            56,
            6,
            1,
            CardinalDir::South,
            biome_alpine,
        );
        Self::stamp_ramp_line_h(
            &mut tiles,
            w,
            111,
            56,
            6,
            1,
            CardinalDir::South,
            biome_alpine,
        );
        Self::stamp_ramp_line_h(
            &mut tiles,
            w,
            75,
            135,
            6,
            1,
            CardinalDir::North,
            biome_alpine,
        );
        Self::stamp_ramp_line_h(
            &mut tiles,
            w,
            111,
            135,
            6,
            1,
            CardinalDir::North,
            biome_alpine,
        );

        // Bridge abutment landings (`y = 85` and `y = 106` at `x = 58..62` & `x = 130..134`) must be flat dry land at elevation 1
        Self::fill_rect(
            &mut tiles,
            w,
            58,
            85,
            4,
            1,
            TilePacked4B::flat_dry_land(1, biome_alpine),
        );
        Self::fill_rect(
            &mut tiles,
            w,
            58,
            106,
            4,
            1,
            TilePacked4B::flat_dry_land(1, biome_alpine),
        );
        Self::fill_rect(
            &mut tiles,
            w,
            130,
            85,
            4,
            1,
            TilePacked4B::flat_dry_land(1, biome_alpine),
        );
        Self::fill_rect(
            &mut tiles,
            w,
            130,
            106,
            4,
            1,
            TilePacked4B::flat_dry_land(1, biome_alpine),
        );

        // Dual elevated bridges spanning the flood basin (`deck_elevation = 1`, `water_elevation = 0`)
        let bridges = vec![
            MapBridgeSpec {
                bridge_id: 0,
                x0: 58,
                y0: 86,
                w: 4,
                h: 20,
                deck_elevation: 1,
                water_elevation: 0,
                axis: BridgeAxis::NorthSouth,
                intact: true,
                water_navigable_under: false,
                span_entity_id: 9_100,
            },
            MapBridgeSpec {
                bridge_id: 1,
                x0: 130,
                y0: 86,
                w: 4,
                h: 20,
                deck_elevation: 1,
                water_elevation: 0,
                axis: BridgeAxis::NorthSouth,
                intact: true,
                water_navigable_under: false,
                span_entity_id: 9_101,
            },
        ];
        Self::stamp_bridges_on_tiles(&mut tiles, w, &bridges);

        // Flood basin rect covering the spillway valley (`max_wave_step >= 78` from each dam!)
        let flood_basin_rects = vec![MapFloodBasinRect {
            x0: 18,
            y0: 86,
            w: 156,
            h: 20,
        }];
        Self::stamp_flood_basins_on_tiles(&mut tiles, w, &flood_basin_rects);

        let dams = vec![
            MapDamSpec {
                dam_id: 0,
                seed_x: 18,
                seed_y: 95,
                dam_entity_id: 9_200,
                state: DamBreachState {
                    dam_id: 0,
                    is_breached: 0,
                    max_wave_step: 0,
                    breached_tick: 0,
                    dam_entity_id: 9_200,
                },
            },
            MapDamSpec {
                dam_id: 1,
                seed_x: 173,
                seed_y: 96,
                dam_entity_id: 9_201,
                state: DamBreachState {
                    dam_id: 1,
                    is_breached: 0,
                    max_wave_step: 0,
                    breached_tick: 0,
                    dam_entity_id: 9_201,
                },
            },
        ];

        let resource_nodes = vec![
            // Ring 1: Home $36,000
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 15,
                tile_y: 23,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 176,
                tile_y: 23,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 15,
                tile_y: 168,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 176,
                tile_y: 168,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            // Ring 2: Natural $30,000
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 34,
                tile_y: 52,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 157,
                tile_y: 52,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 34,
                tile_y: 139,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 157,
                tile_y: 139,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            // Ring 3: Contested Rich $45,000 inside the central spillway valley (4-quadrant symmetric)
            MapResourceNode {
                kind: MapResourceNodeKind::ContestedRichSupply,
                tile_x: 44,
                tile_y: 90,
                credits_pool: CONTESTED_RICH_SUPPLY_CREDITS,
                is_rich: true,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::ContestedRichSupply,
                tile_x: 147,
                tile_y: 90,
                credits_pool: CONTESTED_RICH_SUPPLY_CREDITS,
                is_rich: true,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::ContestedRichSupply,
                tile_x: 44,
                tile_y: 101,
                credits_pool: CONTESTED_RICH_SUPPLY_CREDITS,
                is_rich: true,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::ContestedRichSupply,
                tile_x: 147,
                tile_y: 101,
                credits_pool: CONTESTED_RICH_SUPPLY_CREDITS,
                is_rich: true,
            },
            // Tech Oil Derricks on upper/lower ridge flanks
            MapResourceNode {
                kind: MapResourceNodeKind::TechOilDerrick,
                tile_x: 8,
                tile_y: 80,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::TechOilDerrick,
                tile_x: 182,
                tile_y: 80,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::TechOilDerrick,
                tile_x: 8,
                tile_y: 110,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::TechOilDerrick,
                tile_x: 182,
                tile_y: 110,
                credits_pool: 0,
                is_rich: false,
            },
            // Neutral Garrisons overlooking bridgeheads
            MapResourceNode {
                kind: MapResourceNodeKind::NeutralGarrison,
                tile_x: 64,
                tile_y: 79,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NeutralGarrison,
                tile_x: 126,
                tile_y: 79,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NeutralGarrison,
                tile_x: 64,
                tile_y: 111,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NeutralGarrison,
                tile_x: 126,
                tile_y: 111,
                credits_pool: 0,
                is_rich: false,
            },
        ];
        Self::stamp_resource_markers(&mut tiles, w, &resource_nodes);

        let spawn_presets = vec![
            MapSpawnPreset {
                preset_id: String::from("1v1"),
                team_count: 2,
                players_per_team: 1,
                spawns: vec![
                    MapSpawnSlot {
                        slot_index: 0,
                        team_id: 0,
                        hq_tile_x: 22,
                        hq_tile_y: 22,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: 9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 1,
                        team_id: 1,
                        hq_tile_x: 166,
                        hq_tile_y: 166,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: -9_000,
                    },
                ],
            },
            MapSpawnPreset {
                preset_id: String::from("2v2"),
                team_count: 2,
                players_per_team: 2,
                spawns: vec![
                    MapSpawnSlot {
                        slot_index: 0,
                        team_id: 0,
                        hq_tile_x: 22,
                        hq_tile_y: 22,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: 9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 1,
                        team_id: 0,
                        hq_tile_x: 166,
                        hq_tile_y: 22,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: 9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 2,
                        team_id: 1,
                        hq_tile_x: 22,
                        hq_tile_y: 166,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: -9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 3,
                        team_id: 1,
                        hq_tile_x: 166,
                        hq_tile_y: 166,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: -9_000,
                    },
                ],
            },
        ];

        let mut map = OfficialMapData {
            schema_version: OFFICIAL_MAP_SCHEMA_VERSION,
            map_id: String::from(OfficialMapId::HighlandHydroDam.slug()),
            display_name: String::from(OfficialMapId::HighlandHydroDam.display_name()),
            width: w,
            height: h,
            biome_id: biome_alpine,
            has_navigable_water: false,
            tiles,
            bridges,
            dams,
            flood_basin_rects,
            resource_nodes,
            spawn_presets,
            canonical_hash_bytes: [0_u8; 32],
            canonical_hash_sha256: String::new(),
        };
        map.recompute_canonical_hash();
        map
    }

    /// 4. `official_archipelago_strait` ("Coastal Strait", `256x256`, `2v2` & `4v4`, full land/air/sea combined theater)
    fn build_archipelago_strait() -> OfficialMapData {
        let w: u16 = 256;
        let h: u16 = 256;
        let biome_grass: u8 = 0;
        let biome_beach: u8 = 4;
        let mut tiles =
            vec![TilePacked4B::flat_dry_land(1, biome_grass); (w as u32 * h as u32) as usize];

        // Central Deep Navigable Strait (`y = 104..152`, 48 tiles wide across full width `0..256`)
        Self::fill_rect(
            &mut tiles,
            w,
            0,
            104,
            w,
            48,
            TilePacked4B::deep_naval_water(0, biome_beach),
        );

        // Coastal Amphibious Beaches + Ramps along North (`y = 101..104`) & South (`y = 152..155`) mainland edges
        for bx in [24_u16, 118, 212] {
            let bw = 20_u16;
            Self::fill_rect(
                &mut tiles,
                w,
                bx,
                103,
                bw,
                1,
                TilePacked4B::shallow_amphib_water(0, biome_beach),
            );
            Self::fill_rect(
                &mut tiles,
                w,
                bx,
                102,
                bw,
                1,
                TilePacked4B::flat_dry_land(0, biome_beach),
            );
            Self::stamp_ramp_line_h(
                &mut tiles,
                w,
                bx + 2,
                101,
                bw - 4,
                0,
                CardinalDir::North,
                biome_beach,
            );

            Self::fill_rect(
                &mut tiles,
                w,
                bx,
                152,
                bw,
                1,
                TilePacked4B::shallow_amphib_water(0, biome_beach),
            );
            Self::fill_rect(
                &mut tiles,
                w,
                bx,
                153,
                bw,
                1,
                TilePacked4B::flat_dry_land(0, biome_beach),
            );
            Self::stamp_ramp_line_h(
                &mut tiles,
                w,
                bx + 2,
                154,
                bw - 4,
                0,
                CardinalDir::South,
                biome_beach,
            );
        }

        // West Island (`x = 42..74, y = 116..140`) & East Island (`x = 182..214, y = 116..140`)
        // Exact X mirror: 256 - 74 = 182!
        for ix in [42_u16, 182_u16] {
            // Shallow amphibious perimeter ring at elev 0
            Self::fill_rect(
                &mut tiles,
                w,
                ix,
                116,
                32,
                24,
                TilePacked4B::shallow_amphib_water(0, biome_beach),
            );
            // Dry beach landing skirt at elev 0
            Self::fill_rect(
                &mut tiles,
                w,
                ix + 2,
                117,
                28,
                22,
                TilePacked4B::flat_dry_land(0, biome_beach),
            );
            // Elevated island core at elev 1
            Self::fill_rect(
                &mut tiles,
                w,
                ix + 5,
                119,
                22,
                18,
                TilePacked4B::flat_dry_land(1, biome_grass),
            );
            // Ramps on West & East shores of each island so amphibious units climb onto elev 1
            Self::stamp_ramp_line_v(
                &mut tiles,
                w,
                ix + 4,
                124,
                8,
                0,
                CardinalDir::East,
                biome_beach,
            );
            Self::stamp_ramp_line_v(
                &mut tiles,
                w,
                ix + 27,
                124,
                8,
                0,
                CardinalDir::West,
                biome_beach,
            );
        }

        // High-ground coastal bluffs (`elevation = 2`) on North/South mainland flanks
        for (hx, hy) in [(116_u16, 60_u16), (116, 182)] {
            Self::fill_rect(
                &mut tiles,
                w,
                hx,
                hy,
                24,
                14,
                TilePacked4B::impassable_cliff(2, biome_grass),
            );
            Self::fill_rect(
                &mut tiles,
                w,
                hx + 1,
                hy + 1,
                22,
                12,
                TilePacked4B::flat_dry_land(2, biome_grass),
            );
        }
        Self::stamp_ramp_line_h(
            &mut tiles,
            w,
            122,
            60,
            12,
            1,
            CardinalDir::South,
            biome_grass,
        );
        Self::stamp_ramp_line_h(
            &mut tiles,
            w,
            122,
            195,
            12,
            1,
            CardinalDir::North,
            biome_grass,
        );

        // 4 Dual-Layer Repairable Bridges (`bridge_id = 0..=3`) connecting mainland to West & East Islands
        // Channel North = `y = 104..119` (`h = 15`), Channel South = `y = 137..152` (`h = 15`)
        // Bridge decks span `x = 56..60` (West Island) and `x = 196..200` (East Island; 256 - 60 = 196!)
        let bridges = vec![
            MapBridgeSpec {
                bridge_id: 0,
                x0: 56,
                y0: 104,
                w: 4,
                h: 15,
                deck_elevation: 1,
                water_elevation: 0,
                axis: BridgeAxis::NorthSouth,
                intact: true,
                water_navigable_under: true,
                span_entity_id: 9_300,
            },
            MapBridgeSpec {
                bridge_id: 1,
                x0: 56,
                y0: 137,
                w: 4,
                h: 15,
                deck_elevation: 1,
                water_elevation: 0,
                axis: BridgeAxis::NorthSouth,
                intact: true,
                water_navigable_under: true,
                span_entity_id: 9_301,
            },
            MapBridgeSpec {
                bridge_id: 2,
                x0: 196,
                y0: 104,
                w: 4,
                h: 15,
                deck_elevation: 1,
                water_elevation: 0,
                axis: BridgeAxis::NorthSouth,
                intact: true,
                water_navigable_under: true,
                span_entity_id: 9_302,
            },
            MapBridgeSpec {
                bridge_id: 3,
                x0: 196,
                y0: 137,
                w: 4,
                h: 15,
                deck_elevation: 1,
                water_elevation: 0,
                axis: BridgeAxis::NorthSouth,
                intact: true,
                water_navigable_under: true,
                span_entity_id: 9_303,
            },
        ];
        Self::stamp_bridges_on_tiles(&mut tiles, w, &bridges);

        // Symmetric 3-Ring Supply Nodes for 8 spawns (`x = 26, 86, 166, 226` on North y=26 & South y=226)
        let resource_nodes = vec![
            // Ring 1: 8 Home Supply Nodes ($36,000 each, 7 tiles from each HQ outer edge)
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 19,
                tile_y: 27,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 96,
                tile_y: 27,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 159,
                tile_y: 27,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 236,
                tile_y: 27,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 19,
                tile_y: 228,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 96,
                tile_y: 228,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 159,
                tile_y: 228,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::HomeSupply,
                tile_x: 236,
                tile_y: 228,
                credits_pool: HOME_SUPPLY_CREDITS,
                is_rich: false,
            },
            // Ring 2: 8 Natural Supply Nodes ($30,000 each, forward toward coast)
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 27,
                tile_y: 62,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 87,
                tile_y: 62,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 168,
                tile_y: 62,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 228,
                tile_y: 62,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 27,
                tile_y: 193,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 87,
                tile_y: 193,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 168,
                tile_y: 193,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NaturalSupply,
                tile_x: 228,
                tile_y: 193,
                credits_pool: NATURAL_SUPPLY_CREDITS,
                is_rich: false,
            },
            // Ring 3: Contested Rich Supply Nodes ($45,000 each) on West & East Islands
            MapResourceNode {
                kind: MapResourceNodeKind::ContestedRichSupply,
                tile_x: 57,
                tile_y: 127,
                credits_pool: CONTESTED_RICH_SUPPLY_CREDITS,
                is_rich: true,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::ContestedRichSupply,
                tile_x: 58,
                tile_y: 128,
                credits_pool: CONTESTED_RICH_SUPPLY_CREDITS,
                is_rich: true,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::ContestedRichSupply,
                tile_x: 197,
                tile_y: 127,
                credits_pool: CONTESTED_RICH_SUPPLY_CREDITS,
                is_rich: true,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::ContestedRichSupply,
                tile_x: 198,
                tile_y: 128,
                credits_pool: CONTESTED_RICH_SUPPLY_CREDITS,
                is_rich: true,
            },
            // Tech Oil Derricks (2x2 on mainland coast & island flanks)
            MapResourceNode {
                kind: MapResourceNodeKind::TechOilDerrick,
                tile_x: 56,
                tile_y: 88,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::TechOilDerrick,
                tile_x: 198,
                tile_y: 88,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::TechOilDerrick,
                tile_x: 56,
                tile_y: 166,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::TechOilDerrick,
                tile_x: 198,
                tile_y: 166,
                credits_pool: 0,
                is_rich: false,
            },
            // Neutral Garrisons guarding island bridges
            MapResourceNode {
                kind: MapResourceNodeKind::NeutralGarrison,
                tile_x: 51,
                tile_y: 126,
                credits_pool: 0,
                is_rich: false,
            },
            MapResourceNode {
                kind: MapResourceNodeKind::NeutralGarrison,
                tile_x: 203,
                tile_y: 126,
                credits_pool: 0,
                is_rich: false,
            },
        ];
        Self::stamp_resource_markers(&mut tiles, w, &resource_nodes);

        let spawn_presets = vec![
            MapSpawnPreset {
                preset_id: String::from("2v2"),
                team_count: 2,
                players_per_team: 2,
                spawns: vec![
                    MapSpawnSlot {
                        slot_index: 0,
                        team_id: 0,
                        hq_tile_x: 26,
                        hq_tile_y: 26,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: 9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 1,
                        team_id: 0,
                        hq_tile_x: 226,
                        hq_tile_y: 26,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: 9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 2,
                        team_id: 1,
                        hq_tile_x: 26,
                        hq_tile_y: 226,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: -9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 3,
                        team_id: 1,
                        hq_tile_x: 226,
                        hq_tile_y: 226,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: -9_000,
                    },
                ],
            },
            MapSpawnPreset {
                preset_id: String::from("4v4"),
                team_count: 2,
                players_per_team: 4,
                spawns: vec![
                    MapSpawnSlot {
                        slot_index: 0,
                        team_id: 0,
                        hq_tile_x: 26,
                        hq_tile_y: 26,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: 9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 1,
                        team_id: 0,
                        hq_tile_x: 86,
                        hq_tile_y: 26,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: 9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 2,
                        team_id: 0,
                        hq_tile_x: 166,
                        hq_tile_y: 26,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: 9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 3,
                        team_id: 0,
                        hq_tile_x: 226,
                        hq_tile_y: 26,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: 9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 4,
                        team_id: 1,
                        hq_tile_x: 26,
                        hq_tile_y: 226,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: -9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 5,
                        team_id: 1,
                        hq_tile_x: 86,
                        hq_tile_y: 226,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: -9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 6,
                        team_id: 1,
                        hq_tile_x: 166,
                        hq_tile_y: 226,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: -9_000,
                    },
                    MapSpawnSlot {
                        slot_index: 7,
                        team_id: 1,
                        hq_tile_x: 226,
                        hq_tile_y: 226,
                        starting_credits: DEFAULT_MAP_STARTING_CREDITS,
                        facing_cdeg: -9_000,
                    },
                ],
            },
        ];

        let mut map = OfficialMapData {
            schema_version: OFFICIAL_MAP_SCHEMA_VERSION,
            map_id: String::from(OfficialMapId::ArchipelagoStrait.slug()),
            display_name: String::from(OfficialMapId::ArchipelagoStrait.display_name()),
            width: w,
            height: h,
            biome_id: biome_grass,
            has_navigable_water: true,
            tiles,
            bridges,
            dams: Vec::new(),
            flood_basin_rects: Vec::new(),
            resource_nodes,
            spawn_presets,
            canonical_hash_bytes: [0_u8; 32],
            canonical_hash_sha256: String::new(),
        };
        map.recompute_canonical_hash();
        map
    }
}
