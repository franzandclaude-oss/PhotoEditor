//! Auto (stage 3, Task 7): the film base and the black and white points of
//! a raw negative, worked out from the scanner's own values. Colour only:
//! Auto never trims. It finds the film border only to read the base from
//! it and to keep border and holder out of what it measures; nothing it
//! finds is stored.
//!
//! Everything is read from one pyramid level ([`auto_level`]) in place, as
//! whole numbers (16-bit steps `k`; an 8-bit sample counts as `k × 257`),
//! into integer counts. No float copy of the level is made. Work is split
//! across threads only where each part writes its own counts, or where
//! partial counts are added (whole numbers: the sum is the same in any
//! order), so Auto gives the same bits on any number of threads.
//!
//! **Bare light is not assumed to be at full scale** (R2, C1): where it sits
//! depends on the scanner. **A border is judged by the border, not by the
//! picture** (second check): an overexposed or uniformly dense picture says
//! nothing about whether the flat clear band beside it is film. What tells
//! film from bare light is the physics of the two: bare light is one level,
//! clearer than any film; film has one base, and nothing on it is clearer.
//!
//! The recipe (plan, Task 7, with the checks' findings):
//!
//! 1. **Per line** (each column over the middle half of the rows, each row
//!    over the middle half of the columns): a 256-bin histogram per channel
//!    of the density from full scale, `log10(65535 / k)`, in steps of
//!    [`LINE_BIN`] (0 to 5.12, the density of [`V_FLOOR`]), the sum of the
//!    values (the line's exact mean), and how many pixels are at full scale
//!    in every channel (clipped). From each edge to the middle the lines
//!    fall into **plateaus**: runs whose per-channel medians stay within
//!    [`REBATE_BAND`] of each other. The first, from the edge, is split
//!    where its exact means hold two flat levels, the outer clearer (bare
//!    light and clear film within the band of it, merged by the bins).
//!
//!    A plateau is **flat** when it has at least [`EDGE_LINES`] lines, is
//!    not a steady gradient (every line denser, or every line clearer, than
//!    the last, some channel changing by half the band: a blur or a light
//!    leak), and at most [`FLAT_SHARE`] of its pixels are clearer than its
//!    median by more than [`REBATE_BAND`] in a channel. It is
//!    **border-shaped** when also the picture starts after it (the lines'
//!    mean density rising above it by [`EDGE_STEP`] for [`EDGE_RUN`] lines)
//!    and nothing from there to the middle is clearer than it (at most
//!    [`CLEARER_SHARE`] of the pixels): film is never clearer than its base.
//!    **Border-like**: border-shaped with at least [`MIN_SAMPLED`] pixels
//!    sampled.
//!
//!    From the edge, the **holder** is the run of plateaus that are:
//!    **bare light**: over half clipped; or (rule b) clearer by at least a
//!    bin in every channel than a border-shaped plateau just inside it
//!    (within [`HOLDER_BLUR`], through plateaus lying between the two): by
//!    [`EDGE_STEP`] or more, or less but at the scan's edge, too small to
//!    be a candidate, an edge or a blur (nothing else it could be), so the
//!    inner one is the border, however close to bare light; clearer by
//!    less and none of these, which is film can't be told: that side has
//!    no candidate and the clearer is kept out of an estimate; or as clear
//!    as bare light known from another side (within the band), or a level
//!    found not to be film (below); **opaque** (denser by more than
//!    [`OPAQUE_STEP`] in every channel than the clearest film anywhere, per
//!    channel the least 10th percentile of a line, and ending within
//!    [`OPAQUE_MAX_SHARE`] of the side: a wider dense band is picture, a
//!    sky); its **flare** (after it, within the same share, plateaus
//!    getting clearer but still denser than the clearest film by more than
//!    [`FLARE_STEP`] in every channel); the holder's **edge** (fewer than
//!    [`EDGE_LINES`] lines lying between their neighbours in every channel)
//!    or (rule c) after bare light and within [`HOLDER_BLUR`] of it, a
//!    steady gradient: bare light blurred into what lies inside it. A blur
//!    is passed over in looking for a candidate, and kept out of an
//!    estimate, but is not holder (a picture can start with a gradient
//!    too; step 1b finds the holder's edge line by line). The plateau after
//!    them is the side's **candidate** if at least [`MIN_SAMPLED`] pixels
//!    were sampled in it. Between a border-like candidate and the picture,
//!    a plateau clipped or clearer than it by [`EDGE_STEP`] in every
//!    channel is bare light too (sprocket holes). A candidate inside bare
//!    light, or with holes beside it, is **film for certain**.
//!
//!    **Across the sides** (rule a; film has one base): a border-like
//!    candidate as clear as bare light found on any side is bare light,
//!    unless it is film for certain. With bare light seen anywhere, every
//!    candidate left is film, and the base is the clearest of them: those
//!    within the band of it **agree**, a denser one is picture. With none
//!    seen, a clearer candidate may be bare light straight against the
//!    picture, so those within the band of the densest agree, and the
//!    clearer are read past as bare light: their sides are read again from
//!    the edge with that level known to be bare light, and so on until
//!    nothing new is learnt. The agreeing candidates are **credible**
//!    (decision 207, by Billy) when two or more sides agree: roll film
//!    carries unexposed rebate along its long edges, outside the camera
//!    gate, so bare light meets the picture only at a cut end, never on two
//!    opposite sides with nothing between; were a band on a long edge bare
//!    light, the rebate would lie inside it as a nested plateau (rule b,
//!    which at the scan's edge also takes film flat all the way to the
//!    middle when it is the clearest film in the scan: a blank frame). One
//!    side alone is credible only with evidence that it is not bare light
//!    (decision 205): light clipped at full scale somewhere in the scan; on
//!    its side, a clearer plateau outside it, sprocket holes beside it, or an
//!    opaque holder straight outside it; or a flat border-like band
//!    elsewhere clearer than it (read past as bare light: bare light is the
//!    clearest level of all). One side alone, unclipped, with nothing beyond
//!    it and no other evidence, gives no base: `Estimated`, with every
//!    border-like candidate kept out of the estimate (it may be bare light).
//!    The provisional base `P` is the clearest of the agreeing candidates.
//!
//!    **What R2 can't see** (decision 209, by Billy; it amends 206): bare
//!    light against the picture on two or more sides (opposite or
//!    adjacent), with no rebate anywhere in the scan, is read as border.
//!    Real cases: film exposed across the sprocket holes; trimmed film; a
//!    single frame cut through the picture at both ends with the long
//!    edges hidden; a rebate too thin to resolve ([`EDGE_LINES`] lines at
//!    the level read). The plan's named R2 test (open margin, no film
//!    border) is held only where the bare light is clipped. With no
//!    evidence, agreeing sides are not all taken: film has one base and
//!    bare light is the clearest level, so a side clearer than the densest
//!    agreeing side by [`LINE_BIN`] in every channel (exact means) is
//!    dropped as bare light, and the rest, if two or more, are read.
//!    Documented cost: two rebates that differ by [`LINE_BIN`] or more in
//!    every channel, with no evidence, are estimated, not read. Safe under
//!    R2: the estimate is near the clearer (true) rebate, never bare light.
//! 2. **With `P`**, pixels are classed: **open** where clipped, or clearer
//!    than `P` by more than [`EDGE_STEP`] in every channel; **opaque** where
//!    the transmission is under 2 % of `P` in every channel. Per line again,
//!    the histogram of the other pixels and the shares of these. From each
//!    edge: the **holder** is at least step 1's, then the run of lines over
//!    half open or opaque (an opaque run only if it ends within
//!    [`OPAQUE_MAX_SHARE`] of the side), or whose median is clearer than
//!    `P` by more than [`REBATE_BAND`] (bare light averaged with film); the
//!    **border** starts within [`EDGE_LINES`] lines after it at a line
//!    whose median is within [`REBATE_BAND`] of `P`, and runs while the
//!    line's **dense end** (per channel the 90th percentile of density, mean
//!    over the channels, from `P`) stays within [`REBATE_BAND`] of its
//!    lowest (lines whose median is clearer than that are passed over: a
//!    hole's edge); the **picture** starts where the dense end rises above
//!    the lowest by [`EDGE_STEP`] for [`EDGE_RUN`] lines. The dense end,
//!    not the median: thin picture at the base's density (foliage against a
//!    clear sky) doesn't hold the border open. A side with no picture start
//!    has no border.
//! 3. **The base** (decision 206, by Billy): per side, the median of its
//!    border pixels (whole lines), open and opaque left out; of the sides
//!    whose candidate agreed, whose border has at least [`MIN_PIXELS`]
//!    pixels, and which agree with another such side within the band or
//!    have evidence of their own, the clearest. Film is never clearer than
//!    its base; a denser border is fog or an edge effect (Ste reads his base
//!    by hand from the clearest border). With no such side, the median of
//!    every side's border pixels. "Within the band" compares the 0.02-binned
//!    medians.
//!
//!    `Border`, when nothing in the film inside the border (the level less
//!    holder and border, less a 2 % margin) says the base is too dense: at
//!    most 0.1 % of its pixels open by `P` without being clipped, and no
//!    channel's 0.1st percentile of density below `-REBATE_BAND` (film is
//!    never clearer than its base).
//!
//!    Otherwise: the roll's base (`Roll`), or an estimate (`Estimated`): the
//!    99.9th percentile per channel of the unclipped pixels of the level
//!    less what step 1 kept out (holder, blur, and candidates that may be
//!    bare light), after leaving out a **separate bright cluster**:
//!    everything clearer than the densest gap of at least [`EDGE_STEP`] in
//!    mean density (bins of 0.01 holding at most 1 in 10,000 of the pixels)
//!    that has at most [`BRIGHT_MAX_SHARE`] of the pixels on its clear side.
//!    Bare light, sprocket holes and their averaged edges are such a
//!    cluster; film is continuous. Any holder too thin to be a plateau
//!    (lines over half open or opaque by the base used) is set aside too.
//! 4. **The points** (`align` only): in the measured area (the trim, or the
//!    level less the holder and border found) less a 2 % margin, open
//!    pixels left out, and opaque ones only if an opaque holder was found
//!    (decision 204: with none, a pixel that dense is picture, a dense sky,
//!    and is measured), per channel: black at the 0.1st percentile of
//!    density, white at the 99.9th, from a histogram of every 16-bit step
//!    (exact: density falls as the value rises, so a percentile of values
//!    is the percentile of densities).
//!
//! Nothing credible to measure (no pixel of the measured area that is
//! neither open nor opaque; or an estimated base under
//! [`BASE_MIN`](super::BASE_MIN)) is [`EngineError::NothingToMeasure`].

