//! Cross-channel tone (design 4.2 [C], calls C4, C5, C8): saturation and
//! vibrance, the black-and-white mix, and toning.
//!
//! - **Luminance** `Y` is always the working space's linear luminance
//!   (`ROMM_Y` on linear values), and `L = encode(Y)` (A6).
//! - **Hue** is an sRGB hue: linear working values go through
//!   [`ROMM_TO_SRGB`], are encoded with the sRGB curve, and the HSV hue is
//!   taken from that (A8).
//!
//! These functions do the maths only. They don't look at the groups' `on`
//! switches: the tone stage (Task 7) decides which groups count and leaves
//! the others out.

use super::encode::{decode_f64, encode_f64};
use super::{BwMix, Saturation, Tint, Toning, luminance as luminance_f64};

/// Linear working RGB (ROMM, D50) to linear sRGB (D50-adapted), which is
/// also linear Rec.709: the two share primaries and white.
///
/// It is `S⁻¹ · R`, worked out in exact fractions and rounded to f64, where
/// - `R` is the RGB-to-XYZ matrix of `pe-color`'s `linear_prophoto.icc`
///   (its `rXYZ`, `gXYZ`, `bXYZ` colorant tags, the same tags `ROMM_Y`
///   comes from), and
/// - `S` is the RGB-to-XYZ matrix of `pe-color`'s `srgb.icc` (its colorant
///   tags, which Little CMS adapted to D50 with Bradford when it wrote the
///   profile, as ICC sRGB profiles do).
///
/// So it agrees with the colour conversions the app makes with those
/// profiles. The colorants are stored to 1/65536 (s15Fixed16), so working
/// white (1, 1, 1) comes out within 3e-5 of sRGB white, not exactly on it.
/// The test below re-reads both profiles and pins every entry.
pub(crate) const ROMM_TO_SRGB: [[f64; 3]; 3] = [
    [2.034390679561178, -0.7276576788583089, -0.30674048872171383],
    [
        -0.22883842791771344,
        1.2317588686633563,
        -0.002919930277347119,
    ],
    [
        -0.008543464205339503,
        -0.15326040054820425,
        1.1618253147713768,
    ],
];

/// The inverse of [`ROMM_TO_SRGB`]: `R⁻¹ · S`, from the same two profiles,
/// worked out the same way.
pub(crate) const SRGB_TO_ROMM: [[f64; 3]; 3] = [
    [0.5292757986850007, 0.330157932401257, 0.14056704844004383],
    [
        0.09836981824965901,
        0.8734634494058605,
        0.028166418893947314,
    ],
    [0.01686832464265169, 0.11764939949224185, 0.8654637779056809],
];

/// A colour counts as neutral, with no hue, when its encoded sRGB channels
/// are within this of each other (scaled by the largest channel's size
/// above 1). It is far below one 8-bit step (1/255 ≈ 0.0039), and well
/// above the 3e-5 by which a working-space grey misses sRGB grey (see
/// [`ROMM_TO_SRGB`]), so every working-space grey has no hue.
const NEUTRAL_SPREAD: f64 = 1e-4;

/// Vibrance does half as much to skin: sRGB hues from 20° to 40° (call C5).
const SKIN: (f64, f64) = (20.0, 40.0);
/// The skin factor fades from 0.5 back to 1 over this many degrees either
/// side of [`SKIN`].
const SKIN_FADE: f64 = 10.0;
/// How much vibrance does to skin.
const SKIN_SHARE: f64 = 0.5;

/// Toning's greatest tint, as a share of `Y`, at full strength in the
/// mid-tones (`4·Lc·(1 − Lc)` is 1 at `Lc` = 0.5).
const TINT_SCALE: f64 = 0.25;
/// Half the width of split toning's crossfade, in `Lc`.
const SPLIT_HALF_WIDTH: f64 = 0.1;

fn mul(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    m.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
}

