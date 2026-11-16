//! The fast display path (stage 2, Task 9; plan A4, R-C17, S2-M5): working
//! data to a matrix-and-curves screen profile with a 3 × 3 matrix and the
//! screen's inverse curves from tables, in place of Little CMS's float
//! transform.
//!
//! **Its promise.** Before rounding, every value is within half an 8-bit
//! step of [`FromWorking`]'s; after rounding and dither, every displayed
//! 8-bit value is within 1 of the Little CMS path's. It is for the screen
//! only: exports and previews never use it. [`FastDisplay::new`] makes sure
//! of the first in two ways before the path is used, and refuses the screen
//! ([`Refusal::TooFar`]) if either finds more than half a step:
//! - **a bound, worked out**: the most each curve table can differ from
//!   Little CMS's own inverse, for screen light that the two paths see
//!   alike to float rounding (`Curve::bound`). A sampled curve with a flat
//!   stretch or a clipped white, or a parametric one whose pieces jump
//!   where they meet, is refused here, whatever the probes would find;
//! - **probes**: the whole path against [`FromWorking`] on a grid over
//!   -0.1..=1.2 and on neutrals whose screen light lands where the curves
//!   turn or jump.
//!
//! The matrix is the same one Little CMS uses, worked out here in f32 and
//! there in f64, so the screen light differs by the last bits of f32; for a
//! curve with no straight part at black (a plain power), that can move a
//! dark channel made from large opposite terms by a few hundredths of a
//! step, which the bound does not count.
//!
//! **Which screens.** RGB profiles of matrix and curves only, with no
//! lookup tables (Little CMS would use those instead), whose black is zero
//! (so black-point compensation is a no-op). The curves may be parametric
//! (`para`, or a `curv` gamma) or sampled (`curv` points).
//!
//! **The same on every system** (the display tiles' identity hashes are
//! shared by the Mac and Windows). Per pixel there is only plain `f32` and
//! `f64` arithmetic and integer work, which IEEE 754 and Rust fix exactly;
//! no `powf`, `exp`, `ln` or `cbrt`. The tables are built once:
//! - a **sampled** curve is inverted exactly as Little CMS inverts it
//!   (`cmsReverseToneCurveEx`, 4096 16-bit points) and looked up exactly as
//!   it looks it up (`cmsEvalToneCurveFloat`: the input rounded to 16 bits,
//!   interpolated in 16-bit fixed point), in plain arithmetic, so the
//!   curve step gives the same numbers as Little CMS's own;
//! - a **parametric** curve's inverse is worked out in f64 at 64 points an
//!   octave from 2^-32 to 1, by Little CMS's own inverse formulas, and
//!   each point rounded once to f32. That uses `powf`, but only while the
//!   table is built, and a last-bit difference in an f64 `powf` almost
//!   never survives the rounding to f32. Between the points the value is
//!   interpolated linearly, from the bits of the input.

use std::sync::{Arc, Mutex, PoisonError};

use crate::profiles::{IccProfile, Space};
use crate::transform::{Ch, FromWorking, make_neutrals_exact, rgb, rgb_mut};

/// The most the fast path may differ from Little CMS before rounding, in
/// 8-bit steps: half of one.
const ALLOWED_STEPS: f32 = 0.5;

/// Why a screen profile can't take the fast display path.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum Refusal {
    #[error("the screen's profile isn't an RGB profile")]
    NotRgb,
    #[error("the screen's profile isn't made of a matrix and curves")]
    NotMatrixAndCurves,
    #[error("the screen's profile uses lookup tables")]
    LookupTables,
    #[error("the screen's profile has a black that isn't zero")]
    BlackNotZero,
    #[error("the screen's profile has a curve of a kind the fast path can't invert")]
    Curves,
    #[error("the fast path came {steps:.2} of an 8-bit step from Little CMS (at most 0.5 allowed)")]
    TooFar { steps: f32 },
}

