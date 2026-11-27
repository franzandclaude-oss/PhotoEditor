//! The perceptual encoding (design 4.2): the sRGB tone curve applied to
//! working-space (linear ProPhoto) values. Levels, Curves and saturation
//! work on these perceptual values.

use std::sync::OnceLock;

use super::power::{power, power_lanes};

/// Where the linear segment meets the power law: the root of
/// `12.92 a = 1.055 a^(1/2.4) - 0.055`, found by bisection in 40-digit
/// arithmetic and rounded to f64. The published sRGB text says 0.0031308
/// (and 0.04045 on the encoded side), but those are rounded: the two pieces
/// only meet exactly here, and the exact meeting point is what makes
/// [`decode_f64`] the exact inverse of [`encode_f64`] (no gap for a value to
/// fall into). It differs from the rounded figure by under 2e-7 in linear
/// terms, and encodes to the published value to within 2e-6.
const LINEAR_END: f64 = 0.003_130_668_442_500_634;
const SLOPE: f64 = 12.92;
const GAMMA: f64 = 2.4;
const OFFSET: f64 = 0.055;
const SCALE: f64 = 1.055;
/// [`LINEAR_END`] as an encoded value.
const ENCODED_END: f64 = SLOPE * LINEAR_END;

/// Table sizes (points, ends included): `encode` over linear 0..=1 and
/// `decode` over perceptual 0..=1.
const ENCODE_POINTS: usize = 65_537;
const DECODE_POINTS: usize = 4_097;

/// The sRGB tone curve, applied to working-space (linear ProPhoto) values.
/// Extended beyond 0..=1: odd-symmetric below 0, the same power law above 1.
/// Always inlined (decision 196): without it the compiler stopped inlining
/// this into the tables' fallback once two loops ran in blocks, and the
/// stage lost ~25 ns a pixel.
#[inline(always)]
pub fn encode(linear: f32) -> f32 {
    encode_f64(f64::from(linear)) as f32
}

/// The inverse of [`encode`], to f32 rounding ([`decode_f64`] is exact to
/// 1e-12).
///
/// Always inlined, as [`encode`] is.
#[inline(always)]
pub fn decode(perceptual: f32) -> f32 {
    decode_f64(f64::from(perceptual)) as f32
}

/// The exact [`encode`] in f64, for the tone stage's Levels and Curves path
/// (S2-B1-R1): there, rounding the encoding even to f32 can move a pixel
/// across a black point. Its power is the stage's own (`power`: within 2
/// f64 step of the system's `powf`, and the same on every machine).
///
/// Always inlined, as [`encode`] is.
#[inline(always)]
pub fn encode_f64(linear: f64) -> f64 {
    let a = linear.abs();
    let e = if a <= LINEAR_END {
        SLOPE * a
    } else {
        SCALE * power(a, 1.0 / GAMMA) - OFFSET
    };
    e.copysign(linear)
}

/// The exact inverse of [`encode_f64`], to 1e-12, its power the stage's
/// own (within 4 f64 steps of `powf`).
///
/// Always inlined, as [`encode`] is.
#[inline(always)]
pub fn decode_f64(perceptual: f64) -> f64 {
    let a = perceptual.abs();
    let l = if a <= ENCODED_END {
        a / SLOPE
    } else {
        power((a + OFFSET) / SCALE, GAMMA)
    };
    l.copysign(perceptual)
}

/// [`encode_f64`] of each of `linear`, side by side: the same bit for bit.
#[inline]
pub(crate) fn encode_f64_lanes<const N: usize>(linear: [f64; N]) -> [f64; N] {
    let a = linear.map(f64::abs);
    // Where the linear part applies, the power is worked on 1 and not used.
    let p = power_lanes(
        a.map(|a| if a <= LINEAR_END { 1.0 } else { a }),
        1.0 / GAMMA,
    );
    let mut out = [0.0; N];
    for i in 0..N {
        let e = if a[i] <= LINEAR_END {
            SLOPE * a[i]
        } else {
            SCALE * p[i] - OFFSET
        };
        out[i] = e.copysign(linear[i]);
    }
    out
}

/// [`encode_f64`] with the system's `powf`: the curve as defined, for the
/// references, so the tests never check the stage's power with itself.
pub(super) fn encode_by_powf(linear: f64) -> f64 {
    let a = linear.abs();
    let e = if a <= LINEAR_END {
        SLOPE * a
    } else {
        SCALE * a.powf(1.0 / GAMMA) - OFFSET
    };
    e.copysign(linear)
}

/// [`decode_f64`] with the system's `powf`, for the references.
pub(super) fn decode_by_powf(perceptual: f64) -> f64 {
    let a = perceptual.abs();
    let l = if a <= ENCODED_END {
        a / SLOPE
    } else {
        ((a + OFFSET) / SCALE).powf(GAMMA)
    };
    l.copysign(perceptual)
}