use super::{BASE_MIN, BaseFrom, Conversion, V_FLOOR};
use crate::{EngineError, Raster};
use pe_io::Samples;
use rayon::prelude::*;
use std::sync::OnceLock;

/// How far apart (density) lines of one plateau, or of the border, may be.
pub const REBATE_BAND: f64 = 0.08;
/// The step (density) from bare light to film, and from border to picture.
pub const EDGE_STEP: f64 = 0.15;
/// Lines the picture must stay above the border for it to have started.
pub const EDGE_RUN: usize = 8;
/// A run of fewer lines than this between two others is an edge between
/// them (blurred, or averaged into a reduced level), not a region.
pub const EDGE_LINES: usize = 3;
/// Denser than the clearest film by more than this (2 % of its light) in
/// every channel: an opaque holder.
pub const OPAQUE_STEP: f64 = 1.7;
/// Denser than the clearest film by more than this (6 % of its light) in
/// every channel, getting clearer after an opaque holder: the holder's
/// flared edge (Ste's reaches 3 % of the base).
pub const FLARE_STEP: f64 = 1.2;
/// The most of a side (as a share of its lines) an opaque holder covers.
/// A wider dense band from the edge is picture (a dense sky), not holder.
pub const OPAQUE_MAX_SHARE: f64 = 0.05;
/// The least border pixels a base is read from (whole lines).
pub const MIN_PIXELS: u64 = 2_000;
/// The least pixels a candidate's median is read from: its lines over the
/// middle half of the other side, as they are sampled (2,000 pixels of the
/// level covered).
pub const MIN_SAMPLED: u64 = 1_000;
/// The widest blur (in full-size pixels) between bare light and what lies
/// inside it: the scanner's optics spread a sharp edge over this many
/// pixels at most. Ste's scans: the 120 holder's edge about 32 (8 lines at
/// level 2), the 35 mm strip's about 30 (15 lines at level 1); this is
/// twice that. At a reduced level it is that many pixels of level 0, so
/// halved per level.
pub const HOLDER_BLUR: u32 = 64;
/// The most of a border-like plateau's pixels that may be clearer than its
/// median by more than [`REBATE_BAND`] in a channel.
pub const FLAT_SHARE: f64 = 0.01;
/// The most of the picture's pixels that may be clearer than a border by
/// more than [`REBATE_BAND`] in a channel.
pub const CLEARER_SHARE: f64 = 0.001;
/// The most of the measured area a separate bright cluster (bare light and
/// its blends with the film) may hold for an estimate to leave it out.
pub const BRIGHT_MAX_SHARE: f64 = 0.2;
/// Auto reads the smallest level whose short side is at least this.
pub const AUTO_SHORT_SIDE: u32 = 1_000;
/// The density step of a per-line histogram bin.
pub const LINE_BIN: f64 = 0.02;

/// Bins per channel of a per-line histogram.
const LINE_BINS: usize = 256;
/// A pixel under this share of `P` in every channel is opaque.
const OPAQUE_SHARE: f64 = 0.02;
/// Full scale, as a 16-bit step.
const FULL: u16 = u16::MAX;
/// Steps of a whole-value histogram.
const STEPS: usize = 1 << 16;
/// Bins of 0.01 of mean density (0 to 5.12) for the bright-cluster gap.
const MEAN_BINS: usize = 512;
/// A mean-density bin is empty in a gap if it holds at most 1 in this many
/// of the pixels.
const GAP_EMPTY: u64 = 10_000;
/// Row bands a sweep is split into (fixed, so the partials are the same on
/// any number of threads).
const BANDS: usize = 16;
/// Columns per task when columns are counted.
const COLUMN_GROUP: usize = 256;

/// A rectangle of pixels, half open: `x0..x1` by `y0..y1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

/// What Auto worked out.
#[derive(Clone, Debug, PartialEq)]
pub struct AutoResult {
    /// Valid; `base_from` says how the base was got.
    pub conversion: Conversion,
    /// The measured area, in level 0 source pixels (unturned): the hand
    /// trim, or the level less the holder and border found.
    pub measured: Rect,
    /// The 50th percentile of transmission (0 to 1) of the measured area
    /// less its 2 % margin, open and opaque pixels left out: the base
    /// eyedropper's check. Grey: the one channel, three times.
    pub median_transmission: [f32; 3],
}

/// What is asked (IH2-S7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoMode {
    /// The first Auto on open: exposure, contrast and balances 0.
    Start,
    /// Auto pressed again: base and points worked out again; on or off,
    /// exposure, contrast and balances kept from the current conversion.
    Again,
    /// Detect: the current conversion with only its base and `base_from`
    /// changed (and made valid for the new base).
    DetectBase,
}

/// The level Auto reads, from the sizes of the levels (level 0 first): the
/// smallest whose short side is at least [`AUTO_SHORT_SIDE`], or level 0
/// if none is.
#[doc(hidden)]
pub fn auto_level(dims: &[(u32, u32)]) -> u8 {
    dims.iter()
        .rposition(|&(w, h)| w.min(h) >= AUTO_SHORT_SIDE)
        .map_or(0, |l| l as u8)
}

/// Bytes of Auto's per-line statistics for a scan of this size (level 0):
/// one record per column and per row of the level it reads, 256 bins of
/// `u32` per channel and three counts, and a `u64` sum per channel.
#[doc(hidden)]
pub fn auto_line_stats_bytes(width: u32, height: u32, channels: u8) -> u64 {
    let dims = crate::level_dims(width, height);
    let (w, h) = dims[usize::from(auto_level(&dims))];
    let ch = usize::from(channels);
    (u64::from(w) + u64::from(h)) * (line_stride(ch) * 4 + ch * 8) as u64
}

/// What the renderer hands to Auto.
pub(crate) struct AutoInput<'a> {
    pub level: &'a Raster,
    pub level_number: u8,
    /// The scan's size (level 0).
    pub scan: (u32, u32),
    /// The hand trim: the kept part at this level, and the trim itself in
    /// level 0 pixels.
    pub trim: Option<(Rect, Rect)>,
    pub mode: AutoMode,
    /// The roll setting's base and where that base came from.
    pub roll_base: Option<([f32; 3], BaseFrom)>,
    pub align: bool,
    pub current: Option<&'a Conversion>,
}

/// Auto on one level.
pub(crate) fn auto(input: &AutoInput) -> Result<AutoResult, EngineError> {
    let raster = input.level;
    let found = match &raster.samples {
        Samples::U8(s) => measure(&Img::new(s, raster), input)?,
        Samples::U16(s) => measure(&Img::new(s, raster), input)?,
    };
    Ok(finish(input, raster, found))
}

// ------------------------------------------------------------ the level

/// A sample read as a 16-bit step.
trait Px: Copy + Send + Sync {
    fn k(self) -> u16;
}

impl Px for u16 {
    fn k(self) -> u16 {
        self
    }
}

impl Px for u8 {
    fn k(self) -> u16 {
        u16::from(self) * 257
    }
}

struct Img<'a, T> {
    s: &'a [T],
    w: usize,
    h: usize,
    ch: usize,
}

impl<'a, T: Px> Img<'a, T> {
    fn new(s: &'a [T], raster: &Raster) -> Self {
        Img {
            s,
            w: raster.width as usize,
            h: raster.height as usize,
            ch: usize::from(raster.channels).clamp(1, 3),
        }
    }

    /// Pixels `x0..x1` of row `y`, interleaved.
    fn row(&self, y: usize, x0: usize, x1: usize) -> &'a [T] {
        let at = y * self.w;
        &self.s[(at + x0) * self.ch..(at + x1) * self.ch]
    }
}

/// The middle half of `0..n` (never empty when `n > 0`).
fn middle_half(n: usize) -> (usize, usize) {
    (n / 4, n - n / 4)
}

/// Density from full scale of step `k`.
fn abs_density(k: u16) -> f64 {
    let v = (f64::from(k) / f64::from(FULL)).max(V_FLOOR);
    -v.log10()
}

/// The per-line bin of each 16-bit step.
fn line_bin_of() -> &'static [u8] {
    static BINS: OnceLock<Vec<u8>> = OnceLock::new();
    BINS.get_or_init(|| {
        (0..STEPS)
            .map(|k| {
                let d = abs_density(k as u16);
                ((d / LINE_BIN).floor() as usize).min(LINE_BINS - 1) as u8
            })
            .collect()
    })
}

/// The density from full scale of each 16-bit step, in thousandths.
fn milli_density_of() -> &'static [u16] {
    static MILLI: OnceLock<Vec<u16>> = OnceLock::new();
    MILLI.get_or_init(|| {
        (0..STEPS)
            .map(|k| (abs_density(k as u16) * 1000.0).round() as u16)
            .collect()
    })
}

/// A pixel's mean density over its channels, in bins of 0.01.
fn mean_bin<T: Px>(px: &[T]) -> usize {
    let milli = milli_density_of();
    let sum: usize = px
        .iter()
        .map(|p| usize::from(milli[usize::from(p.k())]))
        .sum();
    (sum / (px.len() * 10)).min(MEAN_BINS - 1)
}

/// Density from full scale at the middle of a per-line bin.
fn bin_density(bin: usize) -> f64 {
    (bin as f64 + 0.5) * LINE_BIN
}

fn clipped<T: Px>(px: &[T]) -> bool {
    px.iter().all(|p| p.k() == FULL)
}

fn mean(d: [f64; 3], ch: usize) -> f64 {
    d.iter().take(ch).sum::<f64>() / ch as f64
}

/// Grey: channel 0 in all three.
fn widen<T: Copy>(a: [T; 3], ch: usize) -> [T; 3] {
    if ch == 1 { [a[0]; 3] } else { a }
}

/// The bin holding the `num / den` quantile (nearest rank) of the counts;
/// `None` when there are none.
fn nearest_rank<N: Copy + Into<u64>>(bins: &[N], num: u64, den: u64) -> Option<usize> {
    let total: u64 = bins.iter().map(|&n| n.into()).sum();
    if total == 0 {
        return None;
    }
    let rank = (total * num).div_ceil(den).max(1);
    let mut seen = 0u64;
    for (i, &n) in bins.iter().enumerate() {
        seen += n.into();
        if seen >= rank {
            return Some(i);
        }
    }
    None
}

// ------------------------------------------------------ per-line counts

/// u32s per line: the bins of every channel, then sampled, flagged (pass 1:
/// clipped; pass 2: open or opaque) and opaque.
fn line_stride(ch: usize) -> usize {
    ch * LINE_BINS + 3
}

/// Per-line counts for every column or every row of the level.
struct Lines {
    ch: usize,
    n: usize,
    data: Vec<u32>,
    /// Per line and channel, the sum of the counted pixels' 16-bit steps:
    /// the line's exact mean, finer than its bins (pass 1).
    sums: Vec<u64>,
}