/// The fast display path for one screen profile and one kind of working
/// data (grey or RGB). Output is always RGB, in 0..=1, as
/// [`FromWorking::apply`] gives.
pub struct FastDisplay {
    src: Ch,
    /// Working RGB to the screen's linear RGB, row by row.
    matrix: [[f64; 3]; 3],
    /// The same, in f32, as used per pixel.
    matrix32: [[f32; 3]; 3],
    /// Working grey (linear luminance) to the screen's linear RGB.
    grey: [f64; 3],
    grey32: [f32; 3],
    curves: [Inverse; 3],
}

impl std::fmt::Debug for FastDisplay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FastDisplay")
            .field("src", &self.src)
            .field("matrix", &self.matrix)
            .field("grey", &self.grey)
            .finish_non_exhaustive()
    }
}

impl FastDisplay {
    /// The fast path for working data of kind `src` to the screen profile
    /// `display`, or why not. Checks itself against [`FromWorking`] before
    /// it is returned.
    pub fn new(display: &IccProfile, src: Ch) -> Result<Self, Refusal> {
        Self::new_within(display, src, ALLOWED_STEPS)
    }

    /// [`FastDisplay::new`], allowed `steps` of an 8-bit step from Little
    /// CMS instead of half of one. For tests.
    #[doc(hidden)]
    pub fn new_within(display: &IccProfile, src: Ch, steps: f32) -> Result<Self, Refusal> {
        let allowed = steps / 255.0;
        if display.space() != Space::Rgb {
            return Err(Refusal::NotRgb);
        }
        let screen = MatrixAndCurves::read(display.bytes())?;
        let working = MatrixAndCurves::read(IccProfile::working_rgb().bytes())
            .map_err(|_| Refusal::NotMatrixAndCurves)?;
        let to_screen = invert(&screen.colorants).ok_or(Refusal::NotMatrixAndCurves)?;
        let matrix = product(&to_screen, &working.colorants);
        let grey = apply_f64(&to_screen, D50);
        let mut curves = Vec::with_capacity(3);
        let mut bound = 0.0f64;
        let mut breaks = Vec::new();
        for curve in &screen.curves {
            if !curve.black_is_zero() {
                return Err(Refusal::BlackNotZero);
            }
            let inverse = curve.inverse()?;
            let (worst, at) = curve.bound(&inverse);
            bound = bound.max(worst);
            breaks.extend(at);
            curves.push(inverse);
        }
        // The worst the curves allow, worked out, not sampled (review I1).
        if bound * 255.0 > f64::from(steps) {
            return Err(Refusal::TooFar {
                steps: (bound * 255.0) as f32,
            });
        }
        let Ok(curves) = <[Inverse; 3]>::try_from(curves) else {
            unreachable!("three curves were read")
        };
        let fast = FastDisplay {
            src,
            matrix,
            matrix32: matrix.map(|row| row.map(|v| v as f32)),
            grey,
            grey32: grey.map(|v| v as f32),
            curves,
        };
        let worst = fast.worst_against_little_cms(display, &breaks);
        if worst > allowed {
            return Err(Refusal::TooFar {
                steps: worst * 255.0,
            });
        }
        Ok(fast)
    }

    /// [`FastDisplay::new`], kept for the process: the last few screens
    /// asked for are remembered, so a new renderer (a new photo) doesn't
    /// build and check the path again. Built under the lock, so tiles drawn
    /// at once wait for one build rather than each making its own.
    pub fn shared(display: &IccProfile, src: Ch) -> Result<Arc<Self>, Refusal> {
        type Built = (u64, Ch, Result<Arc<FastDisplay>, Refusal>);
        static BUILT: Mutex<Vec<Built>> = Mutex::new(Vec::new());
        const REMEMBERED: usize = 4;
        // Each entry is added whole, so the list is sound even if a build
        // panicked while holding the lock.
        let mut built = BUILT.lock().unwrap_or_else(PoisonError::into_inner);
        let key = display.hash();
        if let Some(at) = built.iter().position(|(h, c, _)| *h == key && *c == src) {
            let entry = built.remove(at);
            let result = entry.2.clone();
            built.push(entry);
            return result;
        }
        let result = FastDisplay::new(display, src).map(Arc::new);
        if built.len() >= REMEMBERED {
            drop(built.remove(0));
        }
        built.push((key, src, result.clone()));
        result
    }