/// 0 at or below `e0`, 1 at or above `e1`, and the cubic `3t² − 2t³`
/// between (`e0 < e1`).
fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Luminance `Y` of a linear working-space colour (A6): the Y row of the
/// working space's matrix, read from the shipped linear ProPhoto profile.
/// The weights sum to exactly 1.
pub fn luminance(linear: [f32; 3]) -> f32 {
    luminance_f64(linear.map(f64::from)) as f32
}

/// The sRGB hue, in f64.
fn hue(linear: [f64; 3]) -> Option<f64> {
    let [r, g, b] = mul(&ROMM_TO_SRGB, linear).map(encode_f64);
    if !(r.is_finite() && g.is_finite() && b.is_finite()) {
        return None;
    }
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let spread = max - min;
    if spread <= NEUTRAL_SPREAD * max.abs().max(min.abs()).max(1.0) {
        return None;
    }
    let sixths = if max == r {
        ((g - b) / spread).rem_euclid(6.0)
    } else if max == g {
        (b - r) / spread + 2.0
    } else {
        (r - g) / spread + 4.0
    };
    let h = sixths * 60.0;
    Some(if (0.0..360.0).contains(&h) { h } else { 0.0 })
}

/// The sRGB hue of a linear working-space colour, in degrees, 0 up to 360
/// (A8): through [`ROMM_TO_SRGB`], encoded with the sRGB curve, then the
/// HSV hue. Values outside 0..=1 are allowed (the encoding is extended).
///
/// `None` for a neutral: when the encoded sRGB channels are within 1e-4 of
/// each other (times the largest channel's size, when that is above 1), or
/// any value isn't a number.
pub fn srgb_hue(linear: [f32; 3]) -> Option<f32> {
    hue(linear.map(f64::from)).map(|h| {
        let h = h as f32;
        if h < 360.0 { h } else { 0.0 }
    })
}

/// Vibrance's skin factor (call C5): 0.5 for sRGB hues 20° to 40°, rising
/// smoothly (smoothstep) to 1 over the 10° either side; 1 for a neutral.
fn skin_factor(hue: Option<f64>) -> f64 {
    let Some(h) = hue else { return 1.0 };
    let (from, to) = SKIN;
    let inside = smoothstep(from - SKIN_FADE, from, h) - smoothstep(to, to + SKIN_FADE, h);
    1.0 - (1.0 - SKIN_SHARE) * inside
}

/// The factor vibrance `v` applies to a pixel's distance from grey (A14):
/// `1 + v/100 · clamp(1 − sat, 0, 1) · skin`, where `sat` is the spread
/// (largest minus smallest) of the perceptual channels `enc`, and `skin`
/// comes from the sRGB hue of the linear `lin`. Never below 0.
fn vibrance_factor(enc: [f64; 3], lin: [f64; 3], v: f64) -> f64 {
    let sat = enc[0].max(enc[1]).max(enc[2]) - enc[0].min(enc[1]).min(enc[2]);
    let weight = (1.0 - sat).clamp(0.0, 1.0) * skin_factor(hue(lin));
    (1.0 + v / 100.0 * weight).max(0.0)
}

/// Saturation and vibrance (A6, A14, S2-M1, call C5). **Perceptual in,
/// linear out:** it decodes the input to find `Y`, applies saturation and
/// vibrance on the perceptual values, decodes, and makes the neutral shift.
/// Task 7's order uses it in place of the plain decode, so nothing is
/// encoded or decoded twice.
///
/// With `L = encode(Y)`, each channel `c` becomes `L + (c − L)·a`, where
/// `a = (1 + s/100) × (vibrance factor)`; the two multiply, so saturation
/// −100 gives the true grey whatever the vibrance. Vibrance's factor is
/// `1 + v/100 · clamp(1 − sat, 0, 1) · skin`, measured on the input pixel.
/// The result is decoded and `Y − Y(result)` is added to each channel, so
/// the pixel keeps its linear luminance exactly (the weights sum to 1).
/// Nothing is divided: black, negative and above-white values are all
/// defined, and the result moves smoothly with the sliders. A channel may
/// go below 0; the working space is unbounded.
///
/// Worked in f64 with the exact encoding. Saturation and vibrance both 0
/// give exactly the plain decode.
pub fn saturate(enc: [f32; 3], s: &Saturation) -> [f32; 3] {
    let e = enc.map(f64::from);
    let lin = e.map(decode_f64);
    let amount =
        (1.0 + f64::from(s.saturation) / 100.0) * vibrance_factor(e, lin, f64::from(s.vibrance));
    if amount == 1.0 {
        return lin.map(|c| c as f32);
    }
    let y = luminance_f64(lin);
    let l = encode_f64(y);
    let moved = e.map(|c| decode_f64(l + (c - l) * amount));
    let shift = y - luminance_f64(moved);
    moved.map(|c| (c + shift) as f32)
}