impl Lines {
    fn new(n: usize, ch: usize) -> Result<Self, EngineError> {
        let count = n * line_stride(ch);
        let mut data = Vec::new();
        data.try_reserve_exact(count)
            .map_err(|_| EngineError::too_large(count as u64 * 4))?;
        data.resize(count, 0);
        let mut sums = Vec::new();
        sums.try_reserve_exact(n * ch)
            .map_err(|_| EngineError::too_large((n * ch) as u64 * 8))?;
        sums.resize(n * ch, 0);
        Ok(Lines { ch, n, data, sums })
    }

    fn clear(&mut self) {
        self.data.fill(0);
        self.sums.fill(0);
    }

    /// Per channel, the density (from full scale) of the mean value of the
    /// counted pixels of line `l`: exact, where the median is read to a
    /// bin.
    fn mean_density(&self, l: usize) -> Option<[f64; 3]> {
        let count: u64 = self.line(l)[..LINE_BINS]
            .iter()
            .map(|&n| u64::from(n))
            .sum();
        if count == 0 {
            return None;
        }
        let mut out = [0.0; 3];
        for (c, slot) in out.iter_mut().enumerate().take(self.ch) {
            let v = self.sums[l * self.ch + c] as f64 / count as f64 / f64::from(FULL);
            *slot = -v.max(V_FLOOR).log10();
        }
        Some(widen(out, self.ch))
    }

    fn line(&self, i: usize) -> &[u32] {
        let s = line_stride(self.ch);
        &self.data[i * s..(i + 1) * s]
    }

    fn sampled(&self, i: usize) -> u64 {
        u64::from(self.line(i)[self.ch * LINE_BINS])
    }

    fn flagged(&self, i: usize) -> u64 {
        u64::from(self.line(i)[self.ch * LINE_BINS + 1])
    }

    fn opaque(&self, i: usize) -> u64 {
        u64::from(self.line(i)[self.ch * LINE_BINS + 2])
    }

    /// The per-channel bins of the counted pixels of lines `from..to`.
    fn bins(&self, from: usize, to: usize) -> Vec<[u64; LINE_BINS]> {
        (0..self.ch)
            .map(|c| {
                let mut bins = [0u64; LINE_BINS];
                for i in from..to {
                    let line = &self.line(i)[c * LINE_BINS..(c + 1) * LINE_BINS];
                    for (b, &n) in bins.iter_mut().zip(line) {
                        *b += u64::from(n);
                    }
                }
                bins
            })
            .collect()
    }

    /// Per channel, the `num / den` quantile of density (from full scale)
    /// of the counted pixels of lines `from..to`; `None` if there are none.
    fn quantile(&self, from: usize, to: usize, num: u64, den: u64) -> Option<[f64; 3]> {
        let mut out = [0.0; 3];
        for (slot, bins) in out.iter_mut().zip(self.bins(from, to)) {
            *slot = bin_density(nearest_rank(&bins, num, den)?);
        }
        Some(widen(out, self.ch))
    }

    fn median(&self, from: usize, to: usize) -> Option<[f64; 3]> {
        self.quantile(from, to, 1, 2)
    }

    /// Counted pixels of lines `from..to` clearer than `level - REBATE_BAND`
    /// in channel `c`, the most of any channel, and all counted pixels.
    fn clearer_than(&self, from: usize, to: usize, level: [f64; 3]) -> (u64, u64) {
        let bins = self.bins(from, to);
        let total = bins.first().map_or(0, |b| b.iter().sum());
        let most = bins
            .iter()
            .enumerate()
            .map(|(c, b)| {
                b.iter()
                    .enumerate()
                    .filter(|&(i, _)| bin_density(i) < level[c] - REBATE_BAND - 1e-9)
                    .map(|(_, &n)| n)
                    .sum::<u64>()
            })
            .max()
            .unwrap_or(0);
        (most, total)
    }
}

/// How one pixel counts in a per-line pass: into the histograms, as
/// flagged, as opaque.
type LineClass<'a, T> = &'a (dyn Fn(&[T]) -> (bool, bool, bool) + Sync);

/// Counts every column (over the middle half of the rows) into `cols` and
/// every row (over the middle half of the columns) into `rows`.
fn count_lines<T: Px>(img: &Img<T>, cols: &mut Lines, rows: &mut Lines, class: LineClass<T>) {
    let ch = img.ch;
    let stride = line_stride(ch);
    let bin_of = line_bin_of();
    let add = |record: &mut [u32], sums: &mut [u64], px: &[T]| {
        let (counted, flagged, opaque) = class(px);
        record[ch * LINE_BINS] += 1;
        if flagged {
            record[ch * LINE_BINS + 1] += 1;
        }
        if opaque {
            record[ch * LINE_BINS + 2] += 1;
        }
        if counted {
            for (c, p) in px.iter().enumerate() {
                record[c * LINE_BINS + usize::from(bin_of[usize::from(p.k())])] += 1;
                sums[c] += u64::from(p.k());
            }
        }
    };
    let (cx0, cx1) = middle_half(img.w);
    rows.data
        .par_chunks_mut(stride)
        .zip(rows.sums.par_chunks_mut(ch))
        .enumerate()
        .for_each(|(y, (record, sums))| {
            for px in img.row(y, cx0, cx1).chunks_exact(ch) {
                add(record, sums, px);
            }
        });
    let (ry0, ry1) = middle_half(img.h);
    cols.data
        .par_chunks_mut(stride * COLUMN_GROUP)
        .zip(cols.sums.par_chunks_mut(ch * COLUMN_GROUP))
        .enumerate()
        .for_each(|(g, (records, sums))| {
            let x0 = g * COLUMN_GROUP;
            let x1 = x0 + records.len() / stride;
            for y in ry0..ry1 {
                let row = img.row(y, x0, x1);
                for ((px, record), sums) in row
                    .chunks_exact(ch)
                    .zip(records.chunks_exact_mut(stride))
                    .zip(sums.chunks_exact_mut(ch))
                {
                    add(record, sums, px);
                }
            }
        });
}

// ----------------------------------------------------------------- sides

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Left,
    Top,
    Right,
    Bottom,
}

const SIDES: [Side; 4] = [Side::Left, Side::Top, Side::Right, Side::Bottom];

impl Side {
    fn of<'a>(self, cols: &'a Lines, rows: &'a Lines) -> &'a Lines {
        match self {
            Side::Left | Side::Right => cols,
            Side::Top | Side::Bottom => rows,
        }
    }
}

/// One side's lines, counted from that side inwards.
struct SideLines<'a> {
    side: Side,
    lines: &'a Lines,
}

impl SideLines<'_> {
    /// Lines from the side to the middle.
    fn half(&self) -> usize {
        self.lines.n.div_ceil(2)
    }

    /// The line `i` lines in.
    fn at(&self, i: usize) -> usize {
        match self.side {
            Side::Left | Side::Top => i,
            Side::Right | Side::Bottom => self.lines.n - 1 - i,
        }
    }

    /// Lines `from..to` in, as a range of the level's lines.
    fn range(&self, from: usize, to: usize) -> (usize, usize) {
        match self.side {
            Side::Left | Side::Top => (from, to),
            Side::Right | Side::Bottom => (self.lines.n - to, self.lines.n - from),
        }
    }

    fn median(&self, i: usize) -> Option<[f64; 3]> {
        let l = self.at(i);
        self.lines.median(l, l + 1)
    }

    /// The dense end of line `i`: per channel, the 90th percentile of
    /// density (its densest tenth).
    fn dense_end(&self, i: usize) -> Option<[f64; 3]> {
        let l = self.at(i);
        self.lines.quantile(l, l + 1, 9, 10)
    }

    /// The exact mean of line `i` as a density per channel (pass 1).
    fn mean_density(&self, i: usize) -> Option<[f64; 3]> {
        self.lines.mean_density(self.at(i))
    }

    /// The most lines in an opaque holder may reach.
    fn opaque_cap(&self) -> usize {
        (self.lines.n as f64 * OPAQUE_MAX_SHARE).ceil() as usize
    }

    /// Where the picture starts at or after `from`: the first of
    /// [`EDGE_RUN`] lines whose value from `value` is above `level +
    /// EDGE_STEP`, starting before the middle.
    fn picture_start(
        &self,
        from: usize,
        value: &dyn Fn(usize) -> Option<f64>,
        level: f64,
    ) -> Option<usize> {
        let n = self.half();
        let mut run = 0;
        for j in from..self.lines.n {
            if value(j).is_some_and(|v| v > level + EDGE_STEP) {
                run += 1;
                if run == EDGE_RUN {
                    return Some(j + 1 - EDGE_RUN);
                }
            } else {
                run = 0;
                if j >= n {
                    break;
                }
            }
        }
        None
    }
}

/// A run of lines from one side, `from..to` lines in.
#[derive(Clone, Copy, Debug)]
struct Plateau {
    from: usize,
    to: usize,
    median: [f64; 3],
    sampled: u64,
    clipped: u64,
}

impl Plateau {
    fn lines(&self) -> usize {
        self.to - self.from
    }

    fn is_clipped(&self) -> bool {
        self.clipped * 2 >= self.sampled
    }
}

/// The plateaus of one side, outermost first, from pass 1. The first, if it
/// starts at the side's edge, is split where it holds bare light outside
/// the film within the band ([`split_outer`]).
fn plateaus(s: &SideLines) -> Vec<Plateau> {
    let n = s.half();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < n {
        let from = i;
        let Some(first) = s.median(i) else {
            i += 1;
            continue;
        };
        let (mut lo, mut hi) = (first, first);
        i += 1;
        while i < n {
            let Some(m) = s.median(i) else { break };
            let fits = (0..3).all(|c| hi[c].max(m[c]) - lo[c].min(m[c]) <= REBATE_BAND + 1e-9);
            if !fits {
                break;
            }
            for c in 0..3 {
                lo[c] = lo[c].min(m[c]);
                hi[c] = hi[c].max(m[c]);
            }
            i += 1;
        }
        runs.push((from, i));
    }
    if let Some(&(0, to)) = runs.first()
        && let Some((outer, inner)) = split_outer(s, 0, to)
    {
        let parts = [(0, outer), (outer, inner), (inner, to)];
        runs.splice(0..1, parts.into_iter().filter(|&(a, b)| a < b));
    }
    runs.into_iter()
        .filter_map(|(from, to)| {
            let (a, b) = s.range(from, to);
            let (mut sampled, mut clipped) = (0u64, 0u64);
            for l in a..b {
                sampled += s.lines.sampled(l);
                clipped += s.lines.flagged(l);
            }
            s.lines.median(a, b).map(|median| Plateau {
                from,
                to,
                median,
                sampled,
                clipped,
            })
        })
        .collect()
}