    /// Working data (1 value a pixel for grey, 3 interleaved for RGB) to
    /// the screen's encoded RGB in 0..=1. A value that isn't a number
    /// gives 0. As [`FromWorking::apply`], grey comes out with exactly
    /// equal channels where they differ only by float rounding.
    ///
    /// # Panics
    /// If the slices do not hold the same number of pixels.
    pub fn apply(&self, src: &[f32], dst: &mut [f32]) {
        let out = rgb_mut(dst);
        match self.src {
            Ch::Rgb => {
                let pixels = rgb(src);
                assert_eq!(pixels.len(), out.len(), "pixel counts differ");
                for (px, o) in pixels.iter().zip(out.iter_mut()) {
                    let [r, g, b] = *px;
                    for ((v, [m0, m1, m2]), curve) in
                        o.iter_mut().zip(&self.matrix32).zip(&self.curves)
                    {
                        *v = curve.eval(m0 * r + m1 * g + m2 * b);
                    }
                }
            }
            Ch::Gray => {
                assert_eq!(src.len(), out.len(), "pixel counts differ");
                for (y, o) in src.iter().zip(out.iter_mut()) {
                    for ((v, w), curve) in o.iter_mut().zip(&self.grey32).zip(&self.curves) {
                        *v = curve.eval(w * y);
                    }
                }
                make_neutrals_exact(out);
            }
        }
    }

    /// The largest difference from Little CMS on a grid of probes over
    /// -0.1..=1.2 (33³ for RGB, 4097 values for grey), and on neutrals
    /// whose screen light lands on each of `breaks` (where the curves turn
    /// or jump).
    fn worst_against_little_cms(&self, display: &IccProfile, breaks: &[f64]) -> f32 {
        let Ok(exact) = FromWorking::new(display, self.src, Ch::Rgb) else {
            return f32::INFINITY;
        };
        let at = |i: usize, n: usize| -0.1 + 1.3 * i as f32 / (n - 1) as f32;
        let src: Vec<f32> = match self.src {
            Ch::Gray => (0..4097).map(|i| at(i, 4097)).collect(),
            Ch::Rgb => {
                const N: usize = 33;
                let mut v = Vec::with_capacity(N * N * N * 3);
                for r in 0..N {
                    for g in 0..N {
                        for b in 0..N {
                            v.extend([at(r, N), at(g, N), at(b, N)]);
                        }
                    }
                }
                v
            }
        };
        let mut src = src;
        let to_working = invert(&self.matrix);
        for &light in breaks {
            match (self.src, &to_working) {
                (Ch::Gray, _) => src.push((light / self.grey[1]) as f32),
                (Ch::Rgb, Some(m)) => src.extend(apply_f64(m, [light; 3]).map(|v| v as f32)),
                (Ch::Rgb, None) => {}
            }
        }
        let pixels = match self.src {
            Ch::Gray => src.len(),
            Ch::Rgb => src.len() / 3,
        };
        let mut fast = vec![0.0f32; pixels * 3];
        let mut lcms = vec![0.0f32; pixels * 3];
        self.apply(&src, &mut fast);
        exact.apply(&src, &mut lcms);
        fast.iter()
            .zip(&lcms)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max)
    }
}

/// Little CMS's D50 (`cmsD50X`, `cmsD50Y`, `cmsD50Z`): where it puts a
/// grey profile's white in XYZ.
const D50: [f64; 3] = [0.9642, 1.0, 0.8249];

// ------------------------------------------------------------ the curves

/// One channel's inverse curve, screen light to the screen's encoded value.
enum Inverse {
    /// Little CMS's own inverse of a sampled curve: 4096 16-bit points.
    Sampled(Box<[u16]>),
    /// The inverse of a parametric curve at [`OCTAVE_POINTS`] points an
    /// octave, from 2^-[`OCTAVES`] to 1. Below the first point the
    /// inverse is taken as a straight line to zero.
    Octaves { points: Box<[f32]>, slope: f32 },
}

