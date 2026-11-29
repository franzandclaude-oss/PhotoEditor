//! A loaded scan, and loading one.

use crate::source::header_of;
use crate::{
    EngineError, Fingerprint, LevelAt, Linearizer, Raster, Reduced, Reservation, SourceFile,
    SourceStamp, build_reduced, ch_of, channel_count, scan_bytes_needed,
};
use pe_color::{FromWorking, IccProfile, ToWorking, quantize_u8};
use pe_io::{IoError, PageInfo, PageRole, Samples, ScanMeta, TiffSource};
use std::fmt;
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

/// Rows read from the file at a time.
const BAND_ROWS: u32 = 256;

/// How long a load waits before asking again for a strip another reader
/// holds.
const BUSY_WAIT: Duration = Duration::from_millis(50);

/// The share of a load's progress that is reading; the rest is the pyramid.
const READ_SHARE: f32 = 0.8;

/// The largest preview `quick_preview` makes, on its longer side.
const MAX_PREVIEW_EDGE: u32 = 2048;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// How a long operation reports progress (0 to 1) and is told to stop.
#[derive(Clone, Copy)]
pub struct Progress<'a> {
    pub report: &'a (dyn Fn(f32) + Sync),
    pub cancel: &'a AtomicBool,
}

impl fmt::Debug for Progress<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Progress")
            .field("cancel", &self.cancel)
            .finish_non_exhaustive()
    }
}

/// A loaded scan. Cloning is cheap: the pixel buffers are shared, never
/// copied.
#[derive(Debug, Clone)]
pub struct Scan {
    /// Unique per load in this process; kept by `with_reduced` and
    /// `level0_only`, which have the same pixels.
    pub id: u64,
    pub path: PathBuf,
    pub level0: Arc<Raster>,
    pub reduced: Arc<Reduced>,
    /// The infrared page, at full resolution only.
    pub ir: Option<Arc<Raster>>,
    pub meta: Arc<ScanMeta>,
    pub fingerprint: Fingerprint,
    /// What the file looked like when it was opened.
    pub source: SourceStamp,
}

impl Scan {
    /// Level 0 and the reduced levels.
    pub fn level_count(&self) -> u8 {
        // An image side is at most 2³² px, so there are at most 24 levels.
        1 + self.reduced.levels.len() as u8
    }

    /// Level 0 is the scan itself.
    ///
    /// # Panics
    /// If `level` is not below `level_count()`.
    pub fn level(&self, level: u8) -> &Raster {
        match level {
            0 => &self.level0,
            n => &self.reduced.levels[usize::from(n) - 1],
        }
    }

    /// The level to draw from at this zoom: see [`level_for`].
    pub fn level_for_zoom(&self, screen_px_per_image_px: f32) -> u8 {
        level_for(screen_px_per_image_px, self.level_count())
    }

    /// The last level: at most 512 px on its longer side, unless the scan
    /// itself is smaller.
    pub fn smallest_level(&self) -> Arc<Raster> {
        Arc::clone(self.reduced.levels.last().unwrap_or(&self.level0))
    }

    /// Which level [`Scan::smallest_level`] is, for placing a trim on it.
    pub fn smallest_level_at(&self) -> LevelAt {
        LevelAt {
            number: self.reduced.levels.len() as u8,
            scan_size: (self.level0.width, self.level0.height),
        }
    }

    /// The same level 0 and metadata with no reduced levels and no infrared
    /// page: all an export needs.
    pub fn level0_only(&self) -> Scan {
        Scan {
            reduced: Arc::new(Reduced {
                levels: Vec::new(),
                built_for: self.reduced.built_for,
            }),
            ir: None,
            ..self.clone()
        }
    }

    /// The same level 0 and infrared page with different reduced levels.
    pub fn with_reduced(&self, reduced: Reduced) -> Scan {
        Scan {
            reduced: Arc::new(reduced),
            ..self.clone()
        }
    }
}

/// Places where a test can step into a load. Not for use by the app.
#[doc(hidden)]
#[derive(Clone, Copy, Default)]
pub struct LoadHooks<'a> {
    /// Called after each band of rows has been read, with the number of
    /// rows of that page read so far.
    pub after_band: Option<&'a (dyn Fn(u32) + Sync)>,
    /// Called each time a band has to wait for the strip gate.
    pub on_busy: Option<&'a (dyn Fn() + Sync)>,
    /// Called when the pixels are in and the reader has been dropped, before
    /// the reduced levels are built.
    pub before_reduce: Option<&'a (dyn Fn() + Sync)>,
}

impl fmt::Debug for LoadHooks<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoadHooks").finish_non_exhaustive()
    }
}