/// Tables for the hot path: `encode` over linear 0..=1 and `decode` over
/// perceptual 0..=1, linearly interpolated; outside 0..=1, the exact functions.
pub struct Encoding {
    encode: Vec<f32>,
    decode: Vec<f32>,
}

impl std::fmt::Debug for Encoding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Encoding {{ encode: {} points, decode: {} points }}",
            self.encode.len(),
            self.decode.len()
        )
    }
}

/// One table of `f` over 0..=1, `points` entries, ends included.
fn build(points: usize, f: fn(f64) -> f64) -> Vec<f32> {
    let last = (points - 1) as f64;
    (0..points).map(|i| f(i as f64 / last) as f32).collect()
}

/// Linear interpolation in `table` at `x`, which is within 0..=1. The
/// table has a power of two plus one entries, so `x * last` is exact in f32.
fn lookup(table: &[f32], x: f32) -> f32 {
    let last = table.len() - 1;
    let pos = x * last as f32;
    let i = (pos as usize).min(last - 1);
    let frac = pos - i as f32;
    let [a, b] = table[i..i + 2] else {
        unreachable!("the slice has two entries")
    };
    a + (b - a) * frac
}

impl Encoding {
    /// The shared tables, built the first time they are asked for.
    pub fn get() -> &'static Encoding {
        static TABLES: OnceLock<Encoding> = OnceLock::new();
        TABLES.get_or_init(|| Encoding {
            encode: build(ENCODE_POINTS, encode_f64),
            decode: build(DECODE_POINTS, decode_f64),
        })
    }

    /// [`encode`], from the table inside 0..=1. Outside it, and for NaN, the
    /// exact function is used (an f64 `powf` per value, so it is slower).
    pub fn encode(&self, x: f32) -> f32 {
        if (0.0..=1.0).contains(&x) {
            lookup(&self.encode, x)
        } else {
            encode(x)
        }
    }

    /// [`decode`], from the table inside 0..=1 (the inverse of
    /// [`Encoding::encode`] to f32 rounding). The tables return +0.0 for
    /// -0.0, which is harmless.
    pub fn decode(&self, v: f32) -> f32 {
        if (0.0..=1.0).contains(&v) {
            lookup(&self.decode, v)
        } else {
            decode(v)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 100,000 points over -0.5..=2.
    fn sweep() -> impl Iterator<Item = f64> {
        (0..100_000).map(|i| -0.5 + 2.5 * f64::from(i) / 99_999.0)
    }

    #[test]
    fn encode_matches_srgb_at_known_points() {
        let known = [
            (0.0, 0.0),
            (0.003_130_8, 0.040_45),
            (0.18, 0.461_356_13),
            (0.5, 0.735_356_98),
            (1.0, 1.0),
        ];
        for (lin, enc) in known {
            assert!(
                (encode(lin as f32) - enc as f32).abs() < 2e-6,
                "encode({lin})"
            );
            assert!(
                (decode(enc as f32) - lin as f32).abs() < 2e-6,
                "decode({enc})"
            );
        }
        // Odd-symmetric below 0, the power law above 1.
        assert_eq!(encode(-0.18), -encode(0.18));
        assert!((encode(2.0) - 1.353_256).abs() < 2e-6);
    }

    #[test]
    fn decode_inverts_encode() {
        let mut worst_abs = 0.0_f64;
        let mut worst_rel = 0.0_f64;
        for x in sweep() {
            let x32 = x as f32;
            let back = f64::from(decode(encode(x32)));
            let err = (back - f64::from(x32)).abs();
            if f64::from(x32).abs() < 1e-3 {
                worst_abs = worst_abs.max(err);
                assert!(err < 1e-6, "x {x}: back {back}");
            } else {
                let rel = err / f64::from(x32).abs();
                worst_rel = worst_rel.max(rel);
                assert!(rel < 1e-6, "x {x}: back {back}");
            }
        }
        eprintln!("round trip worst: abs {worst_abs:e} rel {worst_rel:e}");
    }

    #[test]
    fn tables_match_the_functions() {
        let t = Encoding::get();
        let mut worst = 0.0_f64;
        let pts = (0..=1_000_000)
            .map(|i| f64::from(i) / 1e6)
            .chain((0..10_000).map(|i| 1e-3 * f64::from(i) / 9_999.0));
        for x in pts {
            let x = x as f32;
            let e = (f64::from(t.encode(x)) - encode_f64(f64::from(x))).abs();
            let d = (f64::from(t.decode(x)) - decode_f64(f64::from(x))).abs();
            worst = worst.max(e).max(d);
            assert!(e <= 7.6e-6, "encode table at {x}: {e}");
            assert!(d <= 7.6e-6, "decode table at {x}: {d}");
        }
        eprintln!("table worst: {worst:e}");
        // Outside 0..=1 the tables are the exact functions.
        for x in [-0.5_f32, -1e-4, 1.0001, 3.0] {
            assert_eq!(t.encode(x), encode(x));
            assert_eq!(t.decode(x), decode(x));
        }
    }

    #[test]
    fn f64_functions_match_the_f32_ones() {
        let mut worst = 0.0_f64;
        let pts = (0..=1_000_000)
            .map(|i| f64::from(i) / 1e6)
            .chain((0..10_000).map(|i| 1e-3 * f64::from(i) / 9_999.0));
        for x in pts {
            let x = x as f32;
            let e = (f64::from(encode(x)) - encode_f64(f64::from(x))).abs();
            let d = (f64::from(decode(x)) - decode_f64(f64::from(x))).abs();
            worst = worst.max(e).max(d);
            assert!(e < 1e-7, "encode at {x}: {e}");
            assert!(d < 1e-7, "decode at {x}: {d}");
        }
        eprintln!("f32 against f64 worst: {worst:e}");
        // Outside 0..=1 the results are larger than 1, where one f32 step is
        // itself over 1e-7, so there the agreement is stated relatively.
        for x in sweep().filter(|x| !(0.0..=1.0).contains(x)) {
            let x = x as f32;
            for (a, b) in [
                (encode(x), encode_f64(f64::from(x))),
                (decode(x), decode_f64(f64::from(x))),
            ] {
                assert!(
                    (f64::from(a) - b).abs() <= 1e-7 * b.abs().max(1.0),
                    "at {x}"
                );
            }
        }
    }

    #[test]
    fn decode_f64_inverts_encode_f64() {
        let mut worst = 0.0_f64;
        for x in sweep().chain((0..10_000).map(|i| 1e-3 * f64::from(i) / 9_999.0)) {
            let err = (decode_f64(encode_f64(x)) - x).abs();
            worst = worst.max(err);
            assert!(err < 1e-12, "x {x}: {err}");
        }
        eprintln!("f64 round trip worst: {worst:e}");
    }

    #[test]
    fn edge_cases_behave() {
        let t = Encoding::get();
        let fs: [&dyn Fn(f32) -> f32; 4] = [&encode, &decode, &|x| t.encode(x), &|x| t.decode(x)];
        for f in fs {
            assert!(f(f32::NAN).is_nan());
            assert_eq!(f(f32::INFINITY), f32::INFINITY);
            assert_eq!(f(f32::NEG_INFINITY), f32::NEG_INFINITY);
        }
        for x in [-0.0_f32, f32::from_bits(1), f32::MIN_POSITIVE / 2.0] {
            assert!(t.encode(x).is_finite() && t.decode(x).is_finite());
            assert!(t.encode(x).abs() < 1e-5 && t.decode(x).abs() < 1e-5);
        }
        assert_eq!(t.encode(0.0), 0.0);
        assert_eq!(t.encode(1.0), 1.0);
        assert_eq!(t.decode(0.0), 0.0);
        assert_eq!(t.decode(1.0), 1.0);
        let just_below = 1.0 - f32::EPSILON / 2.0;
        assert!(
            (f64::from(t.encode(just_below)) - encode_f64(f64::from(just_below))).abs() < 7.6e-6
        );
        assert!(
            (f64::from(t.decode(just_below)) - decode_f64(f64::from(just_below))).abs() < 7.6e-6
        );
        let linear = SLOPE * LINEAR_END;
        let power = SCALE * LINEAR_END.powf(1.0 / GAMMA) - OFFSET;
        assert!((linear - power).abs() < 1e-15, "{linear} vs {power}");
    }

    /// The encode's and decode's powers are the stage's own (`power`), not
    /// the system's: bit for bit what the curve gives with it.
    #[test]
    fn the_powers_are_the_stages_own() {
        use crate::tone::power::power;
        for x in sweep().chain((0..10_000).map(|i| 1e-3 * f64::from(i) / 9_999.0)) {
            let a = x.abs();
            if a > LINEAR_END {
                let want = (SCALE * power(a, 1.0 / GAMMA) - OFFSET).copysign(x);
                assert_eq!(encode_f64(x).to_bits(), want.to_bits(), "encode {x}");
            }
            if a > ENCODED_END {
                let want = power((a + OFFSET) / SCALE, GAMMA).copysign(x);
                assert_eq!(decode_f64(x).to_bits(), want.to_bits(), "decode {x}");
            }
        }
    }
}
