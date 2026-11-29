//! The histogram of the final image (Task 10), and the rule for when a
//! pixel is clipped, which the clipping overlay (Task 12) shares.
//!
//! The histogram counts every pixel of one level of the pyramid (the one a
//! fit view of the window uses, call C10) after the tone, through the same
//! tone stage as the screen and exports. It goes tile by tile, from the
//! cached working tiles: no float buffer larger than a tile exists.

use crate::cache::{TILE, TileId};
use crate::tone::colour::luminance_f32;
use crate::tone::encode::encode;
use crate::{BwMix, Curves, EditDoc, EngineError, Levels, Renderer, Saturation, Toning};
use std::sync::OnceLock;

/// How far inside 0 and 1 a working value still counts as clipped: half a
/// 16-bit step (A12). Without it, a pixel at exactly 0 or 1 would flicker
/// in and out of the count with the f32 rounding of the colour transforms.
///
/// Shared: the histogram's clipped counts and the clipping overlay (Task
/// 12) both use this margin, through [`clipped`].
pub const CLIP_MARGIN: f32 = 0.5 / 65535.0;

/// Whether one pixel is clipped, and at which end. A pixel can be both:
/// one channel at 0 and another at 1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clipped {
    /// Some channel is at or below 0 + [`CLIP_MARGIN`].
    pub shadows: bool,
    /// Some channel is at or above 1 − [`CLIP_MARGIN`].
    pub highlights: bool,
}

/// Whether a pixel is clipped: the one rule, shared by the histogram and
/// the clipping overlay (Task 12), so the two always agree.
///
/// `px` is one pixel of linear working values after the tone (one channel
/// or three): what Levels and Curves see, not the output profile's
/// colours. A colour that would clip only when written to sRGB is not
/// clipped here (call C9). A value that isn't a number is not clipped.
pub fn clipped(px: &[f32]) -> Clipped {
    Clipped {
        shadows: px.iter().any(|&v| v <= CLIP_MARGIN),
        highlights: px.iter().any(|&v| v >= 1.0 - CLIP_MARGIN),
    }
}

/// The histogram of the final image: what Levels and Curves see after the
/// tone, counted over every pixel of one level of the pyramid.
///
/// One-channel output (a grey scan, or a colour scan made black and white,
/// untoned) gives the same counts in all four sets of bins; toned, the
/// three channels differ (A14).
#[derive(Clone, Debug, PartialEq)]
pub struct Histogram {
    /// 256 bins over perceptual 0..=1 of the final image (call C10).
    pub red: [u32; 256],
    pub green: [u32; 256],
    pub blue: [u32; 256],
    /// The luminance (A6, from the linear values), binned the same way.
    pub luma: [u32; 256],
    pub pixels: u64,
    /// Pixels with any channel at or below 0, or at or above 1, with a
    /// margin of half a 16-bit step (A12). See [`clipped`].
    pub clipped_shadows: u64,
    pub clipped_highlights: u64,
}

impl Histogram {
    /// No pixels counted.
    pub fn empty() -> Self {
        Histogram {
            red: [0; 256],
            green: [0; 256],
            blue: [0; 256],
            luma: [0; 256],
            pixels: 0,
            clipped_shadows: 0,
            clipped_highlights: 0,
        }
    }

    /// [`Histogram::count`] of the part of a tile that is kept: `values` is
    /// the whole tile, `channels` values a pixel, row after row.
    fn count_kept(&mut self, values: &[f32], channels: usize, kept: &Kept) {
        let row_len = kept.tile_w as usize * channels;
        if kept.cols.len() == kept.tile_w as usize {
            // Whole rows are one run.
            let (first, end) = (kept.rows.start as usize, kept.rows.end as usize);
            self.count(&values[first * row_len..end * row_len], channels);
            return;
        }
        for row in kept.rows.clone() {
            let from = row as usize * row_len + kept.cols.start as usize * channels;
            let to = row as usize * row_len + kept.cols.end as usize * channels;
            self.count(&values[from..to], channels);
        }
    }

