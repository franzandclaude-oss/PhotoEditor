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
//! 4. if saturation or vibrance count: `SaturationPlan::apply` (perceptual
//!    in, linear out);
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
//! [`reference_tone`] and [`reference_levels_curves`] are the slow order
//! written separately, straight from the definitions, for the tests.

use std::sync::Arc;

use super::colour::{SaturationPlan, ToningPlan, bw_mix, bw_weights, saturate, tone_grey};
use super::encode::{Encoding, decode_f64, encode_f64};
use super::{Curve, LevelsChannel, Spline, Tone, balance_gains, levels_f64};

/// Which groups of a tone count for a scan: the one place the rules live.
/// `is_identity`, `output_channels`, the stage and the reference all use it.
#[derive(Clone, Copy, Debug)]
struct Counts {
    gray: bool,
    balance: bool,
    /// Levels: master, then red, green, blue.
    levels: [bool; 4],
    /// Curves: master, then red, green, blue.
    curves: [bool; 4],
    saturation: bool,
    bw: bool,
    toning: bool,
}

impl Counts {
    /// A group counts when it is on and not at its neutral values. On grey
    /// scans balance, saturation, the black-and-white mix and the R, G, B
    /// channels of Levels and Curves never count (A5). On colour scans
    /// toning counts only with black-and-white (B9, call C2).
    fn of(tone: &Tone, gray: bool) -> Counts {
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
    fn levels_or_curves(&self) -> bool {
        self.levels.contains(&true) || self.curves.contains(&true)
    }

    fn any(&self) -> bool {
        self.balance || self.levels_or_curves() || self.saturation || self.bw || self.toning
    }

    fn in_channels(&self) -> u8 {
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
fn is_gray(scan_channels: u8) -> bool {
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
}

/// One tone, built for one scan's channel count: the settings that count,
/// with each counting curve's spline solved once. Built once per tone
/// change and shared (`Arc`) by everything that draws the photo.
#[derive(Debug)]
pub struct ToneStage {
    in_channels: u8,
    out_channels: u8,
    /// Balance gains (colour scans).
    gains: Option<[f32; 3]>,
    /// Whether Levels or Curves count: steps 2 and 3 are then exact, in f64.
    exact: bool,
    /// Each channel's own Levels (colour scans), red, green, blue.
    own_levels: [Option<LevelsChannel>; 3],
    master_levels: Option<LevelsChannel>,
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
    pub curves_in: [f32; 3],
    pub out: [f32; 3],
}

/// A curve's spline when it counts.
fn spline_if(counts: bool, curve: &Curve) -> Option<Spline> {
    counts.then(|| curve.spline())
}

/// A Levels channel when it counts.
fn levels_if(counts: bool, ch: &LevelsChannel) -> Option<LevelsChannel> {
    counts.then(|| ch.clone())
}

impl ToneStage {
    /// `None` when `tone.is_identity(..)`: callers then skip tone entirely.
    /// `scan_channels` is 1 for a grey scan; any other count is taken as
    /// colour (3).
    pub fn new(tone: &Tone, scan_channels: u8) -> Option<Arc<ToneStage>> {
        let counts = Counts::of(tone, is_gray(scan_channels));
        if !counts.any() {
            return None;
        }
        let (l, c) = (&tone.levels, &tone.curves);
        Some(Arc::new(ToneStage {
            in_channels: counts.in_channels(),
            out_channels: counts.out_channels(),
            gains: counts.balance.then(|| balance_gains(&tone.balance)),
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
    /// `out_channels`, linear. If the two hold different numbers of pixels,
    /// only as many as the shorter holds are done.
    pub fn apply(&self, src: &[f32], dst: &mut [f32]) {
        let inc = usize::from(self.in_channels);
        let outc = usize::from(self.out_channels);
        debug_assert_eq!(src.len() / inc, dst.len() / outc, "pixel counts differ");
        let tables = Encoding::get();
        for (px, out) in src.chunks_exact(inc).zip(dst.chunks_exact_mut(outc)) {
            let done = self.pixel(tables, px, None);
            out.copy_from_slice(&done[..outc]);
        }
    }

    /// One pixel's perceptual values at Levels' input, at Curves' input and
    /// at the end (for eyedroppers, the curve marker and the histogram),
    /// worked out by the same steps as [`ToneStage::apply`]. `out` is the
    /// exact encoding of what `apply` gives. Where Levels doesn't count,
    /// `curves_in` is `levels_in`; where neither Levels nor Curves count,
    /// both are the encoded pixel after balance. A missing channel is NaN.
    pub fn trace(&self, px: &[f32]) -> ToneTrace {
        let mut full = [f32::NAN; 3];
        for (slot, v) in full.iter_mut().zip(px) {
            *slot = *v;
        }
        let mut trace = ToneTrace {
            levels_in: [f32::NAN; 3],
            curves_in: [f32::NAN; 3],
            out: [f32::NAN; 3],
        };
        let n = usize::from(self.in_channels);
        let done = self.pixel(Encoding::get(), &full[..n], Some(&mut trace));
        let m = usize::from(self.out_channels);
        for c in 0..3 {
            trace.out[c] = encode_f64(f64::from(done[c.min(m - 1)])) as f32;
        }
        if n == 1 {
            trace.levels_in = [trace.levels_in[0]; 3];
            trace.curves_in = [trace.curves_in[0]; 3];
        }
        trace
    }

    /// The stage's per-channel part (step 3) on a perceptual value, in f64:
    /// channel 0, 1, 2 is red, green, blue (own then master); on a grey
    /// stage, or for any other channel, master only. For tests.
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
            v = levels_f64(own, v);
        }
        if let Some(master) = &self.master_levels {
            v = levels_f64(master, v);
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

    /// The whole order for one pixel of `in_channels` values. Gives the
    /// linear result in its first `out_channels` places, and fills in
    /// `trace`'s Levels and Curves inputs when asked.
    fn pixel(&self, tables: &Encoding, px: &[f32], trace: Option<&mut ToneTrace>) -> [f32; 3] {
        let n = px.len();
        let gain = |c: usize| self.gains.map_or(1.0, |g| g[c]);
        // Steps 1 to 5.
        let lin: [f32; 3] = if self.exact {
            // Balance and the encode in f64, so no rounding comes between
            // the pixel and Levels' black point (S2-B1-R1).
            let mut enc = [0.0_f64; 3];
            let mut mid = [0.0_f64; 3];
            let mut done = [0.0_f32; 3];
            for c in 0..n {
                enc[c] = encode_f64(f64::from(px[c]) * f64::from(gain(c)));
                mid[c] = self.levels_part(c, enc[c]);
                done[c] = self.curves_part(c, mid[c]) as f32;
            }
            if let Some(t) = trace {
                for c in 0..n {
                    let levels = self.master_levels.is_some() || self.own_levels[c].is_some();
                    t.levels_in[c] = enc[c] as f32;
                    t.curves_in[c] = if levels { mid[c] } else { enc[c] } as f32;
                }
            }
            match &self.saturation {
                Some(plan) => plan.apply(done),
                None => done.map(|v| tables.decode(v)),
            }
        } else {
            let mut balanced = [0.0_f32; 3];
            for c in 0..n {
                balanced[c] = px[c] * gain(c);
            }
            if let Some(plan) = &self.saturation {
                let enc = balanced.map(|v| tables.encode(v));
                if let Some(t) = trace {
                    t.levels_in = enc;
                    t.curves_in = enc;
                }
                plan.apply(enc)
            } else {
                if let Some(t) = trace {
                    let enc = balanced.map(|v| encode_f64(f64::from(v)) as f32);
                    t.levels_in = enc;
                    t.curves_in = enc;
                }
                balanced
            }
        };
        // Steps 6 and 7.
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

/// Levels on one perceptual value, from the definition (Task 5), written
/// apart from the stage's `levels_f64`: clamp the input to 0..=1, subtract
/// the input black, divide by the span (at least 1/255), clamp, raise to
/// 1/gamma, and map onto the output points.
fn reference_levels(ch: &LevelsChannel, v: f64) -> f64 {
    let black = f64::from(ch.in_black);
    let span = (f64::from(ch.in_white) - black).max(1.0 / 255.0);
    let u = ((v.clamp(0.0, 1.0) - black) / span).clamp(0.0, 1.0);
    let t = u.powf(f64::from(ch.gamma).recip());
    let (low, high) = (f64::from(ch.out_black), f64::from(ch.out_white));
    low + t * (high - low)
}

/// A curve at one value, from the definition (Task 5), written apart from
/// the stage's `Spline`: the natural cubic spline through the points (the
/// second derivatives `m` solved on every call, zero at both ends), in the
/// textbook form, the result clamped to 0..=1, flat beyond the end points.
/// Points that aren't finite, or don't rise in x, are left out; no points
/// is the identity and one point is flat.
fn reference_curve(curve: &Curve, x: f64) -> f64 {
    let mut px: Vec<f64> = Vec::new();
    let mut py: Vec<f64> = Vec::new();
    for p in &curve.points {
        let (a, b) = (f64::from(p[0]), f64::from(p[1]));
        if a.is_finite() && b.is_finite() && px.last().is_none_or(|&last| a > last) {
            px.push(a);
            py.push(b);
        }
    }
    if px.is_empty() {
        return x.clamp(0.0, 1.0);
    }
    let n = px.len();
    if x.is_nan() {
        return x;
    }
    if n == 1 || x <= px[0] {
        return py[0].clamp(0.0, 1.0);
    }
    if x >= px[n - 1] {
        return py[n - 1].clamp(0.0, 1.0);
    }
    // h[i-1] m[i-1] + 2 (h[i-1] + h[i]) m[i] + h[i] m[i+1] = 6 (slope[i] - slope[i-1]),
    // m[0] = m[n-1] = 0; forward elimination, then back substitution.
    let h: Vec<f64> = px.windows(2).map(|w| w[1] - w[0]).collect();
    let mut m = vec![0.0_f64; n];
    if n > 2 {
        let mut diag = vec![0.0_f64; n];
        let mut rhs = vec![0.0_f64; n];
        for i in 1..n - 1 {
            diag[i] = 2.0 * (h[i - 1] + h[i]);
            rhs[i] = 6.0 * ((py[i + 1] - py[i]) / h[i] - (py[i] - py[i - 1]) / h[i - 1]);
        }
        for i in 2..n - 1 {
            let f = h[i - 1] / diag[i - 1];
            diag[i] -= f * h[i - 1];
            rhs[i] -= f * rhs[i - 1];
        }
        for i in (1..n - 1).rev() {
            m[i] = (rhs[i] - h[i] * m[i + 1]) / diag[i];
        }
    }
    let mut i = 0;
    while px[i + 1] <= x {
        i += 1;
    }
    let (a, b) = (px[i + 1] - x, x - px[i]);
    let hi = h[i];
    let y = m[i] * a * a * a / (6.0 * hi)
        + m[i + 1] * b * b * b / (6.0 * hi)
        + (py[i] / hi - m[i] * hi / 6.0) * a
        + (py[i + 1] / hi - m[i + 1] * hi / 6.0) * b;
    y.clamp(0.0, 1.0)
}

/// Step 3 from the definitions: own Levels, master Levels, own curve,
/// master curve, each only if it counts; `own` is `None` for master only.
fn reference_channel(tone: &Tone, counts: &Counts, own: Option<usize>, v: f64) -> f64 {
    let levels = [&tone.levels.red, &tone.levels.green, &tone.levels.blue];
    let curves = [&tone.curves.red, &tone.curves.green, &tone.curves.blue];
    let mut v = v.clamp(0.0, 1.0);
    if let Some(c) = own.filter(|&c| c < 3 && counts.levels[c + 1]) {
        v = reference_levels(levels[c], v);
    }
    if counts.levels[0] {
        v = reference_levels(&tone.levels.master, v);
    }
    if let Some(c) = own.filter(|&c| c < 3 && counts.curves[c + 1]) {
        v = reference_curve(curves[c], v);
    }
    if counts.curves[0] {
        v = reference_curve(&tone.curves.master, v);
    }
    v
}

/// The slow order of design 4.2 [C], pixel by pixel, in f64, with the exact
/// encode and decode functions and no tables. For tests.
///
/// Written apart from the stage: Levels and Curves come from their
/// definitions here (its own clamp, power and spline solve); balance comes
/// from `balance_gains` (the gains, rounded to f32, are the setting's
/// definition), and saturation, the black-and-white mix and toning from the
/// reference free functions (`saturate`, `bw_mix`, `tone_grey`), which take
/// and give f32. `px` holds the scan's channels; the result holds
/// `tone.output_channels(scan_channels)` linear values.
#[doc(hidden)]
pub fn reference_tone(tone: &Tone, scan_channels: u8, px: &[f32]) -> Vec<f64> {
    let gray = is_gray(scan_channels);
    let counts = Counts::of(tone, gray);
    let n = usize::from(counts.in_channels());
    let gains = if counts.balance {
        balance_gains(&tone.balance)
    } else {
        [1.0; 3]
    };
    let mut lin: Vec<f64> = (0..n)
        .map(|c| f64::from(px[c]) * f64::from(gains[c]))
        .collect();
    if counts.levels_or_curves() || counts.saturation {
        let mut enc: Vec<f64> = lin.iter().map(|&x| encode_f64(x)).collect();
        if counts.levels_or_curves() {
            for (c, e) in enc.iter_mut().enumerate() {
                *e = reference_channel(tone, &counts, (!gray).then_some(c), *e);
            }
        }
        lin = if counts.saturation {
            let e = [enc[0] as f32, enc[1] as f32, enc[2] as f32];
            saturate(e, &tone.saturation).map(f64::from).to_vec()
        } else {
            enc.iter().map(|&e| decode_f64(e)).collect()
        };
    }
    if counts.bw {
        let rgb = [lin[0] as f32, lin[1] as f32, lin[2] as f32];
        lin = vec![f64::from(bw_mix(rgb, &tone.bw))];
    }
    if counts.toning {
        lin = tone_grey(lin[0] as f32, &tone.toning)
            .map(f64::from)
            .to_vec();
    }
    lin
}

/// The per-channel part alone (Levels then Curves, call C6) on a perceptual
/// value, in f64, from the definitions. For tests. `channel` 0, 1, 2 is red,
/// green, blue: that channel's own Levels and curve, then master's; any
/// other `channel` gives master's only (a grey scan's path). The groups
/// that count are those of a colour scan.
#[doc(hidden)]
pub fn reference_levels_curves(tone: &Tone, channel: usize, v: f64) -> f64 {
    let counts = Counts::of(tone, false);
    reference_channel(tone, &counts, (channel < 3).then_some(channel), v)
}
