//! The renderer: a scan and an edit document in, finished 8-bit tiles (for
//! the screen) or working-space rows (for an export) out. All on the CPU.
//!
//! Float data exists only per tile or per row band, never for a whole image.

use crate::cache::{CacheKey, TILE, TileCache, TileId};
use crate::doc::{EditDoc, InputProfileChoice, ScanType};
use crate::geometry::Geometry;
use crate::histogram::clipped;
use crate::input_profile::resolve_effective_input_profile;
use crate::tone::encode::encode_f64;
use crate::{EngineError, Raster, Scan, Tone, ToneStage, ToneTrace};
use pe_color::{Ch, FastDisplay, FromWorking, IccProfile, Refusal, ToWorking, quantize_u8};
use pe_io::{Channels, Samples};
use rayon::prelude::*;
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Rows of a display tile drawn together on one thread.
const BAND_ROWS: usize = 32;

/// Width of the border of neighbouring pixels around a display tile.
pub const GUTTER: u32 = 1;

/// How many resolved input profiles a renderer remembers.
const REMEMBERED_PROFILES: usize = 4;

/// How many built tone stages a renderer keeps: two, for before and after
/// (B2).
const REMEMBERED_STAGES: usize = 2;

/// Counters for tests.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderStats {
    /// Working tiles computed (cache misses).
    pub working_tiles_made: u64,
    /// Colour transforms built for tiles and rows.
    pub transforms_built: u64,
    /// Tone stages built.
    pub tone_stages_built: u64,
}

/// Which way a display tile's colours go to the screen (Task 9).
#[derive(Clone, Debug, PartialEq)]
pub enum ScreenPath {
    /// The fast display path: a matrix and the screen's inverse curves.
    Fast,
    /// Little CMS, because the fast path is switched off (for tests).
    SwitchedOff,
    /// Little CMS, because the screen's profile can't take the fast path.
    Refused(Refusal),
}

/// The conversion a display tile takes to the screen.
enum Screen {
    Fast(Arc<FastDisplay>),
    /// Little CMS, and why.
    Exact(Arc<FromWorking>, ScreenPath),
}

impl Screen {
    fn apply(&self, src: &[f32], dst: &mut [f32]) {
        match self {
            Screen::Fast(fast) => fast.apply(src, dst),
            Screen::Exact(exact, _) => exact.apply(src, dst),
        }
    }
}

/// What is drawn over a display tile (Task 12). Off by default: a tile drawn
/// with the default is byte for byte the tile drawn without any overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Overlay {
    /// Mark clipped pixels: highlights red, shadows blue (call C9), by the
    /// shared rule [`crate::clipped`].
    pub clipping: bool,
}

/// The colour of a clipped highlight and of a clipped shadow in the overlay
/// (call C9: Lightroom's red and blue), written to the tile as they are,
/// not through the display profile.
const CLIPPED_HIGHLIGHT: [u8; 3] = [255, 0, 0];
const CLIPPED_SHADOW: [u8; 3] = [0, 0, 255];

/// The largest radius [`Renderer::sample`] takes: a square of 65 × 65.
pub const MAX_SAMPLE_RADIUS: u32 = 32;

/// A finished tile for the screen: RGBA, 8 bits, in the display profile.
///
/// `width` × `height` is the tile's own area. `rgba` holds
/// (`width` + 2·`GUTTER`) × (`height` + 2·`GUTTER`) pixels: the tile plus a
/// one-pixel border of the real neighbouring pixels, each byte-identical to
/// the same pixel in the neighbouring tile. At the edge of the image the
/// border repeats the edge pixel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayTile {
    pub id: TileId,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The input profile a document's settings came to, so that it is worked
/// out once and not for every tile.
#[derive(Debug)]
struct Resolved {
    choice: InputProfileChoice,
    scan_type: ScanType,
    profile: IccProfile,
    /// The choice could not be used with this scan; `Auto` was.
    fell_back: bool,
}

/// A tone stage built for a tone and the channels it was built for.
#[derive(Debug)]
struct BuiltStage {
    tone: Tone,
    channels: u8,
    stage: Arc<ToneStage>,
}

