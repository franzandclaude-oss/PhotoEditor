//! The tone stage (design 4.2 [C], Task 7): one tone, built once for a
//! scan's channel count, applied to every pixel the screen, export, the
//! stored preview, the histogram and the eyedroppers see.
//!
//! **Order.** A group that doesn't count is left out:
//! 1. balance gains (linear);
//! 2. encode, unbounded: when Levels or Curves count, exactly, in f64
//!    (`encode_f64`), carried in f64 through step 3 (S2-B1-R1); otherwise
//!    the `Encoding` table;
//! 3. if Levels or Curves count: each channel's own Levels, then master
//!    Levels, then its own Curve, then the master Curve (call C6), worked
//!    out exactly for the pixel in f64, the input clamped to 0..=1;
//! 4. if saturation or vibrance count: `SaturationPlan::apply_with_tables`
//!    (perceptual in, linear out; its encodes and decodes from the tables,
//!    within the end-to-end allowance of the exact plan);
//! 5. otherwise, decode (the table);
//! 6. the black-and-white mix (to one channel);
//! 7. toning (to three).
//!
//! With nothing in steps 3 and 4 there is nothing to encode or decode, so
//! the pixel stays linear: balance alone runs unclipped (A5).
//!
//! **No lookup table for Levels and Curves** (S2-B1). Levels at a high
//! gamma rises infinitely steeply just above its input black point, and no
//! practical table can follow it. The stage holds the settings and each
//! counting curve's spline, solved once in f64 when it is built; per pixel
//! it does at most three powers and two cubics per channel.
//!
//! **The hot path.** `apply` picks, once per call, a loop made for the
//! stage's channel counts (1 or 3 in, 1 or 3 out), so each pixel is a
//! fixed-size array and a grey stage works on one value. Levels are made
//! ready in f64 when the stage is built (`LevelsPlan`), doing the same
//! operations in the same order as `levels_f64`, so the results are the
//! same bit for bit.
//!
//! `reference_tone` and `reference_levels_curves` (in `reference.rs`) are
//! the slow order written separately, straight from the definitions, for
//! the tests.

use std::sync::Arc;

use super::colour::{SaturationPlan, ToningPlan, bw_weights};
use super::encode::{Encoding, encode_f64, encode_f64_lanes};
use super::power::{LANES, power, power_lanes};
use super::{Curve, LevelsChannel, Spline, Tone, balance_gains};

/// Which groups of a tone count for a scan: the one place the rules live.
/// `is_identity`, `output_channels`, the stage and the reference all use it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Counts {
    gray: bool,
    pub(super) balance: bool,
    /// Levels: master, then red, green, blue.
    pub(super) levels: [bool; 4],
    /// Curves: master, then red, green, blue.
    pub(super) curves: [bool; 4],
    pub(super) saturation: bool,
    pub(super) bw: bool,
    pub(super) toning: bool,
}

impl Counts {
    /// A group counts when it is on and not at its neutral values. On grey
    /// scans balance, saturation, the black-and-white mix and the R, G, B
    /// channels of Levels and Curves never count (A5). On colour scans
    /// toning counts only with black-and-white (B9, call C2).
    pub(super) fn of(tone: &Tone, gray: bool) -> Counts {
        let colour = !gray;
        let neutral = LevelsChannel::default();
        let l = &tone.levels;
        let levels = [&l.master, &l.red, &l.green, &l.blue].map(|ch| l.on && *ch != neutral);
        let c = &tone.curves;
        let curves =
            [&c.master, &c.red, &c.green, &c.blue].map(|curve| c.on && !curve.is_identity());
        let own = |set: [bool; 4]| [set[0], colour && set[1], colour && set[2], colour && set[3]];
        let b = &tone.balance;
        let bw = colour && tone.bw.on;
        Counts {
            gray,
            balance: colour && b.on && (b.temperature != 0.0 || b.tint != 0.0),
            levels: own(levels),
            curves: own(curves),
            saturation: colour
                && tone.saturation.on
                && SaturationPlan::new(&tone.saturation).is_some(),
            bw,
            toning: tone.toning.on && (gray || bw) && ToningPlan::new(&tone.toning).is_some(),
        }
    }

    /// Whether Levels or Curves count in any channel: the exact path.
    pub(super) fn levels_or_curves(&self) -> bool {
        self.levels.contains(&true) || self.curves.contains(&true)
    }

    fn any(&self) -> bool {
        self.balance || self.levels_or_curves() || self.saturation || self.bw || self.toning
    }

    pub(super) fn in_channels(&self) -> u8 {
        if self.gray { 1 } else { 3 }
    }

    fn out_channels(&self) -> u8 {
        if self.toning {
            3
        } else if self.gray || self.bw {
            1
        } else {
            3
        }
    }
}

