//! Decibels and powers, and how a figure is held against a threshold.
//!
//! The score must come out the same on every machine, so that an evaluation
//! stored on one can be recomputed on another and agree. The platform's
//! `log10`, `ln`, `exp`, `powf` and `powi` do not: their last digit differs
//! between C libraries and with what the optimiser makes of them. So [`lin`]
//! and [`db`] are written here from addition, subtraction, multiplication and
//! division, whose results IEEE 754 defines exactly, and from comparisons and
//! `floor`, which are exact. Rust never fuses a multiplication and an addition
//! by itself, so a fixed sequence of these gives the same bits everywhere.
//! `clippy.toml` in this crate refuses the platform's functions, because a
//! test written on one machine cannot see a difference that appears only on
//! another.
//!
//! Both functions reduce their argument to a small interval with exact or
//! once-rounded steps (whole decades, then whole decibels from a table) and
//! finish with a short series. They are within a few units in the last place
//! of the true value, and exact at whole decades: `lin(20)` is 100 and
//! `db(0.01)` is -20.

// Each irrational constant below is the double nearest its true value,
// worked out in 60-digit decimal arithmetic and written in the fewest digits
// that give that double back.

/// `ln(10) / 10`: turns tenths of a decade into the exponent of `e`.
const LN10_OVER_10: f64 = 0.230_258_509_299_404_56;

/// `10 / ln(10)`: turns a natural logarithm into decibels.
const TEN_OVER_LN10: f64 = 4.342_944_819_032_518;

/// `10^(j/10)` for `j` in `0..10`: one decibel steps within a decade.
const TENTHS: [f64; 10] = [
    1.0,
    1.258_925_411_794_167_3,
    1.584_893_192_461_113_4,
    1.995_262_314_968_879_5,
    2.511_886_431_509_58,
    3.162_277_660_168_379_5,
    3.981_071_705_534_972_7,
    5.011_872_336_272_723,
    6.309_573_444_801_932_5,
    7.943_282_347_242_815,
];

/// `10^-0.1`, a decibel under 1: from here to 1, [`db`] takes its argument
/// straight to its last step.
const ONE_DB_BELOW_ONE: f64 = 0.794_328_234_724_281_5;

/// The powers of ten a double holds exactly.
const POW10: [f64; 23] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
    1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
];

/// `10^(x/10)`: a level in decibels (dBm) as a power (mW), or a ratio in
/// decibels as a plain ratio.
///
/// `lin(-inf)` is 0, `lin(+inf)` is `+inf`, and `lin(NaN)` is NaN.
pub fn lin(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    // Past these the answer over- or underflows whatever the method, and the
    // reduction below would work with needlessly large whole numbers.
    if x > 3_090.0 {
        return f64::INFINITY;
    }
    if x < -3_250.0 {
        return 0.0;
    }
    // x = 10 k + j + g, with k and j whole and g in [0, 1), so
    // 10^(x/10) = 10^k * 10^(j/10) * e^(g ln(10)/10).
    let mut k = (x / 10.0).floor();
    // Exact: x and 10 k are within a few units of each other, and 10 k is a
    // whole number.
    let mut f = x - 10.0 * k;
    // The quotient above was rounded, so f may sit just outside [0, 10).
    // Below first: a remainder a hair under 0 (the smallest negative
    // subnormals, whose tenth rounds to -0) becomes exactly 10 when 10 is
    // added, and must then come back down, or j would index past the table.
    if f < 0.0 {
        f += 10.0;
        k -= 1.0;
    }
    if f >= 10.0 {
        f -= 10.0;
        k += 1.0;
    }
    let j = f.floor();
    let g = f - j;
    // f is in [0, 10), so j is a whole number from 0 to 9.
    let m = TENTHS[j as usize] * exp_small(g * LN10_OVER_10);
    scale_by_ten(m, k as i32)
}