/// Draws one scan. Shares the scan's buffers and the app-wide tile cache,
/// and keeps its colour transforms: one per input profile and one per
/// display profile and channel count, built on first use, never per tile;
/// and the last two tone stages, built when the tone changes.
///
/// Tile bodies run on the caller's thread; callers draw several tiles at
/// once by calling from several threads.
pub struct Renderer {
    scan: Scan,
    cache: Arc<TileCache>,
    resolved: Mutex<Vec<Resolved>>,
    to_working: Mutex<HashMap<u64, Arc<ToWorking>>>,
    from_working: Mutex<HashMap<(u64, u8), Arc<FromWorking>>>,
    /// The tone stages used last, the most recent at the end.
    stages: Mutex<Vec<BuiltStage>>,
    /// Whether display tiles may take the fast display path (Task 9).
    fast_display: AtomicBool,
    working_tiles_made: AtomicU64,
    transforms_built: AtomicU64,
    tone_stages_built: AtomicU64,
}

impl fmt::Debug for Renderer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Renderer")
            .field("scan", &self.scan.id)
            .field("stats", &self.stats())
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Each change to these maps and lists adds or removes one whole entry,
    // built before it is added, so they are sound even if a thread
    // panicked while holding the lock.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn ch_of_count(channels: u8) -> Ch {
    if channels == 1 { Ch::Gray } else { Ch::Rgb }
}

/// Where tile (`tx`, `ty`) lies in a `width` × `height` image: left, top,
/// width, height. `None` if the image has no such tile.
fn tile_rect(width: u32, height: u32, tx: u32, ty: u32) -> Option<(u32, u32, u32, u32)> {
    let x0 = tx.checked_mul(TILE).filter(|&x0| x0 < width)?;
    let y0 = ty.checked_mul(TILE).filter(|&y0| y0 < height)?;
    Some((x0, y0, TILE.min(width - x0), TILE.min(height - y0)))
}

impl Renderer {
    /// The cache is app-wide and shared, so switching photo never holds two
    /// caches. Which scan the cache stores is the caller's decision
    /// ([`TileCache::set_scan`]); making a renderer does not change it.
    pub fn new(scan: Scan, cache: Arc<TileCache>) -> Self {
        Renderer {
            scan,
            cache,
            resolved: Mutex::new(Vec::new()),
            to_working: Mutex::new(HashMap::new()),
            from_working: Mutex::new(HashMap::new()),
            stages: Mutex::new(Vec::new()),
            fast_display: AtomicBool::new(true),
            working_tiles_made: AtomicU64::new(0),
            transforms_built: AtomicU64::new(0),
            tone_stages_built: AtomicU64::new(0),
        }
    }

    #[doc(hidden)]
    pub fn stats(&self) -> RenderStats {
        RenderStats {
            working_tiles_made: self.working_tiles_made.load(Ordering::Relaxed),
            transforms_built: self.transforms_built.load(Ordering::Relaxed),
            tone_stages_built: self.tone_stages_built.load(Ordering::Relaxed),
        }
    }

    /// Samples per pixel of the working data: 1 for grey, 3 for RGB.
    pub fn channels(&self) -> u8 {
        self.scan.level0.channels
    }

    pub(crate) fn level(&self, level: u8) -> Result<&Raster, EngineError> {
        if level < self.scan.level_count() {
            Ok(self.scan.level(level))
        } else {
            Err(EngineError::OutOfRange)
        }
    }

    /// Size of the image after geometry, at `level`; (0, 0) for a level the
    /// scan does not have.
    pub fn output_size(&self, doc: &EditDoc, level: u8) -> (u32, u32) {
        match self.level(level) {
            Ok(raster) => doc.geometry.output_size(raster.width, raster.height),
            Err(_) => (0, 0),
        }
    }

    /// The tiles of the output grid at `level` that the rectangle from
    /// (`x0`, `y0`) up to but not including (`x1`, `y1`) touches, row by
    /// row.
    pub fn tiles_in(
        &self,
        doc: &EditDoc,
        level: u8,
        x0: u32,
        y0: u32,
        x1: u32,
        y1: u32,
    ) -> Vec<TileId> {
        let (out_w, out_h) = self.output_size(doc, level);
        let (x1, y1) = (x1.min(out_w), y1.min(out_h));
        if x0 >= x1 || y0 >= y1 {
            return Vec::new();
        }
        let across = x0 / TILE..=(x1 - 1) / TILE;
        (y0 / TILE..=(y1 - 1) / TILE)
            .flat_map(|ty| across.clone().map(move |tx| TileId { level, tx, ty }))
            .collect()
    }

