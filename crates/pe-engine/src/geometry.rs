//! Rotation in quarter turns. Nothing is resampled: every output pixel is
//! exactly one source pixel.

use serde::{Deserialize, Serialize};

/// How the photo is turned for display and export.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Geometry {
    /// Quarter turns clockwise, 0..=3. A larger value (from a damaged file)
    /// counts as its remainder by four.
    pub quarter_turns: u8,
}

impl Geometry {
    fn turns(&self) -> u8 {
        self.quarter_turns % 4
    }

    /// One quarter turn further clockwise.
    pub fn rotate_cw(&self) -> Self {
        Self {
            quarter_turns: (self.turns() + 1) % 4,
        }
    }

    /// One quarter turn further anticlockwise.
    pub fn rotate_ccw(&self) -> Self {
        Self {
            quarter_turns: (self.turns() + 3) % 4,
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
