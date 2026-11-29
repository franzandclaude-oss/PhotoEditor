//! Rotation in quarter turns, and the part of the scan that is kept.
//! Nothing is resampled: every output pixel is exactly one source pixel.

use serde::{Deserialize, Serialize};

/// How the photo is turned for display and export.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Geometry {
    /// Quarter turns clockwise, 0..=3. A larger value (from a damaged file)
    /// counts as its remainder by four.
    pub quarter_turns: u8,
    /// The part of the scan kept. Added in format 4 of the edits file;
    /// earlier files have none.
    pub trim: Option<Trim>,
}

/// The least a trim may be, each way, in source pixels.
pub const MIN_TRIM_SIDE: u32 = 64;

/// The part of the scan kept, in level 0 source pixels (unturned), half
/// open: `x0..x1` by `y0..y1`. Set by hand only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trim {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

/// Why a trim breaks the rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TrimError {
    #[error("The trim must lie inside the scan.")]
    OutsideScan,
    #[error("The trim must be at least {MIN_TRIM_SIDE} pixels each way.")]
    TooSmall,
}

impl Trim {
    /// Inside the scan; at least [`MIN_TRIM_SIDE`] each way.
    pub fn validate(&self, scan_w: u32, scan_h: u32) -> Result<(), TrimError> {
        if self.x0 > self.x1 || self.y0 > self.y1 || self.x1 > scan_w || self.y1 > scan_h {
            return Err(TrimError::OutsideScan);
        }
        if self.x1 - self.x0 < MIN_TRIM_SIDE || self.y1 - self.y0 < MIN_TRIM_SIDE {
            return Err(TrimError::TooSmall);
        }
        Ok(())
    }

    /// The nearest valid trim: cut to the scan, the ends put the right way
    /// round, and grown to [`MIN_TRIM_SIDE`] where it is smaller (the far
    /// end first, then the near end if the scan's edge is in the way).
    /// `None` stays `None`, and so does any trim of a scan with a side
    /// under [`MIN_TRIM_SIDE`], where no trim can exist.
    pub fn make_valid(trim: Option<Trim>, scan_w: u32, scan_h: u32) -> Option<Trim> {
        let trim = trim?;
        if scan_w < MIN_TRIM_SIDE || scan_h < MIN_TRIM_SIDE {
            return None;
        }
        let (x0, x1) = fit_side(trim.x0, trim.x1, scan_w);
        let (y0, y1) = fit_side(trim.y0, trim.y1, scan_h);
        Some(Trim { x0, y0, x1, y1 })
    }
}

/// One side of a trim: `from..to` made to lie inside `0..len`, the right
/// way round and at least [`MIN_TRIM_SIDE`] long. `len` is at least that.
fn fit_side(from: u32, to: u32, len: u32) -> (u32, u32) {
    let (low, high) = (from.min(to).min(len), from.max(to).min(len));
    let low = low.min(len - MIN_TRIM_SIDE);
    (low, high.max(low + MIN_TRIM_SIDE))
}

impl Geometry {
    fn turns(&self) -> u8 {
        self.quarter_turns % 4
    }

    /// One quarter turn further clockwise.
    pub fn rotate_cw(&self) -> Self {
        Self {
            quarter_turns: (self.turns() + 1) % 4,
            trim: self.trim,
        }
    }

    /// One quarter turn further anticlockwise.
    pub fn rotate_ccw(&self) -> Self {
        Self {
            quarter_turns: (self.turns() + 3) % 4,
            trim: self.trim,
        }
    }

    /// Size of the turned image for a source of `src_w` × `src_h`. This is
    /// the untrimmed case: it takes no notice of [`Geometry::trim`]. Use
    /// [`Geometry::placed`] to draw anything.
    pub fn output_size(&self, src_w: u32, src_h: u32) -> (u32, u32) {
        if self.turns() % 2 == 1 {
            (src_h, src_w)
        } else {
            (src_w, src_h)
        }
    }

    /// Output pixel that source pixel (x, y) lands at: the inverse of
    /// [`Geometry::source_of`]. The untrimmed case, like it.
    pub fn output_of(&self, x: u32, y: u32, src_w: u32, src_h: u32) -> (u32, u32) {
        let last_col = src_w.saturating_sub(1);
        let last_row = src_h.saturating_sub(1);
        match self.turns() {
            0 => (x, y),
            1 => (last_row.saturating_sub(y), x),
            2 => (last_col.saturating_sub(x), last_row.saturating_sub(y)),
            _ => (y, last_col.saturating_sub(x)),
        }
    }

    /// Source pixel that lands at output (x, y). The untrimmed case: it
    /// takes no notice of [`Geometry::trim`]. Use [`Geometry::placed`] to
    /// draw anything.
    ///
    /// `(x, y)` must lie inside [`Geometry::output_size`]; outside it the
    /// answer is meaningless, but the call does not panic.
    pub fn source_of(&self, x: u32, y: u32, src_w: u32, src_h: u32) -> (u32, u32) {
        let last_col = src_w.saturating_sub(1);
        let last_row = src_h.saturating_sub(1);
        match self.turns() {
            0 => (x, y),
            1 => (y, last_row.saturating_sub(x)),
            2 => (last_col.saturating_sub(x), last_row.saturating_sub(y)),
            _ => (last_col.saturating_sub(y), x),
        }
    }