/// How many octaves below 1 the parametric tables cover.
const OCTAVES: u32 = 32;
/// Points an octave: the mantissa's top 6 bits pick the point.
const POINT_BITS: u32 = 6;
const OCTAVE_POINTS: u32 = 1 << POINT_BITS;
/// The bits of the smallest point, 2^-32.
const LOWEST: u32 = (127 - OCTAVES) << 23;
/// The mantissa bits below those that pick the point.
const REST_BITS: u32 = 23 - POINT_BITS;

/// The f32 at point `i` of an octave table.
fn octave_point(i: u32) -> f32 {
    f32::from_bits(LOWEST + (i << REST_BITS))
}

impl Inverse {
    #[inline(always)]
    fn eval(&self, v: f32) -> f32 {
        // Negative, zero and NaN all give black; above 1, the top.
        let v = if v > 0.0 { v.min(1.0) } else { 0.0 };
        match self {
            Inverse::Sampled(table) => sampled_eval(table, v),
            Inverse::Octaves { points, slope } => {
                let bits = v.to_bits();
                let out = if bits < LOWEST {
                    v * slope
                } else if v >= 1.0 {
                    points[points.len() - 1]
                } else {
                    let pos = bits - LOWEST;
                    let i = (pos >> REST_BITS) as usize;
                    let frac =
                        (pos & ((1 << REST_BITS) - 1)) as f32 * (1.0 / (1 << REST_BITS) as f32);
                    let (a, b) = (points[i], points[i + 1]);
                    a + (b - a) * frac
                };
                out.clamp(0.0, 1.0)
            }
        }
    }
}

/// A screen curve as the profile gives it.
#[derive(Debug)]
enum Curve {
    /// `curv` points, 2 or more.
    Sampled(Vec<u16>),
    /// Little CMS's parametric type (1 to 5) and its parameters.
    Parametric(i32, Vec<f64>),
}

impl Curve {
    /// Light at encoded value 0 is 0.
    fn black_is_zero(&self) -> bool {
        match self {
            Curve::Sampled(points) => points[0] == 0,
            Curve::Parametric(kind, p) => parametric(*kind, p, 0.0) == 0.0,
        }
    }

    /// The most `inverse` can be from Little CMS's own inverse, in screen
    /// values (1 is full), for inputs Little CMS and the fast path see
    /// alike to f32 rounding; and screen-light values where the curve
    /// turns or jumps, for the probes.
    ///
    /// - **Sampled**: both use the same 4096-point table and the same
    ///   lookup, so they differ only where the matrix's last bits make the
    ///   input round to the neighbouring 16-bit value: one step of input
    ///   moves the output by at most a sixteenth of the largest step
    ///   between neighbouring points (4096 points over 65536 inputs), plus
    ///   the lookup's rounding. A flat stretch or a clipped white makes a
    ///   large step, and so a large bound.
    /// - **Parametric**: the table is checked against the exact inverse
    ///   at four places in every interval and below the first point (the
    ///   largest difference counted twice, for what may lie between the
    ///   places checked), and at every f32 either side of where the
    ///   curve's two pieces meet, where they may jump (counted once: the
    ///   jump's error is largest right there).
    fn bound(&self, inverse: &Inverse) -> (f64, Vec<f64>) {
        match (self, inverse) {
            (Curve::Sampled(_), Inverse::Sampled(table)) => {
                let jumps: Vec<u16> = table.windows(2).map(|w| w[0].abs_diff(w[1])).collect();
                let biggest = jumps.iter().copied().max().unwrap_or(0);
                let bound = (f64::from(biggest) / 16.0 + 2.0) / 65535.0;
                // Probes either side of the eight biggest steps.
                let mut order: Vec<usize> = (0..jumps.len()).collect();
                order.sort_by_key(|&i| std::cmp::Reverse(jumps[i]));
                let breaks = order
                    .iter()
                    .take(8)
                    .flat_map(|&i| {
                        let at = i as f64 * 65535.0 / 4095.0;
                        [at - 1.0, at, at + 1.0, at + 16.0, at + 17.0].map(|w| w / 65535.0)
                    })
                    .collect();
                (bound, breaks)
            }
            (Curve::Parametric(kind, p), Inverse::Octaves { .. }) => {
                let exact = |x: f32| parametric(-kind, p, f64::from(x)).clamp(0.0, 1.0);
                let off = |x: f32| (f64::from(inverse.eval(x)) - exact(x)).abs();
                let mut worst = 0.0f64;
                for i in 0..OCTAVES * OCTAVE_POINTS {
                    for k in [1u32, 3, 5, 7] {
                        let bits = LOWEST + (i << REST_BITS) + (k << (REST_BITS - 3));
                        worst = worst.max(off(f32::from_bits(bits)));
                    }
                }
                for shift in [33, 36, 40, 50] {
                    worst = worst.max(off(2.0f32.powi(-shift)));
                }
                let knee = match kind {
                    3 => Some(p[3]),
                    4 => {
                        let e = p[1] * p[4] + p[2];
                        Some(if e < 0.0 { 0.0 } else { e.powf(p[0]) })
                    }
                    5 => Some(p[3] * p[4] + p[6]),
                    _ => None,
                };
                // Where the pieces meet, every f32 either side is checked:
                // a jump there is spread over the interval holding it, and
                // is largest right at it, so this part needs no margin.
                let mut at_knee = 0.0f64;
                let mut breaks = Vec::new();
                if let Some(knee) = knee.filter(|k| *k > 0.0 && *k < 1.0) {
                    let first = (knee as f32).to_bits().saturating_sub(4);
                    for x in (first..).take(9).map(f32::from_bits) {
                        at_knee = at_knee.max(off(x));
                        breaks.push(f64::from(x));
                    }
                }
                ((2.0 * worst).max(at_knee), breaks)
            }
            // Each kind of curve has its own kind of inverse.
            _ => (f64::INFINITY, Vec::new()),
        }
    }

