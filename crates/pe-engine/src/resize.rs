//! Resizing for export (plan, Task 11): separable Lanczos-3 in linear
//! light, streaming. Source rows go in in order; finished rows come out in
//! order, and only the few rows the filter needs at once are held.
//!
//! Values are never clamped: the filter's slight ringing beside a hard edge
//! is kept, as the working space keeps values out of range (M3).

use crate::EngineError;
use std::collections::VecDeque;
use std::f64::consts::PI;

/// The filter reaches this many source pixels each way at 1:1.
const LOBES: f64 = 3.0;

fn lanczos3(x: f64) -> f64 {
    if x == 0.0 {
        return 1.0;
    }
    if x.abs() >= LOBES {
        return 0.0;
    }
    let px = PI * x;
    LOBES * px.sin() * (px / LOBES).sin() / (px * px)
}

/// For one output position: the first source index it reads, and the
/// weight of each source from there on, adding up to 1.
#[derive(Clone, Debug)]
struct Taps {
    first: usize,
    weights: Vec<f32>,
}

/// The taps of every output position along one side.
fn taps(src: u32, dst: u32) -> Vec<Taps> {
    let scale = f64::from(dst) / f64::from(src);
    // Shrinking widens the filter so every source pixel counts.
    let stretch = (1.0 / scale).max(1.0);
    let support = LOBES * stretch;
    let last = i64::from(src) - 1;
    (0..dst)
        .map(|o| {
            let centre = (f64::from(o) + 0.5) / scale - 0.5;
            let lo = ((centre - support).floor() as i64 + 1).clamp(0, last);
            let hi = ((centre + support).ceil() as i64 - 1).clamp(lo, last);
            let mut weights: Vec<f64> = (lo..=hi)
                .map(|i| lanczos3((i as f64 - centre) / stretch))
                .collect();
            let sum: f64 = weights.iter().sum();
            if sum.abs() > 1e-12 {
                for w in &mut weights {
                    *w /= sum;
                }
            } else {
                // Cannot happen with these supports; a nearest pick if it did.
                weights = vec![0.0; weights.len()];
                let nearest = (centre.round() as i64).clamp(lo, hi) - lo;
                weights[nearest as usize] = 1.0;
            }
            Taps {
                first: lo as usize,
                weights: weights.into_iter().map(|w| w as f32).collect(),
            }
        })
        .collect()
}

/// See the module's description.
pub struct Resizer {
    src_w: usize,
    channels: usize,
    dst_w: usize,
    across: Vec<Taps>,
    down: Vec<Taps>,
    /// Same size both ways: rows pass straight through.
    copy: bool,
    /// Source rows pushed so far.
    pushed: usize,
    /// Output rows handed out so far.
    emitted: usize,
    /// Source rows resized across, from `window_first` on.
    window: VecDeque<Vec<f32>>,
    window_first: usize,
    out: Vec<f32>,
}

impl Resizer {
    /// `BadExportSize` if any side is 0.
    pub fn new(
        src_w: u32,
        src_h: u32,
        dst_w: u32,
        dst_h: u32,
        channels: u8,
    ) -> Result<Self, EngineError> {
        if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 || channels == 0 {
            return Err(EngineError::BadExportSize(
                "a side of the picture would be 0 pixels".into(),
            ));
        }
        let copy = (src_w, src_h) == (dst_w, dst_h);
        let (across, down) = if copy {
            (Vec::new(), Vec::new())
        } else {
            (taps(src_w, dst_w), taps(src_h, dst_h))
        };
        let channels = usize::from(channels);
        let mut out = Vec::new();
        out.try_reserve_exact(dst_w as usize * channels)
            .map_err(|_| EngineError::too_large(u64::from(dst_w) * channels as u64 * 4))?;
        out.resize(dst_w as usize * channels, 0.0);
        Ok(Resizer {
            src_w: src_w as usize,
            channels,
            dst_w: dst_w as usize,
            across,
            down,
            copy,
            pushed: 0,
            emitted: 0,
            window: VecDeque::new(),
            window_first: 0,
            out,
        })
    }

    /// Takes the next source row; hands out every output row it completes.
    pub fn push_row(&mut self, row: &[f32], emit: &mut dyn FnMut(&[f32])) {
        debug_assert_eq!(row.len(), self.src_w * self.channels);
        self.pushed += 1;
        if self.copy {
            self.emitted += 1;
            emit(row);
            return;
        }
        let resized = self.across_row(row);
        self.window.push_back(resized);
        self.emit_ready(emit);
    }

    /// Hands out any output rows not yet given (none, once every source
    /// row is in: each is handed out as soon as its last source row is).
    pub fn finish(&mut self, emit: &mut dyn FnMut(&[f32])) {
        if !self.copy {
            self.emit_ready(emit);
        }
    }

    fn across_row(&self, row: &[f32]) -> Vec<f32> {
        let ch = self.channels;
        let mut out = vec![0.0f32; self.dst_w * ch];
        for (x, taps) in self.across.iter().enumerate() {
            let px = &mut out[x * ch..(x + 1) * ch];
            for (k, w) in taps.weights.iter().enumerate() {
                let at = (taps.first + k) * ch;
                for (o, s) in px.iter_mut().zip(&row[at..at + ch]) {
                    *o += w * s;
                }
            }
        }
        out
    }

    /// Every output row whose source rows are all in.
    fn emit_ready(&mut self, emit: &mut dyn FnMut(&[f32])) {
        while let Some(taps) = self.down.get(self.emitted) {
            let last_needed = taps.first + taps.weights.len();
            if last_needed > self.pushed {
                return;
            }
            self.out.iter_mut().for_each(|v| *v = 0.0);
            for (k, w) in taps.weights.iter().enumerate() {
                let row = &self.window[taps.first + k - self.window_first];
                for (o, s) in self.out.iter_mut().zip(row) {
                    *o += w * s;
                }
            }
            emit(&self.out);
            self.emitted += 1;
            // Rows no later output reads are let go.
            let keep_from = self
                .down
                .get(self.emitted)
                .map_or(self.pushed, |next| next.first);
            while self.window_first < keep_from && !self.window.is_empty() {
                self.window.pop_front();
                self.window_first += 1;
            }
        }
    }
}
