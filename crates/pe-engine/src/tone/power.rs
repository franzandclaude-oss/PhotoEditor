//! The tone stage's own `x^y` (Ste, 27 November: the faster powers), in
//! place of the system's `powf`, for the sRGB encode and decode and Levels'
//! gamma.
//!
//! **Why.** The exact path (S2-B1-R1) does up to seven powers a pixel, and
//! the system's `powf` takes about 20 ns each on the laptop. Several at once
//! do no better, because each `powf` is a call the processor can't see
//! into. This one is plain arithmetic the compiler can see, written to work
//! on [`LANES`] values side by side, so their steps overlap.
//!
//! **The same on every machine.** Only `+`, `−`, `×`, `÷` and bit
//! operations on f64, which IEEE 754 defines exactly (Rust never fuses a
//! multiply and an add on its own), so a Mac and a PC give the same bits.
//! The system's `powf` is not promised to: each system has its own.
//!
//! **How.** For `x` a normal, finite number above 0: `x = m · 2^e` with `m`
//! in √½..√2, `log2 m = (2 / ln 2) · atanh(s)` with `s = (m − 1) / (m + 1)`
//! (its series to `s^19`), `t = y · (e + log2 m)`, then `2^t = 2^f · 2^n`
//! with `n` the nearest whole number to `t` and `2^f` its series to `f^13`.
//! Both series stop where the next term is under 0.1 of an f64 step. `y` is
//! split in two (Veltkamp) so that `y · e`, the large part of `t`, is never
//! rounded. 0 gives 0; every other `x` (below 0, below the normal range,
//! infinite, NaN) and a `t` whose power would leave the normal range go to
//! `powf`, as before.
//!
//! Both series are summed by Estrin's scheme (pairs, then pairs of pairs),
//! so few steps wait on the one before.
//!
//! **Accuracy** (the tests, against the PC's `powf`): the encode's power
//! within 2 f64 steps, the decode's within 4, Levels' gamma within 9 (the
//! largest `y`, 10, is the worst). The tests allow 2 steps more each (4, 6
//! and 11), as another system's `powf` may itself be a step away. A result
//! within 0..=1 is under 4e-16 of `powf`'s.

use std::f64::consts::{LN_2, LOG2_E, SQRT_2};

/// How many values [`power_lanes`] is usually given at once.
pub(crate) const LANES: usize = 8;

/// `(2 / ln 2) / (2k + 1)` for k = 0..=9: `log2 m = s · Σ LOG_C[k] · s^2k`.
/// With `|s|` at most `(√2 − 1) / (√2 + 1)`, the first term left out is
/// under 0.1 of an f64 step of the sum.
const LOG_C: [f64; 10] = {
    let mut c = [0.0; 10];
    let mut k = 0;
    while k < 10 {
        c[k] = 2.0 * LOG2_E / (2 * k + 1) as f64;
        k += 1;
    }
    c
};

/// `(ln 2)^k / k!` for k = 0..=13: `2^f = Σ EXP_C[k] · f^k`. With `|f|` at
/// most ½, the first term left out is under 0.1 of an f64 step of the sum.
const EXP_C: [f64; 14] = {
    let mut c = [1.0; 14];
    let mut k = 1;
    while k < 14 {
        c[k] = c[k - 1] * LN_2 / k as f64;
        k += 1;
    }
    c
};

/// `1.5 · 2^52`. Added to a value under `2^51` in size it rounds it to the
/// nearest whole number (ties to even), which then sits in the low bits of
/// the sum; and a whole number added to its bits comes back as that number,
/// as an f64, when it is taken away again.
const ROUND: f64 = 6_755_399_441_055_744.0;

/// The bits of 1.0, and the 52 bits below an f64's exponent.
const ONE: u64 = 1023 << 52;
const MANTISSA: u64 = (1 << 52) - 1;

/// `x^y` for `y` finite and above 0 (debug builds check), and `x` anything:
/// what `powf` gives for 0, a value below 0, NaN and infinity. Always
/// inlined, as [`super::encode::encode`] is (decision 196).
#[inline(always)]
pub(crate) fn power(x: f64, y: f64) -> f64 {
    power_lanes([x], y)[0]
}