/// `scan_channels` 1 is a grey scan; anything else is taken as colour.
pub(super) fn is_gray(scan_channels: u8) -> bool {
    scan_channels == 1
}

impl Tone {
    /// Nothing to do. A group counts as nothing when it is off or neutral.
    /// On `gray` scans the colour-only groups (balance, saturation, the
    /// black-and-white mix) and the R, G, B channels of Levels and Curves
    /// are ignored (A5). On colour scans toning counts only when `bw.on` (B9).
    ///
    /// Neutral means: balance temperature and tint 0; a Levels channel at
    /// 0, 1, gamma 1, 0, 1; a curve that is exactly (0, 0) to (1, 1);
    /// saturation and vibrance 0; toning with no strength in the tint it
    /// uses (both with split). The black-and-white mix has no neutral: when
    /// on, it is the conversion itself.
    pub fn is_identity(&self, gray: bool) -> bool {
        !Counts::of(self, gray).any()
    }

    /// After tone, by the same rules as `is_identity`:
    /// grey scan: 3 if toning counts, else 1.
    /// colour scan: 1 if black-and-white is on and toning doesn't count (A2), else 3.
    pub fn output_channels(&self, scan_channels: u8) -> u8 {
        Counts::of(self, is_gray(scan_channels)).out_channels()
    }

    /// The gains of step 1, balance, as the stage applies them: the only
    /// step before Levels. 1, 1, 1 when balance doesn't count (always on a
    /// grey scan). For the histogram of what goes into Levels.
    pub fn gains_before_levels(&self, scan_channels: u8) -> [f32; 3] {
        match Counts::of(self, is_gray(scan_channels)).balance {
            true => balance_gains(&self.balance),
            false => [1.0; 3],
        }
    }
}

/// One tone, built for one scan's channel count: the settings that count,
/// with each counting curve's spline solved once. Built once per tone
/// change and shared (`Arc`) by everything that draws the photo.
#[derive(Debug)]
pub struct ToneStage {
    in_channels: u8,
    out_channels: u8,
    /// Balance gains (colour scans); 1, 1, 1 when balance doesn't count
    /// (multiplying by 1 changes nothing, in f32 or f64).
    gains: [f32; 3],
    /// Whether Levels or Curves count: steps 2 and 3 are then exact, in f64.
    exact: bool,
    /// Each channel's own Levels (colour scans), red, green, blue.
    own_levels: [Option<LevelsPlan>; 3],
    master_levels: Option<LevelsPlan>,
    /// Each channel's own curve (colour scans), solved.
    own_curves: [Option<Spline>; 3],
    master_curve: Option<Spline>,
    saturation: Option<SaturationPlan>,
    /// The black-and-white mix as weights on linear working values.
    bw: Option<[f32; 3]>,
    toning: Option<ToningPlan>,
}

/// One pixel's perceptual values at Levels' input, at Curves' input and at
/// the end. A one-channel value is given in all three places.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToneTrace {
    pub levels_in: [f32; 3],
    /// What Levels' input is, in f64, exactly as the stage works it out
    /// once Levels counts (balance and the encode in f64), whether or not
    /// it counts now. `levels_in` is this rounded to the nearest f32, which
    /// can lie either side of it. For the eyedroppers, which round a black
    /// point up from it and a white point down, so the pixel chosen is
    /// clipped (S2-I2).
    pub levels_in_exact: [f64; 3],
    pub curves_in: [f32; 3],
    /// What Curves' input is, in f64, exactly as the stage works it out
    /// once Curves counts (`levels_in_exact` through Levels where Levels
    /// counts), whether or not it counts now. Where Levels counts, it is
    /// clamped to 0..=1 as Curves sees it; where not, it is not, and the
    /// eyedroppers clamp it. `curves_in` is this rounded to the nearest
    /// f32, except where saturation is the only perceptual step (the table
    /// encoding there). For the Curves eyedroppers, which round a black point
    /// up from it and a white point down, so the pixel chosen is clipped
    /// however steep the curves after it (S2-A3).
    pub curves_in_exact: [f64; 3],
    pub out: [f32; 3],
}

/// Pixels the exact path works on a step at a time.
const BLOCK: usize = 64;

// One stage is shared between threads (`Arc`): it must stay `Send + Sync`.
const _: fn() = || {
    fn shared<T: Send + Sync>() {}
    shared::<ToneStage>();
};

/// A Levels channel made ready once, in f64: `levels_f64`'s operations in
/// the same order, with what depends only on the settings worked out when
/// the stage is built. The results are the same bit for bit.
#[derive(Clone, Copy, Debug)]
struct LevelsPlan {
    in_black: f64,
    span: f64,
    inv_gamma: Option<f64>,
    out_black: f64,
    out_range: f64,
}

