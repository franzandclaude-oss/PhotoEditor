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
//! depends on the scanner. It is told from film by being clearer than the
//! film beside it.
//!
//! The recipe (plan, Task 7, with the check's findings C1, C2, I3, I4):
//!
//! 1. **Per line** (each column over the middle half of the rows, each row
//!    over the middle half of the columns): a 256-bin histogram per channel
//!    of the density from full scale, `log10(65535 / k)`, in steps of
//!    [`LINE_BIN`] (0 to 5.12, the density of [`V_FLOOR`]), and how many
//!    pixels are at full scale in every channel (clipped). From each edge to
//!    the middle the lines fall into **plateaus**: runs whose per-channel
//!    medians stay within [`REBATE_BAND`] of each other.
//!
//!    A plateau is **border-like** when it covers at least [`MIN_PIXELS`]
//!    pixels, is flat pixel by pixel (at most [`FLAT_SHARE`] of its pixels
//!    clearer than its median by more than [`REBATE_BAND`], in any channel),
//!    the picture starts after it (the lines' mean density rising above it
//!    by [`EDGE_STEP`] for [`EDGE_RUN`] lines), and nothing in the picture
//!    from there to the middle is clearer than it (at most [`CLEARER_SHARE`]
//!    of the pixels, in any channel, by more than [`REBATE_BAND`]): film is
//!    never clearer than its base.
//!
//!    From the edge, the **holder** is the run of plateaus that are **bare
//!    light** (over half clipped; or clearer by [`EDGE_STEP`] in mean
//!    density, and no channel denser, than the first border-like plateau
//!    after it, reached through a transition whose plateaus lie between the
//!    two and which is no longer than [`OPAQUE_MAX_SHARE`] of the side),
//!    **opaque**
//!    (denser by more than [`OPAQUE_STEP`] in every channel than the
//!    clearest film anywhere, per channel the least 10th percentile of a
//!    line, and ending within [`OPAQUE_MAX_SHARE`] of the side: a wider
//!    dense band is picture, a sky), its **flare** (after it, within the
//!    same share, plateaus getting clearer but still denser than the
//!    clearest film by more than [`FLARE_STEP`] in every channel), or the
//!    holder's **edge**: the
//!    transition from bare light or an opaque holder to the border after it
//!    (bare light blends into the film over a few lines; an opaque holder's
//!    edge flares over more), or fewer than [`EDGE_LINES`] lines lying
//!    between their neighbours in every channel (blurred, or averaged into
//!    a reduced level). The plateau after them is
//!    the side's candidate if it covers at least [`MIN_PIXELS`] pixels. A
//!    candidate as clear as bare light found on any side (within
//!    [`REBATE_BAND`] in mean) is bare light too. The provisional base `P`
//!    is the clearest border-like candidate, or else the clearest
//!    candidate.
//! 2. **With `P`**, pixels are classed: **open** where clipped, or clearer
//!    than `P` by more than [`EDGE_STEP`] in every channel; **opaque** where
//!    the transmission is under 2 % of `P` in every channel. Per line again,
//!    the histogram of the other pixels and the shares of these. From each
//!    edge: the **holder** is at least step 1's, then the run of lines over
//!    half open or opaque (an
//!    opaque run only if it ends within [`OPAQUE_MAX_SHARE`] of the side),
//!    or clearer than `P` by more than [`REBATE_BAND`] (bare light averaged
//!    with film); the **border** starts within [`EDGE_LINES`] lines after
//!    it at a line within [`REBATE_BAND`] of `P`, and runs while the mean
//!    (over channels) median density from `P` stays within [`REBATE_BAND`]
//!    of its lowest (lines clearer than that are passed over: a hole's
//!    edge); the **picture** starts where that rises above the lowest by
//!    [`EDGE_STEP`] for [`EDGE_RUN`] lines. A side with no picture start has
//!    no border.
//! 3. **The base**: the median of the border pixels of every side (whole
//!    lines), open and opaque left out, at least [`MIN_PIXELS`] of them:
//!    `Border`, when the border is **credible**: in the film inside it (the
//!    level less holder and border, less a 2 % margin), at most 0.1 % of the
//!    pixels open by `P` without being clipped, no channel's 0.1st
//!    percentile of density below `-REBATE_BAND` (film is never clearer
//!    than its base), and the 0.1st percentile not denser than the base by
//!    more than [`BARE_GAP`] in mean over the channels (else the "border"
//!    may be bare light beside film with no border), unless the border has
//!    bare light outside it (step 1, on a side where it was found) or at
//!    least 1 % of its pixels open (sprocket holes): then it is film.
//!
//!    Otherwise: the roll's base (`Roll`), or an estimate (`Estimated`): the
//!    99.9th percentile per channel of the measured area's unclipped pixels,
//!    after leaving out a **separate bright cluster**: everything clearer
//!    than the densest gap of at least [`EDGE_STEP`] in mean density (bins
//!    of 0.01 holding at most 1 in 10,000 of the pixels) that has at most
//!    [`BRIGHT_MAX_SHARE`] of the pixels on its clear side. Bare light,
//!    sprocket holes and their averaged edges are such a cluster; film is
//!    continuous. Where the "border" failed only the bare-light test, the
//!    measured area leaves it out; any holder too thin to be a plateau
//!    (lines over half open or opaque by the base used) is set aside too.
//! 4. **The points** (`align` only): in the measured area (the trim, or the
//!    level less the holder and border found) less a 2 % margin, open and
//!    opaque (by the base used) left out, per channel: black at the 0.1st
//!    percentile of density, white at the 99.9th, from a histogram of every
//!    16-bit step (exact: density falls as the value rises, so a percentile
//!    of values is the percentile of densities).
//!
//! Nothing credible to measure (every pixel clipped, open or opaque; or an
//! estimated base under [`BASE_MIN`](super::BASE_MIN)) is
//! [`EngineError::NothingToMeasure`].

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
/// The least pixels a border candidate covers, and the least border pixels
/// a base is read from.
pub const MIN_PIXELS: u64 = 2_000;
/// The most of a border-like plateau's pixels that may be clearer than its
/// median by more than [`REBATE_BAND`] in a channel.
pub const FLAT_SHARE: f64 = 0.01;
/// The most of the picture's pixels that may be clearer than a border by
/// more than [`REBATE_BAND`] in a channel.
pub const CLEARER_SHARE: f64 = 0.001;
/// The most (mean density over the channels) the clearest film inside a
/// border may be denser than the border. Past it, the "border" may be bare
/// light beside film with no border: not credible.
pub const BARE_GAP: f64 = 0.2;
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
/// `u32` per channel and three counts.
#[doc(hidden)]
pub fn auto_line_stats_bytes(width: u32, height: u32, channels: u8) -> u64 {
    let dims = crate::level_dims(width, height);
    let (w, h) = dims[usize::from(auto_level(&dims))];
    (u64::from(w) + u64::from(h)) * line_stride(usize::from(channels)) as u64 * 4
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
    pub roll_base: Option<[f32; 3]>,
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
    /// The length of a whole line (the other side of the level).
    len: usize,
    data: Vec<u32>,
}