/// The black-and-white mix (call C4, A9): the linear working values go
/// through [`ROMM_TO_SRGB`] (linear Rec.709), then
/// `(r·red + g·green + b·blue) / 100`. Linear in, one linear channel out.
pub fn bw_mix(px: [f32; 3], m: &BwMix) -> f32 {
    let [r, g, b] = mul(&ROMM_TO_SRGB, px.map(f64::from));
    ((r * f64::from(m.red) + g * f64::from(m.green) + b * f64::from(m.blue)) / 100.0) as f32
}

/// The sRGB colour of hue `hue` at full saturation and value, as **linear**
/// sRGB values (one channel 1, one 0, the third between).
fn full_colour(hue: f64) -> [f64; 3] {
    let h = hue.rem_euclid(360.0) / 60.0;
    let f = h.fract();
    match h as u32 {
        0 => [1.0, f, 0.0],
        1 => [1.0 - f, 1.0, 0.0],
        2 => [0.0, 1.0, f],
        3 => [0.0, 1.0 - f, 1.0],
        4 => [f, 0.0, 1.0],
        _ => [1.0, 0.0, 1.0 - f],
    }
}

/// Toning's tint direction for an sRGB hue (A7, A8): the hue's colour at
/// full saturation and value, taken as linear sRGB, through
/// [`SRGB_TO_ROMM`], minus its own `Y`, scaled to length 1. It has no
/// luminance.
///
/// The colour is taken as **linear** sRGB on purpose (a handover decision):
/// a small tint added to a grey is seen through the sRGB curve at the
/// grey's level, which bends every channel alike, so the toned grey shows
/// the hue of the linear values. Taken this way, a toned grey reads as the
/// preset's sRGB hue (Sepia 35° reads 35.3°). Decoding the 8-bit-style
/// colour first would make Sepia read 18.5°.
fn tint_direction(hue: f64) -> [f64; 3] {
    let colour = mul(&SRGB_TO_ROMM, full_colour(hue));
    let y = luminance_f64(colour);
    let d = colour.map(|c| c - y);
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if length > 0.0 {
        d.map(|c| c / length)
    } else {
        [0.0; 3]
    }
}

/// One tint, `k·d`, for a pixel whose tint size at full strength is `size`.
fn tint(t: &Tint, size: f64) -> [f64; 3] {
    let k = f64::from(t.strength) / 100.0 * size;
    tint_direction(f64::from(t.hue)).map(|c| k * c)
}

/// Toning of a grey (A7, S2-M1, call C8): linear grey `Y` in, linear RGB
/// out, with `Y` kept exactly.
///
/// The pixel is `Y·(1,1,1) + k·d`, `d` the tint direction (no luminance, so
/// nothing is rescaled), `k = strength/100 × 0.25 × 4·Lc·(1 − Lc) × max(Y, 0)`
/// with `Lc = clamp(encode(Y), 0, 1)`: strongest in the mid-tones; black,
/// below black and white and above get no tint. Without `split`, the
/// highlights tint is the one tint. With `split`, the shadows and highlights
/// tints are crossfaded by `smoothstep(b − 0.1, b + 0.1, Lc)`,
/// `b = 0.5 + balance/200`.
pub fn tone_grey(y: f32, t: &Toning) -> [f32; 3] {
    let y64 = f64::from(y);
    let lc = encode_f64(y64).clamp(0.0, 1.0);
    let size = TINT_SCALE * 4.0 * lc * (1.0 - lc) * y64.max(0.0);
    if size == 0.0 || size.is_nan() {
        return [y; 3];
    }
    let offset = if t.split {
        let b = 0.5 + f64::from(t.balance) / 200.0;
        let w = smoothstep(b - SPLIT_HALF_WIDTH, b + SPLIT_HALF_WIDTH, lc);
        let shadows = tint(&t.shadows, size);
        let highlights = tint(&t.highlights, size);
        [0, 1, 2].map(|i| (1.0 - w) * shadows[i] + w * highlights[i])
    } else {
        tint(&t.highlights, size)
    };
    offset.map(|o| (y64 + o) as f32)
}