impl LevelsPlan {
    fn new(ch: &LevelsChannel) -> Self {
        let (in_black, in_white) = (f64::from(ch.in_black), f64::from(ch.in_white));
        let (out_black, out_white) = (f64::from(ch.out_black), f64::from(ch.out_white));
        LevelsPlan {
            in_black,
            span: (in_white - in_black).max(1.0 / 255.0),
            // A gamma of exactly 1 skips the power, as `levels_f64` does.
            inv_gamma: (ch.gamma != 1.0).then(|| 1.0 / f64::from(ch.gamma)),
            out_black,
            out_range: out_white - out_black,
        }
    }

    fn apply(&self, v: f64) -> f64 {
        let u = ((v - self.in_black) / self.span).clamp(0.0, 1.0);
        let t = match self.inv_gamma {
            Some(inv) => power(u, inv),
            None => u,
        };
        self.out_black + t * self.out_range
    }

    /// [`LevelsPlan::apply`] of each of `v`, side by side: the same bit for
    /// bit.
    #[inline]
    fn apply_lanes<const N: usize>(&self, v: [f64; N]) -> [f64; N] {
        let u = v.map(|v| ((v - self.in_black) / self.span).clamp(0.0, 1.0));
        let t = match self.inv_gamma {
            Some(inv) => power_lanes(u, inv),
            None => u,
        };
        t.map(|t| self.out_black + t * self.out_range)
    }
}

/// `f` on `values`, [`LANES`] at a time; the last few padded with 0 (whose
/// results are dropped).
#[inline]
fn by_lanes(values: &mut [f64], f: impl Fn([f64; LANES]) -> [f64; LANES]) {
    let (chunks, rest) = values.as_chunks_mut::<LANES>();
    for chunk in chunks {
        *chunk = f(*chunk);
    }
    if !rest.is_empty() {
        let mut pad = [0.0; LANES];
        pad[..rest.len()].copy_from_slice(rest);
        let done = f(pad);
        rest.copy_from_slice(&done[..rest.len()]);
    }
}

/// A curve's spline when it counts.
fn spline_if(counts: bool, curve: &Curve) -> Option<Spline> {
    counts.then(|| curve.spline())
}

/// A Levels channel, made ready, when it counts.
fn levels_if(counts: bool, ch: &LevelsChannel) -> Option<LevelsPlan> {
    counts.then(|| LevelsPlan::new(ch))
}

impl ToneStage {
    /// `None` when `tone.is_identity(..)`: callers then skip tone entirely.
    /// `scan_channels` must be 1 (a grey scan) or 3 (colour); this is
    /// checked in debug builds, and in a release build any other count is
    /// taken as colour.
    pub fn new(tone: &Tone, scan_channels: u8) -> Option<Arc<ToneStage>> {
        debug_assert!(
            matches!(scan_channels, 1 | 3),
            "a scan has 1 or 3 channels, not {scan_channels}"
        );
        let counts = Counts::of(tone, is_gray(scan_channels));
        if !counts.any() {
            return None;
        }
        let (l, c) = (&tone.levels, &tone.curves);
        Some(Arc::new(ToneStage {
            in_channels: counts.in_channels(),
            out_channels: counts.out_channels(),
            gains: if counts.balance {
                balance_gains(&tone.balance)
            } else {
                [1.0; 3]
            },
            exact: counts.levels_or_curves(),
            own_levels: [
                levels_if(counts.levels[1], &l.red),
                levels_if(counts.levels[2], &l.green),
                levels_if(counts.levels[3], &l.blue),
            ],
            master_levels: levels_if(counts.levels[0], &l.master),
            own_curves: [
                spline_if(counts.curves[1], &c.red),
                spline_if(counts.curves[2], &c.green),
                spline_if(counts.curves[3], &c.blue),
            ],
            master_curve: spline_if(counts.curves[0], &c.master),
            saturation: if counts.saturation {
                SaturationPlan::new(&tone.saturation)
            } else {
                None
            },
            bw: counts.bw.then(|| bw_weights(&tone.bw)),
            toning: if counts.toning {
                ToningPlan::new(&tone.toning)
            } else {
                None
            },
        }))
    }

    /// Channels per pixel in: 1 for a grey scan, 3 for colour.
    pub fn in_channels(&self) -> u8 {
        self.in_channels
    }

    /// Channels per pixel out: see [`Tone::output_channels`].
    pub fn out_channels(&self) -> u8 {
        self.out_channels
    }

