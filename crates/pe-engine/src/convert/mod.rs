//! The negative conversion's stored settings, and the rules they keep.
//!
//! Only the settings are here: how they turn a raw negative into a picture
//! is the renderer's business. The one piece of that arithmetic kept here is
//! [`Conversion::effective_ends`], the black and white densities a channel
//! really uses, because the rules about what may be stored (a white no
//! denser than anything can reach, a black under the white) are about
//! those numbers and must agree with the renderer to the last bit.
//!
//! Like every stored setting, a value that is missing takes its default and
//! the names of the fields are the file format.

use serde::{Deserialize, Serialize};

mod auto;
mod plan;
mod reference;

pub use auto::{
    AUTO_SHORT_SIDE, AutoMode, AutoResult, BRIGHT_MAX_SHARE, CLEARER_SHARE, EDGE_LINES, EDGE_RUN,
    EDGE_STEP, FLARE_STEP, FLAT_SHARE, HOLDER_BLUR, LINE_BIN, MIN_PIXELS, MIN_SAMPLED,
    OPAQUE_MAX_SHARE, OPAQUE_STEP, REBATE_BAND, Rect, auto_level, auto_line_stats_bytes,
};
pub(crate) use auto::{AutoInput, auto};

pub(crate) use plan::adobe_to_working;
pub use plan::{ConversionPlan, ConversionTrace};
pub use reference::{HEADROOM, RANGE, U_MAX, U_MIN, reference_channel};

/// Which curve and constants a conversion was set with. A conversion with a
/// higher recipe than this was made by a newer version of the program.
pub const RECIPE: u8 = 1;
/// The least film base value: four decades below full scale.
pub const BASE_MIN: f32 = 1.0e-4;
/// The most density above the base that the black point may be set to.
pub const DENSITY_MAX: f32 = 4.0;
/// The least density between the black and the white point.
pub const MIN_SPAN: f32 = 0.05;
/// How far a balance of ±100 moves a channel's black or white point.
pub const BALANCE_DENSITY: f32 = 0.2;
/// The least scanner value that is told apart from zero (half a 16-bit step),
/// which is what the densest input reaches.
pub const V_FLOOR: f64 = 0.5 / 65535.0;

/// How far past [`Conversion::reachable_density`] a white may be read. Covers
/// last-bit differences between the platforms' `log10` (a white capped at the
/// reach on one computer must not read as past it on another); far below the
/// 0.001 read grid, so a white a real step past the reach is still refused.
/// `make_valid` still caps strictly at the reach.
pub const REACH_SLACK: f64 = 1.0e-12;

/// Read grid for the film base: values are compared in steps of this much.
const BASE_GRID: f64 = 1.0e4;
/// Read grid for densities.
const DENSITY_GRID: f64 = 1.0e3;

const CHANNELS: [&str; 3] = ["red", "green", "blue"];

/// Where the film base came from. `Estimated` keeps the "base estimated"
/// notice until the base is set another way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BaseFrom {
    #[default]
    Default,
    Border,
    Roll,
    Estimated,
    Picked,
    Preset,
}

impl BaseFrom {
    /// What a base reused from the roll setting reads as: the roll's own,
    /// where it was only estimated (an estimate does not become a
    /// measurement by being kept: S3-ENG-2), and likewise the plain default
    /// (Auto couldn't measure: that badge goes with the base), otherwise
    /// `Roll`.
    pub fn as_rolled(self) -> BaseFrom {
        match self {
            BaseFrom::Estimated => BaseFrom::Estimated,
            BaseFrom::Default => BaseFrom::Default,
            _ => BaseFrom::Roll,
        }
    }
}

