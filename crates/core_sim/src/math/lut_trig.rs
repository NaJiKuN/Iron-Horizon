use crate::math::fixed64::Fixed64;

pub const TRIG_LUT_LEN: u32 = 4096;
pub const FULL_CIRCLE_CDEG: i32 = 36_000;
pub const HALF_CIRCLE_CDEG: i32 = 18_000;
pub const QUARTER_CIRCLE_CDEG: i32 = 9_000;

const ONE_Q60: i128 = 1_i128 << 60;
const HALF_PI_Q60: i128 = 0x1921_FB54_442D_1847_i128;
const PI_Q60_U: u128 = 0x3243_F6A8_885A_308D_u128;
const ATAN_OCTANT_STEPS: u32 = 1024;
const CDEG_FRAC_SCALE: u32 = 65_536;

const fn build_sin_lut_4096() -> [i64; 4096] {
    let mut lut = [0_i64; 4096];
    lut[0] = 0;
    lut[1024] = 1_i64 << 32;
    lut[2048] = 0;
    lut[3072] = -(1_i64 << 32);

    let mut k: u32 = 1;
    while k <= 512 {
        let theta_q60 = (HALF_PI_Q60 * (k as i128)) / 1024;
        let theta2_q60 = (theta_q60 * theta_q60) >> 60;

        let mut sin_term = theta_q60;
        let mut sin_acc = sin_term;
        let mut n: u32 = 1;
        while n <= 9 {
            let denom = ((2 * n) * (2 * n + 1)) as i128;
            sin_term = -((sin_term * theta2_q60) >> 60) / denom;
            sin_acc += sin_term;
            n += 1;
        }

        let mut cos_term = ONE_Q60;
        let mut cos_acc = cos_term;
        let mut m: u32 = 1;
        while m <= 9 {
            let denom = ((2 * m - 1) * (2 * m)) as i128;
            cos_term = -((cos_term * theta2_q60) >> 60) / denom;
            cos_acc += cos_term;
            m += 1;
        }

        let sin_q32 = ((sin_acc + (1_i128 << 27)) >> 28) as i64;
        let cos_q32 = ((cos_acc + (1_i128 << 27)) >> 28) as i64;

        lut[k as usize] = sin_q32;
        lut[(1024 - k) as usize] = cos_q32;
        k += 1;
    }

    let mut q2: u32 = 1;
    while q2 < 1024 {
        lut[(2048 - q2) as usize] = lut[q2 as usize];
        q2 += 1;
    }

    let mut q34: u32 = 1;
    while q34 < 2048 {
        lut[(2048 + q34) as usize] = -lut[q34 as usize];
        q34 += 1;
    }

    lut
}

const fn build_atan_octant_lut() -> [u32; 1025] {
    let mut lut = [0_u32; 1025];
    lut[0] = 0;
    lut[1024] = 4500 * CDEG_FRAC_SCALE;

    let one_q60: u128 = 1_u128 << 60;
    let one_q120: u128 = 1_u128 << 120;
    let pi_q48: u128 = PI_Q60_U >> 12;
    let rad_to_cdeg_q32: u128 =
        (((18_000_u128 * (CDEG_FRAC_SCALE as u128)) << 80) + (pi_q48 / 2)) / pi_q48;

    let mut k: u32 = 1;
    while k < ATAN_OCTANT_STEPS {
        let t_q60: u128 = ((k as u128) << 60) / (ATAN_OCTANT_STEPS as u128);

        let rad1_q120: u128 = one_q120 + t_q60 * t_q60;
        let sqrt1_q60: u128 = rad1_q120.isqrt();
        let t1_q60: u128 = (t_q60 << 60) / (one_q60 + sqrt1_q60);

        let rad2_q120: u128 = one_q120 + t1_q60 * t1_q60;
        let sqrt2_q60: u128 = rad2_q120.isqrt();
        let t2_q60: i128 = ((t1_q60 << 60) / (one_q60 + sqrt2_q60)) as i128;

        let t2_sq_q60: i128 = (t2_q60 * t2_q60) >> 60;
        let mut pow: i128 = t2_q60;
        let mut sum: i128 = pow;
        let mut m: u32 = 1;
        while m <= 8 {
            pow = (pow * t2_sq_q60) >> 60;
            let denom = (2 * m + 1) as i128;
            if m.is_multiple_of(2) {
                sum += pow / denom;
            } else {
                sum -= pow / denom;
            }
            m += 1;
        }

        let atan_rad_q60: u128 = (sum * 4) as u128;
        let prod_q92: u128 = atan_rad_q60 * rad_to_cdeg_q32;
        let scaled: u128 = (prod_q92 + (1_u128 << 91)) >> 92;
        lut[k as usize] = scaled as u32;
        k += 1;
    }

    lut
}

static SIN_LUT_4096: [i64; 4096] = build_sin_lut_4096();
static ATAN_OCTANT_LUT_X65536: [u32; 1025] = build_atan_octant_lut();