    fn inverse(&self) -> Result<Inverse, Refusal> {
        match self {
            Curve::Sampled(points) => Ok(Inverse::Sampled(reverse_sampled(points))),
            Curve::Parametric(kind, p) => {
                let points: Vec<f32> = (0..=OCTAVES * OCTAVE_POINTS)
                    .map(|i| parametric(-kind, p, f64::from(octave_point(i))) as f32)
                    .collect();
                if points.iter().any(|v| !v.is_finite()) || points.windows(2).any(|w| w[1] < w[0]) {
                    return Err(Refusal::Curves);
                }
                let slope = points[0] / octave_point(0);
                Ok(Inverse::Octaves {
                    points: points.into(),
                    slope,
                })
            }
        }
    }
}

/// Little CMS's parametric curves (`DefaultEvalParametricFn`), types 1 to
/// 5 and their inverses -1 to -5, for `r` in 0..=1, in the same steps.
fn parametric(kind: i32, p: &[f64], r: f64) -> f64 {
    const TOLERANCE: f64 = 0.0001;
    let tiny = |v: f64| v.abs() < TOLERANCE;
    match kind {
        1 => r.powf(p[0]),
        -1 => {
            if tiny(p[0]) {
                f64::INFINITY
            } else {
                r.powf(1.0 / p[0])
            }
        }
        2 => {
            if tiny(p[1]) {
                return 0.0;
            }
            let disc = -p[2] / p[1];
            let e = p[1] * r + p[2];
            if r >= disc && e > 0.0 {
                e.powf(p[0])
            } else {
                0.0
            }
        }
        -2 => {
            if tiny(p[0]) || tiny(p[1]) {
                return 0.0;
            }
            let v = (r.powf(1.0 / p[0]) - p[2]) / p[1];
            v.max(0.0)
        }
        3 => {
            if tiny(p[1]) {
                return 0.0;
            }
            let disc = (-p[2] / p[1]).max(0.0);
            if r >= disc {
                let e = p[1] * r + p[2];
                if e > 0.0 { e.powf(p[0]) + p[3] } else { 0.0 }
            } else {
                p[3]
            }
        }
        -3 => {
            if tiny(p[0]) || tiny(p[1]) {
                return 0.0;
            }
            if r >= p[3] {
                let e = r - p[3];
                if e > 0.0 {
                    (e.powf(1.0 / p[0]) - p[2]) / p[1]
                } else {
                    0.0
                }
            } else {
                -p[2] / p[1]
            }
        }
        4 => {
            if r >= p[4] {
                let e = p[1] * r + p[2];
                if e > 0.0 { e.powf(p[0]) } else { 0.0 }
            } else {
                r * p[3]
            }
        }
        -4 => {
            let e = p[1] * p[4] + p[2];
            let disc = if e < 0.0 { 0.0 } else { e.powf(p[0]) };
            if r >= disc {
                if tiny(p[0]) || tiny(p[1]) {
                    0.0
                } else {
                    (r.powf(1.0 / p[0]) - p[2]) / p[1]
                }
            } else if tiny(p[3]) {
                0.0
            } else {
                r / p[3]
            }
        }
        5 => {
            if r >= p[4] {
                let e = p[1] * r + p[2];
                if e > 0.0 { e.powf(p[0]) + p[5] } else { p[5] }
            } else {
                r * p[3] + p[6]
            }
        }
        -5 => {
            let disc = p[3] * p[4] + p[6];
            if r >= disc {
                let e = r - p[5];
                if e < 0.0 || tiny(p[0]) || tiny(p[1]) {
                    0.0
                } else {
                    (e.powf(1.0 / p[0]) - p[2]) / p[1]
                }
            } else if tiny(p[3]) {
                0.0
            } else {
                (r - p[6]) / p[3]
            }
        }
        _ => f64::NAN,
    }
}

