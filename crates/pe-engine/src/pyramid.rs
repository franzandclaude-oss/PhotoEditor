//! The reduced levels of a scan: each half the size of the one before.

use crate::linearize::Curve;
use crate::raster::raster_bytes;
use crate::scan::Progress;
use crate::{EngineError, Linearizer, Raster, Reservation, ScanHeader, channel_count};
use pe_io::{SampleDepth, Samples};
use rayon::prelude::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// A level is the last when its longer side is at most this.
const SMALLEST_SIDE: u32 = 512;

/// The reduced levels (level 1 upward) and what they were averaged with.
#[derive(Debug)]
pub struct Reduced {
    pub levels: Vec<Arc<Raster>>,
    /// `IccProfile::hash` of the input profile they were averaged with.
    pub built_for: u64,
}

/// The size of every level of an image, level 0 first. Each level is
/// `ceil(w/2) × ceil(h/2)` of the one before; the last is the first whose
/// longer side is at most 512.
pub fn level_dims(width: u32, height: u32) -> Vec<(u32, u32)> {
    let mut dims = vec![(width, height)];
    let (mut w, mut h) = (width, height);
    while w.max(h) > SMALLEST_SIDE {
        w = w.div_ceil(2);
        h = h.div_ceil(2);
        dims.push((w, h));
    }
    dims
}

/// Bytes of the reduced levels of an image this size. `None` on overflow.
pub fn reduced_bytes_needed(
    width: u32,
    height: u32,
    channels: u8,
    depth: SampleDepth,
) -> Option<u64> {
    level_dims(width, height)[1..]
        .iter()
        .try_fold(0u64, |sum, &(w, h)| {
            sum.checked_add(raster_bytes(w, h, channels, depth)?)
        })
}

/// Bytes of a whole scan: level 0, its reduced levels and the infrared page.
/// `None` on overflow.
pub fn scan_bytes_needed(header: &ScanHeader) -> Option<u64> {
    let image = &header.image;
    let channels = channel_count(image.channels);
    let level0 = raster_bytes(image.width, image.height, channels, image.depth)?;
    let reduced = reduced_bytes_needed(image.width, image.height, channels, image.depth)?;
    let ir = match &header.ir {
        Some(ir) => raster_bytes(ir.width, ir.height, channel_count(ir.channels), ir.depth)?,
        None => 0,
    };
    level0.checked_add(reduced)?.checked_add(ir)
}

/// Builds the reduced levels of `level0` with a 2×2 box filter (edge pixels
/// average what exists), averaging through `lin`.
///
/// `grant` must hold at least `reduced_bytes_needed`; every level is carved
/// from it, and what is left over goes back to the ledger. Reads no file.
/// Fails only with `Cancelled`, or `TooLarge` when the grant is too small or
/// the system refuses the memory.
pub fn build_reduced(
    level0: &Raster,
    lin: &Linearizer,
    built_for: u64,
    mut grant: Reservation,
    p: &Progress,
) -> Result<Reduced, EngineError> {
    let dims = level_dims(level0.width, level0.height);
    let needed = reduced_bytes_needed(level0.width, level0.height, level0.channels, level0.depth())
        .ok_or_else(EngineError::beyond_counting)?;
    // All or nothing: refused here, nothing has been allocated.
    if grant.bytes() < needed {
        return Err(EngineError::too_large(needed));
    }
    let total: f32 = dims[1..].iter().map(|&(w, h)| w as f32 * h as f32).sum();
    let mut done = 0.0f32;

    let mut levels: Vec<Arc<Raster>> = Vec::with_capacity(dims.len() - 1);
    for &(w, h) in &dims[1..] {
        if p.cancel.load(Ordering::SeqCst) {
            return Err(EngineError::Cancelled);
        }
        let src: &Raster = levels.last().map_or(level0, |level| level);
        let mut dst = Raster::alloc(w, h, level0.channels, level0.depth(), &mut grant)?;
        reduce(src, &mut dst, lin, p.cancel);
        if p.cancel.load(Ordering::SeqCst) {
            return Err(EngineError::Cancelled);
        }
        levels.push(Arc::new(dst));
        done += w as f32 * h as f32;
        (p.report)((done / total).min(1.0));
    }
    if levels.is_empty() {
        (p.report)(1.0);
    }
    Ok(Reduced { levels, built_for })
}