/// Where the lines `from..to` of a side (a plateau from its edge) hold two
/// flat levels, the outer clearer in every channel: bare light outside
/// film that is within the band of it (clear film beside bare light that
/// is not at full scale), merged into one plateau by the bins. Read from
/// the lines' exact means: two runs of at least [`EDGE_LINES`] lines, with
/// at most `EDGE_LINES - 1` lines of blur between them lying between the
/// two, apart in every channel by at least twice the larger run's own
/// spread (a steady gradient never is: across at most two lines of blur its
/// gap is at most 1.5 times the spread of the shortest runs), and in mean
/// density by at least [`LINE_BIN`] (more than a film border's own
/// unevenness: Ste's varies by about 0.01 across its width). The largest
/// such step: `(outer end, inner start)`.
fn split_outer(s: &SideLines, from: usize, to: usize) -> Option<(usize, usize)> {
    let ch = s.lines.ch;
    let n = to - from;
    if n < 2 * EDGE_LINES {
        return None;
    }
    let d: Vec<[f64; 3]> = (from..to)
        .map(|i| s.mean_density(i))
        .collect::<Option<_>>()?;
    // Per channel (least, most, sum) of lines 0..i, and of lines i..n.
    type Span = ([f64; 3], [f64; 3], [f64; 3]);
    let empty: Span = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3], [0.0; 3]);
    let with = |(mut lo, mut hi, mut sum): Span, l: &[f64; 3]| {
        for c in 0..3 {
            lo[c] = lo[c].min(l[c]);
            hi[c] = hi[c].max(l[c]);
            sum[c] += l[c];
        }
        (lo, hi, sum)
    };
    let mut before = vec![empty; n + 1];
    for i in 0..n {
        before[i + 1] = with(before[i], &d[i]);
    }
    let mut after = vec![empty; n + 1];
    for i in (0..n).rev() {
        after[i] = with(after[i + 1], &d[i]);
    }
    let mut best: Option<(f64, usize, usize)> = None;
    for a in EDGE_LINES..=n - EDGE_LINES {
        for b in a..(a + EDGE_LINES).min(n - EDGE_LINES + 1) {
            let (olo, ohi, osum) = before[a];
            let (ilo, ihi, isum) = after[b];
            let apart = (0..ch).all(|c| {
                let gap = ilo[c] - ohi[c];
                gap > 0.0 && gap >= 2.0 * (ohi[c] - olo[c]).max(ihi[c] - ilo[c])
            });
            let blur_between = d[a..b]
                .iter()
                .all(|l| (0..ch).all(|c| olo[c] <= l[c] && l[c] <= ihi[c]));
            if !(apart && blur_between) {
                continue;
            }
            let step = (0..ch)
                .map(|c| isum[c] / (n - b) as f64 - osum[c] / a as f64)
                .sum::<f64>()
                / ch as f64;
            if step >= LINE_BIN && best.is_none_or(|(most, _, _)| step > most) {
                best = Some((step, a, b));
            }
        }
    }
    best.map(|(_, a, b)| (from + a, from + b))
}

/// Whether plateau `p` is a steady gradient, not a flat region: every line
/// denser than the one before it, or every line clearer (exact means, mean
/// over the channels), with some channel changing by at least half the band
/// across it. Bare light blurred into what lies inside it is such a run,
/// and so is a light leak; a film border is flat (its unevenness is a few
/// hundredths across its width, not a change line on line).
fn is_slope(s: &SideLines, p: &Plateau) -> bool {
    let ch = s.lines.ch;
    if p.lines() < 2 {
        return false;
    }
    let Some(d) = (p.from..p.to)
        .map(|i| s.mean_density(i))
        .collect::<Option<Vec<[f64; 3]>>>()
    else {
        return false;
    };
    let m: Vec<f64> = d.iter().map(|l| mean(*l, ch)).collect();
    let steady = m.windows(2).all(|w| w[1] > w[0]) || m.windows(2).all(|w| w[1] < w[0]);
    let (first, last) = (d[0], d[d.len() - 1]);
    steady && (0..ch).any(|c| (last[c] - first[c]).abs() >= REBATE_BAND / 2.0)
}

/// The clearest film per channel: the least 10th percentile of density of
/// any line that is not over half clipped.
fn clearest_film(cols: &Lines, rows: &Lines) -> Option<[f64; 3]> {
    let mut best: Option<[f64; 3]> = None;
    for lines in [cols, rows] {
        for l in 0..lines.n {
            if lines.flagged(l) * 2 >= lines.sampled(l) {
                continue;
            }
            if let Some(q) = lines.quantile(l, l + 1, 1, 10) {
                let b = best.get_or_insert(q);
                for c in 0..3 {
                    b[c] = b[c].min(q[c]);
                }
            }
        }
    }
    best
}

/// Whether plateau `p` of side `s` is a flat region: at least
/// [`EDGE_LINES`] lines, not a steady rise, and flat pixel by pixel.
fn flat(s: &SideLines, p: &Plateau) -> bool {
    if p.lines() < EDGE_LINES || is_slope(s, p) {
        return false;
    }
    let (a, b) = s.range(p.from, p.to);
    let (clearer, total) = s.lines.clearer_than(a, b, p.median);
    clearer as f64 <= FLAT_SHARE * total as f64
}

/// Whether next to nothing in the whole scan (`whole`: every column, at
/// most [`FLAT_SHARE`] of the pixels, in any channel) lies between `outer`
/// and `inner` (densities from full scale), more than the band from both:
/// `inner` is then the clearest film there is, past `outer`.
fn nothing_between(whole: &Lines, outer: [f64; 3], inner: [f64; 3]) -> bool {
    let bins = whole.bins(0, whole.n);
    let total: u64 = bins.first().map_or(0, |b| b.iter().sum());
    bins.iter().enumerate().all(|(c, b)| {
        let between: u64 = b
            .iter()
            .enumerate()
            .filter(|&(i, _)| {
                let d = bin_density(i);
                d > outer[c] + REBATE_BAND + 1e-9 && d < inner[c] - REBATE_BAND - 1e-9
            })
            .map(|(_, &n)| n)
            .sum();
        between as f64 <= FLAT_SHARE * total as f64
    })
}

/// Whether plateau `p` of side `s` looks like a film border (see the
/// module's notes), and has the pixels to be a candidate.
fn border_like(s: &SideLines, p: &Plateau) -> bool {
    p.sampled >= MIN_SAMPLED && border_shaped(s, p)
}

/// Whether plateau `p` of side `s` has a film border's shape, whatever its
/// size: flat, the picture starting after it, and nothing in the picture
/// clearer than it.
fn border_shaped(s: &SideLines, p: &Plateau) -> bool {
    let ch = s.lines.ch;
    if !flat(s, p) {
        return false;
    }
    let line_mean = |i: usize| s.median(i).map(|m| mean(m, ch));
    let Some(start) = s.picture_start(p.to, &line_mean, mean(p.median, ch)) else {
        return false;
    };
    let end = s.half().max(start);
    let (a, b) = s.range(start, end);
    let (clearer, total) = s.lines.clearer_than(a, b, p.median);
    clearer as f64 <= CLEARER_SHARE * total as f64
}

/// A side's film-border candidate.
#[derive(Clone, Copy, Debug)]
struct Candidate {
    median: [f64; 3],
    border_like: bool,
    /// Film for certain: inside bare light (rule (b)), or with bare light
    /// (sprocket holes) between it and the picture.
    film: bool,
    /// Evidence on its own side that it is film (decision 205): film for
    /// certain, or straight inside an opaque holder.
    evidence: bool,
    /// Where it starts and ends, in lines from the side.
    from: usize,
    to: usize,
}

/// Step 1 for one side.
struct Step1 {
    /// The holder's width in lines: bare light, an opaque holder and its
    /// flare, and the edge or blur after them.
    holder: usize,
    candidate: Option<Candidate>,
    /// The levels of the bare light found on this side.
    bare: Vec<[f64; 3]>,
    /// Whether an opaque holder was found.
    opaque: bool,
    /// Lines from the side an estimate leaves out: the holder, and a
    /// plateau clearer than the flat film inside it that can't be told
    /// from bare light.
    set_aside: usize,
}

/// Bare light known before a side is read: a level, and how much denser a
/// plateau may be and still be it.
type KnownBare = ([f64; 3], f64);

