use alloc::string::String;
use alloc::vec::Vec;

use crate::pathfinding::tile_packed::{BridgeAxis, TilePacked4B};

const SHA256_INITIAL_H: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";
const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Pure-integer `#![no_std]` + `#![forbid(unsafe_code)]` FIPS 180-4 SHA-256 hasher.
#[derive(Clone, Debug)]
pub struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    block_len: u32,
    total_bits: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    pub const fn new() -> Self {
        Self {
            state: SHA256_INITIAL_H,
            block: [0_u8; 64],
            block_len: 0,
            total_bits: 0,
        }
    }

    pub fn update(&mut self, data: &[u8]) {
        let data_len = data.len() as u32;
        let mut offset: u32 = 0;

        self.total_bits = self.total_bits.wrapping_add((data_len as u64) * 8);

        if self.block_len > 0 {
            let need = 64 - self.block_len;
            let take = if data_len < need { data_len } else { need };
            let dst_start = self.block_len;
            let dst_end = dst_start + take;
            self.block[dst_start as usize..dst_end as usize]
                .copy_from_slice(&data[0..take as usize]);
            self.block_len = dst_end;
            offset += take;

            if self.block_len == 64 {
                let full_block = self.block;
                self.compress_block(&full_block);
                self.block_len = 0;
            }
        }

        while offset + 64 <= data_len {
            let mut full_block = [0_u8; 64];
            full_block.copy_from_slice(&data[offset as usize..(offset + 64) as usize]);
            self.compress_block(&full_block);
            offset += 64;
        }

        if offset < data_len {
            let rem = data_len - offset;
            self.block[0..rem as usize].copy_from_slice(&data[offset as usize..data_len as usize]);
            self.block_len = rem;
        }
    }

    pub fn write_u8(&mut self, v: u8) {
        self.update(&[v]);
    }

    pub fn write_bool(&mut self, v: bool) {
        self.write_u8(u8::from(v));
    }

    pub fn write_u16_le(&mut self, v: u16) {
        self.update(&v.to_le_bytes());
    }

    pub fn write_i16_le(&mut self, v: i16) {
        self.update(&v.to_le_bytes());
    }

    pub fn write_u32_le(&mut self, v: u32) {
        self.update(&v.to_le_bytes());
    }

    pub fn write_i32_le(&mut self, v: i32) {
        self.update(&v.to_le_bytes());
    }

    pub fn write_u64_le(&mut self, v: u64) {
        self.update(&v.to_le_bytes());
    }

    pub fn write_str_len_prefixed(&mut self, s: &str) {
        let bytes = s.as_bytes();
        self.write_u32_le(bytes.len() as u32);
        self.update(bytes);
    }

    pub fn finalize(mut self) -> [u8; 32] {
        let total_bits = self.total_bits;

        self.block[self.block_len as usize] = 0x80;
        self.block_len += 1;

        if self.block_len > 56 {
            let mut z = self.block_len;
            while z < 64 {
                self.block[z as usize] = 0;
                z += 1;
            }
            let full = self.block;
            self.compress_block(&full);
            self.block = [0_u8; 64];
            self.block_len = 0;
        } else {
            let mut z = self.block_len;
            while z < 56 {
                self.block[z as usize] = 0;
                z += 1;
            }
        }

        self.block[56..64].copy_from_slice(&total_bits.to_be_bytes());
        let final_block = self.block;
        self.compress_block(&final_block);

        let mut out = [0_u8; 32];
        let mut i: u32 = 0;
        while i < 8 {
            let word = self.state[i as usize].to_be_bytes();
            let base = i * 4;
            out[base as usize..(base + 4) as usize].copy_from_slice(&word);
            i += 1;
        }
        out
    }

    fn compress_block(&mut self, block: &[u8; 64]) {
        let mut w = [0_u32; 64];
        let mut i: u32 = 0;
        while i < 16 {
            let b = i * 4;
            w[i as usize] = u32::from_be_bytes([
                block[b as usize],
                block[(b + 1) as usize],
                block[(b + 2) as usize],
                block[(b + 3) as usize],
            ]);
            i += 1;
        }

        while i < 64 {
            let w15 = w[(i - 15) as usize];
            let w2 = w[(i - 2) as usize];
            let s0 = w15.rotate_right(7) ^ w15.rotate_right(18) ^ (w15 >> 3);
            let s1 = w2.rotate_right(17) ^ w2.rotate_right(19) ^ (w2 >> 10);
            w[i as usize] = w[(i - 16) as usize]
                .wrapping_add(s0)
                .wrapping_add(w[(i - 7) as usize])
                .wrapping_add(s1);
            i += 1;
        }

        let mut a = self.state[0];
        let mut b = self.state[1];
        let mut c = self.state[2];
        let mut d = self.state[3];
        let mut e = self.state[4];
        let mut f = self.state[5];
        let mut g = self.state[6];
        let mut h = self.state[7];

        let mut t: u32 = 0;
        while t < 64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[t as usize])
                .wrapping_add(w[t as usize]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
            t += 1;
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize()
}

