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
//! The recipe (plan, Task 7):
//!
//! 1. **Per line** (each column over the middle half of the rows, each row
//!    over the middle half of the columns): a 256-bin histogram per channel
//!    of the density from full scale, `log10(65535 / k)`, in steps of
//!    [`LINE_BIN`] (0 to 5.12, which is the density of [`V_FLOOR`]), and how
//!    many pixels are at full scale in every channel (clipped). From each
//!    edge to the middle the lines fall into **plateaus**: runs whose
//!    per-channel medians stay within [`REBATE_BAND`] of each other. Outer
//!    plateaus that are **bare light** (over half clipped; or within
//!    [`EDGE_STEP`] of full scale and at least [`EDGE_STEP`] brighter than
//!    the next plateau, in every channel) or **opaque** (denser by more than
//!    [`OPAQUE_STEP`] than the clearest unclipped line of the level, in
//!    every channel) are the holder, with any short plateau (under
//!    [`EDGE_RUN`] lines) after them that lies between its neighbours in
//!    every channel (the holder's edge, blurred or averaged into a reduced
//!    level). The plateau after them is the side's
//!    film-border candidate if it covers at least [`MIN_PIXELS`] pixels;
//!    the clearest candidate (least mean density) gives the provisional
//!    base `P`.
//! 2. **With `P`**, pixels are classed: **open** where clipped, or denser
//!    than `P` by less than `-EDGE_STEP` in every channel; **opaque** where
//!    the transmission is under 2 % of `P` in every channel. Per line again,
//!    the histogram of the other pixels and the share of these. From each
//!    edge: the **holder** is the run of lines over half open or opaque (or
//!    clearer than `P` by more than [`REBATE_BAND`]: bare light averaged
//!    with film at a reduced level); the **border** the run after it,
//!    starting within [`REBATE_BAND`] of `P`, whose mean (over channels)
//!    median density from `P` stays within [`REBATE_BAND`] of its lowest
//!    (lines clearer than `P` by more than that are passed over: a hole's
//!    edge); the **picture** starts where that rises above the lowest by
//!    [`EDGE_STEP`] for [`EDGE_RUN`] lines. A side with no picture start has
//!    no border.
//! 3. **The base**: the median of the border pixels of every side (whole
//!    lines), open and opaque left out, at least [`MIN_PIXELS`] of them:
//!    `Border`, when the border is **credible**: at most 0.1 % of the
//!    measured area is open by `P` without being clipped (film is never
//!    clearer than its base), and no channel's 0.1st percentile of density
//!    in it is below `-REBATE_BAND`. Otherwise the roll's base (`Roll`), or
//!    the 99.9th percentile of the unclipped pixels of the measured area
//!    (`Estimated`). Bare light is never a base: clipped pixels never count.
//! 4. **The points** (`align` only): in the measured area (the trim, or the
//!    level less the holder and border found) less a 2 % margin, open and
//!    opaque left out, per channel: black at the 0.1st percentile of
//!    density, white at the 99.9th, from a histogram of every 16-bit step
//!    (exact: density falls as the value rises, so a percentile of values
//!    is the percentile of densities).

use super::{BaseFrom, Conversion, V_FLOOR};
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
/// Denser than the clearest line by more than this (2 % of its light) in
/// every channel: an opaque holder.
pub const OPAQUE_STEP: f64 = 1.7;
/// The least pixels a border candidate covers, and the least border pixels
/// a base is read from.
pub const MIN_PIXELS: u64 = 2_000;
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
/// Row bands the whole-value histograms are split into (fixed, so the
/// partials are the same on any number of threads).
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
    /// The measured area's 50th percentile of transmission (0 to 1), open
    /// and opaque pixels left out: the base eyedropper's check. 0 when
    /// nothing in it could be measured. Grey: the one channel, three times.
    pub median_transmission: [f32; 3],
}

/// What is asked (IH2-S7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoMode {
    /// The first Auto on open: exposure, contrast and balances 0.
    Start,
    /// Auto pressed again: base and points worked out again; exposure,
    /// contrast and balances kept from the current conversion.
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
/// `u32` per channel and two counts.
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

/// Density from full scale of step `k`.
fn abs_density(k: u16) -> f64 {
    let v = (f64::from(k) / f64::from(FULL)).max(V_FLOOR);
    -v.log10()
}