/// Step 1 for one side, over its plateaus. `known`: bare light found on
/// any side (within the band), and candidates found not to be film (no
/// denser); `blur`: [`HOLDER_BLUR`] in lines of this level.
fn step1(
    s: &SideLines,
    whole: &Lines,
    plateaus: &[Plateau],
    clearest: Option<[f64; 3]>,
    known: &[KnownBare],
    blur: usize,
) -> Step1 {
    let ch = s.lines.ch;
    let all = |f: &dyn Fn(usize) -> bool| (0..3).all(f);
    let cap = s.opaque_cap();
    let mut out = Step1 {
        holder: 0,
        candidate: None,
        bare: Vec::new(),
        opaque: false,
        set_aside: 0,
    };
    // The first plateau after plateau `k` that is `like` film, starting
    // within `reach` lines of it, reached through a transition: plateaus
    // each lying between plateau `k` and it (mean density, within the band).
    let film_after = |k: usize, reach: usize, like: &dyn Fn(&Plateau) -> bool| -> Option<usize> {
        let p = &plateaus[k];
        let pm = mean(p.median, ch);
        for j in k + 1..plateaus.len() {
            let q = &plateaus[j];
            if q.from - p.to > reach {
                return None;
            }
            if like(q) {
                let qm = mean(q.median, ch);
                let (lo, hi) = (pm.min(qm) - REBATE_BAND, pm.max(qm) + REBATE_BAND);
                let between = plateaus[k + 1..j].iter().all(|t| {
                    let tm = mean(t.median, ch);
                    lo <= tm && tm <= hi
                });
                return between.then_some(j);
            }
        }
        None
    };
    let mut k = 0;
    let mut after_opaque = false;
    // Whether the holder so far ends in an opaque holder (or its flare or
    // edge), with no bare light after it.
    let mut inside_opaque = false;
    let mut bare_end: Option<usize> = None;
    // Whether plateau `k` is the flat film found inside bare light.
    let mut inside_bare = false;
    while let Some(p) = plateaus.get(k) {
        let pm = mean(p.median, ch);
        let opaque =
            p.to <= cap && clearest.is_some_and(|r| all(&|c| p.median[c] - r[c] > OPAQUE_STEP));
        // After an opaque holder, clearer and clearer but still far denser
        // than any film: its flared edge, with or without a border after.
        let flare = after_opaque
            && p.to <= cap
            && pm < mean(plateaus[k - 1].median, ch)
            && clearest.is_some_and(|r| all(&|c| p.median[c] - r[c] > FLARE_STEP));
        after_opaque = opaque || flare;
        let edge = k > 0
            && p.lines() < EDGE_LINES
            && plateaus.get(k + 1).is_some_and(|q| {
                let o = &plateaus[k - 1];
                all(&|c| (o.median[c] - p.median[c]) * (p.median[c] - q.median[c]) >= 0.0)
            });
        // (c) After bare light, a steady rise within the blur: its edge.
        let blur_run = bare_end.is_some_and(|e| p.to <= e + blur) && is_slope(s, p);
        // (b) Clearer in every channel than a film border just inside it
        // (of any width): outside the film. Within the step of it, only
        // where it can't be the film's own border: at the scan's edge
        // (nothing outside it to be the holder), or too small, an edge or a
        // blur. Film already found inside bare light is not bare light.
        // At the scan's edge, film flat all the way to the middle counts as
        // well, if it is the clearest film in the whole scan (film
        // unexposed from there on: the rebate and a blank frame as one
        // level; a flat picture beside a border has clearer film elsewhere).
        let film = film_after(k, blur, &|q| {
            border_shaped(s, q)
                || (p.from == 0
                    && q.to >= s.half()
                    && flat(s, q)
                    && nothing_between(whole, p.median, q.median))
        });
        // A step, not a drift: denser in every channel by at least a bin.
        let step = film.map(|j| {
            let q = &plateaus[j];
            (
                mean(q.median, ch) - pm,
                all(&|c| q.median[c] - p.median[c] >= LINE_BIN - 1e-9),
            )
        });
        let outside = !inside_bare && matches!(step, Some((_, true)));
        let nested = outside
            && (step.is_some_and(|(d, _)| d >= EDGE_STEP - 1e-9)
                || p.from == 0
                || p.sampled < MIN_SAMPLED
                || edge
                || blur_run);
        if outside && !nested {
            // Which of the two is film can't be told: neither is a
            // candidate, and the clearer is kept out of an estimate.
            out.set_aside = p.to;
            return out;
        }
        // Film found inside bare light is film, however close to it.
        let bare = nested
            || !inside_bare
                && (p.is_clipped()
                    || known
                        .iter()
                        .any(|&(b, within)| pm - mean(b, ch) <= within + 1e-9));
        if bare {
            out.bare.push(p.median);
        }
        out.opaque |= opaque;
        if !(bare || opaque || flare || edge || blur_run) {
            break;
        }
        if opaque || flare {
            inside_opaque = true;
        }
        if bare || blur_run {
            inside_opaque = false;
        }
        if blur_run && !(bare || opaque || flare || edge) {
            // Passed over for a candidate and kept out of an estimate, but
            // not holder: a picture can start with a gradient too, and
            // step 1b finds the holder's edge line by line.
            out.set_aside = p.to;
            k += 1;
            continue;
        }
        // Bare light or an opaque holder with a film border after it: the
        // transition to the border is the holder's edge.
        let next = match (nested, film) {
            (true, Some(j)) => j,
            _ if opaque => match film_after(k, cap, &|q| border_like(s, q)) {
                Some(j) if mean(plateaus[j].median, ch) < pm => j,
                _ => k + 1,
            },
            _ => k + 1,
        };
        if bare {
            bare_end = Some(p.to);
        }
        inside_bare = nested;
        out.holder = plateaus[next - 1].to;
        out.set_aside = out.holder;
        k = next;
    }
    out.candidate = plateaus
        .get(k)
        .filter(|p| p.sampled >= MIN_SAMPLED)
        .map(|p| {
            let like = border_like(s, p);
            // Between a border and the picture, a plateau clipped or clearer
            // than it by the step in every channel is bare light: holes in
            // the border (35 mm). Bare light clearer than it: film.
            let mut holed = false;
            if like {
                let line_mean = |i: usize| s.median(i).map(|m| mean(m, ch));
                let start = s
                    .picture_start(p.to, &line_mean, mean(p.median, ch))
                    .unwrap_or(p.to);
                for q in plateaus[k + 1..].iter().take_while(|q| q.to <= start) {
                    if q.is_clipped() || all(&|c| p.median[c] - q.median[c] >= EDGE_STEP - 1e-9) {
                        out.bare.push(q.median);
                        holed = true;
                    }
                }
            }
            Candidate {
                median: p.median,
                border_like: like,
                film: inside_bare || holed,
                evidence: inside_bare || holed || inside_opaque,
                from: p.from,
                to: p.to,
            }
        });
    out
}

/// What step 1b found on one side, in lines from that side.
#[derive(Clone, Copy, Debug, Default)]
struct SideFound {
    /// The border lines (`from..to`), if a border was found.
    border: Option<(usize, usize)>,
    /// Where the measured area starts: the picture start where there is a
    /// border, else the holder's end.
    edge: usize,
    /// Whether the holder held an opaque run.
    opaque: bool,
}

/// Step 1b for one side, from pass 2 (pixels classed by `P`, whose density
/// from full scale is `p`). The holder reaches at least `holder` lines in
/// (step 1's: bare light or an opaque holder, and its edge as far as the
/// film border).
fn border_of(s: &SideLines, p: [f64; 3], holder: usize) -> SideFound {
    let n = s.half();
    let lines = s.lines;
    let ch = lines.ch;
    let mostly = |count: u64, i: usize| count * 2 > lines.sampled(s.at(i));
    let from_p = |d: [f64; 3]| mean(std::array::from_fn(|c| d[c] - p[c]), ch);
    // Mean over the channels of the median density from P.
    let m = |i: usize| s.median(i).map(from_p);
    // The same of the line's dense end: thin picture at the base's density
    // (foliage against a clear sky) doesn't hold the border open, as it
    // would hold the median.
    let dense = |i: usize| s.dense_end(i).map(from_p);
    // A line clearer than P by more than the band is bare light mixed in:
    // the edge of an open holder or of a sprocket hole, averaged with film
    // into a pixel of a reduced level. Right after the holder it is part of
    // the holder; in the border it is passed over, neither ending the
    // border nor lowering it.
    let bare_mix = |v: f64| v < -REBATE_BAND - 1e-9;
    let cap = s.opaque_cap();
    let mut opaque = false;
    let mut i = holder.min(n);
    while i < n {
        if mostly(lines.opaque(s.at(i)), i) {
            // An opaque run is holder only if it ends within the cap.
            let mut j = i;
            while j < n && mostly(lines.opaque(s.at(j)), j) {
                j += 1;
            }
            if j > cap {
                break;
            }
            opaque = true;
            i = j;
        } else if mostly(lines.flagged(s.at(i)), i) || m(i).is_none_or(bare_mix) {
            i += 1;
        } else {
            break;
        }
    }
    let no_border = SideFound {
        border: None,
        edge: i,
        opaque,
    };
    // The border starts at the first line within the band of P, if one
    // comes within EDGE_LINES lines of the holder: lines before it are the
    // holder's edge (an opaque holder averaged with film).
    let Some((start, first)) = (i..n.min(i + EDGE_LINES)).find_map(|j| {
        m(j).filter(|v| v.abs() <= REBATE_BAND + 1e-9)
            .and(dense(j))
            .map(|v| (j, v))
    }) else {
        return no_border;
    };
    i = start;
    let from = i;
    let mut lowest = first;
    i += 1;
    while i < n {
        match (m(i), dense(i)) {
            (Some(v), _) if bare_mix(v) => {}
            (Some(_), Some(v)) if v <= lowest + REBATE_BAND + 1e-9 => lowest = lowest.min(v),
            (Some(_), Some(_)) => break,
            _ => {}
        }
        i += 1;
    }
    let to = i;
    match s.picture_start(to, &dense, lowest) {
        Some(edge) => SideFound {
            border: Some((from, to)),
            edge,
            opaque,
        },
        None => no_border,
    }
}

// ------------------------------------------------------- pixel classes

/// Open and opaque by a base, as thresholds on 16-bit steps per channel.
#[derive(Clone, Copy, Debug)]
struct Classes {
    ch: usize,
    /// Open in a channel above this step.
    open_above: [u32; 3],
    /// Opaque in a channel below this step.
    opaque_below: [u32; 3],
    /// Whether opaque pixels are classed so (to be left out). Decision
    /// 204: where no opaque holder was found, a pixel that dense is
    /// picture (a dense sky), and is measured.
    opaque_out: bool,
}

impl Classes {
    /// `base`: transmission (0 to 1) per channel.
    fn new(base: [f64; 3], ch: usize) -> Self {
        let first = |pred: &dyn Fn(u32) -> bool| (0..=u32::from(FULL)).find(|&k| pred(k));
        let v = |k: u32| (f64::from(k) / f64::from(FULL)).max(V_FLOOR);
        let open_above = std::array::from_fn(|c| {
            // Open: density from the base below -EDGE_STEP.
            let lb = base[c].max(V_FLOOR).log10();
            first(&|k| lb - v(k).log10() < -EDGE_STEP)
                .map_or(u32::from(FULL), |k| k.saturating_sub(1))
        });
        let opaque_below = std::array::from_fn(|c| {
            first(&|k| f64::from(k) / f64::from(FULL) >= OPAQUE_SHARE * base[c])
                .unwrap_or(u32::from(FULL) + 1)
        });
        Classes {
            ch,
            open_above,
            opaque_below,
            opaque_out: true,
        }
    }

    /// The same, opaque pixels classed only if `out`.
    fn opaque_out(self, out: bool) -> Self {
        Classes {
            opaque_out: out,
            ..self
        }
    }

    /// (open, opaque, clipped), opaque only if opaque pixels are left out.
    fn of<T: Px>(&self, px: &[T]) -> (bool, bool, bool) {
        let (open, opaque, clipped) = self.raw(px);
        (open, opaque && self.opaque_out, clipped)
    }

    /// (open, opaque, clipped), whatever is left out.
    fn raw<T: Px>(&self, px: &[T]) -> (bool, bool, bool) {
        let clipped = clipped(px);
        let mut open = true;
        let mut opaque = true;
        for (c, p) in px.iter().enumerate().take(self.ch) {
            let k = u32::from(p.k());
            open &= k > self.open_above[c];
            opaque &= k < self.opaque_below[c];
        }
        (open || clipped, opaque, clipped)
    }
}

// ------------------------------------------------ whole-value histograms

/// A histogram of every 16-bit step, per channel.
struct Steps {
    ch: usize,
    bins: Vec<u32>,
}

impl Steps {
    fn new(ch: usize) -> Result<Self, EngineError> {
        let count = ch * STEPS;
        let mut bins = Vec::new();
        bins.try_reserve_exact(count)
            .map_err(|_| EngineError::too_large(count as u64 * 4))?;
        bins.resize(count, 0);
        Ok(Steps { ch, bins })
    }

    fn add<T: Px>(&mut self, px: &[T]) {
        for (c, p) in px.iter().enumerate() {
            self.bins[c * STEPS + usize::from(p.k())] += 1;
        }
    }