/// Loads a scan through `src`, the one handle the open sequence uses.
///
/// `opened` is the stamp taken from `src` before anything was read from it.
/// `grant` must hold at least `scan_bytes_needed`: the whole load is granted
/// once, before the first buffer is allocated, and every buffer is carved
/// from it. After the last row the stamp is taken again; `SourceChanged` if
/// the file's length or modified time are no longer those of `opened`.
///
/// A band of rows that needs a large LZW strip while another reader holds
/// the strip gate waits for it, looking at `cancel` every 50 ms.
pub fn load_scan(
    src: &mut SourceFile,
    opened: SourceStamp,
    lin: &Linearizer,
    built_for: u64,
    grant: Reservation,
    p: &Progress,
) -> Result<Scan, EngineError> {
    load_scan_hooked(src, opened, lin, built_for, grant, p, &LoadHooks::default())
}

/// `load_scan` with test hooks.
#[doc(hidden)]
pub fn load_scan_hooked(
    src: &mut SourceFile,
    opened: SourceStamp,
    lin: &Linearizer,
    built_for: u64,
    mut grant: Reservation,
    p: &Progress,
    hooks: &LoadHooks,
) -> Result<Scan, EngineError> {
    if p.cancel.load(Ordering::SeqCst) {
        return Err(EngineError::Cancelled);
    }
    let mut tiff = src.tiff()?;
    let header = header_of(&tiff);

    // All or nothing: a grant that is too small is refused here, before any
    // buffer exists and before any pixel is read.
    let needed = scan_bytes_needed(&header).ok_or_else(EngineError::beyond_counting)?;
    if grant.bytes() < needed {
        // A file rewritten since it was opened can need more than was
        // granted for it: then that is what to say (IH-12).
        if !src.stamp()?.is_same_file(&opened) {
            return Err(EngineError::SourceChanged);
        }
        return Err(EngineError::too_large(needed));
    }
    let image = &header.image;
    let mut level0 = Raster::alloc(
        image.width,
        image.height,
        channel_count(image.channels),
        image.depth,
        &mut grant,
    )?;
    let mut ir = match &header.ir {
        Some(page) => Some(Raster::alloc(
            page.width,
            page.height,
            channel_count(page.channels),
            page.depth,
            &mut grant,
        )?),
        None => None,
    };

    let image_samples = level0.samples.len() as f32;
    let all_samples =
        (image_samples + ir.as_ref().map_or(0.0, |r| r.samples.len() as f32)).max(1.0);
    let report_image = |part: f32| (p.report)(READ_SHARE * part * image_samples / all_samples);
    read_page(
        &mut tiff,
        image,
        &mut level0,
        p.cancel,
        hooks,
        &report_image,
    )?;
    if let (Some(page), Some(raster)) = (&header.ir, &mut ir) {
        let report_ir = |part: f32| {
            let samples = image_samples + part * (all_samples - image_samples);
            (p.report)(READ_SHARE * samples / all_samples);
        };
        read_page(&mut tiff, page, raster, p.cancel, hooks, &report_ir)?;
    }
    // The reader goes, and with it any large decoded strip and its permit,
    // before the reduced levels are built.
    drop(tiff);

    let fingerprint = src.fingerprint(image.width, image.height)?;
    // Everything has been read. Was it one file, unchanged, all the way?
    if !src.stamp()?.is_same_file(&opened) {
        return Err(EngineError::SourceChanged);
    }

    if let Some(before_reduce) = hooks.before_reduce {
        before_reduce();
    }
    let report_reduce = |part: f32| (p.report)((READ_SHARE + (1.0 - READ_SHARE) * part).min(1.0));
    let reduce_progress = Progress {
        report: &report_reduce,
        cancel: p.cancel,
    };
    let reduced = build_reduced(&level0, lin, built_for, grant, &reduce_progress)?;
    (p.report)(1.0);

    Ok(Scan {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        path: src.path().to_path_buf(),
        level0: Arc::new(level0),
        reduced: Arc::new(reduced),
        ir: ir.map(Arc::new),
        meta: Arc::new(header.meta),
        fingerprint,
        source: opened,
    })
}

/// Reads every row of `page` straight into `raster`, in bands.
fn read_page<R: Read + Seek>(
    tiff: &mut TiffSource<R>,
    page: &PageInfo,
    raster: &mut Raster,
    cancel: &AtomicBool,
    hooks: &LoadHooks,
    report: &dyn Fn(f32),
) -> Result<(), EngineError> {
    let row_samples = raster.width as usize * usize::from(raster.channels);
    let height = raster.height;
    let mut y0 = 0u32;
    while y0 < height {
        if cancel.load(Ordering::SeqCst) {
            return Err(EngineError::Cancelled);
        }
        let rows = BAND_ROWS.min(height - y0);
        let range = y0 as usize * row_samples..(y0 + rows) as usize * row_samples;
        loop {
            let read = match &mut raster.samples {
                Samples::U8(v) => {
                    tiff.read_rows_into_u8(page.index, y0, rows, &mut v[range.clone()])
                }
                Samples::U16(v) => {
                    tiff.read_rows_into_u16(page.index, y0, rows, &mut v[range.clone()])
                }
            };
            match read {
                Ok(()) => break,
                // Not an error: another reader holds the one large decoded
                // strip. Wait for it, unless told to stop.
                Err(IoError::Busy) => {
                    if let Some(on_busy) = hooks.on_busy {
                        on_busy();
                    }
                    thread::sleep(BUSY_WAIT);
                    if cancel.load(Ordering::SeqCst) {
                        return Err(EngineError::Cancelled);
                    }
                }
                Err(other) => return Err(other.into()),
            }
        }
        y0 += rows;
        report(y0 as f32 / height as f32);
        if let Some(after_band) = hooks.after_band {
            after_band(y0);
        }
    }
    Ok(())
}