#[cfg(test)]
mod tests {
    use super::super::ROMM_Y;
    use super::*;

    type Matrix = [[f64; 3]; 3];

    /// A profile's RGB-to-XYZ matrix, from its colorant tags (s15Fixed16):
    /// column j is the XYZ of `rXYZ`, `gXYZ`, `bXYZ`.
    fn colorants(icc: &[u8]) -> Matrix {
        let n = u32::from_be_bytes(icc[128..132].try_into().unwrap()) as usize;
        let mut m = [[f64::NAN; 3]; 3];
        for i in 0..n {
            let e = 132 + 12 * i;
            let off = u32::from_be_bytes(icc[e + 4..e + 8].try_into().unwrap()) as usize;
            let col = match &icc[e..e + 4] {
                b"rXYZ" => 0,
                b"gXYZ" => 1,
                b"bXYZ" => 2,
                _ => continue,
            };
            for (row, line) in m.iter_mut().enumerate() {
                let at = off + 8 + 4 * row;
                let v = i32::from_be_bytes(icc[at..at + 4].try_into().unwrap());
                line[col] = f64::from(v) / 65536.0;
            }
        }
        m
    }

    fn romm() -> Matrix {
        colorants(include_bytes!(
            "../../../pe-color/profiles/linear_prophoto.icc"
        ))
    }

    fn srgb() -> Matrix {
        colorants(include_bytes!("../../../pe-color/profiles/srgb.icc"))
    }

    fn product(a: &Matrix, b: &Matrix) -> Matrix {
        let mut p = [[0.0; 3]; 3];
        for (i, row) in p.iter_mut().enumerate() {
            for (j, v) in row.iter_mut().enumerate() {
                *v = (0..3).map(|k| a[i][k] * b[k][j]).sum();
            }
        }
        p
    }

    /// The inverse by cofactors.
    fn inverse(m: &Matrix) -> Matrix {
        let c = |i: usize, j: usize| {
            let (r0, r1) = ((i + 1) % 3, (i + 2) % 3);
            let (c0, c1) = ((j + 1) % 3, (j + 2) % 3);
            m[r0][c0] * m[r1][c1] - m[r0][c1] * m[r1][c0]
        };
        let det: f64 = (0..3).map(|j| m[0][j] * c(0, j)).sum();
        let mut inv = [[0.0; 3]; 3];
        for (i, row) in inv.iter_mut().enumerate() {
            for (j, v) in row.iter_mut().enumerate() {
                *v = c(j, i) / det;
            }
        }
        inv
    }

    fn close(a: &Matrix, b: &Matrix, tol: f64) -> bool {
        a.iter()
            .flatten()
            .zip(b.iter().flatten())
            .all(|(x, y)| (x - y).abs() <= tol)
    }

    /// Encoded (perceptual) f32 values of a linear working colour.
    fn enc(lin: [f64; 3]) -> [f32; 3] {
        lin.map(|c| encode_f64(c) as f32)
    }

    /// `Y` of an encoded pixel, decoded exactly.
    fn y_of(enc: [f32; 3]) -> f64 {
        luminance_f64(enc.map(|c| decode_f64(f64::from(c))))
    }

    fn y_out(px: [f32; 3]) -> f64 {
        luminance_f64(px.map(f64::from))
    }