    /// Counts `pixels`, of `channels` linear values each (1 or 3).
    fn count(&mut self, pixels: &[f32], channels: usize) {
        let edges = bin_edges();
        let mut n = 0u64;
        for px in pixels.chunks_exact(channels) {
            let (r, g, b, y) = match *px {
                [v] => {
                    let bin = bin_in(edges, v);
                    (bin, bin, bin, bin)
                }
                [r, g, b] => (
                    bin_in(edges, r),
                    bin_in(edges, g),
                    bin_in(edges, b),
                    bin_in(edges, luminance_f32([r, g, b])),
                ),
                _ => continue,
            };
            self.red[r] += 1;
            self.green[g] += 1;
            self.blue[b] += 1;
            self.luma[y] += 1;
            let clip = clipped(px);
            self.clipped_shadows += u64::from(clip.shadows);
            self.clipped_highlights += u64::from(clip.highlights);
            n += 1;
        }
        self.pixels += n;
    }
}

/// The part of one tile that the trim keeps, in the tile's own numbering.
struct Kept {
    tile_w: u32,
    cols: std::ops::Range<u32>,
    rows: std::ops::Range<u32>,
}

/// The bin of a linear working value, the plain way: the perceptual
/// encoding, kept to 0..=1, times 255, rounded. A value that isn't a
/// number goes in bin 0.
#[doc(hidden)]
pub fn plain_bin(linear: f32) -> usize {
    (encode(linear).clamp(0.0, 1.0) * 255.0).round() as usize
}

/// The bin of a linear working value: exactly [`plain_bin`]'s, for every
/// f32, found among 255 edges in linear terms instead of by an f64 power
/// per value.
#[doc(hidden)]
pub fn bin_of(linear: f32) -> usize {
    bin_in(bin_edges(), linear)
}

fn bin_in(edges: &[f32; 255], linear: f32) -> usize {
    // How many edges are at or below the value; none for a value that
    // isn't a number, as `plain_bin` gives it bin 0.
    edges.partition_point(|&edge| edge <= linear)
}

/// Edge `b − 1` is the smallest f32 whose plain bin is `b` or more, for
/// `b` in 1..=255. [`plain_bin`] never goes down as its value goes up,
/// so a value's bin is the number of edges at or below it, exactly.
fn bin_edges() -> &'static [f32; 255] {
    static EDGES: OnceLock<[f32; 255]> = OnceLock::new();
    EDGES.get_or_init(|| {
        let mut edges = [0.0f32; 255];
        // Non-negative f32s are in the same order as their bits.
        let one = 1.0f32.to_bits();
        for (edge, bin) in edges.iter_mut().zip(1usize..) {
            // `lo` is below the edge, `hi` at or above it.
            let (mut lo, mut hi) = (0u32, one);
            while hi - lo > 1 {
                let mid = lo + (hi - lo) / 2;
                match plain_bin(f32::from_bits(mid)) >= bin {
                    true => hi = mid,
                    false => lo = mid,
                }
            }
            *edge = f32::from_bits(hi);
        }
        edges
    })
}

/// The two histograms the window shows, made in one pass over the tiles.
#[derive(Clone, Debug, PartialEq)]
pub struct Histograms {
    /// The final picture, after the whole tone ([`Renderer::histogram`]):
    /// the histogram at the top of the panel.
    pub picture: Histogram,
    /// The picture going into Levels: after balance, the only step before
    /// it, and before Levels, Curves and everything after them. The Levels
    /// panel draws this one under its handles, as Photoshop does, so the
    /// graph stays put while the handles move (Ste, 17 November). Always
    /// the scan's own channels (three for colour, even when black-and-white
    /// comes later). Binned as the picture is: balance alone gives the
    /// same counts in both.
    pub levels_input: Histogram,
    /// The picture going into Curves: after balance and Levels, before
    /// Curves, saturation, black-and-white and toning. The Curves panel
    /// draws this one behind the curve, as Photoshop does, so the graph
    /// stays put while the points move (Task 13). For each of red, green
    /// and blue it is that channel's values after its own Levels and the
    /// master Levels, before any curve; the master's bins are the
    /// luminance of that same picture (not of what the colour curves make
    /// of it), exactly as the Levels graph's master bins are the luminance
    /// of its picture. Always the scan's own channels. Where Levels is off
    /// or does nothing, it is `levels_input`.
    pub curves_input: Histogram,
}

impl Renderer {
    /// The histogram of `doc` at `level`: every pixel of the level, once,
    /// after the tone (the same stage as the screen and exports), counted
    /// tile by tile from the cached working tiles. The turn doesn't change
    /// the counts, so the tiles are taken as the scan lies.
    ///
    /// On one thread: the caller decides where it runs. Fails if the level
    /// doesn't exist or any of its working tiles can't be made; nothing is
    /// counted then.
    pub fn histogram(&self, doc: &EditDoc, level: u8) -> Result<Histogram, EngineError> {
        self.count_histograms(doc, level, false)
            .map(|made| made.picture)
    }