    /// `src`: n pixels of linear working data; `dst`: n pixels of
    /// `out_channels`, linear.
    ///
    /// The two must hold the same number of whole pixels, with no part of a
    /// pixel at the end of either: this is checked in debug builds. In a
    /// release build the stage stops at the shorter; values left over after
    /// the last whole pixel of `src` (`src.len() % in_channels`) are not
    /// done, and those after the last whole pixel of `dst`
    /// (`dst.len() % out_channels`) are left as they were.
    ///
    /// Values that aren't finite give values that aren't finite, or the
    /// clip; nothing panics.
    pub fn apply(&self, src: &[f32], dst: &mut [f32]) {
        let inc = usize::from(self.in_channels);
        let outc = usize::from(self.out_channels);
        debug_assert_eq!(src.len() % inc, 0, "part of a pixel in src");
        debug_assert_eq!(dst.len() % outc, 0, "part of a pixel in dst");
        debug_assert_eq!(src.len() / inc, dst.len() / outc, "pixel counts differ");
        match (self.in_channels, self.out_channels) {
            (1, 1) => self.run::<1, 1>(src, dst),
            (1, _) => self.run::<1, 3>(src, dst),
            (_, 1) => self.run::<3, 1>(src, dst),
            _ => self.run::<3, 3>(src, dst),
        }
    }

    /// `apply` for a stage of `IN` channels in and `OUT` out. The exact path
    /// goes in blocks of [`BLOCK`] pixels, one step at a time across each
    /// block, so the independent powers of many pixels overlap instead of
    /// each waiting on the last. Each pixel gets the same operations, in
    /// the same order, as in `pixel`: the results are the same bit for bit.
    fn run<const IN: usize, const OUT: usize>(&self, src: &[f32], dst: &mut [f32]) {
        if !self.exact {
            return self.run_per_pixel::<IN, OUT>(src, dst);
        }
        self.run_blocked::<IN, OUT>(src, dst, None);
    }

    /// The exact path in blocks, for `run` and `run_with`: with
    /// `into_curves`, each pixel's place there gets what `pixel` gives it
    /// (the table decode of Levels' output).
    fn run_blocked<const IN: usize, const OUT: usize>(
        &self,
        src: &[f32],
        dst: &mut [f32],
        mut into_curves: Option<&mut [[f32; IN]]>,
    ) {
        let tables = Encoding::get();
        let (pixels, _) = src.as_chunks::<IN>();
        let (outs, _) = dst.as_chunks_mut::<OUT>();
        // One channel of the block at a time, so its encodes and Levels
        // powers go [`LANES`] side by side.
        let mut column = [0.0_f64; BLOCK];
        let mut done = [[0.0_f32; 3]; BLOCK];
        let mut lin = [[0.0_f32; 3]; BLOCK];
        // Places past `IN` are never written and stay 0.0, as in `pixel`:
        // saturation reads all three on a grey stage.
        for (b, (pxs, outs)) in pixels.chunks(BLOCK).zip(outs.chunks_mut(BLOCK)).enumerate() {
            let n = pxs.len().min(outs.len());
            let first = b * BLOCK;
            for c in 0..IN {
                let col = &mut column[..n];
                for (v, px) in col.iter_mut().zip(&pxs[..n]) {
                    *v = f64::from(px[c]) * f64::from(self.gains[c]);
                }
                by_lanes(col, encode_f64_lanes);
                by_lanes(col, |v| self.levels_part_lanes(c, v));
                if let Some(into) = into_curves.as_deref_mut() {
                    for (seen, v) in into[first..].iter_mut().zip(col.iter()) {
                        seen[c] = tables.decode(*v as f32);
                    }
                }
                for (d, v) in done.iter_mut().zip(col.iter()) {
                    d[c] = self.curves_part(c, *v) as f32;
                }
            }
            for (l, d) in lin.iter_mut().zip(&done[..n]) {
                *l = match &self.saturation {
                    Some(plan) => plan.apply_with_tables(tables, *d),
                    None => {
                        let mut l = [0.0_f32; 3];
                        for c in 0..IN {
                            l[c] = tables.decode(d[c]);
                        }
                        l
                    }
                };
            }
            for (out, l) in outs.iter_mut().zip(&lin[..n]) {
                let r = self.finish(*l);
                out.copy_from_slice(&r[..OUT]);
            }
        }
    }

    /// `apply`'s loop one whole pixel at a time: what `run` must equal bit
    /// for bit.
    fn run_per_pixel<const IN: usize, const OUT: usize>(&self, src: &[f32], dst: &mut [f32]) {
        let tables = Encoding::get();
        let (pixels, _) = src.as_chunks::<IN>();
        let (outs, _) = dst.as_chunks_mut::<OUT>();
        for (px, out) in pixels.iter().zip(outs) {
            let done = self.pixel(tables, px, None, None);
            out.copy_from_slice(&done[..OUT]);
        }
    }