    /// The profile the scan's samples are read with under `doc`.
    fn input_profile(&self, doc: &EditDoc) -> Result<IccProfile, EngineError> {
        self.effective_input_profile(doc)
            .map(|(profile, _)| profile)
    }

    /// The profile the scan's samples are read with under `doc`, by
    /// [`resolve_effective_input_profile`], and whether a stored choice this
    /// scan cannot use gave way to `Auto`. Everything that draws from this
    /// scan (tiles, rebuilds, previews, exports) goes through here, so they
    /// all agree with what opening used.
    pub fn effective_input_profile(
        &self,
        doc: &EditDoc,
    ) -> Result<(IccProfile, bool), EngineError> {
        let mut resolved = lock(&self.resolved);
        let known = resolved
            .iter()
            .find(|r| r.choice == doc.input_profile && r.scan_type == doc.film.scan_type);
        if let Some(known) = known {
            return Ok((known.profile.clone(), known.fell_back));
        }
        let channels = match self.channels() {
            1 => Channels::Gray,
            _ => Channels::Rgb,
        };
        let (profile, _, fell_back) =
            resolve_effective_input_profile(&self.scan.meta, channels, doc)?;
        if resolved.len() >= REMEMBERED_PROFILES {
            resolved.remove(0);
        }
        resolved.push(Resolved {
            choice: doc.input_profile.clone(),
            scan_type: doc.film.scan_type,
            profile: profile.clone(),
            fell_back,
        });
        Ok((profile, fell_back))
    }

    /// The transform from `profile`, built the first time it is wanted.
    fn to_working(&self, profile: &IccProfile) -> Result<Arc<ToWorking>, EngineError> {
        // Built under the lock: a second thread wanting the same transform
        // waits for the first instead of building its own.
        let mut transforms = lock(&self.to_working);
        if let Some(transform) = transforms.get(&profile.hash()) {
            return Ok(Arc::clone(transform));
        }
        let transform = Arc::new(ToWorking::new(profile, ch_of_count(self.channels()))?);
        self.transforms_built.fetch_add(1, Ordering::Relaxed);
        transforms.insert(profile.hash(), Arc::clone(&transform));
        Ok(transform)
    }

    /// The transform to `display` (always RGB out) from working data of
    /// `channels` channels, built the first time. A one-channel source
    /// (a grey scan, or a colour scan made black-and-white) goes grey to
    /// RGB, whose neutrals are exact.
    fn display_transform(
        &self,
        display: &IccProfile,
        channels: u8,
    ) -> Result<Arc<FromWorking>, EngineError> {
        let key = (display.hash(), channels);
        let mut transforms = lock(&self.from_working);
        if let Some(transform) = transforms.get(&key) {
            return Ok(Arc::clone(transform));
        }
        let transform = Arc::new(FromWorking::new(display, ch_of_count(channels), Ch::Rgb)?);
        self.transforms_built.fetch_add(1, Ordering::Relaxed);
        transforms.insert(key, Arc::clone(&transform));
        Ok(transform)
    }

    /// The tone stage for `tone` on this scan, or `None` when the tone does
    /// nothing (then tone is skipped entirely, without waiting on the
    /// lock). The last two stages used are kept (B2), so a stage is built
    /// only when the tone changes; it is built under the lock, so two
    /// threads wanting the same new tone build it once (A11).
    ///
    /// `tone` must be valid (`Tone::make_valid`), as every tone in a
    /// document is: a value that isn't a number never equals itself, so it
    /// would be built afresh every time. Checked in debug builds.
    pub fn tone_stage(&self, tone: &Tone) -> Option<Arc<ToneStage>> {
        let channels = self.channels();
        if tone.is_identity(channels == 1) {
            return None;
        }
        debug_assert!(tone.validate().is_ok(), "an invalid tone: {tone:?}");
        let mut stages = lock(&self.stages);
        if let Some(at) = stages
            .iter()
            .position(|s| s.channels == channels && s.tone == *tone)
        {
            let used = stages.remove(at);
            let stage = Arc::clone(&used.stage);
            stages.push(used);
            return Some(stage);
        }
        let stage = ToneStage::new(tone, channels)?;
        self.tone_stages_built.fetch_add(1, Ordering::Relaxed);
        if stages.len() >= REMEMBERED_STAGES {
            stages.remove(0);
        }
        stages.push(BuiltStage {
            tone: tone.clone(),
            channels,
            stage: Arc::clone(&stage),
        });
        Some(stage)
    }