pub fn sha256_hex_lowercase(digest: &[u8; 32]) -> String {
    let mut out = String::new();
    let mut i: u32 = 0;
    while i < 32 {
        let byte = digest[i as usize];
        out.push(HEX_LOWER[(byte >> 4) as usize] as char);
        out.push(HEX_LOWER[(byte & 0x0F) as usize] as char);
        i += 1;
    }
    out
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Base64DecodeError {
    InvalidLength,
    InvalidCharacter { byte_offset: u32, byte: u8 },
    InvalidPadding,
}

pub fn base64_encode(input: &[u8]) -> String {
    let len = input.len() as u32;
    let mut out = String::new();
    let mut i: u32 = 0;
    while i + 3 <= len {
        let b0 = input[i as usize] as u32;
        let b1 = input[(i + 1) as usize] as u32;
        let b2 = input[(i + 2) as usize] as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(BASE64_ALPHABET[((triple >> 18) & 0x3F) as usize] as char);
        out.push(BASE64_ALPHABET[((triple >> 12) & 0x3F) as usize] as char);
        out.push(BASE64_ALPHABET[((triple >> 6) & 0x3F) as usize] as char);
        out.push(BASE64_ALPHABET[(triple & 0x3F) as usize] as char);
        i += 3;
    }

    let rem = len - i;
    if rem == 1 {
        let b0 = input[i as usize] as u32;
        let triple = b0 << 16;
        out.push(BASE64_ALPHABET[((triple >> 18) & 0x3F) as usize] as char);
        out.push(BASE64_ALPHABET[((triple >> 12) & 0x3F) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let b0 = input[i as usize] as u32;
        let b1 = input[(i + 1) as usize] as u32;
        let triple = (b0 << 16) | (b1 << 8);
        out.push(BASE64_ALPHABET[((triple >> 18) & 0x3F) as usize] as char);
        out.push(BASE64_ALPHABET[((triple >> 12) & 0x3F) as usize] as char);
        out.push(BASE64_ALPHABET[((triple >> 6) & 0x3F) as usize] as char);
        out.push('=');
    }
    out
}

const fn decode_base64_sextet(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

pub fn base64_decode(input: &str) -> Result<Vec<u8>, Base64DecodeError> {
    let bytes = input.as_bytes();
    let len = bytes.len() as u32;
    if len == 0 {
        return Ok(Vec::new());
    }
    if !len.is_multiple_of(4) {
        return Err(Base64DecodeError::InvalidLength);
    }

    let mut out = Vec::new();
    let mut i: u32 = 0;
    while i < len {
        let c0 = bytes[i as usize];
        let c1 = bytes[(i + 1) as usize];
        let c2 = bytes[(i + 2) as usize];
        let c3 = bytes[(i + 3) as usize];
        let is_last_block = i + 4 == len;

        let v0 = decode_base64_sextet(c0).ok_or(Base64DecodeError::InvalidCharacter {
            byte_offset: i,
            byte: c0,
        })?;
        let v1 = decode_base64_sextet(c1).ok_or(Base64DecodeError::InvalidCharacter {
            byte_offset: i + 1,
            byte: c1,
        })?;

        if c2 == b'=' {
            if !is_last_block || c3 != b'=' {
                return Err(Base64DecodeError::InvalidPadding);
            }
            // Enforce canonical zero unused low bits in trailing sextet
            if (v1 & 0x0F) != 0 {
                return Err(Base64DecodeError::InvalidPadding);
            }
            out.push((v0 << 2) | (v1 >> 4));
        } else if c3 == b'=' {
            if !is_last_block {
                return Err(Base64DecodeError::InvalidPadding);
            }
            let v2 = decode_base64_sextet(c2).ok_or(Base64DecodeError::InvalidCharacter {
                byte_offset: i + 2,
                byte: c2,
            })?;
            if (v2 & 0x03) != 0 {
                return Err(Base64DecodeError::InvalidPadding);
            }
            out.push((v0 << 2) | (v1 >> 4));
            out.push((v1 << 4) | (v2 >> 2));
        } else {
            let v2 = decode_base64_sextet(c2).ok_or(Base64DecodeError::InvalidCharacter {
                byte_offset: i + 2,
                byte: c2,
            })?;
            let v3 = decode_base64_sextet(c3).ok_or(Base64DecodeError::InvalidCharacter {
                byte_offset: i + 3,
                byte: c3,
            })?;
            out.push((v0 << 2) | (v1 >> 4));
            out.push((v1 << 4) | (v2 >> 2));
            out.push((v2 << 6) | v3);
        }

        i += 4;
    }
    Ok(out)
}

/// Deterministic `#![no_std]` SHA-256 canonical map integrity hasher.
#[derive(Clone, Debug)]
pub struct CanonicalMapHasher {
    sha: Sha256,
}

impl Default for CanonicalMapHasher {
    fn default() -> Self {
        Self::new()
    }
}

impl CanonicalMapHasher {
    pub const DOMAIN_TAG: &'static [u8] = b"IRON_HORIZON_CANONICAL_MAP_V1";

    pub fn new() -> Self {
        let mut sha = Sha256::new();
        sha.update(Self::DOMAIN_TAG);
        Self { sha }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn hash_header(
        &mut self,
        schema_version: u32,
        map_id: &str,
        display_name: &str,
        width: u16,
        height: u16,
        biome_id: u8,
        has_navigable_water: bool,
    ) {
        self.sha.write_u8(0x01);
        self.sha.write_u32_le(schema_version);
        self.sha.write_str_len_prefixed(map_id);
        self.sha.write_str_len_prefixed(display_name);
        self.sha.write_u16_le(width);
        self.sha.write_u16_le(height);
        self.sha.write_u8(biome_id);
        self.sha.write_bool(has_navigable_water);
    }

    pub fn hash_tiles(&mut self, tiles: &[TilePacked4B]) {
        self.sha.write_u8(0x02);
        let len = tiles.len() as u32;
        self.sha.write_u32_le(len);
        let mut i: u32 = 0;
        while i < len {
            self.sha.update(&tiles[i as usize].to_le_bytes());
            i += 1;
        }
    }

    pub fn begin_bridges(&mut self, count: u32) {
        self.sha.write_u8(0x03);
        self.sha.write_u32_le(count);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn hash_bridge_span(
        &mut self,
        bridge_id: u8,
        x0: u16,
        y0: u16,
        w: u16,
        h: u16,
        deck_elevation: u8,
        water_elevation: u8,
        axis: BridgeAxis,
        intact: bool,
        water_navigable_under: bool,
        span_entity_id: u32,
    ) {
        self.sha.write_u8(bridge_id);
        self.sha.write_u16_le(x0);
        self.sha.write_u16_le(y0);
        self.sha.write_u16_le(w);
        self.sha.write_u16_le(h);
        self.sha.write_u8(deck_elevation);
        self.sha.write_u8(water_elevation);
        self.sha.write_u8(axis as u8);
        self.sha.write_bool(intact);
        self.sha.write_bool(water_navigable_under);
        self.sha.write_u32_le(span_entity_id);
    }

    pub fn begin_dams(&mut self, count: u32) {
        self.sha.write_u8(0x04);
        self.sha.write_u32_le(count);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn hash_dam_state(
        &mut self,
        dam_id: u8,
        seed_x: u16,
        seed_y: u16,
        is_breached: u8,
        max_wave_step: u16,
        breached_tick: u32,
        dam_entity_id: u32,
    ) {
        self.sha.write_u8(dam_id);
        self.sha.write_u16_le(seed_x);
        self.sha.write_u16_le(seed_y);
        self.sha.write_u8(is_breached);
        self.sha.write_u16_le(max_wave_step);
        self.sha.write_u32_le(breached_tick);
        self.sha.write_u32_le(dam_entity_id);
    }

    pub fn begin_flood_basin_rects(&mut self, count: u32) {
        self.sha.write_u8(0x05);
        self.sha.write_u32_le(count);
    }

    pub fn hash_flood_basin_rect(&mut self, x0: u16, y0: u16, w: u16, h: u16) {
        self.sha.write_u16_le(x0);
        self.sha.write_u16_le(y0);
        self.sha.write_u16_le(w);
        self.sha.write_u16_le(h);
    }

    pub fn begin_resource_nodes(&mut self, count: u32) {
        self.sha.write_u8(0x06);
        self.sha.write_u32_le(count);
    }

    pub fn hash_resource_node(
        &mut self,
        kind_tag: u8,
        tile_x: u16,
        tile_y: u16,
        credits_pool: i32,
        is_rich: bool,
    ) {
        self.sha.write_u8(kind_tag);
        self.sha.write_u16_le(tile_x);
        self.sha.write_u16_le(tile_y);
        self.sha.write_i32_le(credits_pool);
        self.sha.write_bool(is_rich);
    }

    pub fn begin_spawn_presets(&mut self, count: u32) {
        self.sha.write_u8(0x07);
        self.sha.write_u32_le(count);
    }

    pub fn hash_spawn_preset_header(
        &mut self,
        preset_id: &str,
        team_count: u8,
        players_per_team: u8,
        spawn_count: u32,
    ) {
        self.sha.write_str_len_prefixed(preset_id);
        self.sha.write_u8(team_count);
        self.sha.write_u8(players_per_team);
        self.sha.write_u32_le(spawn_count);
    }

    pub fn hash_spawn_slot(
        &mut self,
        slot_index: u8,
        team_id: u8,
        hq_tile_x: u16,
        hq_tile_y: u16,
        starting_credits: i32,
        facing_cdeg: i16,
    ) {
        self.sha.write_u8(slot_index);
        self.sha.write_u8(team_id);
        self.sha.write_u16_le(hq_tile_x);
        self.sha.write_u16_le(hq_tile_y);
        self.sha.write_i32_le(starting_credits);
        self.sha.write_i16_le(facing_cdeg);
    }

    pub fn finish_bytes(self) -> [u8; 32] {
        self.sha.finalize()
    }

    pub fn finish_hex(self) -> String {
        let digest = self.sha.finalize();
        sha256_hex_lowercase(&digest)
    }
}