    /// A linear working colour from 8-bit sRGB values.
    fn from_srgb8(rgb: [u8; 3]) -> [f64; 3] {
        mul(&SRGB_TO_ROMM, rgb.map(|v| decode_f64(f64::from(v) / 255.0)))
    }

    fn sat(saturation: f32, vibrance: f32) -> Saturation {
        Saturation {
            on: true,
            saturation,
            vibrance,
        }
    }

    fn distance(a: [f32; 3], b: [f32; 3]) -> f64 {
        (0..3)
            .map(|i| (f64::from(a[i]) - f64::from(b[i])).powi(2))
            .sum::<f64>()
            .sqrt()
    }

    /// How far vibrance `v` moves a pixel, as a share of how far
    /// saturation `v` would: the saturation that moves the pixel exactly as
    /// far (found by bisection on the outputs), divided by `v`. It also
    /// checks that this saturation gives the same pixel as the vibrance.
    fn vibrance_share(px: [f32; 3], v: f32) -> f64 {
        let base = saturate(px, &sat(0.0, 0.0));
        let target = saturate(px, &sat(0.0, v));
        let want = distance(target, base);
        // Further from 0, further from the base pixel.
        let (mut near, mut far) = (0.0_f32, v);
        for _ in 0..60 {
            let mid = (near + far) / 2.0;
            if distance(saturate(px, &sat(mid, 0.0)), base) < want {
                near = mid;
            } else {
                far = mid;
            }
        }
        let same = distance(saturate(px, &sat(near, 0.0)), target);
        assert!(
            same < 1e-5,
            "{px:?} v {v}: saturation {near} is {same} away"
        );
        f64::from(near) / f64::from(v)
    }

    /// `px`'s perceptual channels moved about their mean so their spread
    /// (largest minus smallest) is `spread`.
    fn with_spread(px: [f32; 3], spread: f64) -> [f32; 3] {
        let e = px.map(f64::from);
        let mean = (e[0] + e[1] + e[2]) / 3.0;
        let now = e[0].max(e[1]).max(e[2]) - e[0].min(e[1]).min(e[2]);
        e.map(|c| (mean + (c - mean) * spread / now) as f32)
    }

    fn spread(px: [f32; 3]) -> f64 {
        let e = px.map(f64::from);
        e[0].max(e[1]).max(e[2]) - e[0].min(e[1]).min(e[2])
    }

    fn hue_of_enc(px: [f32; 3]) -> f32 {
        srgb_hue(px.map(|c| decode_f64(f64::from(c)) as f32)).unwrap()
    }

    // ---- The matrices

    #[test]
    fn the_matrices_are_pinned_to_the_shipped_profiles() {
        let (r, s) = (romm(), srgb());
        assert!(close(&ROMM_TO_SRGB, &product(&inverse(&s), &r), 1e-12));
        assert!(close(&SRGB_TO_ROMM, &product(&inverse(&r), &s), 1e-12));
        let identity = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        assert!(close(
            &product(&ROMM_TO_SRGB, &SRGB_TO_ROMM),
            &identity,
            1e-12
        ));
        // Working white is sRGB white, to the profiles' 1/65536 storage.
        for c in mul(&ROMM_TO_SRGB, [1.0; 3]) {
            assert!((c - 1.0).abs() < 1e-4, "{c}");
        }
        // sRGB's Y row through the matrix is the working space's Y row.
        let y_row = product(&s, &ROMM_TO_SRGB)[1];
        for i in 0..3 {
            assert!((y_row[i] - ROMM_Y[i]).abs() < 1e-12, "{y_row:?}");
        }
    }