    /// Working-space tile in *source* orientation: `id` addresses the grid
    /// of the unturned level. Cached under the full [`CacheKey`] (scan,
    /// input profile, reduced levels, tile).
    pub fn working_tile(&self, doc: &EditDoc, id: TileId) -> Result<Arc<[f32]>, EngineError> {
        let profile = self.input_profile(doc)?;
        self.working_tile_in(&profile, id)
    }

    fn working_tile_in(&self, profile: &IccProfile, id: TileId) -> Result<Arc<[f32]>, EngineError> {
        let level = self.level(id.level)?;
        let (x0, y0, w, h) =
            tile_rect(level.width, level.height, id.tx, id.ty).ok_or(EngineError::OutOfRange)?;
        let key = CacheKey {
            scan: self.scan.id,
            input: profile.hash(),
            reduced: match id.level {
                0 => 0,
                _ => self.scan.reduced.built_for,
            },
            id,
        };
        self.cache.get_or_insert(key, || {
            let to_working = self.to_working(profile)?;
            self.working_tiles_made.fetch_add(1, Ordering::Relaxed);
            let ch = usize::from(level.channels);
            let row_len = w as usize * ch;
            let mut tile = vec![0.0f32; row_len * h as usize];
            let source_row = |y: usize| {
                let at = ((y0 as usize + y) * level.width as usize + x0 as usize) * ch;
                at..at + row_len
            };
            for (y, out) in tile.chunks_exact_mut(row_len).enumerate() {
                match &level.samples {
                    Samples::U8(s) => to_working.apply_u8(&s[source_row(y)], out),
                    Samples::U16(s) => to_working.apply_u16(&s[source_row(y)], out),
                }
            }
            Ok(Arc::from(tile))
        })
    }

    /// Switches the fast display path on (the default) or off. Off, every
    /// display tile goes through Little CMS, as exports do: for the tests
    /// that hold the screen to the export byte for byte (S2-M5).
    #[doc(hidden)]
    pub fn use_fast_display(&self, on: bool) {
        self.fast_display.store(on, Ordering::Relaxed);
    }

    /// How working data of `channels` channels goes to `display`: the fast
    /// path when it is on and takes the screen, otherwise Little CMS.
    fn screen(&self, display: &IccProfile, channels: u8) -> Result<Screen, EngineError> {
        if !self.fast_display.load(Ordering::Relaxed) {
            let exact = self.display_transform(display, channels)?;
            return Ok(Screen::Exact(exact, ScreenPath::SwitchedOff));
        }
        match FastDisplay::shared(display, ch_of_count(channels)) {
            Ok(fast) => Ok(Screen::Fast(fast)),
            Err(refusal) => {
                let exact = self.display_transform(display, channels)?;
                Ok(Screen::Exact(exact, ScreenPath::Refused(refusal)))
            }
        }
    }

    /// Finished 8-bit tile in *output* orientation, in the display profile,
    /// dithered. `id` addresses the grid of the turned image. The source
    /// pixels come from one or more cached working tiles. Where the screen
    /// takes it (and it is on), the colours go by the fast display path,
    /// each 8-bit value within 1 of the Little CMS path's (Task 9, S2-M5);
    /// exports and previews never take it.
    pub fn display_tile(
        &self,
        doc: &EditDoc,
        id: TileId,
        display: &IccProfile,
    ) -> Result<DisplayTile, EngineError> {
        self.display_tile_and_path(doc, id, display)
            .map(|(tile, _)| tile)
    }

    /// [`Renderer::display_tile`] with `overlay` drawn over it (Task 12).
    /// Only the pixels the overlay marks change; every other byte is the
    /// plain tile's. The overlay is made on the tile after it is
    /// finished: it is never in the working-tile cache, and exports and
    /// previews never take one.
    pub fn display_tile_with(
        &self,
        doc: &EditDoc,
        id: TileId,
        display: &IccProfile,
        overlay: Overlay,
    ) -> Result<DisplayTile, EngineError> {
        self.display_tile_and_path_with(doc, id, display, overlay)
            .map(|(tile, _)| tile)
    }