/// A sample type the box filter can average.
trait Sample: Copy + Send + Sync {
    const MAX: f32;
    fn index(self) -> usize;
    fn from_rounded(v: u32) -> Self;
    fn forward(curve: &Curve) -> &[f32];
}

impl Sample for u8 {
    const MAX: f32 = 255.0;
    fn index(self) -> usize {
        usize::from(self)
    }
    fn from_rounded(v: u32) -> Self {
        v.min(255) as u8
    }
    fn forward(curve: &Curve) -> &[f32] {
        curve.forward8()
    }
}

impl Sample for u16 {
    const MAX: f32 = 65535.0;
    fn index(self) -> usize {
        usize::from(self)
    }
    fn from_rounded(v: u32) -> Self {
        v.min(65535) as u16
    }
    fn forward(curve: &Curve) -> &[f32] {
        curve.forward16()
    }
}

/// Fills `dst` (already of the halved size) from `src`.
fn reduce(src: &Raster, dst: &mut Raster, lin: &Linearizer, cancel: &AtomicBool) {
    let (sw, sh) = (src.width as usize, src.height as usize);
    let (dw, ch) = (dst.width as usize, dst.channels as usize);
    match (&src.samples, &mut dst.samples) {
        (Samples::U8(s), Samples::U8(d)) => reduce_samples(s, sw, sh, d, dw, ch, lin, cancel),
        (Samples::U16(s), Samples::U16(d)) => reduce_samples(s, sw, sh, d, dw, ch, lin, cancel),
        // `build_reduced` makes every level at the depth of level 0.
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn reduce_samples<T: Sample>(
    src: &[T],
    sw: usize,
    sh: usize,
    dst: &mut [T],
    dw: usize,
    ch: usize,
    lin: &Linearizer,
    cancel: &AtomicBool,
) {
    let row_len = dw * ch;
    if row_len == 0 || sw == 0 {
        return;
    }
    let src_row = sw * ch;
    let tables = lin.tables();
    dst.par_chunks_mut(row_len)
        .enumerate()
        .for_each(|(y, out)| {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let top = &src[2 * y * src_row..][..src_row];
            // The last row of an odd-height image has no row below it.
            let below = (2 * y + 1 < sh).then(|| &src[(2 * y + 1) * src_row..][..src_row]);
            // Pixels with a right-hand neighbour; an odd width leaves one over.
            let pairs = sw / 2;
            match tables {
                None => {
                    for x in 0..dw {
                        let wide = x < pairs;
                        let at = 2 * x * ch;
                        for c in 0..ch {
                            let i = at + c;
                            let mut sum = top[i].index() as u32;
                            let mut n = 1u32;
                            if wide {
                                sum += top[i + ch].index() as u32;
                                n += 1;
                            }
                            if let Some(below) = below {
                                sum += below[i].index() as u32;
                                n += 1;
                                if wide {
                                    sum += below[i + ch].index() as u32;
                                    n += 1;
                                }
                            }
                            out[x * ch + c] = T::from_rounded((sum + n / 2) / n);
                        }
                    }
                }
                Some(tables) => {
                    for x in 0..dw {
                        let wide = x < pairs;
                        let at = 2 * x * ch;
                        for c in 0..ch {
                            let curve = tables.curve(c);
                            let forward = T::forward(curve);
                            let i = at + c;
                            let mut sum = forward[top[i].index()];
                            let mut n = 1.0f32;
                            if wide {
                                sum += forward[top[i + ch].index()];
                                n += 1.0;
                            }
                            if let Some(below) = below {
                                sum += forward[below[i].index()];
                                n += 1.0;
                                if wide {
                                    sum += forward[below[i + ch].index()];
                                    n += 1.0;
                                }
                            }
                            let encoded = curve.encode(sum / n) * T::MAX;
                            out[x * ch + c] = T::from_rounded((encoded + 0.5) as u32);
                        }
                    }
                    lin.count_lookups(row_len as u64);
                }
            }
        });
}