    /// [`Renderer::histogram`] and the histogram of what goes into Levels,
    /// in one pass over the same tiles. Fails as `histogram` does.
    pub fn histograms(&self, doc: &EditDoc, level: u8) -> Result<Histograms, EngineError> {
        self.count_histograms(doc, level, true)
    }

    fn count_histograms(
        &self,
        doc: &EditDoc,
        level: u8,
        with_levels_input: bool,
    ) -> Result<Histograms, EngineError> {
        let raster = self.level(level)?;
        let (width, height) = (raster.width, raster.height);
        // Only the kept part of the level is counted.
        let (kx0, ky0, kx1, ky1) = self.placed(doc, level)?.kept();
        let develop = self.develop(doc);
        let ch = usize::from(self.channels());
        let out_ch = usize::from(develop.out_channels());
        let gains = doc.tone.gains_before_levels(self.channels());
        let balanced_needed = with_levels_input && gains != [1.0; 3];
        // Where Levels does something and something comes after it, the
        // picture going into Curves is taken from the same pass as the
        // picture (`apply_with_curves_input`); otherwise it is Levels'
        // input, or the picture itself, and costs a copy of the counts.
        let levels_active = doc.tone.levels.on && doc.tone.levels != Levels::default();
        let mut upto_tone = doc.tone.clone();
        upto_tone.curves = Curves::default();
        upto_tone.saturation = Saturation::default();
        upto_tone.bw = BwMix::default();
        upto_tone.toning = Toning::default();
        let nothing_after = upto_tone == doc.tone;
        let from_pass = with_levels_input && levels_active && !nothing_after;
        let mut picture = Histogram::empty();
        let mut levels_input = Histogram::empty();
        let mut curves_input = Histogram::empty();
        // One tile's converted, toned and balanced values, used again for
        // each tile.
        let mut converted = Vec::new();
        let mut toned = Vec::new();
        let mut balanced = Vec::new();
        let mut levelled = Vec::new();
        for ty in ky0 / TILE..ky1.div_ceil(TILE).min(height.div_ceil(TILE)) {
            for tx in kx0 / TILE..kx1.div_ceil(TILE).min(width.div_ceil(TILE)) {
                let cached = self.working_tile(doc, TileId { level, tx, ty })?;
                // The part of this tile that is kept: columns and rows in
                // the tile's own numbering.
                let tile_w = TILE.min(width - tx * TILE);
                let tile_h = TILE.min(height - ty * TILE);
                let cols = kx0.saturating_sub(tx * TILE)..(kx1 - tx * TILE).min(tile_w);
                let rows = ky0.saturating_sub(ty * TILE)..(ky1 - ty * TILE).min(tile_h);
                let kept = Kept { tile_w, cols, rows };
                // The conversion first (a raw negative's scanner values
                // become the positive; any other scan's tile is as it is),
                // then exactly what stage 2 did, on the converted values.
                let tile: &[f32] = if !develop.is_converting() {
                    &cached
                } else {
                    converted.resize(cached.len(), 0.0);
                    develop.convert(&cached, &mut converted);
                    &converted
                };
                let pixels: &[f32] = if develop.has_tone() {
                    toned.resize(tile.len() / ch * out_ch, 0.0);
                    match from_pass {
                        true => {
                            levelled.resize(tile.len(), 0.0);
                            develop.apply_converted_with_curves_input(
                                tile,
                                &mut toned,
                                &mut levelled,
                            );
                        }
                        false => develop.apply_converted(tile, &mut toned),
                    }
                    &toned
                } else {
                    tile
                };
                picture.count_kept(pixels, out_ch, &kept);
                if with_levels_input {
                    // The same product, in f32, as the stage's balance step.
                    let before_levels: &[f32] = if balanced_needed {
                        balanced.clear();
                        balanced.extend(
                            tile.iter()
                                .zip(gains.iter().cycle())
                                .map(|(&v, &gain)| v * gain),
                        );
                        &balanced
                    } else {
                        tile
                    };
                    levels_input.count_kept(before_levels, ch, &kept);
                    if from_pass {
                        curves_input.count_kept(&levelled, ch, &kept);
                    }
                }
            }
        }
        if with_levels_input && !from_pass {
            curves_input = match (levels_active, nothing_after) {
                (true, true) => picture.clone(),
                _ => levels_input.clone(),
            };
        }
        Ok(Histograms {
            picture,
            levels_input,
            curves_input,
        })
    }
}