    /// The geometry as it lies at one pyramid level: the trim mapped to the
    /// level, then the turn. Everything that draws, samples, counts or
    /// exports goes through this.
    ///
    /// `level0` is the scan's size; `level` is the level's number and
    /// `size` its size (level `n` is `ceil(w / 2ⁿ) × ceil(h / 2ⁿ)`).
    ///
    /// With no trim the whole level is kept, exactly as the untrimmed
    /// functions work on a source of `size`. A trim past the scan is cut to
    /// it, and one with nothing left (wholly outside, empty, or the wrong
    /// way round) counts as no trim; this never panics.
    ///
    /// **Rounding at a reduced level is inward**: the first kept pixel is
    /// `ceil(x0 / 2ⁿ)` and the end is `floor(x1 / 2ⁿ)` (the same for y), so
    /// a reduced level never holds a pixel that averages border with
    /// picture. Where that leaves no pixel on an axis (a small trim at a
    /// deep level), that axis keeps the one pixel holding the middle of
    /// the trim, which may reach past the trim a little (see
    /// [`Placed::origin_offset`]). The result is cut to `size`.
    pub fn placed(&self, level0: (u32, u32), level: u8, size: (u32, u32)) -> Placed {
        let trim = self.trim.and_then(|trim| {
            let (x0, x1, dx) = place_side(trim.x0, trim.x1, level0.0, level, size.0)?;
            let (y0, y1, dy) = place_side(trim.y0, trim.y1, level0.1, level, size.1)?;
            Some(((x0, y0, x1, y1), (dx, dy)))
        });
        let (trim, origin_offset) = trim.unwrap_or(((0, 0, size.0, size.1), (0, 0)));
        Placed {
            trim,
            turns: self.turns(),
            origin_offset,
        }
    }
}

/// One side of a trim at a level: `(first, end, offset)` in the level's
/// pixels, `offset` being `first × 2ⁿ − from` in level 0 pixels. `None` if
/// the trim has nothing on this side (once cut to the scan, `scan_len`
/// long) or the level has no pixels.
fn place_side(from: u32, to: u32, scan_len: u32, level: u8, size: u32) -> Option<(u32, u32, i64)> {
    let to = to.min(scan_len);
    if from >= to || size == 0 {
        return None;
    }
    // A level this deep is a single pixel, whatever the trim.
    let step = 1u64 << level.min(40);
    let (from, to, size) = (u64::from(from), u64::from(to), u64::from(size));
    let (mut first, mut end) = (from.div_ceil(step).min(size), (to / step).min(size));
    if first >= end {
        // Inward leaves none: keep the pixel with the trim's middle in it.
        first = ((from + to) / 2 / step).min(size - 1);
        end = first + 1;
    }
    let offset = (first * step) as i64 - from as i64;
    // Both are at most `size`, which is a `u32`.
    Some((first as u32, end as u32, offset))
}

/// The geometry at one pyramid level (see [`Geometry::placed`]): the part
/// of the level that is kept, and the turn. Output pixels are numbered in
/// the kept part after the turn; source pixels are the level's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    /// `(x0, y0, x1, y1)`, half open, in this level's pixels.
    trim: (u32, u32, u32, u32),
    turns: u8,
    /// See [`Placed::origin_offset`].
    origin_offset: (i64, i64),
}

impl Placed {
    /// The part of the level that is kept, `(x0, y0, x1, y1)`, half open,
    /// in the level's own pixels and unturned. The whole level when there
    /// is no trim.
    pub fn kept(&self) -> (u32, u32, u32, u32) {
        self.trim
    }

    /// Width and height of the kept part.
    fn kept_size(&self) -> (u32, u32) {
        let (x0, y0, x1, y1) = self.trim;
        (x1 - x0, y1 - y0)
    }

    /// The turn alone, for the kept part's own size.
    fn turn(&self) -> Geometry {
        Geometry {
            quarter_turns: self.turns,
            trim: None,
        }
    }

    /// Whether the picture is the kept part as it lies, not turned.
    pub(crate) fn is_unturned(&self) -> bool {
        self.turns == 0
    }

    /// Size of the picture: the kept part, with width and height swapped
    /// for an odd number of quarter turns.
    pub fn output_size(&self) -> (u32, u32) {
        let (w, h) = self.kept_size();
        self.turn().output_size(w, h)
    }

    /// The level's pixel that lands at output (x, y), in the level's own
    /// pixels. `(x, y)` must lie inside [`Placed::output_size`]; outside it
    /// the answer is meaningless, but the call does not panic.
    pub fn source_of(&self, x: u32, y: u32) -> (u32, u32) {
        let (w, h) = self.kept_size();
        let (sx, sy) = self.turn().source_of(x, y, w, h);
        (
            sx.saturating_add(self.trim.0),
            sy.saturating_add(self.trim.1),
        )
    }

    /// Where the level's pixel (x, y) lands in the picture: the inverse of
    /// [`Placed::source_of`]. `None` for a pixel outside the kept part.
    pub fn output_of(&self, x: u32, y: u32) -> Option<(u32, u32)> {
        let (x0, y0, x1, y1) = self.trim;
        if x < x0 || x >= x1 || y < y0 || y >= y1 {
            return None;
        }
        let (w, h) = self.kept_size();
        Some(self.turn().output_of(x - x0, y - y0, w, h))
    }

    /// Level 0 pixels from the trim's corner to the corner of this level's
    /// first kept pixel: `x0' × 2ⁿ − x0`, and the same for y (unturned, as
    /// the trim is), in level 0 pixels. It is the shift before any turn:
    /// for drawing a turned picture (lining a level up with level 0, A17)
    /// use `view::viewer::level_origin` in the app, which works it out for
    /// each turn.
    ///
    /// Signed: it is not below 0 when the level rounds inward (the first
    /// kept pixel starts at or after the trim's corner), but where a deep
    /// level keeps one pixel that holds the trim's middle, that pixel may
    /// start before the corner. 0 with no trim.
    pub fn origin_offset(&self) -> (i64, i64) {
        self.origin_offset
    }
}