    #[test]
    fn srgb_hue_reads_srgb_primaries_and_neutrals() {
        let at = |rgb: [u8; 3]| srgb_hue(from_srgb8(rgb).map(|c| c as f32));
        let near = |h: Option<f32>, want: f32| (h.unwrap() - want).abs() < 0.05;
        assert!(near(at([255, 0, 0]), 0.0) || near(at([255, 0, 0]), 360.0));
        assert!(near(at([0, 255, 0]), 120.0));
        assert!(near(at([0, 0, 255]), 240.0));
        assert!(near(at([255, 128, 0]), 30.1));
        for g in [0.0, 1e-6, 0.18, 1.0, 7.5, -0.02] {
            assert_eq!(srgb_hue([g; 3]), None, "grey {g}");
        }
        assert_eq!(srgb_hue([f32::NAN, 0.0, 0.0]), None);
        assert!(luminance([0.5; 3]) == 0.5);
    }

    // ---- Saturation and vibrance

    fn test_pixels() -> Vec<[f32; 3]> {
        let mut px = Vec::new();
        for r in [-0.1, 0.0, 0.03, 0.2, 0.5, 0.9, 1.0, 1.6] {
            for g in [-0.05, 0.0, 0.1, 0.4, 0.8, 1.0, 2.5] {
                for b in [-0.2, 0.0, 0.05, 0.3, 0.7, 1.0, 1.3] {
                    px.push(enc([r, g, b]));
                }
            }
        }
        px
    }

    #[test]
    fn zero_saturation_is_identity() {
        for px in test_pixels() {
            assert_eq!(
                saturate(px, &sat(0.0, 0.0)),
                px.map(super::super::encode::decode)
            );
        }
    }

    #[test]
    fn minus_100_saturation_is_the_true_grey() {
        for px in test_pixels() {
            let y = y_of(px);
            for vibrance in [-100.0, 0.0, 60.0, 100.0] {
                let out = saturate(px, &sat(-100.0, vibrance));
                for c in out {
                    assert!((f64::from(c) - y).abs() < 1e-5, "{px:?} → {out:?}, Y {y}");
                }
            }
        }
    }

    #[test]
    fn saturation_keeps_luminance() {
        for px in test_pixels() {
            let y = y_of(px);
            for s in [-70.0, -20.0, 15.0, 50.0, 100.0] {
                for v in [-100.0, 0.0, 40.0, 100.0] {
                    let out = saturate(px, &sat(s, v));
                    assert!((y_out(out) - y).abs() < 1e-5, "{px:?} s {s} v {v}: {out:?}");
                }
            }
        }
    }

    /// A blue (sRGB hue near 225°) and a skin tone (sRGB hue 30°).
    fn blue() -> [f32; 3] {
        enc(from_srgb8([90, 120, 200]))
    }
    fn skin() -> [f32; 3] {
        enc(from_srgb8([220, 170, 120]))
    }

    #[test]
    fn vibrance_moves_muted_more_than_saturated() {
        for base in [blue(), skin(), enc(from_srgb8([60, 160, 70]))] {
            let muted = with_spread(base, 0.1);
            let vivid = with_spread(base, 0.6);
            for v in [-50.0, 10.0, 50.0] {
                let (m, s) = (vibrance_share(muted, v), vibrance_share(vivid, v));
                assert!(m > s + 0.2, "v {v}: muted {m}, saturated {s}");
            }
        }
    }

    #[test]
    fn vibrance_spares_skin() {
        for spread_to in [0.05, 0.2, 0.4] {
            let skin = with_spread(skin(), spread_to);
            let blue = with_spread(blue(), spread_to);
            assert!((spread(skin) - spread(blue)).abs() < 1e-6);
            let (hs, hb) = (hue_of_enc(skin), hue_of_enc(blue));
            assert!((25.0..35.0).contains(&hs), "skin hue {hs}");
            assert!((200.0..260.0).contains(&hb), "blue hue {hb}");
            for v in [10.0, 40.0, -40.0] {
                let (s, b) = (vibrance_share(skin, v), vibrance_share(blue, v));
                assert!(
                    s <= 0.5 * b + 1e-4,
                    "spread {spread_to} v {v}: skin {s}, blue {b}"
                );
            }
        }
    }