    /// [`ToneStage::apply`], and also the picture going into Curves: for
    /// each pixel, the linear value of each channel after balance and
    /// Levels, before any curve, saturation, black-and-white or toning.
    /// `into_curves` has one place per place in `src` (the scan's own
    /// channels). They are what a stage with Levels alone would give (the
    /// histogram counts them), but made on the way, so no second stage is
    /// applied (Task 13). Where Levels doesn't count they are the
    /// balanced pixels.
    pub fn apply_with_curves_input(&self, src: &[f32], dst: &mut [f32], into_curves: &mut [f32]) {
        let inc = usize::from(self.in_channels);
        let outc = usize::from(self.out_channels);
        debug_assert_eq!(src.len(), into_curves.len(), "one place per place in src");
        debug_assert_eq!(src.len() / inc, dst.len() / outc, "pixel counts differ");
        match (self.in_channels, self.out_channels) {
            (1, 1) => self.run_with::<1, 1>(src, dst, into_curves),
            (1, _) => self.run_with::<1, 3>(src, dst, into_curves),
            (_, 1) => self.run_with::<3, 1>(src, dst, into_curves),
            _ => self.run_with::<3, 3>(src, dst, into_curves),
        }
    }

    /// `apply_with_curves_input` for a stage of `IN` channels in and `OUT`
    /// out: the exact path in blocks, as `run`.
    fn run_with<const IN: usize, const OUT: usize>(
        &self,
        src: &[f32],
        dst: &mut [f32],
        into_curves: &mut [f32],
    ) {
        if !self.exact {
            return self.run_with_per_pixel::<IN, OUT>(src, dst, into_curves);
        }
        let (levelled, _) = into_curves.as_chunks_mut::<IN>();
        self.run_blocked::<IN, OUT>(src, dst, Some(levelled));
    }

    /// `apply_with_curves_input`'s loop one whole pixel at a time: what
    /// `run_with` must equal bit for bit.
    fn run_with_per_pixel<const IN: usize, const OUT: usize>(
        &self,
        src: &[f32],
        dst: &mut [f32],
        into_curves: &mut [f32],
    ) {
        let tables = Encoding::get();
        let (pixels, _) = src.as_chunks::<IN>();
        let (outs, _) = dst.as_chunks_mut::<OUT>();
        let (levelled, _) = into_curves.as_chunks_mut::<IN>();
        for ((px, out), mid) in pixels.iter().zip(outs).zip(levelled) {
            let mut seen = [0.0_f32; 3];
            let done = self.pixel(tables, px, None, Some(&mut seen));
            out.copy_from_slice(&done[..OUT]);
            mid.copy_from_slice(&seen[..IN]);
        }
    }

    /// One pixel's perceptual values at Levels' input, at Curves' input and
    /// at the end (for eyedroppers, the curve marker and the histogram),
    /// worked out by the same steps as [`ToneStage::apply`]. `out` is the
    /// exact encoding of what `apply` gives. Where Levels doesn't count,
    /// `curves_in` is `levels_in`; where neither Levels nor Curves count,
    /// both are the encoded pixel after balance, except where saturation is
    /// the only perceptual step: there they are the table encoding the
    /// saturation step itself is given. A missing channel is NaN.
    ///
    /// Values that aren't finite give values that aren't finite, or the
    /// clip; nothing panics.
    pub fn trace(&self, px: &[f32]) -> ToneTrace {
        let mut full = [f32::NAN; 3];
        for (slot, v) in full.iter_mut().zip(px) {
            *slot = *v;
        }
        let mut trace = ToneTrace {
            levels_in: [f32::NAN; 3],
            levels_in_exact: [f64::NAN; 3],
            curves_in: [f32::NAN; 3],
            curves_in_exact: [f64::NAN; 3],
            out: [f32::NAN; 3],
        };
        let tables = Encoding::get();
        let grey = self.in_channels == 1;
        let done = if grey {
            self.pixel(tables, &[full[0]], Some(&mut trace), None)
        } else {
            self.pixel(tables, &full, Some(&mut trace), None)
        };
        let last = usize::from(self.out_channels) - 1;
        for c in 0..3 {
            trace.out[c] = encode_f64(f64::from(done[c.min(last)])) as f32;
        }
        if grey {
            trace.levels_in = [trace.levels_in[0]; 3];
            trace.levels_in_exact = [trace.levels_in_exact[0]; 3];
            trace.curves_in = [trace.curves_in[0]; 3];
            trace.curves_in_exact = [trace.curves_in_exact[0]; 3];
        }
        trace
    }

    /// The stage's per-channel part (step 3) on a perceptual value, in f64:
    /// channel 0, 1, 2 is red, green, blue (own then master); on a grey
    /// stage, or for any other channel, master only. For tests.
    ///
    /// **Grey numbering differs from the reference's.** On a grey stage
    /// channel 0 is master only, but `reference_levels_curves(tone, 0, v)`
    /// is red then master: compare a grey stage with the reference's
    /// channel 3.
    #[doc(hidden)]
    pub fn levels_curves(&self, channel: usize, v: f64) -> f64 {
        self.curves_part(channel, self.levels_part(channel, v))
    }