    /// The average of a (2r+1)² square around (`x`, `y`) in output
    /// coordinates at `level`, traced through the tone stage (Task 12): the
    /// pixel's perceptual values at Levels' input, at Curves' input and at
    /// the end. The linear working values are averaged first, then traced
    /// once. Where the square runs off the picture it is the part that
    /// exists; a point off the picture is taken as the nearest on it.
    /// `radius` is at most [`MAX_SAMPLE_RADIUS`]. On one thread, from the
    /// cached working tiles; nothing is made larger than a tile.
    pub fn sample(
        &self,
        doc: &EditDoc,
        level: u8,
        x: u32,
        y: u32,
        radius: u32,
    ) -> Result<ToneTrace, EngineError> {
        let raster = self.level(level)?;
        let (src_w, src_h) = (raster.width, raster.height);
        let geometry = &doc.geometry;
        let (out_w, out_h) = geometry.output_size(src_w, src_h);
        if out_w == 0 || out_h == 0 {
            return Err(EngineError::OutOfRange);
        }
        let radius = radius.min(MAX_SAMPLE_RADIUS);
        let (x, y) = (x.min(out_w - 1), y.min(out_h - 1));
        let (x0, x1) = (x.saturating_sub(radius), (x + radius).min(out_w - 1));
        let (y0, y1) = (y.saturating_sub(radius), (y + radius).min(out_h - 1));
        let profile = self.input_profile(doc)?;
        let ch = usize::from(raster.channels);
        let mut sum = [0.0f64; 3];
        let mut count = 0u32;
        // The working tile last read: a square mostly lies in one.
        let mut held: Option<(u32, u32, Arc<[f32]>)> = None;
        for oy in y0..=y1 {
            for ox in x0..=x1 {
                let (sx, sy) = geometry.source_of(ox, oy, src_w, src_h);
                let (tx, ty) = (sx / TILE, sy / TILE);
                let tile = match &held {
                    Some((hx, hy, tile)) if (*hx, *hy) == (tx, ty) => Arc::clone(tile),
                    _ => {
                        let tile = self.working_tile_in(&profile, TileId { level, tx, ty })?;
                        held = Some((tx, ty, Arc::clone(&tile)));
                        tile
                    }
                };
                let tile_w = TILE.min(src_w - tx * TILE);
                let at = ((sy % TILE) * tile_w + sx % TILE) as usize * ch;
                for (total, value) in sum.iter_mut().zip(&tile[at..at + ch]) {
                    *total += f64::from(*value);
                }
                count += 1;
            }
        }
        let mut average = [0.0f32; 3];
        for (a, total) in average.iter_mut().zip(sum).take(ch) {
            *a = (total / f64::from(count.max(1))) as f32;
        }
        Ok(match self.tone_stage(&doc.tone) {
            Some(stage) => stage.trace(&average[..ch]),
            // Nothing counts: what is seen is the pixel encoded.
            None => {
                let mut seen = average.map(|v| encode_f64(f64::from(v)) as f32);
                if ch == 1 {
                    seen = [seen[0]; 3];
                }
                let mut exact = average.map(|v| encode_f64(f64::from(v)));
                if ch == 1 {
                    exact = [exact[0]; 3];
                }
                ToneTrace {
                    levels_in: seen,
                    levels_in_exact: exact,
                    curves_in: seen,
                    curves_in_exact: exact,
                    out: seen,
                }
            }
        })
    }

    /// [`Renderer::display_tile`], and which way its colours went to the
    /// screen (the fast display path, or why not), as the tile itself
    /// found it.
    pub fn display_tile_and_path(
        &self,
        doc: &EditDoc,
        id: TileId,
        display: &IccProfile,
    ) -> Result<(DisplayTile, ScreenPath), EngineError> {
        self.display_tile_and_path_with(doc, id, display, Overlay::default())
    }