    fn merge(&mut self, other: &Steps) {
        for (a, b) in self.bins.iter_mut().zip(&other.bins) {
            *a += b;
        }
    }

    fn count(&self) -> u64 {
        self.bins[..STEPS].iter().map(|&n| u64::from(n)).sum()
    }

    /// Per channel, the step at the `num / den` quantile; `None` if empty.
    fn quantile(&self, num: u64, den: u64) -> Option<[u16; 3]> {
        let mut out = [0u16; 3];
        for (c, slot) in out.iter_mut().enumerate().take(self.ch) {
            *slot = nearest_rank(&self.bins[c * STEPS..(c + 1) * STEPS], num, den)? as u16;
        }
        Some(widen(out, self.ch))
    }
}

/// Half-open ranges, merged and in order.
fn merged(mut ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    ranges.retain(|&(a, b)| a < b);
    ranges.sort_unstable();
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (a, b) in ranges {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// `(x0, y0, x1, y1)` in the level's pixels.
type Area = (usize, usize, usize, usize);

/// What a sweep counts where.
#[derive(Default)]
struct SweepPlan<'a> {
    classes: Option<&'a Classes>,
    /// Border rows (whole) and border columns, merged: their pixels that
    /// are neither open nor opaque.
    border_rows: &'a [(usize, usize)],
    border_cols: &'a [(usize, usize)],
    /// Pixels neither open nor opaque, and the open-but-unclipped count.
    inner: Option<Area>,
    /// The mean-density histogram of the unclipped pixels.
    means: Option<Area>,
    /// The unclipped pixels whose mean-density bin is at least the second.
    area: Option<(Area, usize)>,
}

impl SweepPlan<'_> {
    fn has_border(&self) -> bool {
        !(self.border_rows.is_empty() && self.border_cols.is_empty())
    }
}

/// What one sweep over the level collects.
struct Sweep {
    border: Option<Steps>,
    inner: Option<Steps>,
    means: Option<Vec<u32>>,
    area: Option<Steps>,
    /// Inner pixels that are open without being clipped, that are neither
    /// clipped nor opaque, and that are neither open nor opaque (film).
    open_unclipped: u64,
    usable: u64,
    film: u64,
    /// Border pixels, and those of them that are open (sprocket holes).
    border_seen: u64,
    border_open: u64,
}

impl Sweep {
    fn new(ch: usize, plan: &SweepPlan) -> Result<Self, EngineError> {
        Ok(Sweep {
            border: plan.has_border().then(|| Steps::new(ch)).transpose()?,
            inner: plan.inner.map(|_| Steps::new(ch)).transpose()?,
            means: plan.means.map(|_| vec![0u32; MEAN_BINS]),
            area: plan.area.map(|_| Steps::new(ch)).transpose()?,
            open_unclipped: 0,
            usable: 0,
            film: 0,
            border_seen: 0,
            border_open: 0,
        })
    }

    fn merge(mut self, other: Sweep) -> Sweep {
        for (a, b) in [
            (&mut self.border, &other.border),
            (&mut self.inner, &other.inner),
            (&mut self.area, &other.area),
        ] {
            if let (Some(a), Some(b)) = (a, b) {
                a.merge(b);
            }
        }
        if let (Some(a), Some(b)) = (&mut self.means, &other.means) {
            for (x, y) in a.iter_mut().zip(b) {
                *x += y;
            }
        }
        self.open_unclipped += other.open_unclipped;
        self.usable += other.usable;
        self.film += other.film;
        self.border_seen += other.border_seen;
        self.border_open += other.border_open;
        self
    }
}

fn in_any(ranges: &[(usize, usize)], v: usize) -> bool {
    ranges.iter().any(|&(a, b)| (a..b).contains(&v))
}

fn rows_of(area: Option<Area>, y: usize) -> Option<(usize, usize)> {
    area.filter(|&(_, y0, _, y1)| (y0..y1).contains(&y))
        .map(|(x0, _, x1, _)| (x0, x1))
}

/// One sweep over the rows the plan needs, in [`BANDS`] fixed bands whose
/// whole-number counts are added as they finish (the sum is the same in any
/// order), so no more partials are alive than there are threads at work.
fn sweep<T: Px>(img: &Img<T>, plan: &SweepPlan) -> Result<Sweep, EngineError> {
    let ch = img.ch;
    let band_rows = img.h.div_ceil(BANDS).max(1);
    let whole_row = [(0, img.w)];
    (0..BANDS)
        .into_par_iter()
        .map(|band| {
            let mut s = Sweep::new(ch, plan)?;
            let y0 = (band * band_rows).min(img.h);
            let y1 = ((band + 1) * band_rows).min(img.h);
            for y in y0..y1 {
                if let Some(border) = &mut s.border {
                    let ranges: &[(usize, usize)] = if in_any(plan.border_rows, y) {
                        &whole_row
                    } else {
                        plan.border_cols
                    };
                    for &(a, b) in ranges {
                        for px in img.row(y, a, b).chunks_exact(ch) {
                            let (open, opaque, _) =
                                plan.classes.map_or((false, false, false), |k| k.of(px));
                            if !(open || opaque) {
                                border.add(px);
                            }
                            s.border_seen += 1;
                            s.border_open += u64::from(open);
                        }
                    }
                }
                if let (Some(hist), Some((x0, x1))) = (&mut s.means, rows_of(plan.means, y)) {
                    for px in img.row(y, x0, x1).chunks_exact(ch) {
                        if !clipped(px) {
                            hist[mean_bin(px)] += 1;
                        }
                    }
                }
                if let (Some(steps), Some((area, from))) = (&mut s.area, plan.area)
                    && let Some((x0, x1)) = rows_of(Some(area), y)
                {
                    for px in img.row(y, x0, x1).chunks_exact(ch) {
                        if !clipped(px) && mean_bin(px) >= from {
                            steps.add(px);
                        }
                    }
                }
                if let (Some(steps), Some((x0, x1))) = (&mut s.inner, rows_of(plan.inner, y)) {
                    for px in img.row(y, x0, x1).chunks_exact(ch) {
                        let ((open, opaque, clip), left_out) = match plan.classes {
                            Some(k) => (k.raw(px), k.opaque_out),
                            None => ((clipped(px), false, clipped(px)), true),
                        };
                        if !(open || (opaque && left_out)) {
                            steps.add(px);
                        }
                        s.film += u64::from(!(open || opaque));
                        if !clip && !opaque {
                            s.usable += 1;
                            if open {
                                s.open_unclipped += 1;
                            }
                        }
                    }
                }
            }
            Ok(s)
        })
        .try_reduce_with(|a, b| Ok(a.merge(b)))
        .unwrap_or(Err(EngineError::NothingToMeasure))
}

/// The first mean-density bin kept when the separate bright cluster is left
/// out: the dense end of the densest gap of at least [`EDGE_STEP`] (bins
/// holding at most 1 in [`GAP_EMPTY`] of the pixels) with at most
/// [`BRIGHT_MAX_SHARE`] of the pixels on its clear side; 0 when there is no
/// such gap. The densest, so that bare light and every blend of it with the
/// film (at a hole's edge, averaged into a reduced level, a quarter, half
/// or three quarters bare light, each its own small cluster) go together.
fn past_bright_cluster(hist: &[u32]) -> usize {
    let total: u64 = hist.iter().map(|&n| u64::from(n)).sum();
    let empty = total / GAP_EMPTY;
    let full = |n: u32| u64::from(n) > empty;
    let gap = (EDGE_STEP / 0.01).round() as usize;
    let most = (total as f64 * BRIGHT_MAX_SHARE) as u64;
    let mut kept_from = 0;
    let mut clear_side = 0u64;
    let mut run = 0;
    let mut seen_full = false;
    for (j, &n) in hist.iter().enumerate() {
        if full(n) {
            if seen_full && run >= gap {
                if clear_side > most {
                    break;
                }
                kept_from = j;
            }
            seen_full = true;
            run = 0;
        } else {
            run += 1;
        }
        clear_side += u64::from(n);
    }
    kept_from
}

/// The area with any holder still along its sides set aside: from each
/// side, the lines (over the middle half of the area's other side) that are
/// over half open, or over half opaque in a run ending within
/// [`OPAQUE_MAX_SHARE`] of the side. For a holder too thin to have been a
/// plateau of its own. Also whether opaque lines were set aside (an opaque
/// holder found).
fn set_aside_holder<T: Px>(img: &Img<T>, area: Area, classes: &Classes) -> (Area, bool) {
    let ch = img.ch;
    let (mut x0, mut y0, mut x1, mut y1) = area;
    // (open, opaque, sampled) of row `y` over `xa..xb`, or column `x`.
    let row = |y: usize, xa: usize, xb: usize| {
        let (a, b) = middle_half(xb - xa);
        img.row(y, xa + a, xa + b)
            .chunks_exact(ch)
            .fold((0u64, 0u64, 0u64), |(o, q, n), px| {
                let (open, opaque, _) = classes.of(px);
                (o + u64::from(open), q + u64::from(opaque), n + 1)
            })
    };
    let col = |x: usize, ya: usize, yb: usize| {
        let (a, b) = middle_half(yb - ya);
        (ya + a..ya + b).fold((0u64, 0u64, 0u64), |(o, q, n), y| {
            let (open, opaque, _) = classes.of(img.row(y, x, x + 1));
            (o + u64::from(open), q + u64::from(opaque), n + 1)
        })
    };
    let opaque_cut = std::cell::Cell::new(false);
    let holder = |(open, opaque, n): (u64, u64, u64), lines_in: usize, side_len: usize| {
        let opaque = !(open * 2 > n)
            && opaque * 2 > n
            && lines_in < (side_len as f64 * OPAQUE_MAX_SHARE).ceil() as usize;
        opaque_cut.set(opaque_cut.get() || opaque);
        open * 2 > n || opaque
    };
    while x0 + 1 < x1 && holder(col(x0, y0, y1), x0, img.w) {
        x0 += 1;
    }
    while x0 + 1 < x1 && holder(col(x1 - 1, y0, y1), img.w - x1, img.w) {
        x1 -= 1;
    }
    while y0 + 1 < y1 && holder(row(y0, x0, x1), y0, img.h) {
        y0 += 1;
    }
    while y0 + 1 < y1 && holder(row(y1 - 1, x0, x1), img.h - y1, img.h) {
        y1 -= 1;
    }
    ((x0, y0, x1, y1), opaque_cut.get())
}

// --------------------------------------------------------------- recipe

/// The steps at the black (99.9th percentile of value) and white (0.1st)
/// points, and the median, per channel.
type Points = ([u16; 3], [u16; 3], [u16; 3]);