/// Points in Little CMS's inverse of a sampled curve.
const REVERSED_POINTS: usize = 4096;

/// `cmsReverseToneCurveEx(4096, …)` for a sampled curve, step for step.
fn reverse_sampled(points: &[u16]) -> Box<[u16]> {
    let n = points.len();
    let ascending = points[0] <= points[n - 1];
    let last = (REVERSED_POINTS - 1) as f64;
    let (mut a, mut b) = (0.0f64, 0.0f64);
    let mut out = vec![0u16; REVERSED_POINTS];
    for (i, slot) in out.iter_mut().enumerate() {
        let y = i as f64 * 65535.0 / last;
        if let Some(j) = interval(y, points) {
            let x1 = f64::from(points[j]);
            let x2 = f64::from(points[j + 1]);
            let y1 = (j as f64 * 65535.0) / (n - 1) as f64;
            let y2 = ((j + 1) as f64 * 65535.0) / (n - 1) as f64;
            if x1 == x2 {
                *slot = saturate_word(if ascending { y2 } else { y1 });
                continue;
            }
            a = (y2 - y1) / (x2 - x1);
            b = y2 - a * x2;
        }
        *slot = saturate_word(a * y + b);
    }
    out.into()
}

/// `GetInterval`: the segment of `points` holding `y`, searched from the
/// top for an ascending curve and from the bottom otherwise.
fn interval(y: f64, points: &[u16]) -> Option<usize> {
    let segments = points.len() - 1;
    let holds = |i: usize| {
        let (y0, y1) = (f64::from(points[i]), f64::from(points[i + 1]));
        if y0 <= y1 {
            y >= y0 && y <= y1
        } else {
            y >= y1 && y <= y0
        }
    };
    if points[0] < points[segments] {
        (0..segments).rev().find(|&i| holds(i))
    } else {
        (0..segments).find(|&i| holds(i))
    }
}

/// `_cmsQuickSaturateWord`: rounds to 0..=65535, by Little CMS's own floor.
fn saturate_word(d: f64) -> u16 {
    let d = d + 0.5;
    if d <= 0.0 {
        return 0;
    }
    if d >= 65535.0 {
        return 0xffff;
    }
    // `_cmsQuickFloorWord`, by way of `_cmsQuickFloor`'s magic number.
    let magic = 68_719_476_736.0 * 1.5;
    let floor = ((d - 32767.0) + magic).to_bits() as u32 as i32 >> 16;
    (floor as u16).wrapping_add(32767)
}