    /// [`Renderer::display_tile_and_path`] with `overlay` drawn over it.
    pub fn display_tile_and_path_with(
        &self,
        doc: &EditDoc,
        id: TileId,
        display: &IccProfile,
        overlay: Overlay,
    ) -> Result<(DisplayTile, ScreenPath), EngineError> {
        let level = self.level(id.level)?;
        let (src_w, src_h) = (level.width, level.height);
        let geometry = &doc.geometry;
        let (out_w, out_h) = geometry.output_size(src_w, src_h);
        let (x0, y0, w, h) =
            tile_rect(out_w, out_h, id.tx, id.ty).ok_or(EngineError::OutOfRange)?;
        let profile = self.input_profile(doc)?;
        let stage = self.tone_stage(&doc.tone);
        let ch = usize::from(level.channels);
        let toned_ch = stage.as_ref().map_or(ch, |s| usize::from(s.out_channels()));
        let screen = self.screen(display, toned_ch as u8)?;

        // The tile and those of its neighbours' pixels that exist.
        let (rx0, ry0) = (x0.saturating_sub(GUTTER), y0.saturating_sub(GUTTER));
        let rx1 = (x0 + w).saturating_add(GUTTER).min(out_w);
        let ry1 = (y0 + h).saturating_add(GUTTER).min(out_h);
        let (rw, rh) = ((rx1 - rx0) as usize, (ry1 - ry0) as usize);

        // The working tiles that area comes from. A turn maps a rectangle
        // to a rectangle, so two opposite corners bound it.
        let (ax, ay) = geometry.source_of(rx0, ry0, src_w, src_h);
        let (bx, by) = geometry.source_of(rx1 - 1, ry1 - 1, src_w, src_h);
        let (tx_lo, tx_hi) = (ax.min(bx) / TILE, ax.max(bx) / TILE);
        let (ty_lo, ty_hi) = (ay.min(by) / TILE, ay.max(by) / TILE);
        let across = (tx_hi - tx_lo + 1) as usize;
        let mut tiles = Vec::with_capacity(across * (ty_hi - ty_lo + 1) as usize);
        for ty in ty_lo..=ty_hi {
            for tx in tx_lo..=tx_hi {
                let level = id.level;
                tiles.push(self.working_tile_in(&profile, TileId { level, tx, ty })?);
            }
        }

        // Each row: gather, tone, convert, dither by position in the output.
        // The rows go in bands, drawn on as many threads as are free (so
        // the last tiles of a redraw don't leave cores idle); each band has
        // its own row buffers. Every row is worked out on its own, and the
        // dither depends only on the position, so the result is the same
        // however the bands are shared out.
        let mut real = vec![0u8; rw * rh * 3];
        let band_len = rw * 3 * BAND_ROWS;
        let draw_band = |(band, rows): (usize, &mut [u8])| {
            let mut working = vec![0.0f32; rw * ch];
            let mut toned = vec![0.0f32; if stage.is_some() { rw * toned_ch } else { 0 }];
            let mut encoded = vec![0.0f32; rw * 3];
            let first = ry0 + (band * BAND_ROWS) as u32;
            for (oy, rgb) in (first..ry1).zip(rows.chunks_exact_mut(rw * 3)) {
                for (ox, px) in (rx0..rx1).zip(working.chunks_exact_mut(ch)) {
                    let (sx, sy) = geometry.source_of(ox, oy, src_w, src_h);
                    let (tx, ty) = (sx / TILE, sy / TILE);
                    let tile = &tiles[(ty - ty_lo) as usize * across + (tx - tx_lo) as usize];
                    let tile_w = TILE.min(src_w - tx * TILE);
                    let at = ((sy % TILE) * tile_w + sx % TILE) as usize * ch;
                    px.copy_from_slice(&tile[at..at + ch]);
                }
                let ready = match &stage {
                    Some(stage) => {
                        stage.apply(&working, &mut toned);
                        &toned
                    }
                    None => &working,
                };
                screen.apply(ready, &mut encoded);
                quantize_u8(&encoded, rgb, rx0, oy, 3);
                if overlay.clipping {
                    // After the colours are final, so every pixel it
                    // doesn't mark keeps exactly the bytes it had.
                    for (px, out) in ready.chunks_exact(toned_ch).zip(rgb.as_chunks_mut::<3>().0) {
                        let clip = clipped(px);
                        if clip.highlights {
                            *out = CLIPPED_HIGHLIGHT;
                        } else if clip.shadows {
                            *out = CLIPPED_SHADOW;
                        }
                    }
                }
            }
        };
        real.par_chunks_mut(band_len)
            .enumerate()
            .for_each(draw_band);

        // Lay the result out with its border. Where the image ends, the
        // border repeats the edge pixel.
        let (gw, gh) = (w + 2 * GUTTER, h + 2 * GUTTER);
        let mut rgba = Vec::with_capacity(gw as usize * gh as usize * 4);
        for gy in 0..gh {
            let oy = (y0 + gy).saturating_sub(GUTTER).min(out_h - 1);
            let row = &real[(oy - ry0) as usize * rw * 3..][..rw * 3];
            for gx in 0..gw {
                let ox = (x0 + gx).saturating_sub(GUTTER).min(out_w - 1);
                let at = (ox - rx0) as usize * 3;
                rgba.extend_from_slice(&[row[at], row[at + 1], row[at + 2], 255]);
            }
        }
        let path = match screen {
            Screen::Fast(_) => ScreenPath::Fast,
            Screen::Exact(_, why) => why,
        };
        let tile = DisplayTile {
            id,
            width: w,
            height: h,
            rgba,
        };
        Ok((tile, path))
    }