/// What the measurement found, before the conversion is put together.
struct Found {
    base: [f32; 3],
    base_from: BaseFrom,
    points: Points,
    /// The measured area at the level.
    measured: Rect,
}

/// Light that near full scale in every channel could be bare light: no film
/// base is that clear (colour film's is orange; the clearest black-and-white
/// bases in the tests read 0.93).
pub const NEAR_BARE: f32 = 0.95;

/// How a base read from the border is labelled (S3-ENG-M1, decision 218).
/// Agreement of two sides alone (decisions 207, 209) can't tell film from
/// bare light, so where nothing shows the band is film (`evidence`) and its
/// value is one bare light could have ([`NEAR_BARE`]), the base is inferred,
/// and is kept as `Estimated`, never `Border`: it must not look measured.
/// Any other base found by that agreement keeps `Border` (a plain border on
/// the ordinary orange base is far from full scale).
fn border_source(base: [u16; 3], ch: usize, evidence: bool) -> BaseFrom {
    let near_bare = base[..ch].iter().all(|&b| step_value(b) >= NEAR_BARE);
    if evidence || !near_bare {
        BaseFrom::Border
    } else {
        BaseFrom::Estimated
    }
}

fn step_value(k: u16) -> f32 {
    (f64::from(k) / f64::from(FULL)) as f32
}

/// The area with a 2 % margin taken off each side (the area itself if that
/// leaves nothing).
fn less_margin(r: Area) -> Area {
    let (x0, y0, x1, y1) = r;
    let (mx, my) = ((x1 - x0) / 50, (y1 - y0) / 50);
    if x0 + mx < x1 - mx && y0 + my < y1 - my {
        (x0 + mx, y0 + my, x1 - mx, y1 - my)
    } else {
        r
    }
}

/// Black (99.9th percentile of value), white (0.1st) and median steps of a
/// sweep's inner pixels; nothing to measure if none of them is film.
fn points_of(swept: &Sweep) -> Result<Points, EngineError> {
    if swept.film == 0 {
        return Err(EngineError::NothingToMeasure);
    }
    let inner = swept.inner.as_ref().ok_or(EngineError::NothingToMeasure)?;
    let q = |num, den| {
        inner
            .quantile(num, den)
            .ok_or(EngineError::NothingToMeasure)
    };
    Ok((q(999, 1000)?, q(1, 1000)?, q(1, 2)?))
}

/// What the line statistics found, kept once they are dropped.
struct FromLines {
    /// Per side, the lines an estimate leaves out.
    set_aside: [usize; 4],
    p: Option<[f64; 3]>,
    found: Option<[SideFound; 4]>,
    /// Whether an opaque holder was found (step 1 or 1b).
    opaque: bool,
    /// Per side, whether its candidate agrees, and whether it has evidence
    /// of its own that it is film.
    agreed: [bool; 4],
    side_evidence: [bool; 4],
    /// Whether anything shows the agreeing band is film and not bare light
    /// (decision 205); see [`border_source`].
    evidence: bool,
}

fn from_lines<T: Px>(img: &Img<T>, level: u8) -> Result<FromLines, EngineError> {
    let ch = img.ch;
    let mut cols = Lines::new(img.w, ch)?;
    let mut rows = Lines::new(img.h, ch)?;
    count_lines(img, &mut cols, &mut rows, &|px: &[T]| {
        (true, clipped(px), false)
    });
    let clearest = clearest_film(&cols, &rows);
    let blur = ((HOLDER_BLUR >> u32::from(level).min(31)) as usize).max(EDGE_LINES);
    let sides = SIDES.map(|side| SideLines {
        side,
        lines: side.of(&cols, &rows),
    });
    let plateaus: Vec<Vec<Plateau>> = sides.iter().map(plateaus).collect();
    // Step 1 on every side, again with what was learnt until nothing new
    // is: bare light found on one side is bare light on all (within the
    // band); a candidate found not to be film is bare light on its side,
    // and the side is read on past it (and past its blur).
    let mut known: Vec<KnownBare> = Vec::new();
    let mut steps: Vec<Step1>;
    let mut agreed: Vec<usize>;
    // Whether a flat border-like band was found clearer than the agreeing
    // ones (and read past as bare light).
    let mut clearer_band = false;
    loop {
        steps = (0..4)
            .map(|s| step1(&sides[s], &cols, &plateaus[s], clearest, &known, blur))
            .collect();
        let bare: Vec<[f64; 3]> = steps.iter().flat_map(|s| s.bare.iter().copied()).collect();
        let candidates: Vec<(usize, Candidate)> = steps
            .iter()
            .enumerate()
            .filter_map(|(s, st)| st.candidate.filter(|c| c.border_like).map(|c| (s, c)))
            .collect();
        // As clear as bare light found anywhere: bare light.
        let mut new: Vec<KnownBare> = bare
            .iter()
            .map(|&b| (b, REBATE_BAND))
            .filter(|b| !known.contains(b))
            .collect();
        let film: Vec<(usize, [f64; 3])> = candidates
            .iter()
            .filter(|(_, c)| {
                c.film
                    || bare
                        .iter()
                        .all(|b| mean(c.median, ch) - mean(*b, ch) > REBATE_BAND + 1e-9)
            })
            .map(|&(s, c)| (s, c.median))
            .collect();
        // (a) Film has one base: candidates more than the band apart are
        // not all film. With bare light seen, every candidate left is film
        // and the base is the clearest of them (film is never clearer than
        // its base; a denser one is picture). With none seen, the clearer
        // may be bare light beside the picture, so the denser stays, and the
        // clearer is read past as bare light.
        let read_past = bare.is_empty();
        let levels = film.iter().map(|(_, c)| mean(*c, ch));
        // The level the others are held to: the clearest, or the densest.
        let anchor = if read_past {
            levels.fold(f64::NEG_INFINITY, f64::max)
        } else {
            levels.fold(f64::INFINITY, f64::min)
        };
        let agrees = |c: &[f64; 3]| (mean(*c, ch) - anchor).abs() <= REBATE_BAND + 1e-9;
        agreed = film
            .iter()
            .filter(|(_, c)| agrees(c))
            .map(|&(s, _)| s)
            .collect();
        if read_past {
            clearer_band |= agreed.len() < film.len();
            new.extend(
                film.iter()
                    .filter(|(_, c)| !agrees(c))
                    .map(|&(_, c)| (c, 0.0))
                    .filter(|b| !known.contains(b)),
            );
        }
        let passed_over = film.len() < candidates.len() || (read_past && agreed.len() < film.len());
        if !passed_over || new.is_empty() || known.len() > 16 {
            break;
        }
        known.extend(new);
    }
    let opaque = steps.iter().any(|s| s.opaque);
    // Decision 205: agreement across sides proves one clearest level, not
    // that it is film. The base is read from the border only with evidence
    // that the agreeing band is not bare light: light clipped at full scale
    // somewhere in the scan (bare light is then known to be there, and the
    // band is not); on a side of the agreeing band, a clearer plateau
    // outside it, sprocket holes beside it, or an opaque holder straight
    // outside it; or a flat border-like band elsewhere clearer than it
    // (bare light is the clearest level of all, so the band is not it). A
    // clearest band at the scan's own edge, unclipped, with nothing beyond
    // it, is unproven: it is kept out, and the base is estimated.
    let clipped_all: u64 = (0..rows.n)
        .map(|l| rows.flagged(l))
        .chain((0..cols.n).map(|l| cols.flagged(l)))
        .sum();
    // The agreeing candidates' own lines don't count: a candidate clipped
    // within itself is the very thing in question, not evidence about it.
    let own_clipped: u64 = agreed
        .iter()
        .filter_map(|&s| steps[s].candidate.map(|c| (s, c)))
        .map(|(s, c)| {
            let (a, b) = sides[s].range(c.from, c.to);
            (a..b).map(|l| sides[s].lines.flagged(l)).sum::<u64>()
        })
        .sum();
    let clipped_light = clipped_all.saturating_sub(own_clipped);
    let evidence = clipped_light >= MIN_SAMPLED
        || clearer_band
        || agreed
            .iter()
            .any(|&s| steps[s].candidate.is_some_and(|c| c.evidence));
    // Decision 208: with no evidence, film has one base and bare light is the
    // clearest level, so an agreeing side whose exact mean is clearer than the
    // densest agreeing side by a bin in every channel is bare light: left out.
    if !evidence && agreed.len() >= 2 {
        let exact = |s: usize| -> Option<[f64; 3]> {
            let c = steps[s].candidate?;
            let mut sum = [0.0f64; 3];
            let mut n = 0.0;
            for i in c.from..c.to {
                let d = sides[s].mean_density(i)?;
                for (t, v) in sum.iter_mut().zip(d) {
                    *t += v;
                }
                n += 1.0;
            }
            Some(sum.map(|v| v / n))
        };
        let ex: Vec<(usize, [f64; 3])> = agreed
            .iter()
            .filter_map(|&s| exact(s).map(|e| (s, e)))
            .collect();
        if let Some(&(_, dense)) = ex
            .iter()
            .max_by(|a, b| mean(a.1, ch).total_cmp(&mean(b.1, ch)))
        {
            agreed.retain(|&s| {
                ex.iter()
                    .find(|(t, _)| *t == s)
                    .is_none_or(|(_, e)| (0..ch).any(|c| dense[c] - e[c] < LINE_BIN))
            });
        }
    }
    // Decision 207: two or more sides agreeing are credible on their own.
    // Roll film carries unexposed rebate along its long edges (outside the
    // camera gate), so bare light meets the picture only at a cut end, never
    // on two opposite sides with nothing between; were a band on a long
    // edge bare light, the rebate would lie inside it, a nested plateau
    // (rule b). The evidence above makes one side alone credible.
    let credible = agreed.len() >= 2 || (!agreed.is_empty() && evidence);
    let p = credible
        .then(|| {
            agreed
                .iter()
                .filter_map(|&s| steps[s].candidate.map(|c| c.median))
                .fold(None, |best: Option<[f64; 3]>, c| match best {
                    Some(b) if mean(b, ch) <= mean(c, ch) => Some(b),
                    _ => Some(c),
                })
        })
        .flatten();
    let mut set_aside: [usize; 4] = std::array::from_fn(|s| steps[s].set_aside);
    let holder1: [usize; 4] = std::array::from_fn(|s| steps[s].holder);
    let Some(p) = p else {
        // No base from the border: a candidate left unread could be bare
        // light, so an estimate leaves it out.
        for (s, st) in steps.iter().enumerate() {
            if let Some(c) = st.candidate.filter(|c| c.border_like) {
                set_aside[s] = set_aside[s].max(c.to);
            }
        }
        return Ok(FromLines {
            set_aside,
            p: None,
            found: None,
            opaque,
            agreed: [false; 4],
            side_evidence: [false; 4],
            evidence: false,
        });
    };
    let classes = Classes::new(p.map(|d| 10f64.powf(-d)), ch);
    cols.clear();
    rows.clear();
    count_lines(img, &mut cols, &mut rows, &|px: &[T]| {
        let (open, opaque, _) = classes.of(px);
        (!(open || opaque), open || opaque, opaque)
    });
    let found = std::array::from_fn(|s| {
        let side = SIDES[s];
        border_of(
            &SideLines {
                side,
                lines: side.of(&cols, &rows),
            },
            p,
            holder1[s],
        )
    });
    Ok(FromLines {
        set_aside,
        p: Some(p),
        opaque: opaque || found.iter().any(|f: &SideFound| f.opaque),
        found: Some(found),
        agreed: std::array::from_fn(|s| agreed.contains(&s)),
        side_evidence: std::array::from_fn(|s| steps[s].candidate.is_some_and(|c| c.evidence)),
        evidence,
    })
}

