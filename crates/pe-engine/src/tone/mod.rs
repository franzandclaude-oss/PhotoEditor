//! The tone and colour settings of one photo: what the tool panels set
//! (design 4.2). Stored in the edit document from format 3 of the edits
//! file; the names of the fields are part of that format. A field missing
//! from a file takes its default.
//!
//! **Tone values are always valid** (A1, R-C5). [`Tone::validate`] states
//! the rules and is applied to every tone read from a file;
//! [`Tone::make_valid`] gives the nearest tone that keeps them, and every
//! edit passes through it. Spacings and gaps are compared on the 0–255 grid,
//! rounded, never as exact differences of floats, so every value a panel
//! makes in steps of 1/255 is valid however the arithmetic rounds.

mod balance;
pub mod colour;
mod curve;
pub mod encode;
mod levels;
mod power;
mod reference;
mod stage;

pub use balance::balance_gains;
pub use colour::{
    SaturationPlan, ToningPlan, bw_mix, bw_weights, hue_colour, saturate, srgb_hue, tone_grey,
};
pub use curve::{Curve, MAX_CURVE_POINTS, Spline};
pub use levels::{levels, levels_f64};
pub use reference::{reference_levels_curves, reference_tone};
pub use stage::{ToneStage, ToneTrace};

use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

/// The values a setting may take, and how a message says so.
struct Limit {
    range: RangeInclusive<f32>,
    text: &'static str,
}

/// Temperature, tint, saturation, vibrance and toning balance.
const PERCENT: Limit = Limit {
    range: -100.0..=100.0,
    text: "−100 to 100",
};
/// Each channel of the black-and-white mix, in percent.
const MIX: Limit = Limit {
    range: -200.0..=300.0,
    text: "−200 to 300",
};
/// Toning strength, in percent.
const STRENGTH: Limit = Limit {
    range: 0.0..=100.0,
    text: "0 to 100",
};
/// Levels' gamma.
const GAMMA: Limit = Limit {
    range: 0.10..=9.99,
    text: "0.10 to 9.99",
};
/// Perceptual values: Levels' points and curve points.
const UNIT: Limit = Limit {
    range: 0.0..=1.0,
    text: "0 to 1",
};
/// Hue goes round the circle: 0 up to, not including, 360.
const HUE_TURN: f32 = 360.0;
const HUE_TEXT: &str = "0 up to (but not including) 360";
/// Levels' input black is at least this many steps of 1/255 below its
/// input white.
const LEVELS_MIN_GAP: f32 = 2.0;
/// Neighbouring curve points are at least this many steps of 1/255 apart.
const CURVE_MIN_GAP: f32 = 1.0;

/// The Y row of the working space's RGB-to-XYZ matrix (linear ProPhoto/ROMM,
/// D50): the luminance weights of red, green and blue. Read from the
/// colorants (`rXYZ`, `gXYZ`, `bXYZ`) of `pe-color`'s `linear_prophoto.icc`,
/// the profile the colour conversions use (the test below re-reads them).
/// They sum to 1, so a neutral grey has the luminance of any of its channels.
pub(crate) const ROMM_Y: [f64; 3] = [
    0.288_055_419_921_875,
    0.711_868_286_132_812_5,
    0.000_076_293_945_312_5,
];

/// Luminance of a linear working-space colour: the dot product with
/// [`ROMM_Y`].
pub(crate) fn luminance(rgb: [f64; 3]) -> f64 {
    ROMM_Y[0] * rgb[0] + ROMM_Y[1] * rgb[1] + ROMM_Y[2] * rgb[2]
}

/// All the tone and colour settings of one version of a photo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tone {
    pub balance: Balance,
    pub levels: Levels,
    pub curves: Curves,
    pub saturation: Saturation,
    pub bw: BwMix,
    pub toning: Toning,
}

/// Colour balance. Temperature and tint −100..=100; 0 changes nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Balance {
    pub on: bool,
    pub temperature: f32,
    pub tint: f32,
}

impl Default for Balance {
    fn default() -> Self {
        Balance {
            on: true,
            temperature: 0.0,
            tint: 0.0,
        }
    }
}

/// Levels: the master channel and each of red, green and blue.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Levels {
    pub on: bool,
    pub master: LevelsChannel,
    pub red: LevelsChannel,
    pub green: LevelsChannel,
    pub blue: LevelsChannel,
}

impl Default for Levels {
    fn default() -> Self {
        Levels {
            on: true,
            master: LevelsChannel::default(),
            red: LevelsChannel::default(),
            green: LevelsChannel::default(),
            blue: LevelsChannel::default(),
        }
    }
}

