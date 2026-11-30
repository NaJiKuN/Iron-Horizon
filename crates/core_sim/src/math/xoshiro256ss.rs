#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Xoshiro256StarStar {
    state: [u64; 4],
}
const _: () = assert!(core::mem::size_of::<Xoshiro256StarStar>() == 32);

const fn splitmix64_step(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Xoshiro256StarStar {
    pub const STATE_BYTES: u32 = 32;

    pub const fn from_seed(seed: u64) -> Self {
        let mut sm = seed;
        let s0 = splitmix64_step(&mut sm);
        let s1 = splitmix64_step(&mut sm);
        let s2 = splitmix64_step(&mut sm);
        let mut s3 = splitmix64_step(&mut sm);
        if (s0 | s1 | s2 | s3) == 0 {
            s3 = 0xD1B5_4A32_D192_ED03;
        }
        Self {
            state: [s0, s1, s2, s3],
        }
    }

    pub const fn from_state_words(words: [u64; 4]) -> Option<Self> {
        if (words[0] | words[1] | words[2] | words[3]) == 0 {
            return None;
        }
        Some(Self { state: words })
    }

    pub const fn state_words(&self) -> [u64; 4] {
        self.state
    }

    pub fn to_le_bytes(&self) -> [u8; 32] {
        let mut out = [0_u8; 32];
        out[0..8].copy_from_slice(&self.state[0].to_le_bytes());
        out[8..16].copy_from_slice(&self.state[1].to_le_bytes());
        out[16..24].copy_from_slice(&self.state[2].to_le_bytes());
        out[24..32].copy_from_slice(&self.state[3].to_le_bytes());
        out
    }

    pub fn from_le_bytes(buf: &[u8; 32]) -> Option<Self> {
        let s0 = u64::from_le_bytes([
            buf[0], buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7],
        ]);
        let s1 = u64::from_le_bytes([
            buf[8], buf[9], buf[10], buf[11], buf[12], buf[13], buf[14], buf[15],
        ]);
        let s2 = u64::from_le_bytes([
            buf[16], buf[17], buf[18], buf[19], buf[20], buf[21], buf[22], buf[23],
        ]);
        let s3 = u64::from_le_bytes([
            buf[24], buf[25], buf[26], buf[27], buf[28], buf[29], buf[30], buf[31],
        ]);
        Self::from_state_words([s0, s1, s2, s3])
    }

    pub fn next_u64(&mut self) -> u64 {
        let result = self.state[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.state[1] << 17;

        self.state[2] ^= self.state[0];
        self.state[3] ^= self.state[1];
        self.state[1] ^= self.state[2];
        self.state[0] ^= self.state[3];

        self.state[2] ^= t;
        self.state[3] = self.state[3].rotate_left(45);

        result
    }

    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    /// Unbiased Lemire integer bounded draw in `[0, bound)`. Returns `0` if `bound == 0`.
    pub fn next_bounded_u32(&mut self, bound: u32) -> u32 {
        if bound <= 1 {
            return 0;
        }
        let s = bound as u64;
        let mut x = self.next_u32() as u64;
        let mut m = x * s;
        let mut l = m as u32;
        if l < bound {
            let threshold = bound.wrapping_neg() % bound;
            while l < threshold {
                x = self.next_u32() as u64;
                m = x * s;
                l = m as u32;
            }
        }
        (m >> 32) as u32
    }

    pub fn next_range_i32(&mut self, min_inclusive: i32, max_inclusive: i32) -> i32 {
        if max_inclusive <= min_inclusive {
            return min_inclusive;
        }
        let span = ((max_inclusive as i64) - (min_inclusive as i64)) as u64;
        if span == (u32::MAX as u64) {
            return (min_inclusive as i64 + (self.next_u32() as i64)) as i32;
        }
        let offset = self.next_bounded_u32((span as u32) + 1) as i64;
        ((min_inclusive as i64) + offset) as i32
    }
}