    /// Bytes the built stage holds (settings and solved splines). For tests.
    #[doc(hidden)]
    pub fn memory_bytes(&self) -> usize {
        let splines = self.own_curves.iter().chain([&self.master_curve]);
        size_of::<Self>() + splines.flatten().map(Spline::heap_bytes).sum::<usize>()
    }

    /// Step 3's Levels: the input clamped to 0..=1, the channel's own Levels,
    /// then master's.
    fn levels_part(&self, channel: usize, v: f64) -> f64 {
        let mut v = v.clamp(0.0, 1.0);
        if let Some(own) = self.own_levels.get(channel).and_then(Option::as_ref) {
            v = own.apply(v);
        }
        if let Some(master) = &self.master_levels {
            v = master.apply(v);
        }
        v
    }

    /// [`ToneStage::levels_part`] of each of `v`, side by side: the same
    /// bit for bit.
    #[inline]
    fn levels_part_lanes<const N: usize>(&self, channel: usize, v: [f64; N]) -> [f64; N] {
        let mut v = v.map(|v| v.clamp(0.0, 1.0));
        if let Some(own) = self.own_levels.get(channel).and_then(Option::as_ref) {
            v = own.apply_lanes(v);
        }
        if let Some(master) = &self.master_levels {
            v = master.apply_lanes(v);
        }
        v
    }

    /// Step 3's Curves: the channel's own curve, then master's. Each spline
    /// is flat beyond its end points, which lie within 0..=1, so an input
    /// outside 0..=1 gives what 0 or 1 gives (the clip).
    fn curves_part(&self, channel: usize, v: f64) -> f64 {
        let mut v = v;
        if let Some(own) = self.own_curves.get(channel).and_then(Option::as_ref) {
            v = own.eval(v);
        }
        if let Some(master) = &self.master_curve {
            v = master.eval(v);
        }
        v
    }

    /// The whole order for one pixel of `N` values (`in_channels`). Gives
    /// the linear result in its first `out_channels` places, and fills in
    /// `trace`'s Levels and Curves inputs when asked. Works on the first
    /// `N` places only, so a grey stage encodes and decodes one value.
    #[inline(always)]
    fn pixel<const N: usize>(
        &self,
        tables: &Encoding,
        px: &[f32; N],
        trace: Option<&mut ToneTrace>,
        into_curves: Option<&mut [f32; 3]>,
    ) -> [f32; 3] {
        let gain = |c: usize| self.gains[c];
        // Levels' and Curves' inputs as the exact path works them out, for
        // the trace alone (S2-I2, S2-A3).
        let mut trace = trace;
        if let Some(t) = trace.as_deref_mut() {
            for (c, v) in px.iter().enumerate() {
                let enc = encode_f64(f64::from(*v) * f64::from(gain(c)));
                let levels = self.master_levels.is_some() || self.own_levels[c].is_some();
                t.levels_in_exact[c] = enc;
                t.curves_in_exact[c] = match levels {
                    true => self.levels_part(c, enc),
                    false => enc,
                };
            }
        }
        // Steps 1 to 5.
        let lin: [f32; 3] = if self.exact {
            // Balance and the encode in f64, so no rounding comes between
            // the pixel and Levels' black point (S2-B1-R1).
            let mut enc = [0.0_f64; 3];
            let mut mid = [0.0_f64; 3];
            let mut done = [0.0_f32; 3];
            for c in 0..N {
                enc[c] = encode_f64(f64::from(px[c]) * f64::from(gain(c)));
                mid[c] = self.levels_part(c, enc[c]);
                done[c] = self.curves_part(c, mid[c]) as f32;
            }
            if let Some(seen) = into_curves {
                for c in 0..N {
                    seen[c] = tables.decode(mid[c] as f32);
                }
            }
            if let Some(t) = trace {
                for c in 0..N {
                    let levels = self.master_levels.is_some() || self.own_levels[c].is_some();
                    t.levels_in[c] = enc[c] as f32;
                    t.curves_in[c] = if levels { mid[c] } else { enc[c] } as f32;
                }
            }
            match &self.saturation {
                Some(plan) => plan.apply_with_tables(tables, done),
                None => {
                    let mut lin = [0.0_f32; 3];
                    for c in 0..N {
                        lin[c] = tables.decode(done[c]);
                    }
                    lin
                }
            }
        } else {
            let mut balanced = [0.0_f32; 3];
            for c in 0..N {
                balanced[c] = px[c] * gain(c);
            }
            if let Some(seen) = into_curves {
                *seen = balanced;
            }
            if let Some(plan) = &self.saturation {
                let enc = balanced.map(|v| tables.encode(v));
                if let Some(t) = trace {
                    t.levels_in = enc;
                    t.curves_in = enc;
                }
                plan.apply_with_tables(tables, enc)
            } else {
                if let Some(t) = trace {
                    let enc = balanced.map(|v| encode_f64(f64::from(v)) as f32);
                    t.levels_in = enc;
                    t.curves_in = enc;
                }
                balanced
            }
        };
        self.finish(lin)
    }