/// Why a conversion breaks the rules. One read from an edits file that
/// breaks them makes the file damaged, except [`ConversionError::Newer`].
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum ConversionError {
    /// Made by a newer version of the program: not damaged.
    #[error("This conversion was made by a newer version of PhotoEditor.")]
    Newer,
    #[error("The conversion's {setting} isn't a number.")]
    NotANumber { setting: String },
    #[error("The conversion's {setting} must be from {range}.")]
    OutOfRange {
        setting: String,
        range: &'static str,
    },
    #[error("The conversion's {channel} black point must not be below zero.")]
    BlackBelowZero { channel: &'static str },
    #[error(
        "The conversion's {channel} white point must be at least {MIN_SPAN} above its black point."
    )]
    Span { channel: &'static str },
    #[error("The conversion's {channel} white point is further than the film can reach.")]
    Unreachable { channel: &'static str },
}

/// The settings of the negative conversion (recipe 1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Conversion {
    /// Which curve and constants this was set with, 1..=[`RECIPE`].
    pub recipe: u8,
    /// Off: the raw negative as the scanner recorded it.
    pub on: bool,
    /// The film base, linear scanner value per channel, [`BASE_MIN`]..=1
    /// (grey: channel 0).
    pub base: [f32; 3],
    pub base_from: BaseFrom,
    /// Density above the base that becomes black, per channel,
    /// 0..=[`DENSITY_MAX`].
    pub shadows: [f32; 3],
    /// Density above the base that becomes white, per channel.
    pub highlights: [f32; 3],
    /// −100..=100; ±100 moves that channel's black point ±[`BALANCE_DENSITY`].
    pub shadow_balance: [f32; 3],
    /// −100..=100; the same for the white point.
    pub highlight_balance: [f32; 3],
    /// Stops, −3..=3.
    pub exposure: f32,
    /// −100..=100.
    pub contrast: f32,
}

impl Default for Conversion {
    /// On, recipe 1, base 1 ([`BaseFrom::Default`]), black 0.1 and white
    /// 2.0 in every channel, everything else 0. Written by hand so that
    /// `"conversion": {}` in a file reads as a valid conversion.
    fn default() -> Self {
        Conversion {
            recipe: RECIPE,
            on: true,
            base: [1.0; 3],
            base_from: BaseFrom::Default,
            shadows: [0.1; 3],
            highlights: [2.0; 3],
            shadow_balance: [0.0; 3],
            highlight_balance: [0.0; 3],
            exposure: 0.0,
            contrast: 0.0,
        }
    }
}

/// The density a stored point and its balance come to, in f64.
fn end(stored: f32, balance: f32) -> f64 {
    f64::from(stored) + f64::from(balance) / 100.0 * f64::from(BALANCE_DENSITY)
}

/// Whole steps of `1/grid` from `from` up to `to`, rounded: how far apart
/// two values are on the read grid.
fn grid_steps(from: f64, to: f64, grid: f64) -> f64 {
    ((to - from) * grid).round()
}

fn setting(field: &str, c: usize) -> String {
    format!("{} {field}", CHANNELS[c])
}

fn finite(value: f32, name: impl FnOnce() -> String) -> Result<(), ConversionError> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(ConversionError::NotANumber { setting: name() })
    }
}

fn in_range(
    value: f32,
    range: std::ops::RangeInclusive<f32>,
    text: &'static str,
    name: impl Fn() -> String,
) -> Result<(), ConversionError> {
    finite(value, &name)?;
    if range.contains(&value) {
        Ok(())
    } else {
        Err(ConversionError::OutOfRange {
            setting: name(),
            range: text,
        })
    }
}

fn fix(value: &mut f32, default: f32, range: std::ops::RangeInclusive<f32>) {
    *value = if value.is_finite() {
        value.clamp(*range.start(), *range.end())
    } else {
        default
    };
}

impl Conversion {
    /// The base kept (and where it came from); black at 0.1 and white at
    /// 2.0 above it in every channel; nothing else. Made valid, so it is
    /// valid even on a base too dense for a white of 2.0.
    pub fn neutral(base: [f32; 3], base_from: BaseFrom) -> Self {
        let mut conversion = Conversion {
            base,
            base_from,
            ..Conversion::default()
        };
        conversion.make_valid();
        conversion
    }

    /// The densest value any input reaches for this base: the density of a
    /// scanner value of [`V_FLOOR`], in f64 from the stored f32 base. Written
    /// as a difference of two logs, as the renderer works it out.
    /// `c` is 0, 1 or 2 (a larger one counts as 2).
    pub fn reachable_density(&self, c: usize) -> f64 {
        f64::from(self.base[c.min(2)]).log10() - V_FLOOR.log10()
    }

