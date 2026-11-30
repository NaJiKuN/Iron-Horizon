use core::ops::{Add, Neg, Sub};

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Fixed64 {
    pub raw: i64,
}
const _: () = assert!(core::mem::size_of::<Fixed64>() == 8);

impl Fixed64 {
    pub const ZERO: Self = Self { raw: 0 };
    pub const ONE: Self = Self { raw: 1_i64 << 32 };
    pub const HALF: Self = Self { raw: 1_i64 << 31 };
    pub const NEG_ONE: Self = Self {
        raw: -(1_i64 << 32),
    };
    pub const MIN: Self = Self { raw: i64::MIN };
    pub const MAX: Self = Self { raw: i64::MAX };
    pub const TILE_SIZE_M: Self = Self::from_meters(3);

    pub const fn from_raw(raw: i64) -> Self {
        Self { raw }
    }

    pub const fn to_raw(self) -> i64 {
        self.raw
    }

    pub const fn from_meters(m: i32) -> Self {
        Self {
            raw: (m as i64) << 32,
        }
    }

    pub const fn from_cm(cm: i32) -> Self {
        Self {
            raw: ((cm as i64) << 32) / 100,
        }
    }

    pub const fn from_bps(bps: i32) -> Self {
        Self {
            raw: ((bps as i64) << 32) / 10_000,
        }
    }

    pub const fn to_cm_trunc(self) -> i64 {
        let prod = (self.raw as i128) * 100;
        (prod / (1_i128 << 32)) as i64
    }

    pub const fn saturating_add(self, rhs: Self) -> Self {
        Self {
            raw: self.raw.saturating_add(rhs.raw),
        }
    }

    pub const fn saturating_sub(self, rhs: Self) -> Self {
        Self {
            raw: self.raw.saturating_sub(rhs.raw),
        }
    }

    pub const fn saturating_neg(self) -> Self {
        Self {
            raw: self.raw.saturating_neg(),
        }
    }

    pub const fn saturating_abs(self) -> Self {
        Self {
            raw: self.raw.saturating_abs(),
        }
    }

    pub const fn clamp_bounds(self, min_val: Self, max_val: Self) -> Self {
        if self.raw < min_val.raw {
            min_val
        } else if self.raw > max_val.raw {
            max_val
        } else {
            self
        }
    }

    pub const fn mul(self, rhs: Self) -> Self {
        let neg = (self.raw < 0) ^ (rhs.raw < 0);
        let ua = self.raw.unsigned_abs() as u128;
        let ub = rhs.raw.unsigned_abs() as u128;
        let prod = (ua * ub) >> 32;
        if neg {
            if prod >= 0x8000_0000_0000_0000_u128 {
                Self { raw: i64::MIN }
            } else {
                Self {
                    raw: (0_u64.wrapping_sub(prod as u64)) as i64,
                }
            }
        } else if prod > (i64::MAX as u128) {
            Self { raw: i64::MAX }
        } else {
            Self { raw: prod as i64 }
        }
    }

    pub const fn div(self, rhs: Self) -> Self {
        if rhs.raw == 0 {
            if self.raw == 0 {
                return Self::ZERO;
            }
            return Self {
                raw: if self.raw < 0 { i64::MIN } else { i64::MAX },
            };
        }
        let neg = (self.raw < 0) ^ (rhs.raw < 0);
        let ua = self.raw.unsigned_abs() as u128;
        let ub = rhs.raw.unsigned_abs() as u128;
        let q128 = (ua << 32) / ub;
        if neg {
            if q128 >= 0x8000_0000_0000_0000_u128 {
                Self { raw: i64::MIN }
            } else {
                Self {
                    raw: (0_u64.wrapping_sub(q128 as u64)) as i64,
                }
            }
        } else if q128 > (i64::MAX as u128) {
            Self { raw: i64::MAX }
        } else {
            Self { raw: q128 as i64 }
        }
    }