    #[test]
    fn vibrance_factor_never_negative() {
        let steps = [-1.0, -0.3, 0.0, 0.1, 0.25, 0.5, 0.75, 1.0, 1.4, 3.0];
        for r in steps {
            for g in steps {
                for b in steps {
                    let e = [r, g, b];
                    for v in [-100.0, -60.0, -1.0, 0.0, 1.0, 100.0] {
                        let f = vibrance_factor(e, e.map(decode_f64), v);
                        assert!(f.is_finite() && f >= 0.0, "{e:?} v {v}: {f}");
                    }
                }
            }
        }
    }

    #[test]
    fn saturation_is_finite_and_continuous_everywhere() {
        let pixels = [
            [0.0, 0.0, 0.0],
            [0.68, -0.25, 0.58],
            [0.07119, -0.0288, 0.0],
            [ROMM_Y[1] * 0.1, -ROMM_Y[0] * 0.1, 0.0],
            [-0.05, -0.1, -0.02],
            [-0.2, 0.3, 0.1],
            [1.5, 2.0, 3.0],
            [4.0, 0.5, 1.2],
        ];
        for lin in pixels {
            let px = enc(lin);
            let y = y_of(px);
            for which in 0..2 {
                let mut last: Option<[f32; 3]> = None;
                for i in -10_000..=10_000 {
                    let amount = i as f32 / 100.0;
                    let s = if which == 0 {
                        sat(amount, 0.0)
                    } else {
                        sat(0.0, amount)
                    };
                    let out = saturate(px, &s);
                    assert!(out.iter().all(|c| c.is_finite()), "{lin:?} {s:?}: {out:?}");
                    assert!(
                        (y_out(out) - y).abs() < 1e-5,
                        "{lin:?} {s:?}: {out:?}, Y {y}"
                    );
                    if let Some(prev) = last {
                        for c in 0..3 {
                            let jump = (out[c] - prev[c]).abs();
                            assert!(jump <= 0.05, "{lin:?} {s:?}: jump {jump}");
                        }
                    }
                    last = Some(out);
                }
            }
        }
    }

    // ---- Black-and-white mix

    fn mix(red: f32, green: f32, blue: f32) -> BwMix {
        BwMix {
            on: true,
            red,
            green,
            blue,
        }
    }

    /// Call C4: Neutral, then the Red, Orange, Yellow and Green filters.
    fn c4_presets() -> [BwMix; 5] {
        [
            mix(21.0, 72.0, 7.0),
            mix(80.0, 30.0, -10.0),
            mix(60.0, 50.0, -10.0),
            mix(40.0, 70.0, -10.0),
            mix(10.0, 100.0, -10.0),
        ]
    }

    #[test]
    fn neutral_mix_of_a_neutral_grey_keeps_it() {
        for m in c4_presets() {
            assert_eq!(m.red + m.green + m.blue, 100.0);
            for g in [0.001, 0.05, 0.18, 0.5, 1.0, 2.0] {
                let out = f64::from(bw_mix([g as f32; 3], &m));
                // Within the profiles' 1/65536 storage (see ROMM_TO_SRGB).
                assert!((out - g).abs() <= 1e-4 * g, "{m:?} grey {g}: {out}");
            }
        }
    }

    #[test]
    fn red_filter_darkens_an_srgb_sky_by_at_least_a_stop() {
        let sky = from_srgb8([90, 140, 215]).map(|c| c as f32);
        let [neutral, red, ..] = c4_presets();
        let stops = (f64::from(bw_mix(sky, &neutral)) / f64::from(bw_mix(sky, &red))).log2();
        assert!(stops >= 1.0, "{stops} stops");
    }

    // ---- Toning

    fn toning(hue: f32, strength: f32) -> Toning {
        Toning {
            on: true,
            highlights: Tint { hue, strength },
            shadows: Tint::default(),
            split: false,
            balance: 0.0,
        }
    }

    fn split(shadows: Tint, highlights: Tint, balance: f32) -> Toning {
        Toning {
            on: true,
            highlights,
            shadows,
            split: true,
            balance,
        }
    }