    /// The black and white densities channel `c` really uses: the stored
    /// points moved by their balances, in f64 from the stored f32 values.
    /// The renderer takes them from here, so that what [`Conversion::validate`]
    /// accepts is what is drawn, to the last bit. `c` is 0, 1 or 2 (a larger
    /// one counts as 2).
    pub fn effective_ends(&self, c: usize) -> (f64, f64) {
        let c = c.min(2);
        (
            end(self.shadows[c], self.shadow_balance[c]),
            end(self.highlights[c], self.highlight_balance[c]),
        )
    }

    /// Whether channel `c`'s black and white points keep the rules, with the
    /// balances applied: black not below zero and white at least
    /// [`MIN_SPAN`] above it, both compared on the read grid (steps of
    /// 0.001, rounded: a value the grid cannot tell from the limit passes,
    /// and nothing has to sit on the grid); and white no denser than
    /// [`Conversion::reachable_density`] (plus [`REACH_SLACK`], and no read grid), because a
    /// white past it is a white no input can reach.
    fn check_ends(&self, c: usize) -> Result<(), ConversionError> {
        let channel = CHANNELS[c];
        let (lo, hi) = self.effective_ends(c);
        if grid_steps(0.0, lo, DENSITY_GRID) < 0.0 {
            return Err(ConversionError::BlackBelowZero { channel });
        }
        if grid_steps(lo, hi, DENSITY_GRID) < grid_steps(0.0, f64::from(MIN_SPAN), DENSITY_GRID) {
            return Err(ConversionError::Span { channel });
        }
        if hi > self.reachable_density(c) + REACH_SLACK {
            return Err(ConversionError::Unreachable { channel });
        }
        Ok(())
    }

    /// The rules every conversion keeps; one read from a file is refused if
    /// it breaks any of them. The recipe is 1..=[`RECIPE`] (0 is invalid; a
    /// higher one is [`ConversionError::Newer`], checked before anything
    /// else, and is not damage). Every number is finite and: the base is
    /// [`BASE_MIN`]..=1 (read grid 0.0001); black points 0..=[`DENSITY_MAX`];
    /// balances −100..=100; exposure −3..=3; contrast −100..=100. Per
    /// channel, with the balances applied: see the black and white rules
    /// above. The white's reach is exact, with no tolerance.
    pub fn validate(&self) -> Result<(), ConversionError> {
        if self.recipe > RECIPE {
            return Err(ConversionError::Newer);
        }
        if self.recipe == 0 {
            return Err(ConversionError::OutOfRange {
                setting: "recipe".into(),
                range: "1 up",
            });
        }
        for c in 0..3 {
            let base = self.base[c];
            finite(base, || setting("film base", c))?;
            let bounds = grid_steps(f64::from(BASE_MIN), f64::from(base), BASE_GRID) >= 0.0
                && grid_steps(f64::from(base), 1.0, BASE_GRID) >= 0.0;
            if !bounds {
                return Err(ConversionError::OutOfRange {
                    setting: setting("film base", c),
                    range: "0.0001 to 1",
                });
            }
            in_range(self.shadows[c], 0.0..=DENSITY_MAX, "0 to 4", || {
                setting("black point", c)
            })?;
            finite(self.highlights[c], || setting("white point", c))?;
            in_range(
                self.shadow_balance[c],
                -100.0..=100.0,
                "-100 to 100",
                || setting("black balance", c),
            )?;
            in_range(
                self.highlight_balance[c],
                -100.0..=100.0,
                "-100 to 100",
                || setting("white balance", c),
            )?;
        }
        in_range(self.exposure, -3.0..=3.0, "-3 to 3", || {
            "exposure".to_string()
        })?;
        in_range(self.contrast, -100.0..=100.0, "-100 to 100", || {
            "contrast".to_string()
        })?;
        for c in 0..3 {
            self.check_ends(c)?;
        }
        Ok(())
    }