    /// Steps 6 and 7: the black-and-white mix and toning, on a linear pixel.
    #[inline(always)]
    fn finish(&self, lin: [f32; 3]) -> [f32; 3] {
        let grey = match self.bw {
            Some(w) => w[0] * lin[0] + w[1] * lin[1] + w[2] * lin[2],
            None => lin[0],
        };
        match &self.toning {
            Some(plan) => plan.apply(grey),
            None if self.bw.is_some() => [grey, 0.0, 0.0],
            None => lin,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tone::levels_f64;

    #[test]
    fn levels_plan_is_levels_f64_bit_for_bit() {
        let points = [
            0.0,
            1e-9,
            0.02,
            17.0 / 255.0,
            17.3 / 255.0,
            0.5,
            200.7 / 255.0,
            1.0,
        ];
        let gammas = [0.1, 0.37, 1.0, 1.4, 2.2, 9.99];
        let mut values: Vec<f64> = (0..=2_000)
            .map(|i| -0.1 + 1.2 * f64::from(i) / 2_000.0)
            .collect();
        values.extend([f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.0, 1e-300]);
        for &in_black in &points {
            for &in_white in &points {
                for &gamma in &gammas {
                    for (out_black, out_white) in [(0.0, 1.0), (0.05, 0.95), (1.0, 0.0)] {
                        let ch = LevelsChannel {
                            in_black,
                            in_white,
                            gamma,
                            out_black,
                            out_white,
                        };
                        let plan = LevelsPlan::new(&ch);
                        for &v in &values {
                            let (a, b) = (plan.apply(v), levels_f64(&ch, v));
                            assert!(
                                a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()),
                                "{ch:?} at {v}: {a} against {b}"
                            );
                        }
                    }
                }
            }
        }
    }

    fn curve(points: &[[f32; 2]]) -> Curve {
        Curve {
            points: points.to_vec(),
        }
    }

    fn gamma_levels(in_black: f32, in_white: f32, gamma: f32, ob: f32, ow: f32) -> LevelsChannel {
        LevelsChannel {
            in_black,
            in_white,
            gamma,
            out_black: ob,
            out_white: ow,
        }
    }

    /// `ToneStage::apply` through the per-pixel loop, for the test.
    fn apply_per_pixel(stage: &ToneStage, src: &[f32], dst: &mut [f32]) {
        match (stage.in_channels, stage.out_channels) {
            (1, 1) => stage.run_per_pixel::<1, 1>(src, dst),
            (1, _) => stage.run_per_pixel::<1, 3>(src, dst),
            (_, 1) => stage.run_per_pixel::<3, 1>(src, dst),
            _ => stage.run_per_pixel::<3, 3>(src, dst),
        }
    }

    /// `ToneStage::apply_with_curves_input` through the per-pixel loop.
    fn with_curves_input_per_pixel(
        stage: &ToneStage,
        src: &[f32],
        dst: &mut [f32],
        into: &mut [f32],
    ) {
        match (stage.in_channels, stage.out_channels) {
            (1, 1) => stage.run_with_per_pixel::<1, 1>(src, dst, into),
            (1, _) => stage.run_with_per_pixel::<1, 3>(src, dst, into),
            (_, 1) => stage.run_with_per_pixel::<3, 1>(src, dst, into),
            _ => stage.run_with_per_pixel::<3, 3>(src, dst, into),
        }
    }

    /// Bits equal, or both NaN.
    fn same(name: &str, what: &str, pixels: usize, a: &[f32], b: &[f32]) {
        for (i, (a, b)) in a.iter().zip(b).enumerate() {
            assert!(
                a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()),
                "{name}, {what}, {pixels} px, place {i}: {a} against {b}"
            );
        }
    }

