//! The negative conversion's formula, in f64, for one channel (recipe 1).
//! Nothing else: the plan's tables are made from [`Channel`], so a table
//! entry and [`reference_channel`] are the same arithmetic in the same order.
//!
//! ```text
//! v'  = max(v, V_FLOOR)
//! d   = log10(base) - log10(v')          density above the base
//! lo, hi = Conversion::effective_ends(c)
//! t   = (d - lo) / (hi - lo)             0 black point, 1 white point
//! u   = clamp(0.5 + (t - 0.5) 2^(contrast/50), U_MIN, U_MAX)
//! P(u) = (10^(RANGE (u-1)) - 10^-RANGE) / (1 - 10^-RANGE)         u <= 1
//! P(u) = 1 + HEADROOM (1 - exp(-S (u-1) / HEADROOM))              u > 1
//! L   = P(u) 2^exposure
//! ```

use super::{Conversion, V_FLOOR};

/// Decades of density the straight part of the curve spans: black (`u = 0`)
/// sits `RANGE` decades below white (`u = 1`) in exposure.
pub const RANGE: f64 = 2.0;
/// How far above white the shoulder reaches: one stop (`P` tends to
/// `1 + HEADROOM` and never gets there).
pub const HEADROOM: f64 = 1.0;
/// The least `u` after contrast; below it the toe stops falling.
pub const U_MIN: f64 = -2.0;
/// The most `u` after contrast; above it the shoulder stops rising.
pub const U_MAX: f64 = 6.0;

/// One channel's settings, worked out once: everything in the formula that
/// does not depend on the input.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Channel {
    /// `log10` of the base, from its f32 value in f64.
    pub(crate) log_base: f64,
    lo: f64,
    span: f64,
    k: f64,
    scale: f64,
    /// `10^-RANGE`.
    toe_floor: f64,
    /// `1 - 10^-RANGE`.
    toe_norm: f64,
    /// The shoulder's slope at `u = 1`, which is the line's.
    slope: f64,
}

/// What the formula passes through for one density.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Worked {
    pub(crate) t: f64,
    pub(crate) u: f64,
    pub(crate) l: f64,
}

impl Channel {
    /// Channel `c` (0, 1 or 2) of `conv`.
    pub(crate) fn new(conv: &Conversion, c: usize) -> Channel {
        let c = c.min(2);
        let (lo, hi) = conv.effective_ends(c);
        let toe_floor = 10f64.powf(-RANGE);
        let toe_norm = 1.0 - toe_floor;
        Channel {
            log_base: f64::from(conv.base[c]).log10(),
            lo,
            span: hi - lo,
            k: (f64::from(conv.contrast) / 50.0).exp2(),
            scale: f64::from(conv.exposure).exp2(),
            toe_floor,
            toe_norm,
            slope: RANGE * std::f64::consts::LN_10 / toe_norm,
        }
    }

    /// The density above the base of a scanner value whose `log10` (after
    /// the floor) is `log_v`.
    pub(crate) fn density(&self, log_v: f64) -> f64 {
        self.log_base - log_v
    }

    /// The density of the scanner value `v`.
    pub(crate) fn density_of(&self, v: f64) -> f64 {
        self.density(v.max(V_FLOOR).log10())
    }

    /// The formula from density `d` on.
    pub(crate) fn work_density(&self, d: f64) -> Worked {
        let t = (d - self.lo) / self.span;
        let u = (0.5 + (t - 0.5) * self.k).clamp(U_MIN, U_MAX);
        let p = if u <= 1.0 {
            (10f64.powf(RANGE * (u - 1.0)) - self.toe_floor) / self.toe_norm
        } else {
            1.0 + HEADROOM * (1.0 - (-self.slope * (u - 1.0) / HEADROOM).exp())
        };
        Worked {
            t,
            u,
            l: p * self.scale,
        }
    }
}

/// The reference for channel `c` of `conv` and scanner value `v` (0..=1, f64):
/// the linear positive value, before the matrix and any rounding.
#[doc(hidden)]
pub fn reference_channel(conv: &Conversion, c: usize, v: f64) -> f64 {
    let ch = Channel::new(conv, c);
    ch.work_density(ch.density_of(v)).l
}
