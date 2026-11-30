use crate::serialization::codec::{CANONICAL_XXH64_SEED, DeterministicXxh64};

pub const SUBHASH_SEED_WORLD: u64 = CANONICAL_XXH64_SEED ^ 0x0101_0000_0000_0001;
pub const SUBHASH_SEED_ENTITIES: u64 = CANONICAL_XXH64_SEED ^ 0x0202_0000_0000_0002;
pub const SUBHASH_SEED_ECONOMY: u64 = CANONICAL_XXH64_SEED ^ 0x0303_0000_0000_0003;
pub const SUBHASH_SEED_PROJECTILES: u64 = CANONICAL_XXH64_SEED ^ 0x0404_0000_0000_0004;
pub const SUBHASH_SEED_SENSORS: u64 = CANONICAL_XXH64_SEED ^ 0x0505_0000_0000_0005;
pub const SUBHASH_SEED_PRNG: u64 = CANONICAL_XXH64_SEED ^ 0x0606_0000_0000_0006;
pub const SUBHASH_SEED_TERRAIN: u64 = CANONICAL_XXH64_SEED ^ 0x0707_0000_0000_0007;

/// Normative 56-Byte 7-Section Deterministic Digest (`docs/SPEC.md` §8.2).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct SplitSubHashes {
    pub world: u64,
    pub entities: u64,
    pub economy: u64,
    pub projectiles: u64,
    pub sensors: u64,
    pub prng: u64,
    pub terrain: u64,
}
const _: () = assert!(core::mem::size_of::<SplitSubHashes>() == 56);

impl SplitSubHashes {
    /// Formats a `u64` digest as lossless `18`-byte ASCII `"0x{:016x}"` with `0` heap allocations.
    pub const fn format_hex_bytes(value: u64) -> [u8; 18] {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = [0_u8; 18];
        out[0] = b'0';
        out[1] = b'x';
        let mut nibble_idx: u32 = 0;
        while nibble_idx < 16 {
            let shift = (15 - nibble_idx) * 4;
            let nib = ((value >> shift) & 0x0F) as u32;
            out[(2 + nibble_idx) as usize] = HEX[nib as usize];
            nibble_idx += 1;
        }
        out
    }

    pub fn to_le_bytes(self) -> [u8; 56] {
        let mut out = [0_u8; 56];
        out[0..8].copy_from_slice(&self.world.to_le_bytes());
        out[8..16].copy_from_slice(&self.entities.to_le_bytes());
        out[16..24].copy_from_slice(&self.economy.to_le_bytes());
        out[24..32].copy_from_slice(&self.projectiles.to_le_bytes());
        out[32..40].copy_from_slice(&self.sensors.to_le_bytes());
        out[40..48].copy_from_slice(&self.prng.to_le_bytes());
        out[48..56].copy_from_slice(&self.terrain.to_le_bytes());
        out
    }
}

pub struct SplitSubHasher {
    pub tick: u32,
    pub entities: DeterministicXxh64,
    pub economy: DeterministicXxh64,
    pub projectiles: DeterministicXxh64,
    pub sensors: DeterministicXxh64,
    pub prng: DeterministicXxh64,
    pub terrain: DeterministicXxh64,
}

impl SplitSubHasher {
    pub const fn new(tick: u32) -> Self {
        Self {
            tick,
            entities: DeterministicXxh64::new(SUBHASH_SEED_ENTITIES),
            economy: DeterministicXxh64::new(SUBHASH_SEED_ECONOMY),
            projectiles: DeterministicXxh64::new(SUBHASH_SEED_PROJECTILES),
            sensors: DeterministicXxh64::new(SUBHASH_SEED_SENSORS),
            prng: DeterministicXxh64::new(SUBHASH_SEED_PRNG),
            terrain: DeterministicXxh64::new(SUBHASH_SEED_TERRAIN),
        }
    }

    pub fn finish(self) -> SplitSubHashes {
        let entities = self.entities.finish();
        let economy = self.economy.finish();
        let projectiles = self.projectiles.finish();
        let sensors = self.sensors.finish();
        let prng = self.prng.finish();
        let terrain = self.terrain.finish();

        let mut world_hasher = DeterministicXxh64::new(SUBHASH_SEED_WORLD);
        world_hasher.write_u32_le(self.tick);
        world_hasher.write_u64_le(entities);
        world_hasher.write_u64_le(economy);
        world_hasher.write_u64_le(projectiles);
        world_hasher.write_u64_le(sensors);
        world_hasher.write_u64_le(prng);
        world_hasher.write_u64_le(terrain);

        SplitSubHashes {
            world: world_hasher.finish(),
            entities,
            economy,
            projectiles,
            sensors,
            prng,
            terrain,
        }
    }
}