/// `cmsEvalToneCurveFloat` on a 16-bit table: the input rounded to 16 bits,
/// `LinLerp1D`, and the result over 65535.
#[inline(always)]
fn sampled_eval(table: &[u16], v: f32) -> f32 {
    let w = saturate_word(f64::from(v) * 65535.0);
    let domain = (table.len() - 1) as u32;
    let out = if w == 0xffff {
        table[domain as usize]
    } else {
        let val3 = domain * u32::from(w);
        let val3 = val3 + (val3 + 0x7fff) / 0xffff;
        let cell = (val3 >> 16) as usize;
        let rest = val3 & 0xffff;
        let (y0, y1) = (u32::from(table[cell]), u32::from(table[cell + 1]));
        let dif = y1.wrapping_sub(y0).wrapping_mul(rest).wrapping_add(0x8000);
        ((dif >> 16).wrapping_add(y0)) as u16
    };
    (f64::from(out) / 65535.0) as f32
}

// ------------------------------------------------------ reading the profile

/// The parts of an RGB matrix-and-curves profile the fast path uses.
#[derive(Debug)]
struct MatrixAndCurves {
    /// Device RGB to XYZ: the colorants as columns.
    colorants: [[f64; 3]; 3],
    curves: [Curve; 3],
}

/// Tags whose presence makes Little CMS use lookup tables, not the matrix.
const LOOKUP_TAGS: [&[u8; 4]; 14] = [
    b"A2B0", b"A2B1", b"A2B2", b"B2A0", b"B2A1", b"B2A2", b"D2B0", b"D2B1", b"D2B2", b"D2B3",
    b"B2D0", b"B2D1", b"B2D2", b"B2D3",
];

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn be_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

/// An s15Fixed16Number, exactly.
fn s15(bytes: &[u8], at: usize) -> Option<f64> {
    Some(f64::from(be_u32(bytes, at)? as i32) / 65536.0)
}

impl MatrixAndCurves {
    fn read(bytes: &[u8]) -> Result<Self, Refusal> {
        let bad = Refusal::NotMatrixAndCurves;
        if bytes.get(16..20) != Some(b"RGB ") {
            return Err(Refusal::NotRgb);
        }
        if bytes.get(20..24) != Some(b"XYZ ") {
            return Err(bad);
        }
        let count = be_u32(bytes, 128).ok_or(bad.clone())? as usize;
        if count > (bytes.len().saturating_sub(132)) / 12 {
            return Err(bad);
        }
        let mut tags = Vec::with_capacity(count);
        for i in 0..count {
            let at = 132 + 12 * i;
            let sig = &bytes[at..at + 4];
            let offset = be_u32(bytes, at + 4).ok_or(bad.clone())? as usize;
            let size = be_u32(bytes, at + 8).ok_or(bad.clone())? as usize;
            let data = bytes
                .get(offset..offset.checked_add(size).ok_or(bad.clone())?)
                .ok_or(bad.clone())?;
            tags.push((sig, data));
        }
        if tags
            .iter()
            .any(|(sig, _)| LOOKUP_TAGS.iter().any(|t| *sig == &t[..]))
        {
            return Err(Refusal::LookupTables);
        }
        let tag = |name: &[u8; 4]| {
            tags.iter()
                .find(|(sig, _)| *sig == &name[..])
                .map(|(_, data)| *data)
        };
        let xyz = |name: &[u8; 4]| -> Option<[f64; 3]> {
            let data = tag(name)?;
            if data.get(0..4) != Some(b"XYZ ") {
                return None;
            }
            Some([s15(data, 8)?, s15(data, 12)?, s15(data, 16)?])
        };
        let [r, g, b] = [xyz(b"rXYZ"), xyz(b"gXYZ"), xyz(b"bXYZ")];
        let (Some(r), Some(g), Some(b)) = (r, g, b) else {
            return Err(bad);
        };
        let colorants = [[r[0], g[0], b[0]], [r[1], g[1], b[1]], [r[2], g[2], b[2]]];
        let mut curves = Vec::with_capacity(3);
        for name in [b"rTRC", b"gTRC", b"bTRC"] {
            curves.push(read_curve(tag(name).ok_or(bad.clone())?)?);
        }
        let Ok(curves) = <[Curve; 3]>::try_from(curves) else {
            unreachable!("three curves were read")
        };
        Ok(MatrixAndCurves { colorants, curves })
    }
}