fn measure<T: Px>(img: &Img<T>, input: &AutoInput) -> Result<Found, EngineError> {
    let (w, h, ch) = (img.w, img.h, img.ch);
    if w == 0 || h == 0 {
        return Err(EngineError::NothingToMeasure);
    }
    let trim = input.trim.map(|(kept, _)| {
        (
            kept.x0 as usize,
            kept.y0 as usize,
            kept.x1 as usize,
            kept.y1 as usize,
        )
    });
    let area_of = |edges: [usize; 4]| {
        let (x0, y0, x1, y1) = (
            edges[0],
            edges[1],
            w.saturating_sub(edges[2]),
            h.saturating_sub(edges[3]),
        );
        if x0 < x1 && y0 < y1 {
            (x0, y0, x1, y1)
        } else {
            (0, 0, w, h)
        }
    };

    // Steps 1 and 1b; the line statistics are dropped here.
    let lines = from_lines(img, input.level_number)?;

    // Step 2, with a film border.
    if let (Some(p), Some(found)) = (lines.p, lines.found) {
        let (mut border_rows, mut border_cols) = (Vec::new(), Vec::new());
        for (side, f) in SIDES.iter().zip(&found) {
            if let Some((a, b)) = f.border {
                match side {
                    Side::Left => border_cols.push((a, b)),
                    Side::Right => border_cols.push((w - b, w - a)),
                    Side::Top => border_rows.push((a, b)),
                    Side::Bottom => border_rows.push((h - b, h - a)),
                }
            }
        }
        if !(border_rows.is_empty() && border_cols.is_empty()) {
            let film = area_of(std::array::from_fn(|s| found[s].edge));
            let classes = Classes::new(p.map(|d| 10f64.powf(-d)), ch).opaque_out(lines.opaque);
            let (border_rows, border_cols) = (merged(border_rows), merged(border_cols));
            let swept = sweep(
                img,
                &SweepPlan {
                    classes: Some(&classes),
                    border_rows: &border_rows,
                    border_cols: &border_cols,
                    inner: Some(less_margin(film)),
                    ..SweepPlan::default()
                },
            )?;
            // Decision 206: the base is the clearest agreeing side's border
            // median. Film is never clearer than its base; a denser border
            // is fog or an edge effect (and Ste reads his base by hand from
            // the clearest border). A side counts if its candidate agreed,
            // its border has at least MIN_PIXELS pixels, and it agrees with
            // another such side within the band or has evidence of its own;
            // with none, the median of every side's border pixels.
            let mut sides: Vec<(usize, [u16; 3])> = Vec::new();
            for (s, f) in found.iter().enumerate() {
                let Some((a, b)) = f.border.filter(|_| lines.agreed[s]) else {
                    continue;
                };
                let (rows, cols) = match SIDES[s] {
                    Side::Left => (vec![], vec![(a, b)]),
                    Side::Right => (vec![], vec![(w - b, w - a)]),
                    Side::Top => (vec![(a, b)], vec![]),
                    Side::Bottom => (vec![(h - b, h - a)], vec![]),
                };
                let one = sweep(
                    img,
                    &SweepPlan {
                        classes: Some(&classes),
                        border_rows: &rows,
                        border_cols: &cols,
                        ..SweepPlan::default()
                    },
                )?;
                if let Some(m) = one
                    .border
                    .as_ref()
                    .filter(|b| b.count() >= MIN_PIXELS)
                    .and_then(|b| b.quantile(1, 2))
                {
                    sides.push((s, m));
                }
            }
            let side_density = |m: &[u16; 3]| {
                (0..ch)
                    .map(|c| -(f64::from(m[c].max(1)) / f64::from(FULL)).log10())
                    .sum::<f64>()
                    / ch as f64
            };
            let clearest_side = sides
                .iter()
                .filter(|(s, m)| {
                    lines.side_evidence[*s]
                        || sides.iter().any(|(t, n)| {
                            t != s && (side_density(m) - side_density(n)).abs() <= REBATE_BAND
                        })
                })
                .map(|&(_, m)| m)
                .fold(None, |best: Option<[u16; 3]>, m| match best {
                    Some(b) if side_density(&b) <= side_density(&m) => Some(b),
                    _ => Some(m),
                });
            let border_median = clearest_side.or_else(|| {
                swept
                    .border
                    .as_ref()
                    .filter(|b| b.count() >= MIN_PIXELS)
                    .and_then(|b| b.quantile(1, 2))
            });
            if let Some(base) = border_median {
                let density = |k: u16, c: usize| {
                    f64::from(base[c].max(1)).log10() - f64::from(k.max(1)).log10()
                };
                // Film is never clearer than its base: next to nothing
                // inside the border open by it, and nothing clearer than
                // it by more than the band.
                let clear_enough = swept.open_unclipped * 1000 <= swept.usable;
                let black = swept.inner.as_ref().and_then(|i| i.quantile(999, 1000));
                let not_clearer =
                    black.is_none_or(|b| (0..ch).all(|c| density(b[c], c) >= -REBATE_BAND));
                if clear_enough && not_clearer {
                    let points = match trim {
                        None => points_of(&swept)?,
                        Some(trim) => {
                            let swept = sweep(
                                img,
                                &SweepPlan {
                                    classes: Some(&classes),
                                    inner: Some(less_margin(trim)),
                                    ..SweepPlan::default()
                                },
                            )?;
                            points_of(&swept)?
                        }
                    };
                    return Ok(Found {
                        base: base.map(step_value),
                        base_from: border_source(base, ch, lines.evidence),
                        points,
                        measured: rect(trim.unwrap_or(film)),
                    });
                }
            }
        }
    }

    // No credible film border: the roll's base, or an estimate.
    let area = trim.unwrap_or_else(|| area_of(lines.set_aside));
    let (base, base_from) = match input.roll_base {
        Some((roll, from)) => (widen(roll, ch), from.as_rolled()),
        None => (estimate(img, area)?, BaseFrom::Estimated),
    };
    let classes = Classes::new(base.map(f64::from), ch);
    let (area, opaque_cut) = match trim {
        Some(trim) => (trim, false),
        None => set_aside_holder(img, area, &classes),
    };
    let classes = classes.opaque_out(lines.opaque || opaque_cut);
    let swept = sweep(
        img,
        &SweepPlan {
            classes: Some(&classes),
            inner: Some(less_margin(area)),
            ..SweepPlan::default()
        },
    )?;
    Ok(Found {
        base,
        base_from,
        points: points_of(&swept)?,
        measured: rect(area),
    })
}

/// The estimated base: the 99.9th percentile per channel of the area's
/// unclipped pixels, the separate bright cluster left out.
fn estimate<T: Px>(img: &Img<T>, area: Area) -> Result<[f32; 3], EngineError> {
    let ch = img.ch;
    let swept = sweep(
        img,
        &SweepPlan {
            means: Some(area),
            ..SweepPlan::default()
        },
    )?;
    let from = swept.means.as_deref().map_or(0, past_bright_cluster);
    let swept = sweep(
        img,
        &SweepPlan {
            area: Some((area, from)),
            ..SweepPlan::default()
        },
    )?;
    let k = swept
        .area
        .as_ref()
        .and_then(|a| a.quantile(999, 1000))
        .ok_or(EngineError::NothingToMeasure)?;
    let base = k.map(step_value);
    if base[..ch].iter().any(|&b| b < BASE_MIN) {
        return Err(EngineError::NothingToMeasure);
    }
    Ok(base)
}

fn rect((x0, y0, x1, y1): Area) -> Rect {
    Rect {
        x0: x0 as u32,
        y0: y0 as u32,
        x1: x1 as u32,
        y1: y1 as u32,
    }
}

/// The density from `base` of step `k`, as the renderer works it out.
fn density(base: f32, k: u16) -> f32 {
    let v = f64::from(step_value(k)).max(V_FLOOR);
    (f64::from(base).log10() - v.log10()) as f32
}

/// The conversion, the measured area in level 0 pixels and the median.
fn finish(input: &AutoInput, raster: &Raster, found: Found) -> AutoResult {
    let ch = usize::from(raster.channels).clamp(1, 3);
    let base = widen(found.base, ch);
    let base_from = found.base_from;
    let (black, white, median) = found.points;
    let mut aligned = Conversion::neutral(base, base_from);
    if input.align {
        aligned = Conversion {
            base,
            base_from,
            shadows: std::array::from_fn(|c| density(base[c], black[c])),
            highlights: std::array::from_fn(|c| density(base[c], white[c])),
            ..Conversion::default()
        };
        aligned.make_valid();
    }
    let mut conversion = match (input.mode, input.current) {
        (AutoMode::Start, _) | (AutoMode::Again, None) => aligned,
        (AutoMode::Again, Some(current)) => Conversion {
            on: current.on,
            exposure: current.exposure,
            contrast: current.contrast,
            shadow_balance: current.shadow_balance,
            highlight_balance: current.highlight_balance,
            ..aligned
        },
        (AutoMode::DetectBase, Some(current)) => Conversion {
            base,
            base_from,
            ..current.clone()
        },
        (AutoMode::DetectBase, None) => Conversion::neutral(base, base_from),
    };
    conversion.make_valid();
    let measured = match input.trim {
        Some((_, trim)) => trim,
        None => to_level0(found.measured, input.level_number, input.scan),
    };
    AutoResult {
        conversion,
        measured,
        median_transmission: widen(median.map(step_value), ch),
    }
}

/// A rectangle of level `n` in level 0 pixels, cut to the scan.
fn to_level0(r: Rect, n: u8, (w, h): (u32, u32)) -> Rect {
    let up = |v: u32, max: u32| (u64::from(v) << n).min(u64::from(max)) as u32;
    Rect {
        x0: up(r.x0, w),
        y0: up(r.y0, h),
        x1: up(r.x1, w),
        y1: up(r.y1, h),
    }
}