/// Normalizes any centidegree angle modulo `36000` into `(-18000, +18000]`.
/// `0 cdeg = +X` (East), `+9000 cdeg = +Y` (South), `+18000 cdeg = -X` (West), `-9000 cdeg = -Y` (North).
pub const fn normalize_cdeg(angle_cdeg: i32) -> i16 {
    let mut rem = angle_cdeg % FULL_CIRCLE_CDEG;
    if rem <= -HALF_CIRCLE_CDEG {
        rem += FULL_CIRCLE_CDEG;
    } else if rem > HALF_CIRCLE_CDEG {
        rem -= FULL_CIRCLE_CDEG;
    }
    rem as i16
}

/// Shortest signed angular delta `target - current` in `(-18000, +18000]` centidegrees.
pub const fn angle_delta_cdeg(current_cdeg: i16, target_cdeg: i16) -> i16 {
    normalize_cdeg((target_cdeg as i32) - (current_cdeg as i32))
}

pub fn sin_lut_index(idx_4096: u16) -> Fixed64 {
    let masked = (idx_4096 & 0x0FFF) as u32;
    Fixed64::from_raw(SIN_LUT_4096[masked as usize])
}

pub fn cos_lut_index(idx_4096: u16) -> Fixed64 {
    let masked = (idx_4096.wrapping_add(1024) & 0x0FFF) as u32;
    Fixed64::from_raw(SIN_LUT_4096[masked as usize])
}

pub fn sin_cdeg(angle_cdeg: i32) -> Fixed64 {
    let mut cdeg_pos = angle_cdeg % FULL_CIRCLE_CDEG;
    if cdeg_pos < 0 {
        cdeg_pos += FULL_CIRCLE_CDEG;
    }
    let scaled: u64 = (cdeg_pos as u64) * (TRIG_LUT_LEN as u64);
    let idx0: u32 = (scaled / (FULL_CIRCLE_CDEG as u64)) as u32;
    let rem: i128 = (scaled % (FULL_CIRCLE_CDEG as u64)) as i128;
    let idx1: u32 = (idx0 + 1) & 0x0FFF;

    let v0 = SIN_LUT_4096[idx0 as usize] as i128;
    let v1 = SIN_LUT_4096[idx1 as usize] as i128;
    let interp = v0 + ((v1 - v0) * rem) / (FULL_CIRCLE_CDEG as i128);
    Fixed64::from_raw(interp as i64)
}

pub fn cos_cdeg(angle_cdeg: i32) -> Fixed64 {
    sin_cdeg(angle_cdeg.saturating_add(QUARTER_CIRCLE_CDEG))
}

/// Pure-integer octant-reduced `atan2(dy, dx)` returning centidegrees in `(-18000, +18000]`.
/// `atan2(0, +1) == 0` (+X East), `atan2(+1, 0) == +9000` (+Y South),
/// `atan2(0, -1) == +18000` (-X West), `atan2(-1, 0) == -9000` (-Y North).
pub fn atan2_cdeg(dy: i64, dx: i64) -> i16 {
    if dy == 0 && dx == 0 {
        return 0;
    }

    let ax: u64 = dx.unsigned_abs();
    let ay: u64 = dy.unsigned_abs();

    let octant_cdeg: i32 = if ax == ay {
        4500
    } else {
        let (mn, mx) = if ay < ax { (ay, ax) } else { (ax, ay) };
        let num: u128 = (mn as u128) * (ATAN_OCTANT_STEPS as u128);
        let mx128: u128 = mx as u128;
        let idx: u32 = (num / mx128) as u32;
        let rem: u128 = num % mx128;

        let v0: u128 = ATAN_OCTANT_LUT_X65536[idx as usize] as u128;
        let v1: u128 = ATAN_OCTANT_LUT_X65536[(idx + 1) as usize] as u128;
        let interp_x65536: u128 = v0 + ((v1 - v0) * rem + (mx128 / 2)) / mx128;
        ((interp_x65536 + ((CDEG_FRAC_SCALE as u128) / 2)) / (CDEG_FRAC_SCALE as u128)) as i32
    };

    let q1_cdeg: i32 = if ay <= ax {
        octant_cdeg
    } else {
        QUARTER_CIRCLE_CDEG - octant_cdeg
    };

    let signed_cdeg: i32 = if dx >= 0 {
        if dy >= 0 { q1_cdeg } else { -q1_cdeg }
    } else if dy >= 0 {
        HALF_CIRCLE_CDEG - q1_cdeg
    } else {
        let raw = -(HALF_CIRCLE_CDEG - q1_cdeg);
        if raw <= -HALF_CIRCLE_CDEG {
            -HALF_CIRCLE_CDEG + 1
        } else {
            raw
        }
    };

    normalize_cdeg(signed_cdeg)
}

pub fn atan2_cm(dy_cm: i32, dx_cm: i32) -> i16 {
    atan2_cdeg(dy_cm as i64, dx_cm as i64)
}

pub fn atan2_fixed64(dy: Fixed64, dx: Fixed64) -> i16 {
    atan2_cdeg(dy.raw, dx.raw)
}
