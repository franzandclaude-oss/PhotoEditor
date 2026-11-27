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

use super::encode::{Encoding, decode_f64, encode_f64};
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
/// The weights sum to exactly 1. (The crate's own `tone::luminance` is the
/// same in f64.)
///
/// A value that isn't finite gives a result that isn't finite.
pub fn luminance_f32(linear: [f32; 3]) -> f32 {
    luminance_f64(linear.map(f64::from)) as f32
}

/// The sRGB hue, in f64.
fn hue(linear: [f64; 3]) -> Option<f64> {
    hue_encoded(mul(&ROMM_TO_SRGB, linear).map(encode_f64))
}

/// [`hue`] with the encode read from the `Encoding` table.
fn hue_with_tables(tables: &Encoding, linear: [f64; 3]) -> Option<f64> {
    hue_encoded(mul(&ROMM_TO_SRGB, linear).map(|v| f64::from(tables.encode(v as f32))))
}

/// The HSV hue of encoded sRGB channels; `None` for a neutral or a value
/// that isn't finite.
fn hue_encoded([r, g, b]: [f64; 3]) -> Option<f64> {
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
/// each other (times the largest channel's size, when that is above 1).
/// Also `None` when any value, or any value after the matrix and the
/// encoding, isn't finite.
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

/// The spread (largest minus smallest) of a pixel's perceptual channels:
/// vibrance's measure of how saturated it already is.
fn spread(enc: [f64; 3]) -> f64 {
    enc[0].max(enc[1]).max(enc[2]) - enc[0].min(enc[1]).min(enc[2])
}

/// A vibrance factor below 0 becomes 0; one that isn't a number stays so
/// (`f64::max` would have turned it into 0, and so into grey).
fn at_least_zero(f: f64) -> f64 {
    if f < 0.0 { 0.0 } else { f }
}

/// The factor vibrance `v` applies to a pixel's distance from grey (A14):
/// `1 + v/100 · clamp(1 − sat, 0, 1) · skin`, where `sat` is the spread
/// of the perceptual channels `enc`, and `skin` comes from the sRGB hue of
/// the linear `lin`. Never below 0.
fn vibrance_factor(enc: [f64; 3], lin: [f64; 3], v: f64) -> f64 {
    let weight = (1.0 - spread(enc)).clamp(0.0, 1.0) * skin_factor(hue(lin));
    at_least_zero(1.0 + v / 100.0 * weight)
}

/// Moves the perceptual `enc` (whose decode is `lin`) `amount` times its
/// distance from `L`, decodes, and adds the neutral shift. An amount of
/// exactly 1 gives `lin` itself.
fn saturate_by(enc: [f64; 3], lin: [f64; 3], amount: f64) -> [f32; 3] {
    if amount == 1.0 {
        return lin.map(|c| c as f32);
    }
    let y = luminance_f64(lin);
    let l = encode_f64(y);
    let moved = enc.map(|c| decode_f64(l + (c - l) * amount));
    let shift = y - luminance_f64(moved);
    moved.map(|c| (c + shift) as f32)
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
/// give exactly the plain decode. This is the reference;
/// [`SaturationPlan`] gives the same result, bit for bit, faster.
///
/// A value or setting that isn't finite gives a result that isn't finite,
/// or is unspecified; it never panics. Keeping them finite is
/// `Tone::make_valid`'s job and the scan data's.
pub fn saturate(enc: [f32; 3], s: &Saturation) -> [f32; 3] {
    let e = enc.map(f64::from);
    let lin = e.map(decode_f64);
    let amount =
        (1.0 + f64::from(s.saturation) / 100.0) * vibrance_factor(e, lin, f64::from(s.vibrance));
    saturate_by(e, lin, amount)
}

/// Saturation and vibrance prepared once for many pixels: [`saturate`]
/// with the settings' work done up front, giving the same result bit for
/// bit. It skips the hue and skin work entirely when vibrance is 0, and
/// for a pixel whose perceptual spread is 1 or more (vibrance's weight is
/// then 0).
///
/// [`SaturationPlan::apply`] keeps the exact f64 encoding, as [`saturate`]
/// does. The tone stage uses [`SaturationPlan::apply_with_tables`], which
/// reads the encodes and decodes from the `Encoding` tables (the speed
/// work of 26 November: saturation and vibrance were half the stage's
/// time).
#[derive(Clone, Debug, PartialEq)]
pub struct SaturationPlan {
    /// `1 + saturation/100`.
    gain: f64,
    /// `vibrance/100`.
    vibrance: f64,
}

impl SaturationPlan {
    /// `None` when saturation and vibrance are both 0: the result is then
    /// the plain decode.
    pub fn new(s: &Saturation) -> Option<Self> {
        if s.saturation == 0.0 && s.vibrance == 0.0 {
            return None;
        }
        Some(SaturationPlan {
            gain: 1.0 + f64::from(s.saturation) / 100.0,
            vibrance: f64::from(s.vibrance) / 100.0,
        })
    }

    /// [`saturate`] with the plan's settings. Perceptual in, linear out.
    pub fn apply(&self, enc: [f32; 3]) -> [f32; 3] {
        let e = enc.map(f64::from);
        let lin = e.map(decode_f64);
        let amount = if self.vibrance == 0.0 {
            self.gain
        } else {
            let room = (1.0 - spread(e)).clamp(0.0, 1.0);
            let factor = if room == 0.0 {
                1.0
            } else {
                at_least_zero(1.0 + self.vibrance * (room * skin_factor(hue(lin))))
            };
            self.gain * factor
        };
        saturate_by(e, lin, amount)
    }

    /// [`SaturationPlan::apply`] with its encodes and decodes read from the
    /// `Encoding` tables, for the tone stage's per-pixel path: within the
    /// stage's end-to-end allowance of `apply` (half a 16-bit step plus
    /// 1e-6, in linear light), at under half the cost. Perceptual in,
    /// linear out. Always inlined (decision 196), as the encode is.
    #[inline(always)]
    pub fn apply_with_tables(&self, tables: &Encoding, enc: [f32; 3]) -> [f32; 3] {
        let e = enc.map(f64::from);
        let lin = enc.map(|v| f64::from(tables.decode(v)));
        let amount = if self.vibrance == 0.0 {
            self.gain
        } else {
            let room = (1.0 - spread(e)).clamp(0.0, 1.0);
            let factor = if room == 0.0 {
                1.0
            } else {
                let skin = skin_factor(hue_with_tables(tables, lin));
                at_least_zero(1.0 + self.vibrance * (room * skin))
            };
            self.gain * factor
        };
        if amount == 1.0 {
            return lin.map(|c| c as f32);
        }
        let y = luminance_f64(lin);
        let l = f64::from(tables.encode(y as f32));
        let moved = e.map(|c| f64::from(tables.decode((l + (c - l) * amount) as f32)));
        let shift = y - luminance_f64(moved);
        moved.map(|c| (c + shift) as f32)
    }
}

/// The black-and-white mix (call C4, A9): the linear working values go
/// through [`ROMM_TO_SRGB`] (linear Rec.709), then
/// `(r·red + g·green + b·blue) / 100`. Linear in, one linear channel out.
///
/// This is the reference, in f64; [`bw_weights`] folds it into three
/// weights. A value or setting that isn't finite gives a result that isn't
/// finite, or is unspecified.
pub fn bw_mix(px: [f32; 3], m: &BwMix) -> f32 {
    let [r, g, b] = mul(&ROMM_TO_SRGB, px.map(f64::from));
    ((r * f64::from(m.red) + g * f64::from(m.green) + b * f64::from(m.blue)) / 100.0) as f32
}

/// The black-and-white mix folded into three weights on linear working
/// values: `w · px` is [`bw_mix`], one dot product per pixel. The weights
/// are worked out in f64 and rounded to f32, so an f32 dot product agrees
/// with [`bw_mix`] to a few f32 steps of the terms' size.
pub fn bw_weights(m: &BwMix) -> [f32; 3] {
    let share = [m.red, m.green, m.blue].map(|v| f64::from(v) / 100.0);
    [0, 1, 2].map(|j| {
        let w: f64 = (0..3).map(|i| share[i] * ROMM_TO_SRGB[i][j]).sum();
        w as f32
    })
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

/// The colour of an sRGB hue (degrees) at full saturation and value, for
/// drawing a hue track: the same colour the toning maths starts from
/// (A8), as red, green, blue from 0 to 1. The panels show these values
/// as they are, the way an sRGB hue is defined.
pub fn hue_colour(hue: f32) -> [f32; 3] {
    full_colour(f64::from(hue)).map(|c| c as f32)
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

/// A tint's direction times its strength as a share: `strength/100 · d`.
fn scaled_direction(t: &Tint) -> [f64; 3] {
    let share = f64::from(t.strength) / 100.0;
    tint_direction(f64::from(t.hue)).map(|c| share * c)
}

/// Where split toning's crossfade is centred, in `Lc`: `0.5 + balance/200`.
fn balance_point(balance: f32) -> f64 {
    0.5 + f64::from(balance) / 200.0
}

/// `Lc = clamp(encode(Y), 0, 1)` and the tint's size at full strength,
/// `0.25 × 4·Lc·(1 − Lc) × max(Y, 0)`.
fn tint_size(y: f64) -> (f64, f64) {
    let lc = encode_f64(y).clamp(0.0, 1.0);
    (lc, TINT_SCALE * 4.0 * lc * (1.0 - lc) * y.max(0.0))
}

/// The toned pixel: `Y` plus the tint (or the crossfade of the shadows and
/// highlights tints about `point`), each `size` times its scaled direction.
fn toned(
    y: f64,
    lc: f64,
    size: f64,
    highlights: [f64; 3],
    split: Option<([f64; 3], f64)>,
) -> [f32; 3] {
    let offset = match split {
        Some((shadows, point)) => {
            let w = smoothstep(point - SPLIT_HALF_WIDTH, point + SPLIT_HALF_WIDTH, lc);
            [0, 1, 2].map(|i| (1.0 - w) * (size * shadows[i]) + w * (size * highlights[i]))
        }
        None => highlights.map(|c| size * c),
    };
    offset.map(|o| (y + o) as f32)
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
///
/// This is the reference; [`ToningPlan`] gives the same result, bit for
/// bit, faster. A value or setting that isn't finite gives a result that
/// isn't finite, or is unspecified; it never panics.
pub fn tone_grey(y: f32, t: &Toning) -> [f32; 3] {
    let y64 = f64::from(y);
    let (lc, size) = tint_size(y64);
    if size == 0.0 || size.is_nan() {
        return [y; 3];
    }
    let highlights = scaled_direction(&t.highlights);
    let split = t
        .split
        .then(|| (scaled_direction(&t.shadows), balance_point(t.balance)));
    toned(y64, lc, size, highlights, split)
}

/// Toning prepared once for many pixels: [`tone_grey`] with the tint
/// directions (already scaled by their strengths) and the balance point
/// worked out up front, giving the same result bit for bit. It keeps the
/// exact f64 encoding, as [`tone_grey`] does; whether the tone stage swaps
/// in the `Encoding` tables is for Task 7 to settle.
#[derive(Clone, Debug, PartialEq)]
pub struct ToningPlan {
    /// The highlights tint (the one tint without split), scaled.
    highlights: [f64; 3],
    /// With split: the shadows tint, scaled, and the balance point.
    split: Option<([f64; 3], f64)>,
}

impl ToningPlan {
    /// `None` when toning tints nothing: the strength of the tint in use
    /// is 0 (both tints' with split). The result is then `[y; 3]`.
    pub fn new(t: &Toning) -> Option<Self> {
        let used = t.highlights.strength != 0.0 || (t.split && t.shadows.strength != 0.0);
        if !used {
            return None;
        }
        Some(ToningPlan {
            highlights: scaled_direction(&t.highlights),
            split: t
                .split
                .then(|| (scaled_direction(&t.shadows), balance_point(t.balance))),
        })
    }

    /// [`tone_grey`] with the plan's settings. Linear grey in, linear RGB
    /// out.
    pub fn apply(&self, y: f32) -> [f32; 3] {
        let y64 = f64::from(y);
        let (lc, size) = tint_size(y64);
        if size == 0.0 || size.is_nan() {
            return [y; 3];
        }
        toned(y64, lc, size, self.highlights, self.split)
    }
}

#[cfg(test)]
mod tests;