    fn greys() -> impl Iterator<Item = f32> {
        (0..=300).map(|i| -0.05 + i as f32 * 0.01)
    }

    #[test]
    fn toning_keeps_linear_luminance() {
        let mut settings = Vec::new();
        for h in (0..24).map(|i| i as f32 * 15.0) {
            settings.push(toning(h, 100.0));
            settings.push(toning(h, 37.0));
            for balance in [-100.0, -30.0, 0.0, 70.0] {
                let shadows = Tint {
                    hue: (h + 150.0) % 360.0,
                    strength: 80.0,
                };
                settings.push(split(
                    shadows,
                    Tint {
                        hue: h,
                        strength: 100.0,
                    },
                    balance,
                ));
            }
        }
        for t in &settings {
            for y in greys() {
                let out = tone_grey(y, t);
                let diff = (y_out(out) - f64::from(y)).abs();
                assert!(diff < 1e-5, "{t:?} Y {y}: {out:?}");
            }
        }
    }

    #[test]
    fn toning_at_black_below_black_and_above_white_is_untinted() {
        let t = split(
            Tint {
                hue: 210.0,
                strength: 100.0,
            },
            Tint {
                hue: 35.0,
                strength: 100.0,
            },
            0.0,
        );
        for y in [0.0, -0.01, -1.0, 1.0, 1.2, 40.0] {
            for t in [&t, &toning(320.0, 100.0)] {
                let out = tone_grey(y, t);
                assert!(out.iter().all(|c| c.is_finite()), "{y}: {out:?}");
                assert_eq!(out, [y; 3], "Y {y}");
            }
        }
        // Just inside the range, there is a tint.
        let out = tone_grey(0.18, &t);
        assert!(out[0] != out[2], "{out:?}");
    }

    #[test]
    fn toning_strength_zero_is_grey() {
        let t = split(
            Tint {
                hue: 120.0,
                strength: 0.0,
            },
            Tint {
                hue: 35.0,
                strength: 0.0,
            },
            20.0,
        );
        for y in greys() {
            assert_eq!(tone_grey(y, &t), [y; 3]);
            assert_eq!(tone_grey(y, &toning(35.0, 0.0)), [y; 3]);
        }
    }

    #[test]
    fn split_toning_crosses_smoothly() {
        let shadows = Tint {
            hue: 210.0,
            strength: 100.0,
        };
        let highlights = Tint {
            hue: 35.0,
            strength: 100.0,
        };
        for balance in [-60.0, 0.0, 60.0] {
            let t = split(shadows.clone(), highlights.clone(), balance);
            let mut last: Option<[f32; 3]> = None;
            for i in 0..=2000 {
                let l = f64::from(i) / 2000.0;
                let y = decode_f64(l) as f32;
                // The tint alone: the toned pixel minus its grey.
                let tinted = tone_grey(y, &t).map(|c| c - y);
                if let Some(prev) = last {
                    for c in 0..3 {
                        let jump = (tinted[c] - prev[c]).abs();
                        assert!(jump < 2e-3, "balance {balance} L {l}: jump {jump}");
                    }
                }
                last = Some(tinted);
            }
            // The two tints both show: shadows blue, highlights warm.
            let low = tone_grey(decode_f64(0.25) as f32, &t);
            let high = tone_grey(decode_f64(0.75) as f32, &t);
            if balance == 0.0 {
                assert!(low[2] > low[0] && high[0] > high[2], "{low:?} {high:?}");
            }
        }
    }

    #[test]
    fn preset_hues_read_as_srgb() {
        // Call C8: Sepia, Selenium, Cyanotype blue.
        for (hue, strength) in [(35.0, 30.0), (320.0, 15.0), (210.0, 60.0)] {
            for y in [0.02, 0.05, 0.18, 0.4, 0.7] {
                let read = srgb_hue(tone_grey(y, &toning(hue, strength))).unwrap();
                let off = (read - hue + 540.0).rem_euclid(360.0) - 180.0;
                assert!(off.abs() <= 2.0, "hue {hue} at Y {y} reads {read}");
            }
        }
    }
}
