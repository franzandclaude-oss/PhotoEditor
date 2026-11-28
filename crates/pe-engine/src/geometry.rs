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

    /// Size of the turned image for a source of `src_w` × `src_h`.
    pub fn output_size(&self, src_w: u32, src_h: u32) -> (u32, u32) {
        if self.turns() % 2 == 1 {
            (src_h, src_w)
        } else {
            (src_w, src_h)
        }
    }

    /// Output pixel that source pixel (x, y) lands at: the inverse of
    /// [`Geometry::source_of`].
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

    /// Source pixel that lands at output (x, y).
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
}