/// A `curv` or `para` tag, as Little CMS reads it.
fn read_curve(data: &[u8]) -> Result<Curve, Refusal> {
    match data.get(0..4) {
        Some(b"curv") => {
            let n = be_u32(data, 8).ok_or(Refusal::Curves)? as usize;
            match n {
                0 => Ok(Curve::Parametric(1, vec![1.0])),
                1 => {
                    let gamma = f64::from(be_u16(data, 12).ok_or(Refusal::Curves)?) / 256.0;
                    Ok(Curve::Parametric(1, vec![gamma]))
                }
                _ => {
                    if data.len() < 12 + 2 * n {
                        return Err(Refusal::Curves);
                    }
                    let points = (0..n)
                        .map(|i| be_u16(data, 12 + 2 * i).ok_or(Refusal::Curves))
                        .collect::<Result<Vec<u16>, Refusal>>()?;
                    Ok(Curve::Sampled(points))
                }
            }
        }
        Some(b"para") => {
            let kind = be_u16(data, 8).ok_or(Refusal::Curves)?;
            let count = match kind {
                0 => 1,
                1 => 3,
                2 => 4,
                3 => 5,
                4 => 7,
                _ => return Err(Refusal::Curves),
            };
            let params = (0..count)
                .map(|i| s15(data, 12 + 4 * i).ok_or(Refusal::Curves))
                .collect::<Result<Vec<f64>, Refusal>>()?;
            Ok(Curve::Parametric(i32::from(kind) + 1, params))
        }
        _ => Err(Refusal::Curves),
    }
}

// ------------------------------------------------------------- 3 × 3 sums

fn invert(m: &[[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    let c = |r: usize, k: usize| {
        let (r1, r2) = ((r + 1) % 3, (r + 2) % 3);
        let (k1, k2) = ((k + 1) % 3, (k + 2) % 3);
        m[r1][k1] * m[r2][k2] - m[r1][k2] * m[r2][k1]
    };
    let det = m[0][0] * c(0, 0) + m[0][1] * c(0, 1) + m[0][2] * c(0, 2);
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let mut inv = [[0.0; 3]; 3];
    for (r, row) in inv.iter_mut().enumerate() {
        for (k, v) in row.iter_mut().enumerate() {
            *v = c(k, r) / det;
        }
    }
    Some(inv)
}

fn product(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    for (r, row) in out.iter_mut().enumerate() {
        for (k, v) in row.iter_mut().enumerate() {
            *v = a[r][0] * b[0][k] + a[r][1] * b[1][k] + a[r][2] * b[2][k];
        }
    }
    out
}

fn apply_f64(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    m.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saturate_word_rounds_like_little_cms() {
        assert_eq!(saturate_word(-3.0), 0);
        assert_eq!(saturate_word(0.49), 0);
        assert_eq!(saturate_word(0.5), 1);
        assert_eq!(saturate_word(1234.4), 1234);
        assert_eq!(saturate_word(1234.6), 1235);
        assert_eq!(saturate_word(65534.4), 65534);
        assert_eq!(saturate_word(65534.5), 65535);
        assert_eq!(saturate_word(1e9), 65535);
    }

    #[test]
    fn a_matrix_and_its_inverse_give_the_identity() {
        let m = [[0.4, 0.35, 0.18], [0.21, 0.71, 0.07], [0.02, 0.1, 0.95]];
        let p = product(&m, &invert(&m).unwrap_or_default());
        for (r, row) in p.iter().enumerate() {
            for (k, v) in row.iter().enumerate() {
                let want = if r == k { 1.0 } else { 0.0 };
                assert!((v - want).abs() < 1e-12, "{p:?}");
            }
        }
    }

    #[test]
    fn octave_points_reach_one() {
        assert_eq!(octave_point(0), 2.0f32.powi(-32));
        assert_eq!(octave_point(OCTAVES * OCTAVE_POINTS), 1.0);
    }
}