/// The image page and metadata of the file at `path`. Header only: for the
/// thumbnail strip.
pub fn peek_meta(path: &Path) -> Result<(PageInfo, ScanMeta), EngineError> {
    let tiff = TiffSource::open(BufReader::new(File::open(path)?))?;
    Ok((tiff.image_page().clone(), tiff.meta().clone()))
}

/// A small sRGB RGBA preview (width, height, pixels) without loading the
/// image: the thumbnail page if the file has one that can be read, else the
/// image page read with row and column subsampling. Neither side is longer
/// than `max_edge` (itself held to 1..=2048).
///
/// `input` is the scan's input profile; if it is not of the page's kind
/// (grey or RGB) a standard one stands in. A file whose rows need the strip
/// gate while another reader holds it gives `IoError::Busy`: try again later.
pub fn quick_preview(
    path: &Path,
    input: &IccProfile,
    max_edge: u32,
) -> Result<(u32, u32, Vec<u8>), EngineError> {
    quick_preview_from(File::open(path)?, input, max_edge)
}

/// [`quick_preview`] on any reader. Only there so a test can count the bytes
/// a preview reads; the app goes through `quick_preview`.
#[doc(hidden)]
pub fn quick_preview_from<R: Read + Seek>(
    reader: R,
    input: &IccProfile,
    max_edge: u32,
) -> Result<(u32, u32, Vec<u8>), EngineError> {
    let mut tiff = TiffSource::open(BufReader::new(reader))?;
    let page = tiff
        .pages()
        .iter()
        .find(|page| page.role == PageRole::Thumbnail && tiff.page_is_readable(page.index))
        .unwrap_or_else(|| tiff.image_page())
        .clone();

    let max_edge = max_edge.clamp(1, MAX_PREVIEW_EDGE);
    let step = page.width.max(page.height).div_ceil(max_edge).max(1);
    let (width, height) = (page.width.div_ceil(step), page.height.div_ceil(step));
    let channels = usize::from(channel_count(page.channels));
    let ch = ch_of(page.channels);

    let gray = page.channels == pe_io::Channels::Gray;
    let stand_in;
    let profile = if input.is_gray() == gray {
        input
    } else {
        stand_in = if gray {
            IccProfile::gray_gamma22()
        } else {
            IccProfile::srgb()
        };
        &stand_in
    };
    let to_working = ToWorking::new(profile, ch)?;
    let to_srgb = FromWorking::new(&IccProfile::srgb(), ch, pe_color::Ch::Rgb)?;

    // At most 2048 × 2048 × 4 bytes.
    let out_len = width as usize * height as usize * 4;
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(out_len)
        .map_err(|_| EngineError::too_large(out_len as u64))?;

    let w = width as usize;
    let mut working = vec![0.0f32; w * channels];
    let mut srgb = vec![0.0f32; w * 3];
    let mut rgb = vec![0u8; w * 3];
    for oy in 0..height {
        let picked = |x: usize| x * step as usize * channels;
        match tiff.read_rows(page.index, oy * step, 1)? {
            Samples::U8(row) => {
                let some: Vec<u8> = (0..w)
                    .flat_map(|x| row[picked(x)..][..channels].iter().copied())
                    .collect();
                to_working.apply_u8(&some, &mut working);
            }
            Samples::U16(row) => {
                let some: Vec<u16> = (0..w)
                    .flat_map(|x| row[picked(x)..][..channels].iter().copied())
                    .collect();
                to_working.apply_u16(&some, &mut working);
            }
        }
        to_srgb.apply(&working, &mut srgb);
        quantize_u8(&srgb, &mut rgb, 0, oy, 3);
        for &[r, g, b] in rgb.as_chunks::<3>().0 {
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    Ok((width, height, rgba))
}

/// The level to draw from at `zoom` (screen pixels per image pixel) when a
/// scan has `level_count` levels: the largest `L` with `2^L ≤ 1/zoom`,
/// capped to the last level; 0 at 100% and above.
pub fn level_for(zoom: f32, level_count: u8) -> u8 {
    let last = level_count.saturating_sub(1);
    let mut level = 0u8;
    while level < last && zoom * 2f32.powi(i32::from(level) + 1) <= 1.0 {
        level += 1;
    }
    level
}