    /// Portable 64-bit limb reference multiplication (`0` `u128`/`i128` operations)
    /// used to prove bit-identity against `Fixed64::mul`.
    pub const fn mul_portable_limbs(self, rhs: Self) -> Self {
        let neg = (self.raw < 0) ^ (rhs.raw < 0);
        let ua: u64 = self.raw.unsigned_abs();
        let ub: u64 = rhs.raw.unsigned_abs();

        let a_lo: u64 = ua & 0xFFFF_FFFF;
        let a_hi: u64 = ua >> 32;
        let b_lo: u64 = ub & 0xFFFF_FFFF;
        let b_hi: u64 = ub >> 32;

        let p0: u64 = a_lo * b_lo;
        let p1: u64 = a_lo * b_hi;
        let p2: u64 = a_hi * b_lo;
        let p3: u64 = a_hi * b_hi;

        let mid: u64 = (p0 >> 32) + (p1 & 0xFFFF_FFFF) + (p2 & 0xFFFF_FFFF);
        let lo64: u64 = (p0 & 0xFFFF_FFFF) | (mid << 32);
        let hi64: u64 = p3 + (p1 >> 32) + (p2 >> 32) + (mid >> 32);

        let prod_hi: u64 = hi64 >> 32;
        let prod_lo: u64 = (hi64 << 32) | (lo64 >> 32);

        if neg {
            if prod_hi > 0 || prod_lo >= 0x8000_0000_0000_0000_u64 {
                Self { raw: i64::MIN }
            } else {
                Self {
                    raw: (0_u64.wrapping_sub(prod_lo)) as i64,
                }
            }
        } else if prod_hi > 0 || prod_lo > (i64::MAX as u64) {
            Self { raw: i64::MAX }
        } else {
            Self {
                raw: prod_lo as i64,
            }
        }
    }

    /// Portable 64-bit limb reference division (`0` `u128`/`i128` operations)
    /// used to prove bit-identity against `Fixed64::div`.
    pub const fn div_portable_limbs(self, rhs: Self) -> Self {
        if rhs.raw == 0 {
            if self.raw == 0 {
                return Self::ZERO;
            }
            return Self {
                raw: if self.raw < 0 { i64::MIN } else { i64::MAX },
            };
        }
        let neg = (self.raw < 0) ^ (rhs.raw < 0);
        let ua: u64 = self.raw.unsigned_abs();
        let ub: u64 = rhs.raw.unsigned_abs();

        let num_hi: u64 = ua >> 32;
        let mut num_lo: u64 = ua << 32;

        if num_hi >= ub {
            return Self {
                raw: if neg { i64::MIN } else { i64::MAX },
            };
        }

        let mut rem: u64 = num_hi;
        let mut q64: u64 = 0;
        let mut bit_idx: u32 = 0;
        while bit_idx < 64 {
            let carry = (rem >> 63) != 0;
            let rem_shifted = (rem << 1) | (num_lo >> 63);
            num_lo <<= 1;
            q64 <<= 1;
            if carry || rem_shifted >= ub {
                rem = rem_shifted.wrapping_sub(ub);
                q64 |= 1;
            } else {
                rem = rem_shifted;
            }
            bit_idx += 1;
        }

        if neg {
            if q64 >= 0x8000_0000_0000_0000_u64 {
                Self { raw: i64::MIN }
            } else {
                Self {
                    raw: (0_u64.wrapping_sub(q64)) as i64,
                }
            }
        } else if q64 > (i64::MAX as u64) {
            Self { raw: i64::MAX }
        } else {
            Self { raw: q64 as i64 }
        }
    }

    pub const fn sqrt(self) -> Self {
        if self.raw <= 0 {
            return Self::ZERO;
        }
        let ux = self.raw as u64;
        let mut hi = ux >> 32;
        let mut lo = ux << 32;
        let mut iters: u32 = 64;
        if hi == 0 {
            hi = lo;
            lo = 0;
            iters = 32;
        }
        let skip_pairs: u32 = hi.leading_zeros() / 2;
        if skip_pairs > 0 {
            let shift: u32 = skip_pairs * 2;
            hi = (hi << shift) | (lo >> (64 - shift));
            lo <<= shift;
            iters -= skip_pairs;
        }
        let mut rem: u64 = 0;
        let mut root: u64 = 0;
        let mut i: u32 = 0;
        while i < iters {
            rem = (rem << 2) | (hi >> 62);
            hi = (hi << 2) | (lo >> 62);
            lo <<= 2;
            let cand = (root << 2) | 1;
            root <<= 1;
            if rem >= cand {
                rem -= cand;
                root |= 1;
            }
            i += 1;
        }
        Self { raw: root as i64 }
    }
}

impl Add for Fixed64 {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        self.saturating_add(rhs)
    }
}

impl Sub for Fixed64 {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        self.saturating_sub(rhs)
    }
}

impl Neg for Fixed64 {
    type Output = Self;

    fn neg(self) -> Self::Output {
        self.saturating_neg()
    }
}