impl Lines {
    fn new(n: usize, len: usize, ch: usize) -> Result<Self, EngineError> {
        let count = n * line_stride(ch);
        let mut data = Vec::new();
        data.try_reserve_exact(count)
            .map_err(|_| EngineError::too_large(count as u64 * 4))?;
        data.resize(count, 0);
        Ok(Lines { ch, n, len, data })
    }

    fn clear(&mut self) {
        self.data.fill(0);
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
    let add = |record: &mut [u32], px: &[T]| {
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
            }
        }
    };
    let (cx0, cx1) = middle_half(img.w);
    rows.data
        .par_chunks_mut(stride)
        .enumerate()
        .for_each(|(y, record)| {
            for px in img.row(y, cx0, cx1).chunks_exact(ch) {
                add(record, px);
            }
        });
    let (ry0, ry1) = middle_half(img.h);
    cols.data
        .par_chunks_mut(stride * COLUMN_GROUP)
        .enumerate()
        .for_each(|(g, records)| {
            let x0 = g * COLUMN_GROUP;
            let x1 = x0 + records.len() / stride;
            for y in ry0..ry1 {
                let row = img.row(y, x0, x1);
                for (px, record) in row.chunks_exact(ch).zip(records.chunks_exact_mut(stride)) {
                    add(record, px);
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

/// The plateaus of one side, outermost first, from pass 1.
fn plateaus(s: &SideLines) -> Vec<Plateau> {
    let n = s.half();
    let mut out = Vec::new();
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
        let (a, b) = s.range(from, i);
        let (mut sampled, mut clipped) = (0u64, 0u64);
        for l in a..b {
            sampled += s.lines.sampled(l);
            clipped += s.lines.flagged(l);
        }
        if let Some(median) = s.lines.median(a, b) {
            out.push(Plateau {
                from,
                to: i,
                median,
                sampled,
                clipped,
            });
        }
    }
    out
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

/// Whether plateau `p` of side `s` looks like a film border (see the
/// module's notes).
fn border_like(s: &SideLines, p: &Plateau) -> bool {
    let ch = s.lines.ch;
    if ((p.lines() * s.lines.len) as u64) < MIN_PIXELS {
        return false;
    }
    let (a, b) = s.range(p.from, p.to);
    let (clearer, total) = s.lines.clearer_than(a, b, p.median);
    if clearer as f64 > FLAT_SHARE * total as f64 {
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

/// Step 1 for one side.
struct Step1 {
    /// The holder's width in lines.
    holder: usize,
    /// The film-border candidate's median density (from full scale), and
    /// whether it is border-like.
    candidate: Option<([f64; 3], bool)>,
    /// The levels of the bare light found.
    bare: Vec<[f64; 3]>,
}

fn step1(s: &SideLines, clearest: Option<[f64; 3]>) -> Step1 {
    let ch = s.lines.ch;
    let plateaus = plateaus(s);
    let all = |f: &dyn Fn(usize) -> bool| (0..3).all(f);
    let cap = s.opaque_cap();
    let mut out = Step1 {
        holder: 0,
        candidate: None,
        bare: Vec::new(),
    };
    // The first border-like plateau after plateau `k`, reached through a
    // transition: plateaus each lying between plateau `k` and it (mean
    // density, within the band), the transition no longer than the cap. Bare
    // light blends into the film over a few lines; an opaque holder's edge
    // flares over more.
    let border_after = |k: usize| -> Option<usize> {
        let p = &plateaus[k];
        let pm = mean(p.median, ch);
        for j in k + 1..plateaus.len() {
            let q = &plateaus[j];
            if q.from - p.to > cap {
                return None;
            }
            if border_like(s, q) {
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
    while let Some(p) = plateaus.get(k) {
        let pm = mean(p.median, ch);
        let film = border_after(k);
        // Clearer than the film border after it.
        let clearer_than_film = film.is_some_and(|j| {
            let q = &plateaus[j];
            mean(q.median, ch) - pm >= EDGE_STEP - 1e-9
                && all(&|c| q.median[c] >= p.median[c] - 1e-9)
        });
        let bare = p.is_clipped() || clearer_than_film;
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
        if bare {
            out.bare.push(p.median);
        }
        if !(bare || opaque || flare || edge) {
            break;
        }
        // Bare light or an opaque holder with a film border after it: the
        // transition to the border is the holder's edge.
        let next = match film {
            Some(j) if clearer_than_film || (opaque && mean(plateaus[j].median, ch) < pm) => j,
            _ => k + 1,
        };
        out.holder = plateaus[next - 1].to;
        k = next;
    }
    out.candidate = plateaus
        .get(k)
        .filter(|p| ((p.lines() * s.lines.len) as u64) >= MIN_PIXELS)
        .map(|p| (p.median, border_like(s, p)));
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
    // Mean over the channels of the median density from P.
    let m = |i: usize| {
        s.median(i)
            .map(|d| mean(std::array::from_fn(|c| d[c] - p[c]), ch))
    };
    // A line clearer than P by more than the band is bare light mixed in:
    // the edge of an open holder or of a sprocket hole, averaged with film
    // into a pixel of a reduced level. Right after the holder it is part of
    // the holder; in the border it is passed over, neither ending the
    // border nor lowering it.
    let bare_mix = |v: f64| v < -REBATE_BAND - 1e-9;
    let cap = s.opaque_cap();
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
    };
    // The border starts at the first line within the band of P, if one
    // comes within EDGE_LINES lines of the holder: lines before it are the
    // holder's edge (an opaque holder averaged with film).
    let Some((start, first)) = (i..n.min(i + EDGE_LINES)).find_map(|j| {
        m(j).filter(|v| v.abs() <= REBATE_BAND + 1e-9)
            .map(|v| (j, v))
    }) else {
        return no_border;
    };
    i = start;
    let from = i;
    let mut lowest = first;
    i += 1;
    while i < n {
        match m(i) {
            None => {}
            Some(v) if bare_mix(v) => {}
            Some(v) if v <= lowest + REBATE_BAND + 1e-9 => lowest = lowest.min(v),
            Some(_) => break,
        }
        i += 1;
    }
    let to = i;
    match s.picture_start(to, &m, lowest) {
        Some(edge) => SideFound {
            border: Some((from, to)),
            edge,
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
        }
    }

    /// (open, opaque, clipped).
    fn of<T: Px>(&self, px: &[T]) -> (bool, bool, bool) {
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
    /// Inner pixels that are open without being clipped, and that are
    /// neither clipped nor opaque.
    open_unclipped: u64,
    usable: u64,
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
                        let (open, opaque, clip) = match plan.classes {
                            Some(k) => k.of(px),
                            None => (clipped(px), false, clipped(px)),
                        };
                        if !(open || opaque) {
                            steps.add(px);
                        }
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
/// plateau of its own.
fn set_aside_holder<T: Px>(img: &Img<T>, area: Area, classes: &Classes) -> Area {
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
    let holder = |(open, opaque, n): (u64, u64, u64), lines_in: usize, side_len: usize| {
        open * 2 > n
            || (opaque * 2 > n && lines_in < (side_len as f64 * OPAQUE_MAX_SHARE).ceil() as usize)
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
    (x0, y0, x1, y1)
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

/// Black (99.9th percentile of value), white (0.1st) and median steps.
fn points_of(inner: Option<&Steps>) -> Result<Points, EngineError> {
    let inner = inner.ok_or(EngineError::NothingToMeasure)?;
    let q = |num, den| {
        inner
            .quantile(num, den)
            .ok_or(EngineError::NothingToMeasure)
    };
    Ok((q(999, 1000)?, q(1, 1000)?, q(1, 2)?))
}

/// What the line statistics found, kept once they are dropped.
struct FromLines {
    holder1: [usize; 4],
    /// The sides where step 1 found bare light.
    bare_sides: [bool; 4],
    p: Option<[f64; 3]>,
    found: Option<[SideFound; 4]>,
}

fn from_lines<T: Px>(img: &Img<T>) -> Result<FromLines, EngineError> {
    let ch = img.ch;
    let mut cols = Lines::new(img.w, img.h, ch)?;
    let mut rows = Lines::new(img.h, img.w, ch)?;
    count_lines(img, &mut cols, &mut rows, &|px: &[T]| {
        (true, clipped(px), false)
    });
    let clearest = clearest_film(&cols, &rows);
    let steps: Vec<Step1> = SIDES
        .iter()
        .map(|&side| {
            step1(
                &SideLines {
                    side,
                    lines: side.of(&cols, &rows),
                },
                clearest,
            )
        })
        .collect();
    let holder1 = std::array::from_fn(|s| steps[s].holder);
    let bare_sides = std::array::from_fn(|s| !steps[s].bare.is_empty());
    // A candidate as clear as bare light seen on any side is bare light.
    let bare: Vec<[f64; 3]> = steps.iter().flat_map(|s| s.bare.iter().copied()).collect();
    let eligible = |c: &[f64; 3]| {
        bare.iter()
            .all(|b| mean(*c, ch) - mean(*b, ch) > REBATE_BAND + 1e-9)
    };
    let candidates: Vec<([f64; 3], bool)> = steps
        .iter()
        .filter_map(|s| s.candidate)
        .filter(|(c, _)| eligible(c))
        .collect();
    let clearest_of = |want_border_like: bool| {
        candidates
            .iter()
            .filter(|(_, like)| *like || !want_border_like)
            .map(|(c, _)| *c)
            .fold(None, |best: Option<[f64; 3]>, c| match best {
                Some(b) if mean(b, ch) <= mean(c, ch) => Some(b),
                _ => Some(c),
            })
    };
    let p = clearest_of(true).or_else(|| clearest_of(false));
    let Some(p) = p else {
        return Ok(FromLines {
            holder1,
            bare_sides,
            p: None,
            found: None,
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
        holder1,
        bare_sides,
        p: Some(p),
        found: Some(found),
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
    let lines = from_lines(img)?;

    // Step 2, with a film border.
    let mut maybe_bare_border: Option<Area> = None;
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
            let classes = Classes::new(p.map(|d| 10f64.powf(-d)), ch);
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
            let border_median = swept
                .border
                .as_ref()
                .filter(|b| b.count() >= MIN_PIXELS)
                .and_then(|b| b.quantile(1, 2));
            if let Some(base) = border_median {
                let density = |k: u16, c: usize| {
                    f64::from(base[c].max(1)).log10() - f64::from(k.max(1)).log10()
                };
                let clear_enough = swept.open_unclipped * 1000 <= swept.usable;
                let black = swept.inner.as_ref().and_then(|i| i.quantile(999, 1000));
                let not_clearer =
                    black.is_none_or(|b| (0..ch).all(|c| density(b[c], c) >= -REBATE_BAND));
                let not_bare = black.is_none_or(|b| {
                    (0..ch).map(|c| density(b[c], c)).sum::<f64>() / ch as f64 <= BARE_GAP
                });
                // A border with bare light outside it, or holes in it, is
                // film whatever the picture beside it.
                let beside_bare = SIDES
                    .iter()
                    .enumerate()
                    .any(|(s, _)| lines.bare_sides[s] && found[s].border.is_some())
                    || swept.border_open * 100 >= swept.border_seen;
                if clear_enough && not_clearer && (not_bare || beside_bare) {
                    let points = match trim {
                        None => points_of(swept.inner.as_ref())?,
                        Some(trim) => {
                            let swept = sweep(
                                img,
                                &SweepPlan {
                                    classes: Some(&classes),
                                    inner: Some(less_margin(trim)),
                                    ..SweepPlan::default()
                                },
                            )?;
                            points_of(swept.inner.as_ref())?
                        }
                    };
                    return Ok(Found {
                        base: base.map(step_value),
                        base_from: BaseFrom::Border,
                        points,
                        measured: rect(trim.unwrap_or(film)),
                    });
                }
                if clear_enough && not_clearer {
                    // A "border" that is bare light beside film: left out.
                    maybe_bare_border = Some(film);
                }
            }
        }
    }

    // No credible film border: the roll's base, or an estimate.
    let area = trim
        .or(maybe_bare_border)
        .unwrap_or_else(|| area_of(lines.holder1));
    let (base, base_from) = match input.roll_base {
        Some(roll) => (widen(roll, ch), BaseFrom::Roll),
        None => (estimate(img, area)?, BaseFrom::Estimated),
    };
    let classes = Classes::new(base.map(f64::from), ch);
    let area = match trim {
        Some(trim) => trim,
        None => set_aside_holder(img, area, &classes),
    };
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
        points: points_of(swept.inner.as_ref())?,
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