    /// One band of working-space rows in output orientation at level 0, for
    /// export: rows `y0` to `y0 + rows` of the turned image.
    /// `out.len() == rows × out_w × channels`.
    ///
    /// Reads the source directly and does not touch the tile cache, so an
    /// export never evicts the viewer's tiles.
    pub fn working_rows(
        &self,
        doc: &EditDoc,
        y0: u32,
        rows: u32,
        out: &mut [f32],
    ) -> Result<(), EngineError> {
        let level = &*self.scan.level0;
        let (out_w, out_h) = doc.geometry.output_size(level.width, level.height);
        let row_len = out_w as usize * usize::from(level.channels);
        let in_range = y0.checked_add(rows).is_some_and(|end| end <= out_h);
        if !in_range || (rows as usize).checked_mul(row_len) != Some(out.len()) {
            return Err(EngineError::OutOfRange);
        }
        let profile = self.input_profile(doc)?;
        let to_working = self.to_working(&profile)?;
        turned_rows(level, &doc.geometry, &to_working, y0, out);
        Ok(())
    }
}

/// Fills `out` with whole working-space rows of `level` as it lies after
/// `geometry`, from row `y0` of the turned image. The caller has checked
/// that those rows exist.
fn turned_rows(
    level: &Raster,
    geometry: &Geometry,
    to_working: &ToWorking,
    y0: u32,
    out: &mut [f32],
) {
    match &level.samples {
        Samples::U8(s) => turn(s, level, geometry, y0, out, |src, dst| {
            to_working.apply_u8(src, dst);
        }),
        Samples::U16(s) => turn(s, level, geometry, y0, out, |src, dst| {
            to_working.apply_u16(src, dst);
        }),
    }
}

fn turn<T: Copy + Default>(
    samples: &[T],
    level: &Raster,
    geometry: &Geometry,
    y0: u32,
    out: &mut [f32],
    convert: impl Fn(&[T], &mut [f32]),
) {
    let (src_w, src_h) = (level.width, level.height);
    let ch = usize::from(level.channels);
    let (out_w, _) = geometry.output_size(src_w, src_h);
    let row_len = out_w as usize * ch;
    if row_len == 0 {
        return;
    }
    let unturned = geometry.quarter_turns.is_multiple_of(4);
    let mut gathered = vec![T::default(); if unturned { 0 } else { row_len }];
    for (oy, out_row) in (y0..).zip(out.chunks_exact_mut(row_len)) {
        if unturned {
            // A row of the output is a row of the source.
            convert(&samples[oy as usize * row_len..][..row_len], out_row);
            continue;
        }
        for (ox, px) in (0..out_w).zip(gathered.chunks_exact_mut(ch)) {
            let (sx, sy) = geometry.source_of(ox, oy, src_w, src_h);
            let at = (sy as usize * src_w as usize + sx as usize) * ch;
            px.copy_from_slice(&samples[at..at + ch]);
        }
        convert(&gathered, out_row);
    }
}