/// [`power`] of each of `x`, the same bit for bit as `power` one at a time.
#[inline]
pub(crate) fn power_lanes<const N: usize>(x: [f64; N], y: f64) -> [f64; N] {
    debug_assert!(y.is_finite() && y > 0.0, "power to {y}");
    // Each step is one loop over the lanes, so the compiler can put lanes
    // side by side. A value the series can't take works on 1 meanwhile.
    let series = x.map(|v| (f64::MIN_POSITIVE..f64::INFINITY).contains(&v));
    // y = y_hi + y_lo, y_hi with 26 bits (Veltkamp's split), so y_hi · e
    // and y_lo · e are exact for any whole e of 11 bits: the large part of
    // t is never rounded, and the error doesn't grow with |t|.
    let split = y * 134_217_729.0;
    let y_hi = split - (split - y);
    let y_lo = y - y_hi;
    // t = big + small + rest: big and small exact, rest = y · log2 m.
    let mut big = [0.0; N];
    let mut small = [0.0; N];
    let mut rest = [0.0; N];
    for i in 0..N {
        let bits = if series[i] { x[i] } else { 1.0 }.to_bits();
        // x = m · 2^e, m in √½..√2.
        let m = f64::from_bits((bits & MANTISSA) | ONE);
        let high = m > SQRT_2;
        let m = if high { m * 0.5 } else { m };
        let e = ((bits >> 52) as i64 - 1023 + i64::from(high)) as u64;
        let e = f64::from_bits(ROUND.to_bits().wrapping_add(e)) - ROUND;
        let s = (m - 1.0) / (m + 1.0);
        let z = s * s;
        // The series in z, by Estrin's scheme.
        let c = &LOG_C;
        let (z2, z4) = (z * z, z * z * (z * z));
        let z8 = z4 * z4;
        let low = (c[0] + c[1] * z) + (c[2] + c[3] * z) * z2;
        let high = (c[4] + c[5] * z) + (c[6] + c[7] * z) * z2;
        let sum = (low + high * z4) + (c[8] + c[9] * z) * z8;
        big[i] = y_hi * e;
        small[i] = y_lo * e;
        rest[i] = y * (s * sum);
    }
    let mut t = [0.0; N];
    let mut out = [0.0; N];
    for i in 0..N {
        // 2^t = 2^f · 2^n, n the nearest whole number to t. big − n is
        // exact: both are multiples of big's last bit (2^-29 or more for
        // any y from 0.1) and, with |rest| at most 5, the difference needs
        // under 53 bits.
        t[i] = big[i] + rest[i];
        let r = t[i] + ROUND;
        let n = r - ROUND;
        let f = ((big[i] - n) + small[i]) + rest[i];
        let c = &EXP_C;
        let f2 = f * f;
        let f4 = f2 * f2;
        let f8 = f4 * f4;
        let low = ((c[0] + c[1] * f) + (c[2] + c[3] * f) * f2)
            + ((c[4] + c[5] * f) + (c[6] + c[7] * f) * f2) * f4;
        let high = ((c[8] + c[9] * f) + (c[10] + c[11] * f) * f2) + (c[12] + c[13] * f) * f4;
        let p = low + high * f8;
        let n = r.to_bits().wrapping_sub(ROUND.to_bits());
        let scale = f64::from_bits((n.wrapping_add(1023) & 0x7ff) << 52);
        out[i] = p * scale;
    }
    for i in 0..N {
        // 2^n is a normal number for n in -1022..=1023, and p within √½..√2
        // keeps the result one when t is inside -1022..1023.
        if !(series[i] && t[i] > -1022.0 && t[i] < 1023.0) {
            out[i] = if x[i] == 0.0 { 0.0 } else { x[i].powf(y) };
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One f64 step at `v`: the gap to the next larger magnitude.
    fn step(v: f64) -> f64 {
        let a = v.abs();
        f64::from_bits(a.to_bits() + 1) - a
    }

    /// How many f64 steps `power` is from `powf` at `x`.
    fn steps_off(x: f64, y: f64) -> f64 {
        (power(x, y) - x.powf(y)).abs() / step(x.powf(y))
    }

    fn check(name: &str, xs: impl Iterator<Item = f64>, ys: &[f64], allowed: f64) {
        let mut worst = 0.0_f64;
        let mut count = 0_u64;
        for x in xs {
            for &y in ys {
                let off = steps_off(x, y);
                assert!(off <= allowed, "{name}: {x}^{y}: {off} steps off powf");
                worst = worst.max(off);
                count += 1;
            }
        }
        eprintln!("{name}: worst {worst} steps over {count} powers");
    }

    /// `n` values spread evenly in log from `lo` to `hi`.
    fn log_spread(lo: f64, hi: f64, n: u32) -> impl Iterator<Item = f64> {
        let (a, b) = (lo.ln(), hi.ln());
        (0..=n).map(move |i| (a + (b - a) * f64::from(i) / f64::from(n)).exp())
    }

    /// The encode's power: `x^(1/2.4)` from where the curve's linear part
    /// ends to well past anything a scan holds.
    #[test]
    fn the_encode_power_is_within_its_allowance_of_powf() {
        check(
            "encode",
            log_spread(0.003_130_668_442_500_634, 1.0, 400_000)
                .chain(log_spread(1.0, 1e38, 20_000)),
            &[1.0 / 2.4],
            4.0,
        );
    }

    /// The decode's power: `x^2.4` over `(e + 0.055) / 1.055` for `e` from
    /// where the linear part ends.
    #[test]
    fn the_decode_power_is_within_its_allowance_of_powf() {
        check(
            "decode",
            log_spread(0.04045 / 1.055, 1.0, 400_000).chain(log_spread(1.0, 1e38, 20_000)),
            &[2.4],
            6.0,
        );
    }

    /// Levels' gamma: `u^(1/gamma)` for `u` in 0..=1 and every gamma a
    /// panel can set (0.10 to 9.99, in steps of 0.01).
    #[test]
    fn the_levels_power_is_within_its_allowance_of_powf() {
        let ys: Vec<f64> = (10..=999)
            .map(|g| 1.0 / f64::from(g as f32 / 100.0))
            .collect();
        check(
            "levels",
            log_spread(1e-12, 1.0, 2_000).chain((0..=2_000).map(|i| 1.0 - f64::from(i) * 1e-6)),
            &ys,
            11.0,
        );
        // A result within 0..=1 is under 4e-16 of powf.
        for x in log_spread(1e-12, 1.0, 2_000) {
            for &y in &ys {
                assert!((power(x, y) - x.powf(y)).abs() < 4e-16, "{x}^{y}");
            }
        }
    }

    #[test]
    fn the_ends_and_odd_values_are_what_powf_gives() {
        for y in [0.1, 1.0 / 2.4, 1.0, 2.4, 10.0] {
            assert_eq!(power(1.0, y), 1.0, "1^{y}");
            assert_eq!(power(0.0, y).to_bits(), 0.0_f64.to_bits(), "0^{y}");
            assert!(power(f64::NAN, y).is_nan());
            assert_eq!(power(-1.0, y).to_bits(), (-1.0_f64).powf(y).to_bits());
            assert_eq!(power(f64::INFINITY, y), f64::INFINITY);
            // Below the normal range.
            for x in [f64::from_bits(1), f64::MIN_POSITIVE / 3.0] {
                assert_eq!(power(x, y).to_bits(), x.powf(y).to_bits(), "{x}^{y}");
            }
        }
        // Powers that leave the normal range.
        for (x, y) in [(1e300, 2.4), (1e300, 10.0), (1e-300, 2.4), (1e-40, 10.0)] {
            assert_eq!(power(x, y).to_bits(), x.powf(y).to_bits(), "{x}^{y}");
        }
    }

    /// Side by side or one at a time, each value gets the same steps.
    #[test]
    fn lanes_give_what_one_at_a_time_gives() {
        let xs: [f64; LANES] = [0.0, 1e-9, 0.002, 0.18, 0.5, 1.0, 3.0, f64::NAN];
        for y in [0.1, 1.0 / 2.4, 2.4, 10.0] {
            let side = power_lanes(xs, y);
            for (x, got) in xs.iter().zip(side) {
                assert_eq!(got.to_bits(), power(*x, y).to_bits(), "{x}^{y}");
            }
        }
    }
}