    /// The nearest valid conversion: a number that isn't finite takes its
    /// default; the rest is clamped into range; a recipe of 0 or above
    /// [`RECIPE`] becomes [`RECIPE`]. Then, per channel, with the balances
    /// applied: a white past [`Conversion::reachable_density`] has its
    /// stored white set to the largest f32 whose effective white is at or
    /// below it; a black below zero is raised to zero; and a black less than
    /// [`MIN_SPAN`] under the white is moved down to that (or, where it
    /// cannot go lower, the white moves up). Uses `validate`'s own rules
    /// (including its read grid), so whatever `validate` accepts comes back
    /// unchanged, and making valid twice is making valid once.
    pub fn make_valid(&mut self) {
        let default = Conversion::default();
        if self.recipe == 0 || self.recipe > RECIPE {
            self.recipe = RECIPE;
        }
        for c in 0..3 {
            // The base's grid tolerance is kept: a base `validate` accepts
            // is not touched.
            if !self.base[c].is_finite() {
                self.base[c] = default.base[c];
            } else if grid_steps(f64::from(BASE_MIN), f64::from(self.base[c]), BASE_GRID) < 0.0 {
                self.base[c] = BASE_MIN;
            } else if grid_steps(f64::from(self.base[c]), 1.0, BASE_GRID) < 0.0 {
                self.base[c] = 1.0;
            }
            fix(&mut self.shadows[c], default.shadows[c], 0.0..=DENSITY_MAX);
            // A white point can be as dense as the densest base allows.
            fix(
                &mut self.highlights[c],
                default.highlights[c],
                -1.0e6..=1.0e6,
            );
            fix(&mut self.shadow_balance[c], 0.0, -100.0..=100.0);
            fix(&mut self.highlight_balance[c], 0.0, -100.0..=100.0);
        }
        fix(&mut self.exposure, 0.0, -3.0..=3.0);
        fix(&mut self.contrast, 0.0, -100.0..=100.0);
        for c in 0..3 {
            self.make_ends_valid(c);
        }
    }

    fn make_ends_valid(&mut self, c: usize) {
        if self.check_ends(c).is_ok() {
            return;
        }
        let reach = self.reachable_density(c);
        let black_balance = f64::from(self.shadow_balance[c]) / 100.0 * f64::from(BALANCE_DENSITY);
        let white_balance =
            f64::from(self.highlight_balance[c]) / 100.0 * f64::from(BALANCE_DENSITY);
        // The least black the stored black allows: not below zero, and not
        // below what the balance adds to a black of zero.
        let least_black = black_balance.max(0.0);
        let span = f64::from(MIN_SPAN);

        // The white: not past the reach, and not so low that no black can
        // sit a span under it.
        let lowest_white = least_black + span;
        if self.effective_white(c) < lowest_white {
            self.highlights[c] = (lowest_white - white_balance) as f32;
            while self.effective_white(c) < lowest_white {
                self.highlights[c] = self.highlights[c].next_up();
            }
        }
        if self.effective_white(c) > reach {
            let mut white = (reach - white_balance) as f32;
            while end(white, self.highlight_balance[c]) > reach {
                white = white.next_down();
            }
            // The largest that stays at or below the reach.
            while end(white.next_up(), self.highlight_balance[c]) <= reach {
                white = white.next_up();
            }
            self.highlights[c] = white;
        }

        // The black: not below zero, and a span under the white. Moved only
        // as far as that takes.
        if self.check_ends(c).is_err() {
            let (low, white) = self.effective_ends(c);
            let wanted = low.max(0.0).min(white - span).max(least_black);
            let mut black = ((wanted - black_balance) as f32).clamp(0.0, DENSITY_MAX);
            // Rounding to f32 can leave it just short: step until both
            // rules hold.
            for _ in 0..64 {
                self.shadows[c] = black;
                if self.check_ends(c).is_ok() {
                    break;
                }
                black = if self.effective_black(c) < 0.0 {
                    black.next_up()
                } else {
                    black.next_down().max(0.0)
                };
            }
        }
    }

    fn effective_black(&self, c: usize) -> f64 {
        self.effective_ends(c).0
    }

    fn effective_white(&self, c: usize) -> f64 {
        self.effective_ends(c).1
    }
}