/// `10 * log10(y)`: a power (mW) as a level in decibels (dBm), or a ratio as
/// decibels.
///
/// `db(0)` is `-inf`, `db(+inf)` is `+inf`, and a negative or NaN `y` gives
/// NaN.
pub fn db(y: f64) -> f64 {
    if y.is_nan() || y < 0.0 {
        return f64::NAN;
    }
    if y == 0.0 {
        return f64::NEG_INFINITY;
    }
    if y == f64::INFINITY {
        return f64::INFINITY;
    }
    // Just under 1 the answer is just under 0 dB, and scaling by ten first
    // would round away the digits of so small an answer.
    if y > ONE_DB_BELOW_ONE && y < 1.0 {
        return TEN_OVER_LN10 * ln_near_one(y);
    }
    // y = 10^k * m with m in [1, 10): whole decades first, by exact powers of
    // ten, so that a power of ten comes out exact.
    let mut k: i32 = 0;
    let mut m = y;
    while m >= POW10[22] {
        m /= POW10[22];
        k += 22;
    }
    while m < 1e-22 {
        m *= POW10[22];
        k -= 22;
    }
    if m >= 1.0 {
        let mut e = 0;
        while e < 22 && m >= POW10[e + 1] {
            e += 1;
        }
        m /= POW10[e];
        k += e as i32;
    } else {
        let mut e = 1;
        while e < 22 && m * POW10[e] < 1.0 {
            e += 1;
        }
        m *= POW10[e];
        k -= e as i32;
    }
    // The scaling was rounded, so m may have come out as 10 (1e-291 does). It
    // is never under 1: each branch above stops at 1 or more.
    if m >= 10.0 {
        m /= 10.0;
        k += 1;
    }
    // Then whole decibels: m = 10^(j/10) * w with w in [1, 10^0.1).
    let mut j = 9;
    while j > 0 && TENTHS[j] > m {
        j -= 1;
    }
    let w = m / TENTHS[j];
    let whole = 10.0 * f64::from(k) + j as f64;
    whole + TEN_OVER_LN10 * ln_near_one(w)
}

/// A figure in whole hundredths of its unit, as every threshold is compared:
/// `round(100 x)`, halves away from zero. `None` for NaN, which meets nothing.
pub fn hundredths(x: f64) -> Option<i64> {
    if x.is_nan() {
        return None;
    }
    // `as` saturates, so the infinities become the ends of the range.
    Some((x * 100.0).round() as i64)
}

/// Whether `x` meets the threshold `t`, compared in whole hundredths:
/// `round(100 x) >= round(100 t)`.
///
/// A figure that is the threshold on paper and lands a few units in the last
/// place under it in floating point meets it, on every machine alike.
pub fn meets(x: f64, t: f64) -> bool {
    matches!((hundredths(x), hundredths(t)), (Some(x), Some(t)) if x >= t)
}

/// `e^u` for `u` in `[0, 0.231)`, by its Taylor series in Horner's form. The
/// fourteenth term is under 1e-20 of the sum there.
fn exp_small(u: f64) -> f64 {
    let mut sum = 1.0;
    for n in (1..=14u32).rev() {
        sum = 1.0 + u * sum / f64::from(n);
    }
    sum
}

/// `ln(w)` for `w` in `(0.79, 1.26)`: `2 atanh(s)` with
/// `s = (w - 1) / (w + 1)`, so `|s|` is under 0.115 and ten terms of the
/// series in `s^2` leave less than 1e-19. `w - 1` is exact there.
fn ln_near_one(w: f64) -> f64 {
    let s = (w - 1.0) / (w + 1.0);
    let s2 = s * s;
    let mut sum = 0.0;
    for n in (0..10u32).rev() {
        sum = 1.0 / f64::from(2 * n + 1) + s2 * sum;
    }
    2.0 * s * sum
}

/// `m * 10^k`, through the exact powers of ten, in steps of `10^22` beyond
/// them.
fn scale_by_ten(mut m: f64, mut k: i32) -> f64 {
    while k > 22 {
        m *= POW10[22];
        k -= 22;
    }
    while k < -22 {
        m /= POW10[22];
        k += 22;
    }
    if k >= 0 {
        m * POW10[k as usize]
    } else {
        // Dividing by the exact power rounds once; multiplying by its
        // inexact reciprocal would round twice.
        m / POW10[(-k) as usize]
    }
}