/// Density from full scale at the middle of a per-line bin.
fn bin_density(bin: usize) -> f64 {
    (bin as f64 + 0.5) * LINE_BIN
}

fn clipped<T: Px>(px: &[T]) -> bool {
    px.iter().all(|p| p.k() == FULL)
}

// ------------------------------------------------------ per-line counts

/// u32s per line: the bins of every channel, then sampled, then flagged.
fn line_stride(ch: usize) -> usize {
    ch * LINE_BINS + 2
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

    fn sampled(&self, i: usize) -> u32 {
        self.line(i)[self.ch * LINE_BINS]
    }

    fn flagged(&self, i: usize) -> u32 {
        self.line(i)[self.ch * LINE_BINS + 1]
    }

    /// Per channel, the median density (from full scale) of the counted
    /// pixels of lines `from..to`; `None` if there are none.
    fn median(&self, from: usize, to: usize) -> Option<[f64; 3]> {
        let mut out = [0.0; 3];
        for (c, slot) in out.iter_mut().enumerate().take(self.ch) {
            let mut bins = [0u64; LINE_BINS];
            for i in from..to {
                let line = &self.line(i)[c * LINE_BINS..(c + 1) * LINE_BINS];
                for (b, &n) in bins.iter_mut().zip(line) {
                    *b += u64::from(n);
                }
            }
            *slot = bin_density(nearest_rank(&bins, 1, 2)?);
        }
        Some(widen(out, self.ch))
    }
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

/// How one pixel counts in a per-line pass: into the histograms, and as
/// flagged.
type LineClass<'a, T> = &'a (dyn Fn(&[T]) -> (bool, bool) + Sync);

/// Counts every column (over the middle half of the rows) into `cols` and
/// every row (over the middle half of the columns) into `rows`.
fn count_lines<T: Px>(img: &Img<T>, cols: &mut Lines, rows: &mut Lines, class: LineClass<T>) {
    let ch = img.ch;
    let stride = line_stride(ch);
    let bin_of = line_bin_of();
    let add = |record: &mut [u32], px: &[T]| {
        let (counted, flagged) = class(px);
        record[ch * LINE_BINS] += 1;
        if flagged {
            record[ch * LINE_BINS + 1] += 1;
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

    /// The line `i` lines in from this side.
    fn line(self, lines: &Lines, i: usize) -> usize {
        match self {
            Side::Left | Side::Top => i,
            Side::Right | Side::Bottom => lines.n - 1 - i,
        }
    }
}

/// Lines from each side to the middle.
fn half(lines: &Lines) -> usize {
    lines.n.div_ceil(2)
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
    fn is_clipped(&self) -> bool {
        self.clipped * 2 >= self.sampled
    }
}

/// The plateaus of one side, outermost first, from pass 1.
fn plateaus(side: Side, lines: &Lines) -> Vec<Plateau> {
    let n = half(lines);
    let med = |i: usize| {
        let l = side.line(lines, i);
        lines.median(l, l + 1)
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let from = i;
        let Some(first) = med(i) else {
            i += 1;
            continue;
        };
        let (mut lo, mut hi) = (first, first);
        i += 1;
        while i < n {
            let Some(m) = med(i) else { break };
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
        let (a, b) = match side {
            Side::Left | Side::Top => (from, i),
            Side::Right | Side::Bottom => (lines.n - i, lines.n - from),
        };
        let (mut sampled, mut clipped) = (0u64, 0u64);
        for l in a..b {
            sampled += u64::from(lines.sampled(l));
            clipped += u64::from(lines.flagged(l));
        }
        if let Some(median) = lines.median(a, b) {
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

/// The clearest median density per channel of any unclipped line.
fn clearest_line(cols: &Lines, rows: &Lines) -> Option<[f64; 3]> {
    let mut best: Option<[f64; 3]> = None;
    for lines in [cols, rows] {
        for l in 0..lines.n {
            if u64::from(lines.flagged(l)) * 2 >= u64::from(lines.sampled(l)) {
                continue;
            }
            if let Some(m) = lines.median(l, l + 1) {
                let b = best.get_or_insert(m);
                for c in 0..3 {
                    b[c] = b[c].min(m[c]);
                }
            }
        }
    }
    best
}

/// Step 1 for one side: the holder's width in lines and the film-border
/// candidate's median density (from full scale), if any.
fn holder_and_candidate(
    side: Side,
    lines: &Lines,
    clearest: Option<[f64; 3]>,
) -> (usize, Option<[f64; 3]>) {
    let plateaus = plateaus(side, lines);
    let all = |f: &dyn Fn(usize) -> bool| (0..3).all(f);
    let mut holder = 0;
    let mut k = 0;
    while let Some(p) = plateaus.get(k) {
        let near_full = all(&|c| p.median[c] <= EDGE_STEP + 1e-9);
        let brighter = plateaus
            .get(k + 1)
            .is_some_and(|q| all(&|c| q.median[c] - p.median[c] >= EDGE_STEP - 1e-9));
        let bare = p.is_clipped() || (near_full && brighter);
        let opaque = clearest.is_some_and(|r| all(&|c| p.median[c] - r[c] > OPAQUE_STEP));
        // After the holder, a short plateau between the one before and the
        // one after in every channel is the holder's edge: blurred by the
        // scanner, or averaged with the film into a reduced level.
        let edge = k > 0
            && p.to - p.from < EDGE_RUN
            && plateaus.get(k + 1).is_some_and(|q| {
                let o = &plateaus[k - 1];
                all(&|c| (o.median[c] - p.median[c]) * (p.median[c] - q.median[c]) >= 0.0)
            });
        if !(bare || opaque || edge) {
            break;
        }
        holder = p.to;
        k += 1;
    }
    let candidate = plateaus
        .get(k)
        .filter(|p| ((p.to - p.from) * lines.len) as u64 >= MIN_PIXELS)
        .map(|p| p.median);
    (holder, candidate)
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
/// from full scale is `p`).
fn border_of(side: Side, lines: &Lines, p: [f64; 3]) -> SideFound {
    let n = half(lines);
    let flagged_mostly = |i: usize| {
        let l = side.line(lines, i);
        u64::from(lines.flagged(l)) * 2 > u64::from(lines.sampled(l))
    };
    // Mean over the channels of the median density from P.
    let m = |i: usize| {
        let l = side.line(lines, i);
        lines.median(l, l + 1).map(|d| {
            let ch = lines.ch;
            (0..ch).map(|c| d[c] - p[c]).sum::<f64>() / ch as f64
        })
    };
    // A line clearer than P by more than the band is bare light mixed in:
    // the edge of an open holder or of a sprocket hole, averaged with film
    // into a pixel of a reduced level. Right after the holder it is part of
    // the holder; in the border it is passed over, neither ending the
    // border nor lowering it.
    let bare_mix = |v: f64| v < -REBATE_BAND - 1e-9;
    let mut i = 0;
    while i < n && (flagged_mostly(i) || m(i).is_none_or(bare_mix)) {
        i += 1;
    }
    let no_border = SideFound {
        border: None,
        edge: i,
    };
    // The border starts at the first line within the band of P, if one
    // comes within EDGE_RUN lines of the holder: lines before it are the
    // holder's edge (an opaque holder averaged with film).
    let Some((start, first)) = (i..n.min(i + EDGE_RUN)).find_map(|j| {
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
    let mut run = 0;
    for j in to..lines.n {
        if m(j).is_some_and(|v| v > lowest + EDGE_STEP) {
            run += 1;
            if run == EDGE_RUN {
                return SideFound {
                    border: Some((from, to)),
                    edge: j + 1 - EDGE_RUN,
                };
            }
        } else {
            run = 0;
            if j >= n {
                break;
            }
        }
    }
    no_border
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

/// Half-open ranges of a row, merged and in order.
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

/// What one sweep over the level collects.
struct Sweep {
    /// Border pixels (neither open nor opaque).
    border: Option<Steps>,
    /// The measured area less its margin (neither open nor opaque).
    inner: Option<Steps>,
    /// The measured area (unclipped): for an estimated base.
    area: Option<Steps>,
    /// Pixels of the inner area that are open without being clipped, and
    /// that are neither clipped nor opaque.
    open_unclipped: u64,
    usable: u64,
}

impl Sweep {
    fn new(ch: usize, plan: &SweepPlan) -> Result<Self, EngineError> {
        let border = !(plan.border_rows.is_empty() && plan.border_cols.is_empty());
        Ok(Sweep {
            border: border.then(|| Steps::new(ch)).transpose()?,
            inner: plan.inner.map(|_| Steps::new(ch)).transpose()?,
            area: plan.area.map(|_| Steps::new(ch)).transpose()?,
            open_unclipped: 0,
            usable: 0,
        })
    }

    fn merge(&mut self, other: &Sweep) {
        for (a, b) in [
            (&mut self.border, &other.border),
            (&mut self.inner, &other.inner),
            (&mut self.area, &other.area),
        ] {
            if let (Some(a), Some(b)) = (a, b) {
                a.merge(b);
            }
        }
        self.open_unclipped += other.open_unclipped;
        self.usable += other.usable;
    }
}

/// What a sweep counts where, in the level's pixels.
struct SweepPlan<'a> {
    classes: Option<&'a Classes>,
    /// Border rows (whole) and border columns, merged.
    border_rows: &'a [(usize, usize)],
    border_cols: &'a [(usize, usize)],
    /// `(x0, y0, x1, y1)`.
    inner: Option<(usize, usize, usize, usize)>,
    area: Option<(usize, usize, usize, usize)>,
}

fn in_any(ranges: &[(usize, usize)], v: usize) -> bool {
    ranges.iter().any(|&(a, b)| (a..b).contains(&v))
}

/// One sweep over the rows the plan needs, in [`BANDS`] fixed bands whose
/// counts are added in order.
fn sweep<T: Px>(img: &Img<T>, plan: &SweepPlan) -> Result<Sweep, EngineError> {
    let ch = img.ch;
    let band_rows = img.h.div_ceil(BANDS).max(1);
    let whole_row = [(0, img.w)];
    let partials: Result<Vec<Sweep>, EngineError> = (0..BANDS)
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
                        }
                    }
                }
                if let (Some(steps), Some((x0, ya, x1, yb))) = (&mut s.area, plan.area)
                    && (ya..yb).contains(&y)
                {
                    for px in img.row(y, x0, x1).chunks_exact(ch) {
                        if !clipped(px) {
                            steps.add(px);
                        }
                    }
                }
                if let (Some(steps), Some((x0, ya, x1, yb))) = (&mut s.inner, plan.inner)
                    && (ya..yb).contains(&y)
                {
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
        .collect();
    let mut partials = partials?.into_iter();
    let mut total = partials.next().ok_or(EngineError::OutOfRange)?;
    for p in partials {
        total.merge(&p);
    }
    Ok(total)
}

// --------------------------------------------------------------- recipe

/// What the measurement found, before the conversion is put together.
struct Found {
    /// Base as 16-bit steps (or the roll's base), and where it came from.
    base: [f32; 3],
    base_from: BaseFrom,
    /// The steps at the black (99.9th percentile of value) and white (0.1st)
    /// points, and the median; `None` when nothing could be measured.
    points: Option<([u16; 3], [u16; 3], [u16; 3])>,
    /// The measured area at the level.
    measured: Rect,
}

fn step_value(k: u16) -> f32 {
    (f64::from(k) / f64::from(FULL)) as f32
}

/// The measured area with a 2 % margin taken off each side (the area
/// itself if that leaves nothing).
fn less_margin(r: (usize, usize, usize, usize)) -> (usize, usize, usize, usize) {
    let (x0, y0, x1, y1) = r;
    let (mx, my) = ((x1 - x0) / 50, (y1 - y0) / 50);
    if x0 + mx < x1 - mx && y0 + my < y1 - my {
        (x0 + mx, y0 + my, x1 - mx, y1 - my)
    } else {
        r
    }
}

fn measure<T: Px>(img: &Img<T>, input: &AutoInput) -> Result<Found, EngineError> {
    let (w, h, ch) = (img.w, img.h, img.ch);
    if w == 0 || h == 0 {
        return Err(EngineError::OutOfRange);
    }
    let trim = input.trim.map(|(kept, _)| {
        (
            kept.x0 as usize,
            kept.y0 as usize,
            kept.x1 as usize,
            kept.y1 as usize,
        )
    });

    // Step 1: bare light, opaque and the film candidate.
    let mut cols = Lines::new(w, h, ch)?;
    let mut rows = Lines::new(h, w, ch)?;
    count_lines(img, &mut cols, &mut rows, &|px: &[T]| (true, clipped(px)));
    let clearest = clearest_line(&cols, &rows);
    let mut holder1 = [0usize; 4];
    let mut p: Option<[f64; 3]> = None;
    for (s, side) in SIDES.iter().enumerate() {
        let (holder, candidate) = holder_and_candidate(*side, side.of(&cols, &rows), clearest);
        holder1[s] = holder;
        if let Some(c) = candidate {
            let mean = |d: [f64; 3]| d.iter().take(ch).sum::<f64>();
            if p.is_none_or(|q| mean(c) < mean(q)) {
                p = Some(c);
            }
        }
    }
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

    // Step 1b and 2, with a credible film border.
    if let Some(p) = p {
        let p_base = p.map(|d| 10f64.powf(-d));
        let classes = Classes::new(p_base, ch);
        cols.clear();
        rows.clear();
        count_lines(img, &mut cols, &mut rows, &|px: &[T]| {
            let (open, opaque, _) = classes.of(px);
            (!(open || opaque), open || opaque)
        });
        let found: Vec<SideFound> = SIDES
            .iter()
            .map(|side| border_of(*side, side.of(&cols, &rows), p))
            .collect();
        drop((cols, rows));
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
            let area = trim.unwrap_or_else(|| area_of(std::array::from_fn(|s| found[s].edge)));
            let inner = less_margin(area);
            let (border_rows, border_cols) = (merged(border_rows), merged(border_cols));
            let swept = sweep(
                img,
                &SweepPlan {
                    classes: Some(&classes),
                    border_rows: &border_rows,
                    border_cols: &border_cols,
                    inner: Some(inner),
                    area: None,
                },
            )?;
            let border_median = swept
                .border
                .as_ref()
                .filter(|b| b.count() >= MIN_PIXELS)
                .and_then(|b| b.quantile(1, 2));
            if let Some(base) = border_median {
                let clear_enough = swept.open_unclipped * 1000 <= swept.usable;
                let black = swept.inner.as_ref().and_then(|i| i.quantile(999, 1000));
                let lb = base.map(|k| f64::from(k.max(1)).log10());
                let not_clearer = black.is_none_or(|b| {
                    (0..ch).all(|c| lb[c] - f64::from(b[c].max(1)).log10() >= -REBATE_BAND)
                });
                if clear_enough && not_clearer {
                    return Ok(Found {
                        base: base.map(step_value),
                        base_from: BaseFrom::Border,
                        points: swept.inner.as_ref().and_then(points_of),
                        measured: rect(area),
                    });
                }
            }
        }
    }

    // No credible film border: the roll's base, or an estimate.
    let area = trim.unwrap_or_else(|| area_of(holder1));
    let inner = less_margin(area);
    let (base, base_from) = match input.roll_base {
        Some(roll) => (roll, BaseFrom::Roll),
        None => {
            let swept = sweep(
                img,
                &SweepPlan {
                    classes: None,
                    border_rows: &[],
                    border_cols: &[],
                    inner: None,
                    area: Some(area),
                },
            )?;
            match swept.area.as_ref().and_then(|a| a.quantile(999, 1000)) {
                Some(k) => (k.map(step_value), BaseFrom::Estimated),
                None => ([1.0; 3], BaseFrom::Default),
            }
        }
    };
    let classes = Classes::new(base.map(f64::from), ch);
    let swept = sweep(
        img,
        &SweepPlan {
            classes: Some(&classes),
            border_rows: &[],
            border_cols: &[],
            inner: Some(inner),
            area: None,
        },
    )?;
    Ok(Found {
        base,
        base_from,
        points: swept.inner.as_ref().and_then(points_of),
        measured: rect(area),
    })
}

fn rect((x0, y0, x1, y1): (usize, usize, usize, usize)) -> Rect {
    Rect {
        x0: x0 as u32,
        y0: y0 as u32,
        x1: x1 as u32,
        y1: y1 as u32,
    }
}

/// Black (99.9th percentile of value), white (0.1st) and median steps.
fn points_of(inner: &Steps) -> Option<([u16; 3], [u16; 3], [u16; 3])> {
    Some((
        inner.quantile(999, 1000)?,
        inner.quantile(1, 1000)?,
        inner.quantile(1, 2)?,
    ))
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
    let mut aligned = Conversion::neutral(base, base_from);
    if input.align
        && let Some((black, white, _)) = found.points
    {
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

    let median_transmission = found
        .points
        .map_or([0.0; 3], |(_, _, median)| median.map(step_value));
    let measured = match input.trim {
        Some((_, trim)) => trim,
        None => to_level0(found.measured, input.level_number, input.scan),
    };
    AutoResult {
        conversion,
        measured,
        median_transmission: widen(median_transmission, ch),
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