/// One channel of Levels, on perceptual values.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LevelsChannel {
    /// Input black and white, 0..=1, input black at least 2/255 below
    /// input white on the 0–255 grid. Default 0 and 1.
    pub in_black: f32,
    pub in_white: f32,
    /// 0.10..=9.99, default 1.
    pub gamma: f32,
    /// Output black and white, 0..=1 each, in either order (the other way
    /// round inverts). Default 0 and 1.
    pub out_black: f32,
    pub out_white: f32,
}

impl Default for LevelsChannel {
    fn default() -> Self {
        LevelsChannel {
            in_black: 0.0,
            in_white: 1.0,
            gamma: 1.0,
            out_black: 0.0,
            out_white: 1.0,
        }
    }
}

/// Curves: the master curve and one for each of red, green and blue.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Curves {
    pub on: bool,
    pub master: Curve,
    pub red: Curve,
    pub green: Curve,
    pub blue: Curve,
}

impl Default for Curves {
    fn default() -> Self {
        Curves {
            on: true,
            master: Curve::identity(),
            red: Curve::identity(),
            green: Curve::identity(),
            blue: Curve::identity(),
        }
    }
}

/// Saturation and vibrance, −100..=100 each; 0 changes nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saturation {
    pub on: bool,
    pub saturation: f32,
    pub vibrance: f32,
}

impl Default for Saturation {
    fn default() -> Self {
        Saturation {
            on: true,
            saturation: 0.0,
            vibrance: 0.0,
        }
    }
}

/// The black-and-white conversion: `on` is the conversion itself. Each
/// channel's share in percent, −200..=300; default 21, 72, 7 (call C4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BwMix {
    pub on: bool,
    pub red: f32,
    pub green: f32,
    pub blue: f32,
}

impl Default for BwMix {
    fn default() -> Self {
        BwMix {
            on: false,
            red: 21.0,
            green: 72.0,
            blue: 7.0,
        }
    }
}

/// Toning: one tint, or a highlight and a shadow tint (`split`) with the
/// balance between them, −100..=100.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Toning {
    pub on: bool,
    pub highlights: Tint,
    pub shadows: Tint,
    pub split: bool,
    pub balance: f32,
}

/// A tint: its hue, 0 up to 360 (an sRGB hue, A8), and strength, 0..=100.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tint {
    pub hue: f32,
    pub strength: f32,
}