    /// The blocked path, for `apply` and for `apply_with_curves_input` (the
    /// histogram's), is the per-pixel loop bit for bit.
    #[test]
    fn blocked_run_is_the_per_pixel_loop_bit_for_bit() {
        let five = {
            let mut t = Tone::default();
            t.balance.temperature = 30.0;
            t.balance.tint = -12.0;
            t.levels.master = gamma_levels(0.04, 0.93, 1.4, 0.03, 0.96);
            t.levels.red = gamma_levels(0.0, 1.0, 0.6, 0.0, 1.0);
            t.levels.blue = gamma_levels(0.02, 0.9, 2.2, 0.0, 1.0);
            t.curves.master = curve(&[[0.0, 0.0], [0.25, 0.15], [0.75, 0.85], [1.0, 1.0]]);
            t.saturation.saturation = 25.0;
            t.saturation.vibrance = 40.0;
            t
        };
        let levels_alone = {
            let mut t = Tone::default();
            t.levels.master = gamma_levels(0.05, 0.95, 1.8, 0.0, 1.0);
            t
        };
        let levels_channel_curves = {
            let mut t = Tone::default();
            t.levels.green = gamma_levels(0.0, 1.0, 0.7, 0.02, 0.98);
            t.curves.red = curve(&[[0.0, 0.1], [0.5, 0.4], [1.0, 1.0]]);
            t.curves.blue = curve(&[[0.0, 0.0], [0.3, 0.5], [1.0, 0.9]]);
            t
        };
        // Levels too, so the stage takes the exact (blocked) path.
        let vibrance = {
            let mut t = Tone::default();
            t.levels.master = gamma_levels(0.0, 1.0, 1.1, 0.0, 1.0);
            t.saturation.vibrance = -60.0;
            t
        };
        // Colour in, grey out (3 in, 1 out): black-and-white, no toning.
        let bw_alone = {
            let mut t = Tone::default();
            t.curves.green = curve(&[[0.0, 0.0], [0.4, 0.5], [1.0, 1.0]]);
            t.bw.on = true;
            t.bw.red = 30.0;
            t.bw.green = 60.0;
            t.bw.blue = 10.0;
            t
        };
        let bw_split = {
            let mut t = Tone::default();
            t.levels.master = gamma_levels(0.0, 1.0, 1.3, 0.0, 1.0);
            t.bw.on = true;
            t.bw.red = 40.0;
            t.bw.green = 50.0;
            t.bw.blue = 10.0;
            t.toning.on = true;
            t.toning.highlights.hue = 40.0;
            t.toning.highlights.strength = 60.0;
            t.toning.shadows.hue = 210.0;
            t.toning.shadows.strength = 30.0;
            t.toning.split = true;
            t
        };
        let grey_tone = {
            let mut t = Tone::default();
            t.levels.master = gamma_levels(0.03, 0.97, 1.6, 0.0, 1.0);
            t.curves.master = curve(&[[0.0, 0.0], [0.5, 0.6], [1.0, 1.0]]);
            t
        };
        let grey_toned = {
            let mut t = grey_tone.clone();
            t.toning.on = true;
            t.toning.highlights.hue = 30.0;
            t.toning.highlights.strength = 50.0;
            t
        };
        let cases: [(&str, Tone, u8); 8] = [
            ("five tools", five, 3),
            ("levels alone", levels_alone, 3),
            ("levels + channel curves", levels_channel_curves, 3),
            ("vibrance -60", vibrance, 3),
            ("b&w + split toning", bw_split, 3),
            ("b&w alone", bw_alone, 3),
            ("grey", grey_tone, 1),
            ("grey + toning", grey_toned, 1),
        ];
        let values = [
            0.0,
            1.0,
            1e-30,
            1e-6,
            0.002,
            0.0183,
            0.18,
            0.5,
            0.9,
            1.5,
            7.0,
            -0.0,
            -0.3,
            -1.0,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::MAX,
            f32::MIN,
        ];
        let n = values.len();
        for (name, tone, scan) in cases {
            let Some(stage) = ToneStage::new(&tone, scan) else {
                panic!("{name}: stage is identity");
            };
            assert!(stage.exact, "{name}: not the blocked path");
            let inc = usize::from(stage.in_channels);
            let outc = usize::from(stage.out_channels);
            for pixels in [64 * 3 + 17, 64, 5] {
                let src: Vec<f32> = (0..pixels * inc)
                    .map(|i| {
                        let p = i / inc;
                        let c = i % inc;
                        values[(p * (7 + 6 * c) + 3 * c + p / 11) % n]
                    })
                    .collect();
                let mut blocked = vec![0.25_f32; pixels * outc];
                let mut single = vec![0.5_f32; pixels * outc];
                stage.apply(&src, &mut blocked);
                apply_per_pixel(&stage, &src, &mut single);
                same(name, "apply", pixels, &blocked, &single);
                let mut into_blocked = vec![0.25_f32; src.len()];
                let mut into_single = vec![0.5_f32; src.len()];
                stage.apply_with_curves_input(&src, &mut blocked, &mut into_blocked);
                with_curves_input_per_pixel(&stage, &src, &mut single, &mut into_single);
                same(name, "with curves input", pixels, &blocked, &single);
                same(name, "curves input", pixels, &into_blocked, &into_single);
            }
        }
    }
}