/// The small sRGB picture stored in the sidecar, made from one small level.
/// Needs no `Renderer`, no tile cache and no scan: only the level, the
/// profile its samples are read with, and the document.
///
/// Returns width, height and RGB8 in output orientation. The picture is the
/// turned level with the document's tone, made smaller (never larger) so
/// that neither side is longer than `max_edge`; pixels are averaged in
/// linear light, after tone, as an export resizes after tone.
pub fn render_preview(
    level: &Raster,
    input: &IccProfile,
    doc: &EditDoc,
    max_edge: u32,
) -> Result<(u32, u32, Vec<u8>), EngineError> {
    let scan_ch = usize::from(level.channels);
    let to_working = ToWorking::new(input, ch_of_count(level.channels))?;
    let stage = ToneStage::new(&doc.tone, level.channels);
    let ch = stage
        .as_ref()
        .map_or(scan_ch, |s| usize::from(s.out_channels()));
    let to_srgb = FromWorking::new(&IccProfile::srgb(), ch_of_count(ch as u8), Ch::Rgb)?;

    let geometry = &doc.geometry;
    let (full_w, full_h) = geometry.output_size(level.width, level.height);
    if full_w == 0 || full_h == 0 {
        return Ok((0, 0, Vec::new()));
    }
    let longer = full_w.max(full_h);
    let max_edge = max_edge.max(1);
    let fit = |side: u32| -> u32 {
        if longer <= max_edge {
            return side;
        }
        let scaled =
            (u64::from(side) * u64::from(max_edge) + u64::from(longer) / 2) / u64::from(longer);
        // At most `max_edge`, so it fits.
        (scaled as u32).max(1)
    };
    let (w, h) = (fit(full_w), fit(full_h));

    let bytes = u64::from(w) * u64::from(h) * 3;
    let mut rgb = Vec::new();
    usize::try_from(bytes)
        .ok()
        .and_then(|len| rgb.try_reserve_exact(len).ok())
        .ok_or_else(|| EngineError::too_large(bytes))?;

    let across = spans(full_w, w);
    let mut full_row = vec![0.0f32; full_w as usize * scan_ch];
    let mut toned_row = vec![
        0.0f32;
        if stage.is_some() {
            full_w as usize * ch
        } else {
            0
        }
    ];
    let mut sum = vec![0.0f32; w as usize * ch];
    let mut encoded = vec![0.0f32; w as usize * 3];
    let mut out_row = vec![0u8; w as usize * 3];
    for (oy, rows) in (0..h).zip(spans(full_h, h)) {
        // Average the rows this output row covers, each first averaged
        // across. One row of floats at a time.
        sum.fill(0.0);
        for (row, row_weight) in rows.pieces() {
            turned_rows(level, geometry, &to_working, row, &mut full_row);
            let row_after_tone = match &stage {
                Some(stage) => {
                    stage.apply(&full_row, &mut toned_row);
                    &toned_row
                }
                None => &full_row,
            };
            for (px, columns) in sum.chunks_exact_mut(ch).zip(&across) {
                for (column, weight) in columns.pieces() {
                    let source = &row_after_tone[column as usize * ch..][..ch];
                    for (total, value) in px.iter_mut().zip(source) {
                        *total += value * weight * row_weight;
                    }
                }
            }
        }
        to_srgb.apply(&sum, &mut encoded);
        quantize_u8(&encoded, &mut out_row, 0, oy, 3);
        rgb.extend_from_slice(&out_row);
    }
    Ok((w, h, rgb))
}

/// The stretch of source pixels one output pixel covers when `full` pixels
/// are averaged down to fewer: from `start` up to but not including `end`,
/// in source pixels, either of which may fall part-way through a pixel.
#[derive(Clone, Copy)]
struct Span {
    start: f64,
    end: f64,
}

impl Span {
    /// Each source pixel touched, with its share of the whole (the shares
    /// add up to 1).
    fn pieces(self) -> impl Iterator<Item = (u32, f32)> {
        let Span { start, end } = self;
        let first = start.floor() as u32;
        let last = end.ceil() as u32;
        (first..last).filter_map(move |i| {
            let covered = (f64::from(i) + 1.0).min(end) - f64::from(i).max(start);
            (covered > 0.0).then(|| (i, (covered / (end - start)) as f32))
        })
    }
}

/// The span of each of `fewer` output pixels over `full` source pixels
/// (`1 ≤ fewer ≤ full`).
fn spans(full: u32, fewer: u32) -> Vec<Span> {
    let step = f64::from(full) / f64::from(fewer);
    (0..fewer)
        .map(|i| Span {
            start: f64::from(i) * step,
            // The last ends exactly at the edge, whatever the rounding.
            end: if i + 1 == fewer {
                f64::from(full)
            } else {
                f64::from(i + 1) * step
            },
        })
        .collect()
}