/// Why a tone breaks the rules. A tone read from an edits file that breaks
/// them makes the file damaged; one in a preset makes the preset unusable.
/// Each message names the setting, as the panels call it.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum ToneError {
    #[error("The {setting} isn't a number.")]
    NotANumber { setting: String },
    #[error("The {setting} must be from {range}.")]
    OutOfRange {
        setting: String,
        range: &'static str,
    },
    #[error("The {levels} input black point must be at least 2/255 below its input white point.")]
    LevelsGap { levels: &'static str },
    #[error("The {curve} must have from 2 to {max} points.", max = MAX_CURVE_POINTS)]
    CurvePointCount { curve: &'static str },
    #[error("The {curve}'s points must be in order of input and at least 1/255 apart.")]
    CurveSpacing { curve: &'static str },
}

/// A setting's name: the part of a panel it belongs to, and the value.
fn setting(part: &'static str, field: &'static str) -> String {
    format!("{part} {field}")
}

/// Whole steps of 1/255 from `from` up to `to`, rounded: how far apart two
/// values are on the 0–255 grid (A1).
fn grid_steps(from: f32, to: f32) -> f32 {
    ((to - from) * 255.0).round()
}

/// `part`'s `field` is a number within `limit`.
fn check(
    part: &'static str,
    field: &'static str,
    value: f32,
    limit: &Limit,
) -> Result<(), ToneError> {
    if !value.is_finite() {
        Err(ToneError::NotANumber {
            setting: setting(part, field),
        })
    } else if !limit.range.contains(&value) {
        Err(ToneError::OutOfRange {
            setting: setting(part, field),
            range: limit.text,
        })
    } else {
        Ok(())
    }
}

fn check_hue(part: &'static str, hue: f32) -> Result<(), ToneError> {
    if !hue.is_finite() {
        Err(ToneError::NotANumber {
            setting: setting(part, "hue"),
        })
    } else if !(0.0..HUE_TURN).contains(&hue) {
        Err(ToneError::OutOfRange {
            setting: setting(part, "hue"),
            range: HUE_TEXT,
        })
    } else {
        Ok(())
    }
}

/// `value` brought into `limit`; the default if it isn't a number.
fn fix(value: &mut f32, default: f32, limit: &Limit) {
    *value = if value.is_finite() {
        value.clamp(*limit.range.start(), *limit.range.end())
    } else {
        default
    };
}

/// A hue taken round the circle into 0 up to 360; 0 if it isn't a number.
fn fix_hue(hue: &mut f32) {
    if !hue.is_finite() {
        *hue = 0.0;
    } else if !(0.0..HUE_TURN).contains(hue) {
        let turned = hue.rem_euclid(HUE_TURN);
        // A tiny negative hue comes back as 360 itself in f32.
        *hue = if (0.0..HUE_TURN).contains(&turned) {
            turned
        } else {
            0.0
        };
    }
}

impl LevelsChannel {
    /// `levels` names the channel: "red Levels".
    fn validate(&self, levels: &'static str) -> Result<(), ToneError> {
        check(levels, "input black point", self.in_black, &UNIT)?;
        check(levels, "input white point", self.in_white, &UNIT)?;
        check(levels, "gamma", self.gamma, &GAMMA)?;
        check(levels, "output black point", self.out_black, &UNIT)?;
        check(levels, "output white point", self.out_white, &UNIT)?;
        if grid_steps(self.in_black, self.in_white) < LEVELS_MIN_GAP {
            return Err(ToneError::LevelsGap { levels });
        }
        Ok(())
    }

    fn make_valid(&mut self) {
        let default = LevelsChannel::default();
        fix(&mut self.in_black, default.in_black, &UNIT);
        fix(&mut self.in_white, default.in_white, &UNIT);
        fix(&mut self.gamma, default.gamma, &GAMMA);
        fix(&mut self.out_black, default.out_black, &UNIT);
        fix(&mut self.out_white, default.out_white, &UNIT);
        if self.in_black > self.in_white {
            std::mem::swap(&mut self.in_black, &mut self.in_white);
        }
        if grid_steps(self.in_black, self.in_white) < LEVELS_MIN_GAP {
            // Input black moves down to 2/255 below input white; where
            // there is no room for that, input white moves up instead.
            let gap = LEVELS_MIN_GAP / 255.0;
            let black = self.in_white - gap;
            if black >= 0.0 {
                self.in_black = black;
            } else {
                self.in_black = 0.0;
                self.in_white = gap;
            }
        }
    }
}

impl Curve {
    /// `curve` names it: "red curve".
    fn validate(&self, curve: &'static str) -> Result<(), ToneError> {
        if !(2..=MAX_CURVE_POINTS).contains(&self.points.len()) {
            return Err(ToneError::CurvePointCount { curve });
        }
        for &[input, output] in &self.points {
            check(curve, "point's input", input, &UNIT)?;
            check(curve, "point's output", output, &UNIT)?;
        }
        let spaced = self
            .points
            .windows(2)
            .all(|pair| grid_steps(pair[0][0], pair[1][0]) >= CURVE_MIN_GAP);
        if !spaced {
            return Err(ToneError::CurveSpacing { curve });
        }
        Ok(())
    }

    /// The nearest curve that keeps the rules:
    /// - a point that isn't a number, fewer than two points, or two end
    ///   points closer than 1/255: the identity;
    /// - every value clamped to 0..=1 and the points sorted by input;
    /// - a point closer than 1/255 to the point before it or to the last
    ///   point is dropped, never the end points;
    /// - at most 16 points: the first 15 and the last are kept.
    fn make_valid(&mut self) {
        if self.points.iter().flatten().any(|value| !value.is_finite()) {
            *self = Curve::identity();
            return;
        }
        for point in &mut self.points {
            for value in point {
                *value = value.clamp(*UNIT.range.start(), *UNIT.range.end());
            }
        }
        self.points.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let (Some(&first), Some(&last)) = (self.points.first(), self.points.last()) else {
            *self = Curve::identity();
            return;
        };
        if self.points.len() < 2 || grid_steps(first[0], last[0]) < CURVE_MIN_GAP {
            *self = Curve::identity();
            return;
        }
        let interior = &self.points[1..self.points.len() - 1];
        let mut kept = Vec::with_capacity(self.points.len().min(MAX_CURVE_POINTS));
        kept.push(first);
        for &point in interior {
            let previous = kept[kept.len() - 1][0];
            if grid_steps(previous, point[0]) >= CURVE_MIN_GAP
                && grid_steps(point[0], last[0]) >= CURVE_MIN_GAP
            {
                kept.push(point);
            }
        }
        kept.truncate(MAX_CURVE_POINTS - 1);
        kept.push(last);
        self.points = kept;
    }
}

impl Tone {
    /// The rules every tone keeps; a tone read from a file is refused if it
    /// breaks any of them. Every number is finite and:
    /// - temperature, tint, saturation, vibrance, toning balance: −100..=100;
    /// - the black-and-white mix: −200..=300 each;
    /// - toning hue: 0 up to, not including, 360; strength: 0..=100;
    /// - Levels (each channel): points 0..=1, gamma 0.10..=9.99, and input
    ///   black at least 2/255 below input white on the 0–255 grid;
    /// - curves: 2 to 16 points, each 0..=1 both ways, in order of input,
    ///   neighbours at least 1/255 apart on the 0–255 grid.
    pub fn validate(&self) -> Result<(), ToneError> {
        let balance = &self.balance;
        check(
            "colour balance",
            "temperature",
            balance.temperature,
            &PERCENT,
        )?;
        check("colour balance", "tint", balance.tint, &PERCENT)?;
        self.levels.master.validate("master Levels")?;
        self.levels.red.validate("red Levels")?;
        self.levels.green.validate("green Levels")?;
        self.levels.blue.validate("blue Levels")?;
        self.curves.master.validate("master curve")?;
        self.curves.red.validate("red curve")?;
        self.curves.green.validate("green curve")?;
        self.curves.blue.validate("blue curve")?;
        let saturation = &self.saturation;
        check("saturation", "amount", saturation.saturation, &PERCENT)?;
        check("saturation", "vibrance", saturation.vibrance, &PERCENT)?;
        check("black-and-white mix", "red", self.bw.red, &MIX)?;
        check("black-and-white mix", "green", self.bw.green, &MIX)?;
        check("black-and-white mix", "blue", self.bw.blue, &MIX)?;
        for (part, tint) in [
            ("toning highlight tint", &self.toning.highlights),
            ("toning shadow tint", &self.toning.shadows),
        ] {
            check_hue(part, tint.hue)?;
            check(part, "strength", tint.strength, &STRENGTH)?;
        }
        check("toning", "balance", self.toning.balance, &PERCENT)?;
        Ok(())
    }

    /// The nearest valid tone (A1, R-C5): non-finite → default; clamp;
    /// Levels in_black at least 2/255 below in_white; curve points sorted,
    /// at least 1/255 apart (a point too close to its neighbour is dropped,
    /// never the end points), at most 16.
    ///
    /// In detail: a number that isn't finite takes its default; a number
    /// out of range is clamped to it, except a hue, which goes round the
    /// circle. Levels' input points the wrong way round are swapped; then,
    /// if they are closer than 2/255, input black moves down to 2/255 below
    /// input white (or, with no room, input white moves up to 2/255). Curves
    /// as `Curve::make_valid` says. A tone that is already valid is left
    /// exactly as it is.
    pub fn make_valid(&mut self) {
        let default = Tone::default();
        fix(
            &mut self.balance.temperature,
            default.balance.temperature,
            &PERCENT,
        );
        fix(&mut self.balance.tint, default.balance.tint, &PERCENT);
        for channel in [
            &mut self.levels.master,
            &mut self.levels.red,
            &mut self.levels.green,
            &mut self.levels.blue,
        ] {
            channel.make_valid();
        }
        for curve in [
            &mut self.curves.master,
            &mut self.curves.red,
            &mut self.curves.green,
            &mut self.curves.blue,
        ] {
            curve.make_valid();
        }
        fix(
            &mut self.saturation.saturation,
            default.saturation.saturation,
            &PERCENT,
        );
        fix(
            &mut self.saturation.vibrance,
            default.saturation.vibrance,
            &PERCENT,
        );
        fix(&mut self.bw.red, default.bw.red, &MIX);
        fix(&mut self.bw.green, default.bw.green, &MIX);
        fix(&mut self.bw.blue, default.bw.blue, &MIX);
        for (tint, default) in [
            (&mut self.toning.highlights, &default.toning.highlights),
            (&mut self.toning.shadows, &default.toning.shadows),
        ] {
            fix_hue(&mut tint.hue);
            fix(&mut tint.strength, default.strength, &STRENGTH);
        }
        fix(&mut self.toning.balance, default.toning.balance, &PERCENT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ICC colorant Y values of `linear_prophoto.icc` (s15Fixed16).
    fn icc_y_row() -> [f64; 3] {
        let d = include_bytes!("../../../pe-color/profiles/linear_prophoto.icc");
        let n = u32::from_be_bytes(d[128..132].try_into().unwrap()) as usize;
        let mut row = [f64::NAN; 3];
        for i in 0..n {
            let e = 132 + 12 * i;
            let off = u32::from_be_bytes(d[e + 4..e + 8].try_into().unwrap()) as usize;
            let slot = match &d[e..e + 4] {
                b"rXYZ" => 0,
                b"gXYZ" => 1,
                b"bXYZ" => 2,
                _ => continue,
            };
            let y = i32::from_be_bytes(d[off + 12..off + 16].try_into().unwrap());
            row[slot] = f64::from(y) / 65536.0;
        }
        row
    }

    #[test]
    fn the_luminance_weights_sum_to_one_and_match_the_profile() {
        let sum: f64 = ROMM_Y.iter().sum();
        assert!((sum - 1.0).abs() < 1e-7, "{sum}");
        assert_eq!(ROMM_Y, icc_y_row());
        assert!((luminance([1.0, 1.0, 1.0]) - 1.0).abs() < 1e-7);
    }
}
