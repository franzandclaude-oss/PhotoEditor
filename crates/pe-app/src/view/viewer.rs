//! The tiled viewer: draws the open photo from GPU tiles, asks the worker
//! for the visible tiles it lacks, and handles zoom and pan (plan, Task
//! 13b). The arithmetic is in small functions at the top, tested without a
//! window.

use crate::before_after::{Compare, Shown, Stream, before_use, sides};
use crate::session::{HistogramFor, PhotoView};
use crate::shortcuts::Command;
use crate::tools::{ConversionDropper, ImageTool};
use crate::trim_tool::{self, Handle};
use crate::view::gpu_tiles::TextureAlloc;
use crate::view::pacing::{DrawKey, EditsDrawn, FrameInput, FrameOutcome, TileView};
use crate::view::transform::ViewTransform;
use crate::view::whole_scan::WholeScanView;
use crate::worker::{TileFailure, Worker};
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, PointerButton, Rect, Sense, Stroke, pos2, vec2,
};
use pe_color::IccProfile;
use pe_engine::{
    DisplayTile, EditDoc, GUTTER, Geometry, Placed, Renderer, TILE, TileId, Trim, level_for,
};
use std::sync::Arc;
use std::time::Instant;

/// The largest zoom: 16 screen pixels per photo pixel.
pub const MAX_ZOOM: f32 = 16.0;

/// How much one point of scrolling zooms: about 15% per wheel notch.
const WHEEL_ZOOM_PER_POINT: f32 = 0.0028;

/// Zoom in or out by this factor for the keyboard and toolbar.
pub const ZOOM_STEP: f32 = 1.25;

/// Behind the photo: a neutral grey, so it does not tint how the photo
/// looks.
pub const BACKGROUND: Color32 = Color32::from_gray(38);

/// Half the width, in points, of the split divider's strip that can be
/// grabbed.
const DIVIDER_GRAB: f32 = 6.0;

/// How far, in points, from a trim edge a press still takes its handle.
const TRIM_REACH: f32 = 8.0;

/// Half the side, in points, of a trim handle's square.
const TRIM_HANDLE: f32 = 4.0;

/// A small label on a dark ground, `pos` being its `anchor` corner.
fn badge(painter: &egui::Painter, pos: egui::Pos2, anchor: Align2, text: &str) {
    let galley =
        painter.layout_no_wrap(text.to_owned(), FontId::proportional(13.0), Color32::WHITE);
    let rect = anchor.anchor_size(pos, galley.size() + vec2(12.0, 6.0));
    painter.rect_filled(rect, 4.0, Color32::from_black_alpha(170));
    painter.galley(rect.min + vec2(6.0, 3.0), galley, Color32::WHITE);
}

/// Finished tiles uploaded per frame; the rest wait with the worker.
const UPLOADS_PER_FRAME: usize = 8;

/// Zoom range for a photo whose fitted zoom is `fit`: from a quarter of
/// the fitted size to 16×, or the fitted size if that is larger still.
pub fn zoom_limits(fit: f32) -> (f32, f32) {
    (fit / 4.0, MAX_ZOOM.max(fit))
}

/// The factor to apply to `zoom` so that `zoom × factor` stays within
/// `limits`.
pub fn clamped_factor(zoom: f32, factor: f32, limits: (f32, f32)) -> f32 {
    (zoom * factor).clamp(limits.0, limits.1) / zoom
}

/// The zoom factor for `points` of vertical scrolling (up zooms in).
pub fn wheel_factor(points: f32) -> f32 {
    (points * WHEEL_ZOOM_PER_POINT).exp()
}

/// The part of `level` (whose size is `level_size`) that covers the image
/// rectangle `image_rect` (level 0 pixels, `[x0, y0, x1, y1)`). `origin` is
/// the level's shift (see [`level_origin`]): level pixel `i` spans image
/// pixels from `i × 2ⁿ + origin` for `2ⁿ`.
pub fn level_rect(
    image_rect: [u32; 4],
    level: u8,
    level_size: [u32; 2],
    origin: [i64; 2],
) -> [u32; 4] {
    let scale = 1i64 << level;
    let [x0, y0, x1, y1] = image_rect;
    let first = |v: u32, o: i64, size: u32| {
        (i64::from(v) - o)
            .div_euclid(scale)
            .clamp(0, i64::from(size)) as u32
    };
    let end = |v: u32, o: i64, size: u32| {
        // Rounded up.
        (-(o - i64::from(v)).div_euclid(scale)).clamp(0, i64::from(size)) as u32
    };
    [
        first(x0, origin[0], level_size[0]),
        first(y0, origin[1], level_size[1]),
        end(x1, origin[0], level_size[0]),
        end(y1, origin[1], level_size[1]),
    ]
}

/// How far, in level 0 pixels, the first pixel of `level` (in the picture's
/// own turned orientation) starts from the corner of the picture, on each
/// axis, so a reduced level lines up with level 0 when the trim does not
/// fall on the level's pixel grid (A17). `placed0` and `placed` are the
/// geometry at level 0 and at `level` (whose size is `level_size`).
///
/// [`Placed::origin_offset`] is this shift before the turn; the picture's
/// corner is a different corner of the kept part for each turn, so this
/// works it out from where the level's first output pixel really is: the
/// scan pixels it holds, found by [`Placed::source_of`], and where level 0
/// puts them. A level that keeps the whole of its pixels (no trim) has no
/// shift, as before.
pub fn level_origin(
    geometry: &Geometry,
    placed0: &Placed,
    placed: &Placed,
    level: u8,
    level_size: [u32; 2],
) -> [i64; 2] {
    let (kx0, ky0, kx1, ky1) = placed.kept();
    if (kx0, ky0, kx1, ky1) == (0, 0, level_size[0], level_size[1]) {
        return [0, 0];
    }
    let (x0, y0, x1, y1) = placed0.kept();
    let (w2, h2) = (2 * i64::from(x1 - x0), 2 * i64::from(y1 - y0));
    // Everything doubled, so a pixel's centre is a whole number.
    let (sx, sy) = placed.source_of(0, 0);
    let (cx, cy) = (
        ((2 * i64::from(sx) + 1) << level) - 2 * i64::from(x0),
        ((2 * i64::from(sy) + 1) << level) - 2 * i64::from(y0),
    );
    let (ox, oy) = match geometry.quarter_turns % 4 {
        0 => (cx, cy),
        1 => (h2 - cy, cx),
        2 => (w2 - cx, h2 - cy),
        _ => (cy, w2 - cx),
    };
    let half = 1i64 << level;
    [(ox - half) / 2, (oy - half) / 2]
}

/// The shift of `level` of the photo in `renderer` under `doc`; none for a
/// level the scan does not have.
fn level_origin_of(renderer: &Renderer, doc: &EditDoc, level: u8) -> [i64; 2] {
    match (
        renderer.placed(doc, 0),
        renderer.placed(doc, level),
        renderer.level_size(level),
    ) {
        (Ok(p0), Ok(placed), Some((w, h))) => {
            level_origin(&doc.geometry, &p0, &placed, level, [w, h])
        }
        _ => [0, 0],
    }
}

/// Sorts tiles so that those nearest the middle of the viewport come first:
/// they are drawn first. `origin` is the shift of their level.
pub fn nearest_centre_first(
    ids: &mut [TileId],
    t: &ViewTransform,
    origin: [i64; 2],
    viewport: [f32; 2],
) {
    let middle = [viewport[0] / 2.0, viewport[1] / 2.0];
    let distance = |id: &TileId| {
        let [l, top, r, b] = t.tile_screen_rect(id.level, origin, id.tx, id.ty, TILE, TILE, false);
        let (dx, dy) = ((l + r) / 2.0 - middle[0], (top + b) / 2.0 - middle[1]);
        dx * dx + dy * dy
    };
    ids.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
}

/// The tiles of coarser levels that cover `id`, nearest first, up to the
/// last level: what is drawn while `id` itself is not yet there.
pub fn coarser(id: TileId, level_count: u8) -> Vec<TileId> {
    (id.level + 1..level_count)
        .map(|level| {
            let up = level - id.level;
            TileId {
                level,
                tx: id.tx >> up,
                ty: id.ty >> up,
            }
        })
        .collect()
}

/// The size of tile (`tx`, `ty`) of a level of `level_size`: 512 × 512
/// except at the right and bottom edges.
pub fn tile_size(id: TileId, level_size: [u32; 2]) -> [u32; 2] {
    [
        TILE.min(level_size[0].saturating_sub(id.tx * TILE)),
        TILE.min(level_size[1].saturating_sub(id.ty * TILE)),
    ]
}

/// The visible tiles of `level` for the view `t` of a `viewport`, nearest
/// the middle first.
pub fn visible_tiles(
    renderer: &Renderer,
    doc: &EditDoc,
    t: &ViewTransform,
    viewport: [f32; 2],
    level: u8,
) -> Vec<TileId> {
    let (w, h) = renderer.output_size(doc, 0);
    let (lw, lh) = renderer.output_size(doc, level);
    let origin = level_origin_of(renderer, doc, level);
    let rect = t.visible_image_rect(viewport, [w, h]);
    let [x0, y0, x1, y1] = level_rect(rect, level, [lw, lh], origin);
    let mut ids = renderer.tiles_in(doc, level, x0, y0, x1, y1);
    nearest_centre_first(&mut ids, t, origin, viewport);
    ids
}

// ------------------------------------------------------ pressing the photo

/// A press on the photo made while an image tool is in use: where to
/// sample, in the pixels of the level on screen (Task 12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageClick {
    pub level: u8,
    pub at: [u32; 2],
}

/// The level 0 source pixel (unturned) under `screen`, for a scan of `scan`
/// pixels shown under `geometry`; none when the press is not on the
/// picture. With a geometry that has no trim, this is the pixel of the
/// whole scan, border and all (the film base eyedropper, Task 11).
pub fn source_under(
    t: &ViewTransform,
    screen: [f32; 2],
    scan: [u32; 2],
    geometry: &Geometry,
) -> Option<[u32; 2]> {
    let scan = (scan[0], scan[1]);
    let placed0 = geometry.placed(scan, 0, scan);
    let (image_w, image_h) = placed0.output_size();
    let [x, y] = t.image_at(screen);
    let inside = |v: f32, size: u32| v >= 0.0 && v < size as f32;
    if !inside(x, image_w) || !inside(y, image_h) {
        return None;
    }
    let (sx, sy) = placed0.source_of(x as u32, y as u32);
    Some([sx, sy])
}

/// The pixel of `level` under `screen` (physical pixels of the viewport),
/// for a scan of `scan` pixels at level 0 shown under `geometry` (the kept
/// part, turned); none when the press is not on the picture. The pixel is
/// in the level's own trimmed, turned picture.
pub fn click_on_image(
    t: &ViewTransform,
    screen: [f32; 2],
    scan: [u32; 2],
    geometry: &Geometry,
    level: u8,
) -> Option<ImageClick> {
    let scan = (scan[0], scan[1]);
    let placed0 = geometry.placed(scan, 0, scan);
    let (image_w, image_h) = placed0.output_size();
    let [x, y] = t.image_at(screen);
    // Pixel edges are whole numbers: the pixel under a point is the whole
    // number at or below it, and a point at or past the far edge is off the
    // photo. (NaN is off it too.)
    let inside = |v: f32, size: u32| v >= 0.0 && v < size as f32;
    if !inside(x, image_w) || !inside(y, image_h) {
        return None;
    }
    // The levels are made from the photo as scanned, each the size before
    // it halved and rounded up, and a sample is placed in the level's own
    // trimmed, turned picture. So find the level-0 scanned pixel pressed,
    // take the level pixel that holds it, and place that pixel as the level
    // is placed. Shifting the turned coordinate instead can pick a
    // neighbour when the size is not a multiple of the level's step. A
    // level that rounds the trim inward has no pixel for a sliver of the
    // picture's edge: the nearest kept pixel stands for it.
    let (sx, sy) = placed0.source_of(x as u32, y as u32);
    let level_size = (
        scan.0.div_ceil(1 << level.min(31)),
        scan.1.div_ceil(1 << level.min(31)),
    );
    let placed = geometry.placed(scan, level, level_size);
    let (kx0, ky0, kx1, ky1) = placed.kept();
    let held = (
        (sx >> level.min(31)).clamp(kx0, kx1.saturating_sub(1).max(kx0)),
        (sy >> level.min(31)).clamp(ky0, ky1.saturating_sub(1).max(ky0)),
    );
    let (ax, ay) = placed.output_of(held.0, held.1)?;
    Some(ImageClick {
        level,
        at: [ax, ay],
    })
}

// --------------------------------------------------------- the histogram

/// Which documents have had their visible tiles arrive, for the histogram
/// (Task 10): once a generation is resolved with every visible tile drawn,
/// so the histogram never slows the redraw (A11). Whether to ask the
/// worker is the session's: it is keyed by the photo, its opening, the
/// version, the document and the fit level, not by the viewer's generation
/// (B7), so zooming and panning, which resolve new generations of the same
/// document, don't ask again ([`Session::want_histogram`]).
///
/// Not wished for: a generation resolved with a tile that failed (the
/// failure is in the top bar already; the next generation of the same
/// document to resolve cleanly wishes for it), or one whose document is no
/// longer the photo's (its histogram would be dropped when it came).
///
/// [`Session::want_histogram`]: crate::session::Session::want_histogram
#[derive(Default)]
struct HistogramAsk {
    /// The generation started last, and its document: the only one that
    /// can be resolved next, perhaps frames later.
    latest: Option<(u64, Arc<EditDoc>)>,
}

impl HistogramAsk {
    /// After a frame: the document whose visible tiles have just all
    /// arrived, if it is still `current`.
    fn after_frame(
        &mut self,
        outcome: &FrameOutcome,
        current: &Arc<EditDoc>,
    ) -> Option<Arc<EditDoc>> {
        let resolved = outcome.resolved;
        // The resolved generation was the one being drawn: started in an
        // earlier frame, or in this one before any started after it.
        let started = self
            .latest
            .iter()
            .map(|(generation, doc)| (*generation, doc))
            .chain(outcome.started.iter().map(|s| (s.generation, &s.doc)));
        let mut resolved_doc = None;
        for (generation, doc) in started {
            if resolved.is_some_and(|r| r.generation == generation) {
                resolved_doc = Some(Arc::clone(doc));
            }
        }
        if let Some(last) = outcome.started.last() {
            self.latest = Some((last.generation, Arc::clone(&last.doc)));
        }
        let doc = resolved_doc?;
        let clean = resolved.is_some_and(|r| !r.failed);
        (clean && Arc::ptr_eq(&doc, current)).then_some(doc)
    }
}

// ------------------------------------------------------------ the viewer

/// Uploads tiles as egui textures. Bytes go through unchanged: alpha is
/// 255, and they are drawn with a white tint (Task 1b).
pub struct EguiTextures {
    ctx: egui::Context,
}

impl TextureAlloc for EguiTextures {
    type Handle = egui::TextureHandle;

    fn upload(&mut self, tile: &DisplayTile, linear: bool) -> egui::TextureHandle {
        let size = [
            (tile.width + 2 * GUTTER) as usize,
            (tile.height + 2 * GUTTER) as usize,
        ];
        let image = egui::ColorImage::from_rgba_unmultiplied(size, &tile.rgba);
        let options = match linear {
            true => egui::TextureOptions::LINEAR,
            false => egui::TextureOptions::NEAREST,
        };
        let TileId { level, tx, ty } = tile.id;
        self.ctx
            .load_texture(format!("tile {level}/{tx}/{ty}"), image, options)
    }
}

/// What the layout depends on. When it changes, the photo is fitted again
/// and older tiles are forgotten: they would be drawn in the wrong place.
#[derive(Clone, PartialEq)]
struct Layout {
    photo: u64,
    geometry: Geometry,
    size: [u32; 2],
    /// The trim tool is in use: entering and leaving fit the view again
    /// (Task 12); within it the view is kept.
    trimming: bool,
}

/// Where the photo is on screen, and whether it is still fitted: until the
/// user zooms or pans, a fitted photo is fitted again every frame to the
/// space it has, so a change of space (a banner, the top bar wrapping, a
/// resize, a first frame measured before the layout settled) never leaves
/// it the wrong size or off centre.
#[derive(Default)]
struct Placement {
    transform: Option<ViewTransform>,
    fitted: bool,
}

impl Placement {
    /// The transform for this frame. `new_layout`: another photo, or a
    /// turn, which is always fitted.
    fn current(&mut self, new_layout: bool, fit: ViewTransform) -> &mut ViewTransform {
        if new_layout || self.transform.is_none() {
            self.fitted = true;
        }
        if self.fitted {
            self.transform = Some(fit);
        }
        self.transform.get_or_insert(fit)
    }

    /// *Fit*.
    fn fit(&mut self, fit: ViewTransform) {
        self.transform = Some(fit);
        self.fitted = true;
    }

    /// The user zoomed or panned: their view is kept as it is.
    fn moved(&mut self) {
        self.fitted = false;
    }
}

/// See the module's description.
pub struct Viewer {
    textures: EguiTextures,
    tiles: TileView<EguiTextures>,
    placement: Placement,
    layout: Option<Layout>,
    /// The view and viewport of the last frame drawn.
    last_view: Option<(ViewTransform, [f32; 2])>,
    /// The colour profile of the screen the window is on; sRGB until it
    /// has been read.
    display: IccProfile,
    /// The level a fit view of the window uses, as of the last frame.
    fit_level: u8,
    histograms: HistogramAsk,
    /// The split view (Task 17).
    compare: Compare,
    /// The before picture has been shown and is kept, even when `\` is let
    /// go. Only closing the split view with the key up
    /// ([`Compare::toggle_split`]) or closing the photo ([`Viewer::clear`])
    /// resets it here; another photo, version or layout is dropped by the
    /// tile view itself when it next sees the kept stream.
    before_kept: bool,
    /// The whole scan, untrimmed, while the film base eyedropper is armed
    /// (Task 11).
    whole: WholeScanView,
    /// The trim handle held by the press under way, and how far the press
    /// was from its edge, in pixels of the seen scan (Task 12).
    trim_grab: Option<(Handle, [f32; 2])>,
    /// Where the picture was drawn in the last frame, in points, and the
    /// points' scale (for tests that point at the picture).
    last_rect: Option<(Rect, f32)>,
}

impl Viewer {
    pub fn new(ctx: egui::Context, texture_budget: u64) -> Self {
        Viewer {
            textures: EguiTextures { ctx },
            tiles: TileView::new(texture_budget),
            placement: Placement::default(),
            layout: None,
            last_view: None,
            display: IccProfile::srgb(),
            fit_level: 0,
            histograms: HistogramAsk::default(),
            compare: Compare::default(),
            before_kept: false,
            whole: WholeScanView::default(),
            trim_grab: None,
            last_rect: None,
        }
    }

    /// Where `image` (a point of the picture on show, in level 0 pixels,
    /// turned) is on screen, in points, as of the last frame.
    #[doc(hidden)]
    pub fn screen_of(&self, image: [f32; 2]) -> Option<egui::Pos2> {
        let (rect, ppp) = self.last_rect?;
        let t = self.placement.transform?;
        Some(pos2(
            rect.min.x + (t.offset[0] + image[0] * t.zoom) / ppp,
            rect.min.y + (t.offset[1] + image[1] * t.zoom) / ppp,
        ))
    }

    /// Whether the whole-scan view is in use.
    #[doc(hidden)]
    pub fn shows_whole_scan(&self) -> bool {
        self.whole.is_kept()
    }

    /// Whether the before picture has been shown and is kept.
    #[doc(hidden)]
    pub fn shows_before(&self) -> bool {
        self.before_kept
    }

    /// Whether the before-and-after split view is open.
    pub fn split(&self) -> bool {
        self.compare.split
    }

    /// The zoom on screen (physical pixels per photo pixel), once a photo
    /// has been shown.
    pub fn zoom(&self) -> Option<f32> {
        self.placement.transform.map(|t| t.zoom)
    }

    /// The viewer's tile generation: it goes up whenever what the tiles
    /// are drawn from changes (the photo, its edits, the screen's profile,
    /// the filtering). Not the photo's own generation (B7).
    pub fn generation(&self) -> u64 {
        self.tiles.generation()
    }

    /// Whether every visible tile was drawn at the right level on the last
    /// frame, those that failed aside (for the `--debug` readout).
    pub fn sharp(&self) -> bool {
        self.tiles.sharp()
    }

    /// Edits drawn in the second up to `now`, and those drawn with a part
    /// missing (for the `--debug` readout).
    pub fn edits_drawn(&self, now: Instant) -> EditsDrawn {
        self.tiles.edits_drawn(now)
    }

    /// The tiles that couldn't be drawn, for the top bar: see
    /// [`TileView::failures_shown`].
    pub fn tile_failures(&self) -> Vec<TileFailure> {
        self.tiles.failures_shown()
    }

    /// The level a fit view of the photo in the current window uses (B7),
    /// as of the last frame drawn: the level the histogram is counted at
    /// (call C10), whatever the zoom. 0 before a photo has been shown.
    pub fn fit_level(&self) -> u8 {
        self.fit_level
    }

    /// The screen's colour profile. A different one starts a new
    /// generation: the tiles are drawn again for it, and the old ones stay
    /// on screen until replaced.
    pub fn set_display(&mut self, profile: IccProfile) {
        self.display = profile;
    }

    /// No photo is open: frees every texture, and tells the worker the
    /// before picture is not wanted.
    pub fn clear(&mut self, worker: &Worker) {
        self.tiles.clear(worker);
        self.placement = Placement::default();
        self.layout = None;
        self.last_view = None;
        self.fit_level = 0;
        self.histograms = HistogramAsk::default();
        // The split view closes with the photo; the divider stays where it
        // was put.
        self.compare.split = false;
        self.before_kept = false;
    }

    /// Draws `photo` in the rest of `ui`, after applying `commands` and the
    /// mouse. `tool` is what a press on the photo is for now, and
    /// `options.clipping` whether the clipping overlay is drawn over the
    /// tiles (Task 12; the overlay is part of the tile request, so a change
    /// of it draws the tiles again).
    ///
    /// `options.held`: `\` is held, so the whole view shows the before picture, and
    /// the tools on the image do nothing (Task 17). In the split view they
    /// act on the right (after) side only.
    ///
    /// Returns the histogram wanted, when the visible tiles of the photo's
    /// document have all just arrived (for the session to ask for, Task
    /// 10), and the place pressed when an eyedropper is in use (Task 12):
    /// at the press, not the release, and never while Space is held (that
    /// pans).
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        photo: &PhotoView<'_>,
        worker: &Worker,
        commands: &[Command],
        tool: ImageTool,
        options: ViewOptions,
    ) -> ViewerOutput {
        let ViewOptions {
            clipping,
            held,
            trim: held_trim,
        } = options;
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = response.rect;
        painter.rect_filled(rect, 0.0, BACKGROUND);
        let ppp = ui.ctx().pixels_per_point();
        let viewport = [rect.width() * ppp, rect.height() * ppp];
        if viewport[0] < 1.0 || viewport[1] < 1.0 {
            return ViewerOutput::default();
        }
        // The film base eyedropper shows the whole scan, untrimmed, by the
        // kept whole-scan view; the saved trim never changes.
        let trimming = tool == ImageTool::Trim;
        let whole_scan = trimming || matches!(tool, ImageTool::Conversion(ConversionDropper::Base));
        // The split view closes while trimming, so before and after are
        // never drawn under different layouts.
        if trimming {
            self.compare.split = false;
            self.before_kept = false;
        }
        if !trimming {
            self.trim_grab = None;
        }
        let whole_doc = match whole_scan {
            true => Some(self.whole.get(photo.state.doc())),
            false => {
                self.whole.release();
                None
            }
        };
        let doc: &Arc<EditDoc> = whole_doc.as_ref().unwrap_or(photo.state.doc());
        let renderer = photo.renderer;
        let (w, h) = renderer.output_size(doc, 0);
        let image = [w, h];
        let fit = ViewTransform::fit(image, viewport);
        let limits = zoom_limits(fit.zoom);

        // A new photo, or a turn: fitted again, older tiles forgotten.
        let layout = Layout {
            photo: photo.generation,
            geometry: doc.geometry.clone(),
            size: image,
            trimming,
        };
        let new_layout = self.layout.as_ref() != Some(&layout);
        if new_layout {
            self.layout = Some(layout);
        }
        let mut moved = false;
        let mut fitted = false;
        let t = self.placement.current(new_layout, fit);

        // Keyboard and toolbar.
        let middle = [viewport[0] / 2.0, viewport[1] / 2.0];
        for command in commands {
            match command {
                Command::Fit => {
                    *t = fit;
                    (fitted, moved) = (true, false);
                }
                Command::ActualPixels => {
                    *t = ViewTransform::actual_pixels(image, viewport);
                    moved = true;
                }
                Command::ZoomIn => {
                    t.zoom_about(middle, clamped_factor(t.zoom, ZOOM_STEP, limits));
                    moved = true;
                }
                Command::ZoomOut => {
                    t.zoom_about(middle, clamped_factor(t.zoom, 1.0 / ZOOM_STEP, limits));
                    moved = true;
                }
                Command::ToggleSplit if trimming => {}
                Command::ToggleSplit => {
                    if self.compare.toggle_split(held) {
                        self.before_kept = false;
                    }
                }
                // The window acts on these; a turn re-fits through the layout.
                Command::Open
                | Command::RotateCw
                | Command::RotateCcw
                | Command::Undo
                | Command::Redo
                | Command::Export
                | Command::ShowPanel(_) => {}
            }
        }

        // The wheel and pinch zoom about the pointer; Space-drag and
        // middle-drag pan.
        if let Some(at) = response.hover_pos() {
            let cursor = [(at.x - rect.min.x) * ppp, (at.y - rect.min.y) * ppp];
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            let factor = wheel_factor(scroll) * pinch;
            if factor != 1.0 {
                t.zoom_about(cursor, clamped_factor(t.zoom, factor, limits));
                moved = true;
            }
        }
        let space = ui.input(|i| i.key_down(egui::Key::Space));
        if space && response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        if response.dragged_by(PointerButton::Middle)
            || (space && response.dragged_by(PointerButton::Primary))
        {
            let d = response.drag_delta();
            if d != egui::Vec2::ZERO {
                t.pan([d.x * ppp, d.y * ppp]);
                moved = true;
            }
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        let t = *t;
        if moved {
            self.placement.moved();
        } else if fitted {
            self.placement.fit(t);
        }

        // Nearest filtering at 100% and above, linear below; a change of
        // either starts a new generation, as an edit does.
        let linear = t.zoom < 1.0;
        let levels = photo.scan.level_count();
        self.fit_level = level_for(fit.zoom, levels);
        let visible = |level: u8| visible_tiles(renderer, doc, &t, viewport, level);
        let view_moved = self.last_view != Some((t, viewport));
        self.last_view = Some((t, viewport));
        // Before and after are never drawn under different layouts.
        let shown = match whole_scan {
            true => Shown::After,
            false => self.compare.shown(held),
        };
        let before = before_use(shown, &mut self.before_kept);
        let outcome = self.tiles.frame(
            &FrameInput {
                now: Instant::now(),
                key: DrawKey {
                    photo: photo.generation,
                    version: photo.state.current_version(),
                    display: self.display.hash(),
                    linear,
                    clipping,
                },
                doc,
                renderer: Arc::downgrade(renderer),
                display: &self.display,
                new_layout,
                moved: view_moved,
                level: level_for(t.zoom, levels),
                levels,
                visible: &visible,
                uploads: UPLOADS_PER_FRAME,
                before,
            },
            worker,
            &mut self.textures,
        );
        // Once the visible tiles of a document have arrived, its histogram
        // is wanted, at the fit level.
        let wanted = self
            .histograms
            .after_frame(&outcome, doc)
            // The whole scan's histogram is not the photo's.
            .filter(|_| !whole_scan)
            .map(|doc| HistogramFor {
                photo: photo.state.photo,
                opening: photo.generation,
                version: photo.state.current_version(),
                doc,
                level: self.fit_level,
            });
        if let Some(after) = outcome.repaint_after {
            ui.ctx().request_repaint_after(after);
        }
        let level_size = |level: u8| {
            let (lw, lh) = renderer.output_size(doc, level);
            [lw, lh]
        };

        // Screen edges in points. Snapping is to whole physical pixels of
        // the window, so equal edges stay equal (M2).
        let snap = !linear;
        let to_points = |r: [f32; 4]| {
            let at = |origin: f32, v: f32| {
                let px = origin * ppp + v;
                (if snap { px.round() } else { px }) / ppp
            };
            Rect::from_min_max(
                pos2(at(rect.min.x, r[0]), at(rect.min.y, r[1])),
                pos2(at(rect.min.x, r[2]), at(rect.min.y, r[3])),
            )
        };
        let draw = |painter: &egui::Painter, id: TileId, handle: &egui::TextureHandle| {
            let [tw, th] = tile_size(id, level_size(id.level));
            let origin = level_origin_of(renderer, doc, id.level);
            let screen = t.tile_screen_rect(id.level, origin, id.tx, id.ty, tw, th, false);
            let [u0, v0, u1, v1] = ViewTransform::tile_uv_rect(tw, th);
            painter.image(
                handle.id(),
                to_points(screen),
                Rect::from_min_max(pos2(u0, v0), pos2(u1, v1)),
                Color32::WHITE,
            );
        };

        // The divider, in the split view: a thin strip that is dragged. It
        // is on a whole physical pixel, so the two sides meet without a
        // seam.
        let mut divider_x = self.compare.divider_x(rect);
        let mut divider_busy = false;
        if shown == Shown::Split {
            let strip = Rect::from_min_max(
                pos2(divider_x - DIVIDER_GRAB, rect.min.y),
                pos2(divider_x + DIVIDER_GRAB, rect.max.y),
            );
            let handle = ui.interact(strip, ui.scope_id().with("split divider"), Sense::drag());
            if handle.hovered() || handle.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            }
            if handle.dragged()
                && let Some(at) = handle.interact_pointer_pos()
            {
                self.compare.drag_to(at.x, rect);
            }
            divider_busy = handle.hovered() || handle.dragged();
            divider_x = self.compare.divider_x(rect);
            divider_x = (divider_x * ppp).round() / ppp;
        }

        // Each part of the view from its own stream; the before side is
        // never painted from the after stream, nor the after from the
        // before.
        for (stream, clip) in sides(shown, rect, divider_x) {
            let painter = painter.with_clip_rect(clip);
            let ids = match stream {
                Stream::After => &outcome.draw,
                Stream::Before => &outcome.draw_before,
            };
            for id in ids {
                if let Some(handle) = self.tiles.texture_of(stream, *id) {
                    draw(&painter, *id, handle);
                }
            }
        }
        if shown == Shown::Split {
            let line = Stroke::new(2.0, Color32::from_white_alpha(200));
            painter.line_segment(
                [pos2(divider_x, rect.min.y), pos2(divider_x, rect.max.y)],
                line,
            );
            painter.circle(
                pos2(divider_x, rect.center().y),
                9.0,
                Color32::from_black_alpha(160),
                line,
            );
            badge(
                &painter,
                pos2(divider_x - 8.0, rect.min.y + 8.0),
                Align2::RIGHT_TOP,
                "Before",
            );
            badge(
                &painter,
                pos2(divider_x + 8.0, rect.min.y + 8.0),
                Align2::LEFT_TOP,
                "After",
            );
        } else if shown == Shown::Before {
            badge(
                &painter,
                pos2(rect.min.x + 8.0, rect.min.y + 8.0),
                Align2::LEFT_TOP,
                "Before",
            );
        }
        self.placement.transform = Some(t);
        self.last_rect = Some((rect, ppp));

        // The trim, as a dimmed outline on the whole scan: the saved one
        // for the film base eyedropper, the one being made for the trim
        // tool, which also has its handles.
        let scan_size = (photo.scan.level0.width, photo.scan.level0.height);
        let outline = match trimming {
            true => held_trim,
            false => photo.state.doc().geometry.trim.filter(|_| whole_scan),
        };
        let mut trim_out = None;
        if let Some(trim) = outline {
            let seen = trim_tool::seen(&doc.geometry, trim, scan_size);
            let at = |i: usize, v: i64| t.offset[i] + v as f32 * t.zoom;
            let inner = to_points([
                at(0, seen[0]),
                at(1, seen[1]),
                at(0, seen[2]),
                at(1, seen[3]),
            ]);
            let dim = Color32::from_black_alpha(130);
            for part in [
                Rect::from_min_max(rect.min, pos2(rect.max.x, inner.min.y)),
                Rect::from_min_max(pos2(rect.min.x, inner.max.y), rect.max),
                Rect::from_min_max(
                    pos2(rect.min.x, inner.min.y),
                    pos2(inner.min.x, inner.max.y),
                ),
                Rect::from_min_max(
                    pos2(inner.max.x, inner.min.y),
                    pos2(rect.max.x, inner.max.y),
                ),
            ] {
                let part = part.intersect(rect);
                if part.is_positive() {
                    painter.rect_filled(part, 0.0, dim);
                }
            }
            painter.rect_stroke(
                inner,
                0.0,
                Stroke::new(1.5, Color32::from_white_alpha(220)),
                egui::StrokeKind::Middle,
            );
            if trimming {
                // The handles: the corners and the middles of the edges.
                let (cx, cy) = (inner.center().x, inner.center().y);
                for p in [
                    inner.left_top(),
                    inner.right_top(),
                    inner.left_bottom(),
                    inner.right_bottom(),
                    pos2(cx, inner.min.y),
                    pos2(cx, inner.max.y),
                    pos2(inner.min.x, cy),
                    pos2(inner.max.x, cy),
                ] {
                    let square =
                        Rect::from_center_size(p, vec2(TRIM_HANDLE * 2.0, TRIM_HANDLE * 2.0));
                    painter.rect_filled(square, 1.0, Color32::WHITE);
                    painter.rect_stroke(
                        square,
                        1.0,
                        Stroke::new(1.0, Color32::BLACK),
                        egui::StrokeKind::Middle,
                    );
                }
                // A press on a handle moves it; Space-drag and middle-drag
                // pan instead (a middle press is not the primary button's).
                let (pressed, down, latest) = ui.input(|i| {
                    (
                        i.pointer.button_pressed(PointerButton::Primary),
                        i.pointer.button_down(PointerButton::Primary),
                        i.pointer.latest_pos(),
                    )
                });
                let to_seen = |p: egui::Pos2| {
                    [
                        ((p.x - rect.min.x) * ppp - t.offset[0]) / t.zoom,
                        ((p.y - rect.min.y) * ppp - t.offset[1]) / t.zoom,
                    ]
                };
                let screen = [inner.min.x, inner.min.y, inner.max.x, inner.max.y];
                // Space pans: a handle held when it goes down is let go, so
                // it does not jump when Space is let go again.
                if !down || space {
                    self.trim_grab = None;
                }
                if pressed
                    && !space
                    && let Some(at) = response.hover_pos()
                    && let Some(handle) = trim_tool::hit(screen, [at.x, at.y], TRIM_REACH)
                {
                    let edge = trim_tool::edge_at(seen, handle);
                    let p = to_seen(at);
                    self.trim_grab = Some((handle, [edge[0] as f32 - p[0], edge[1] as f32 - p[1]]));
                }
                if let (Some((handle, offset)), Some(at), false) = (self.trim_grab, latest, space) {
                    let p = to_seen(at);
                    let to = [
                        (p[0] + offset[0]).round() as i64,
                        (p[1] + offset[1]).round() as i64,
                    ];
                    let size = (image[0], image[1]);
                    let new = trim_tool::unturned(
                        &doc.geometry,
                        trim_tool::moved(seen, handle, to, size),
                        scan_size,
                    );
                    if new != trim {
                        trim_out = Some(new);
                    }
                }
                let over = match self.trim_grab {
                    Some((handle, _)) => Some(handle),
                    None => response
                        .hover_pos()
                        .filter(|_| !space)
                        .and_then(|at| trim_tool::hit(screen, [at.x, at.y], TRIM_REACH)),
                };
                if let Some(handle) = over {
                    ui.ctx().set_cursor_icon(match handle {
                        Handle::Left | Handle::Right => CursorIcon::ResizeHorizontal,
                        Handle::Top | Handle::Bottom => CursorIcon::ResizeVertical,
                        Handle::TopLeft | Handle::BottomRight => CursorIcon::ResizeNwSe,
                        Handle::TopRight | Handle::BottomLeft => CursorIcon::ResizeNeSw,
                    });
                }
            }
        }

        // An image tool in use (an eyedropper, or the on-image curve point):
        // the cursor says so, and a press on the photo asks for a sample
        // there. Whatever the tool, the pixel under the pointer is told, for
        // the curve marker (Task 14).
        let mut click = None;
        let mut click_source = None;
        let mut missed = false;
        let mut hover = None;
        // Only the after picture takes them: not while `\` is held, not on
        // the before side of the split, nor on its divider.
        let on_after = |at: egui::Pos2| match shown {
            Shown::After => true,
            Shown::Before => false,
            Shown::Split => at.x >= divider_x + DIVIDER_GRAB && !divider_busy,
        };
        let pressed = ui.input(|i| i.pointer.button_pressed(PointerButton::Primary));
        if !space && let Some(at) = response.hover_pos().filter(|at| on_after(*at)) {
            let screen = [(at.x - rect.min.x) * ppp, (at.y - rect.min.y) * ppp];
            let scan = [photo.scan.level0.width, photo.scan.level0.height];
            let under = click_on_image(&t, screen, scan, &doc.geometry, level_for(t.zoom, levels));
            if matches!(
                tool,
                ImageTool::Eyedropper { .. } | ImageTool::Conversion(_) | ImageTool::CurvePoint
            ) {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
                if pressed {
                    click = under;
                    click_source = source_under(&t, screen, scan, &doc.geometry);
                    // A press beside the picture: the window says so for
                    // the conversion eyedroppers.
                    missed = under.is_none() && matches!(tool, ImageTool::Conversion(_));
                }
            }
            // The curve marker is off while the whole scan shows.
            hover = under.filter(|_| !whole_scan);
        }
        // A whole drag up the picture: its height on screen, and no more
        // than the space it is shown in (decision 120).
        let span = (image[1] as f32 * t.zoom / ppp).min(rect.height());
        ViewerOutput {
            wanted,
            click,
            click_source,
            hover,
            span,
            trim: trim_out,
            missed,
        }
    }
}

/// What the window asks of the viewer each frame, besides the tool.
#[derive(Clone, Copy, Debug, Default)]
pub struct ViewOptions {
    /// The clipping overlay is drawn over the tiles (Task 12).
    pub clipping: bool,
    /// `\` is held (Task 17).
    pub held: bool,
    /// The trim being made, while the trim tool is in use (Task 12).
    pub trim: Option<Trim>,
}

/// What a frame of the viewer asks of the window.
#[derive(Debug, Default)]
pub struct ViewerOutput {
    /// The histogram wanted: see [`Viewer::show`].
    pub wanted: Option<HistogramFor>,
    /// Where the photo was pressed for an image tool.
    pub click: Option<ImageClick>,
    /// The level 0 source pixel (unturned) of `click`: the film base
    /// eyedropper's, which is placed in the whole scan.
    pub click_source: Option<[u32; 2]>,
    /// The pixel under the pointer, when it is over the photo (not while
    /// Space is held, which pans).
    pub hover: Option<ImageClick>,
    /// The photo's height on screen, in points, no more than the viewer's:
    /// what a drag up the picture is measured against.
    pub span: f32,
    /// The trim after this frame's drag of a handle, when it moved
    /// (Task 12).
    pub trim: Option<Trim>,
    /// A press with a conversion eyedropper that was not on the picture.
    pub missed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::before_after::{Compare, HeldKey, Shown, Stream, sides};
    use eframe::egui::{Context, Event, Key, Modifiers, RawInput};

    fn fit_for(viewport: [f32; 2]) -> ViewTransform {
        ViewTransform::fit([2272, 1511], viewport)
    }

    #[test]
    fn a_fitted_photo_follows_the_viewport() {
        let mut p = Placement::default();
        assert_eq!(
            *p.current(true, fit_for([1000.0, 400.0])),
            fit_for([1000.0, 400.0])
        );
        // The space changed (a banner went, the window was resized, the
        // first frame was measured too small): still fitted, to the new
        // space.
        assert_eq!(
            *p.current(false, fit_for([1500.0, 1000.0])),
            fit_for([1500.0, 1000.0])
        );
    }

    #[test]
    fn a_view_the_user_chose_is_kept() {
        let mut p = Placement::default();
        p.current(true, fit_for([1000.0, 400.0]))
            .zoom_about([10.0, 10.0], 2.0);
        p.moved();
        let chosen = *p.current(false, fit_for([1000.0, 400.0]));
        assert_eq!(*p.current(false, fit_for([1500.0, 1000.0])), chosen);
        // Fit, or another photo or a turn, fits again.
        p.fit(fit_for([1500.0, 1000.0]));
        assert_eq!(
            *p.current(false, fit_for([900.0, 900.0])),
            fit_for([900.0, 900.0])
        );
        p.moved();
        assert_eq!(
            *p.current(true, fit_for([800.0, 800.0])),
            fit_for([800.0, 800.0])
        );
    }

    fn id(level: u8, tx: u32, ty: u32) -> TileId {
        TileId { level, tx, ty }
    }

    #[test]
    fn zoom_is_limited_to_a_quarter_of_fit_and_sixteen_times() {
        assert_eq!(zoom_limits(0.2), (0.05, 16.0));
        // A photo so small that it fits at more than 16×.
        assert_eq!(zoom_limits(20.0), (5.0, 20.0));
        let limits = (0.05, 16.0);
        assert_eq!(clamped_factor(1.0, 2.0, limits), 2.0);
        assert_eq!(clamped_factor(10.0, 2.0, limits), 1.6);
        assert!((clamped_factor(0.1, 0.25, limits) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn scrolling_up_zooms_in_and_back_down_returns() {
        let up = wheel_factor(50.0);
        assert!(up > 1.1 && up < 1.2, "{up}");
        assert!((up * wheel_factor(-50.0) - 1.0).abs() < 1e-6);
        assert_eq!(wheel_factor(0.0), 1.0);
    }

    #[test]
    fn level_rect_covers_the_image_rect() {
        // Level 2 of a 4500 × 3000 image is 1125 × 750.
        assert_eq!(
            level_rect([0, 0, 4500, 3000], 2, [1125, 750], [0, 0]),
            [0, 0, 1125, 750]
        );
        // A part pixel at either end is included.
        assert_eq!(
            level_rect([5, 6, 11, 13], 2, [1125, 750], [0, 0]),
            [1, 1, 3, 4]
        );
        // Never past the level's own size (levels round odd sizes up).
        assert_eq!(
            level_rect([0, 0, 4501, 3001], 1, [2251, 1501], [0, 0]),
            [0, 0, 2251, 1501]
        );
        assert_eq!(level_rect([0, 0, 0, 0], 3, [10, 10], [0, 0]), [0, 0, 0, 0]);
    }

    #[test]
    fn tiles_near_the_middle_come_first() {
        // At 100%, the image's origin at the screen's, a 1500 × 1100
        // viewport: its middle, (750, 550), is in tile (1, 1).
        let t = ViewTransform {
            zoom: 1.0,
            offset: [0.0, 0.0],
        };
        let mut ids = vec![
            id(0, 0, 0),
            id(0, 2, 0),
            id(0, 1, 1),
            id(0, 0, 1),
            id(0, 2, 1),
        ];
        nearest_centre_first(&mut ids, &t, [0, 0], [1500.0, 1100.0]);
        assert_eq!(ids[0], id(0, 1, 1));
        assert_eq!(ids.len(), 5);
    }

    #[test]
    fn coarser_tiles_cover_the_same_place() {
        assert_eq!(
            coarser(id(0, 5, 3), 4),
            [id(1, 2, 1), id(2, 1, 0), id(3, 0, 0)]
        );
        assert!(coarser(id(3, 0, 0), 4).is_empty());
    }

    /// A frame that started `started` (generation, document) and resolved
    /// `resolved` (generation, failed).
    fn frame(started: &[(u64, &Arc<EditDoc>)], resolved: Option<(u64, bool)>) -> FrameOutcome {
        use crate::view::pacing::{Resolved, Started};
        FrameOutcome {
            started: started
                .iter()
                .map(|(generation, doc)| Started {
                    generation: *generation,
                    doc: Arc::clone(doc),
                    level: 0,
                    edit: false,
                })
                .collect(),
            resolved: resolved.map(|(generation, failed)| Resolved {
                generation,
                failed,
                took: std::time::Duration::ZERO,
            }),
            ..FrameOutcome::default()
        }
    }

    /// The document a histogram is wished for after each of `frames`.
    fn wished(
        ask: &mut HistogramAsk,
        frame: FrameOutcome,
        current: &Arc<EditDoc>,
    ) -> Option<Arc<EditDoc>> {
        ask.after_frame(&frame, current)
    }

    /// The histogram is wished for once the visible tiles of a document
    /// have arrived: the document of the generation resolved, which may
    /// have started frames before; not when a tile failed, nor when the
    /// document has moved on since. (Whether to ask the worker again, B7,
    /// is the session's: `tests/histogram.rs`.)
    #[test]
    fn the_document_whose_tiles_arrived_is_wished_for() {
        let mut ask = HistogramAsk::default();
        let a = Arc::new(EditDoc::default());
        assert!(wished(&mut ask, frame(&[(1, &a)], None), &a).is_none());
        let doc = wished(&mut ask, frame(&[], Some((1, false))), &a).unwrap();
        assert!(Arc::ptr_eq(&doc, &a));
        // Started and resolved in one frame.
        let doc = wished(&mut ask, frame(&[(2, &a)], Some((2, false))), &a).unwrap();
        assert!(Arc::ptr_eq(&doc, &a));

        // Resolved with a tile that failed.
        let b = Arc::new(EditDoc::default());
        assert!(wished(&mut ask, frame(&[(3, &b)], Some((3, true))), &b).is_none());
        assert!(wished(&mut ask, frame(&[(4, &b)], Some((4, false))), &b).is_some());

        // Resolved after the document moved on; then, in one frame, the
        // waiting document is started, and resolved in the next.
        let c = Arc::new(EditDoc::default());
        let d = Arc::new(EditDoc::default());
        assert!(wished(&mut ask, frame(&[(5, &c)], None), &c).is_none());
        assert!(wished(&mut ask, frame(&[(6, &d)], Some((5, false))), &d).is_none());
        let doc = wished(&mut ask, frame(&[], Some((6, false))), &d).unwrap();
        assert!(Arc::ptr_eq(&doc, &d));
    }

    #[test]
    fn a_press_gives_the_pixel_of_the_level_on_screen() {
        let t = ViewTransform::actual_pixels([4500, 3000], [1200.0, 900.0]);
        let click =
            |screen, level| click_on_image(&t, screen, [4500, 3000], &Geometry::default(), level);
        // The middle of the viewport is the middle of the image.
        assert_eq!(
            click([600.0, 450.0], 0),
            Some(ImageClick {
                level: 0,
                at: [2250, 1500]
            })
        );
        // At level 2 the same place is a quarter as far in.
        assert_eq!(
            click([600.7, 450.9], 2),
            Some(ImageClick {
                level: 2,
                at: [562, 375]
            })
        );
        // The first and the last pixel of the image.
        let corner = t.offset;
        assert_eq!(
            click([corner[0] + 0.2, corner[1] + 0.2], 0).map(|c| c.at),
            Some([0, 0])
        );
        let end = [corner[0] + 4499.9, corner[1] + 2999.9];
        assert_eq!(click(end, 0).map(|c| c.at), Some([4499, 2999]));
    }

    /// The level pixel holding the level-0 source pixel under a press, for
    /// every turn and level: found by brute force from the pyramid's sizes
    /// (each level is the size before it, halved and rounded up).
    #[test]
    fn a_press_gives_the_level_pixel_holding_the_clicked_pixel_after_a_turn() {
        for (src_w, src_h) in [(5u32, 3u32), (7, 5), (6, 4), (9, 7)] {
            for turns in 0..4u8 {
                let geometry = Geometry {
                    quarter_turns: turns,
                    ..Default::default()
                };
                let (ow, oh) = geometry.output_size(src_w, src_h);
                let t = ViewTransform::actual_pixels([ow, oh], [100.0, 100.0]);
                for level in 1..=2u8 {
                    let (lw, lh) = (src_w.div_ceil(1 << level), src_h.div_ceil(1 << level));
                    let (low, loh) = geometry.output_size(lw, lh);
                    for y in 0..oh {
                        for x in 0..ow {
                            let screen =
                                [t.offset[0] + x as f32 + 0.5, t.offset[1] + y as f32 + 0.5];
                            let got = click_on_image(&t, screen, [src_w, src_h], &geometry, level)
                                .unwrap()
                                .at;
                            let (sx, sy) = geometry.source_of(x, y, src_w, src_h);
                            let held = (sx >> level, sy >> level);
                            let want = (0..low)
                                .flat_map(|lx| (0..loh).map(move |ly| (lx, ly)))
                                .find(|&(lx, ly)| geometry.source_of(lx, ly, lw, lh) == held)
                                .unwrap();
                            assert_eq!(
                                (got[0], got[1]),
                                want,
                                "{src_w}x{src_h}, {turns} turns, level {level}, click {x},{y}"
                            );
                        }
                    }
                }
            }
        }
    }

    /// A press with a trim, at every turn and level: the level pixel that
    /// holds the clicked scan pixel (the nearest kept one where the level
    /// rounds the trim inward), in the level's own trimmed picture; and
    /// nothing outside the trimmed picture, though still on the scan.
    /// The film base eyedropper's click, on the whole scan, at every turn:
    /// the level 0 source pixel under the pointer, whatever the turn, even
    /// where a trim would have cut it away.
    #[test]
    fn a_press_on_the_whole_scan_gives_the_source_pixel_at_every_turn() {
        for (src_w, src_h) in [(7u32, 5u32), (6, 4), (160, 128)] {
            for turns in 0..4u8 {
                let geometry = Geometry {
                    quarter_turns: turns,
                    trim: None,
                };
                let (out_w, out_h) = geometry.output_size(src_w, src_h);
                let t = ViewTransform::actual_pixels([out_w, out_h], [900.0, 700.0]);
                for sy in 0..src_h {
                    for sx in 0..src_w {
                        let (ox, oy) = geometry.output_of(sx, sy, src_w, src_h);
                        let screen = [
                            t.offset[0] + (ox as f32 + 0.5) * t.zoom,
                            t.offset[1] + (oy as f32 + 0.5) * t.zoom,
                        ];
                        assert_eq!(
                            source_under(&t, screen, [src_w, src_h], &geometry),
                            Some([sx, sy]),
                            "turn {turns} pixel {sx},{sy}"
                        );
                    }
                }
                // Off the picture is nothing.
                assert_eq!(
                    source_under(
                        &t,
                        [t.offset[0] - 1.0, t.offset[1]],
                        [src_w, src_h],
                        &geometry
                    ),
                    None
                );
            }
        }
    }

    #[test]
    fn a_press_with_a_trim_gives_the_level_pixel_inside_the_trimmed_picture() {
        let scan = (137u32, 111u32);
        let trim = pe_engine::Trim {
            x0: 3,
            y0: 5,
            x1: 131,
            y1: 107,
        };
        for turns in 0..4u8 {
            let geometry = Geometry {
                quarter_turns: turns,
                trim: Some(trim),
            };
            let p0 = geometry.placed(scan, 0, scan);
            let (ow, oh) = p0.output_size();
            assert_eq!(
                (ow, oh),
                if turns % 2 == 1 {
                    (102, 128)
                } else {
                    (128, 102)
                }
            );
            let t = ViewTransform::actual_pixels([ow, oh], [300.0, 300.0]);
            for level in 0..=2u8 {
                let size = (scan.0.div_ceil(1 << level), scan.1.div_ceil(1 << level));
                let pn = geometry.placed(scan, level, size);
                let (low, loh) = pn.output_size();
                let (kx0, ky0, kx1, ky1) = pn.kept();
                for y in 0..oh {
                    for x in 0..ow {
                        let screen = [t.offset[0] + x as f32 + 0.5, t.offset[1] + y as f32 + 0.5];
                        let got = click_on_image(&t, screen, [scan.0, scan.1], &geometry, level)
                            .unwrap()
                            .at;
                        let (sx, sy) = p0.source_of(x, y);
                        let held = (
                            (sx >> level).clamp(kx0, kx1 - 1),
                            (sy >> level).clamp(ky0, ky1 - 1),
                        );
                        let want = (0..low)
                            .flat_map(|lx| (0..loh).map(move |ly| (lx, ly)))
                            .find(|&(lx, ly)| pn.source_of(lx, ly) == held)
                            .unwrap();
                        assert_eq!(
                            (got[0], got[1]),
                            want,
                            "{turns} turns, level {level}, click {x},{y}"
                        );
                        assert!(got[0] < low && got[1] < loh);
                    }
                }
                // On the scan but past the trimmed picture: not on the photo.
                let past = [t.offset[0] + ow as f32 + 0.5, t.offset[1] + 3.0];
                assert_eq!(
                    click_on_image(&t, past, [scan.0, scan.1], &geometry, level),
                    None
                );
                let before = [t.offset[0] - 0.5, t.offset[1] + 3.0];
                assert_eq!(
                    click_on_image(&t, before, [scan.0, scan.1], &geometry, level),
                    None
                );
            }
        }
    }

    /// With an off-grid trim, a level drawn from the fit and the sharp level
    /// that follows put a feature at the same place on screen (A17): at
    /// every level, at the zoom where its pixels are one screen pixel, the
    /// centre of each level pixel is where the centre of the scan pixels it
    /// holds is at level 0. The scan pixels' places at level 0 are worked
    /// out from the whole scan turned, not from `Placed`, so the one-pixel
    /// level that reaches past a small trim is held to it too.
    #[test]
    fn the_viewer_lines_up_levels_with_a_trim() {
        let trim = |x0, y0, x1, y1| pe_engine::Trim { x0, y0, x1, y1 };
        let cases = [
            // Off the grid.
            ((3001u32, 2003u32), trim(37, 53, 2890, 1951)),
            // The smallest trim, off the grid, on a long strip: the deep
            // levels keep one pixel that holds the trim's middle.
            ((23651, 3000), trim(70, 70, 134, 134)),
            ((23651, 3000), trim(23001, 2801, 23065, 2865)),
            // Touching the far edge of an odd scan.
            ((3001, 2003), trim(101, 77, 3001, 2003)),
            ((4097, 1025), trim(5, 3, 4097, 1025)),
        ];
        for (scan, trim) in cases {
            for turns in 0..4u8 {
                lines_up(scan, trim, turns);
            }
        }
    }

    fn lines_up(scan: (u32, u32), trim: pe_engine::Trim, turns: u8) {
        let geometry = Geometry {
            quarter_turns: turns,
            trim: Some(trim),
        };
        let whole = Geometry {
            quarter_turns: turns,
            ..Default::default()
        };
        // Where the whole turned scan puts a pixel, relative to the kept
        // part's own corner (the smaller end of its two corners).
        let turned = |x: u32, y: u32| {
            let at = |x, y| {
                let (a, b) = whole.output_of(x, y, scan.0, scan.1);
                (i64::from(a), i64::from(b))
            };
            let (c1, c2) = (at(trim.x0, trim.y0), at(trim.x1 - 1, trim.y1 - 1));
            let (p, q) = at(x, y);
            (p - c1.0.min(c2.0), q - c1.1.min(c2.1))
        };
        let p0 = geometry.placed(scan, 0, scan);
        let mut level = 1u8;
        loop {
            let step = 1u32 << level;
            let size = (scan.0.div_ceil(step), scan.1.div_ceil(step));
            let pn = geometry.placed(scan, level, size);
            let origin = level_origin(&geometry, &p0, &pn, level, [size.0, size.1]);
            let (lw, lh) = pn.output_size();
            let t = ViewTransform {
                zoom: 1.0 / step as f32,
                offset: [13.37, 7.5],
            };
            // The screen position of the top-left corner of level pixel (x, y).
            let corner = |x: u32, y: u32| {
                let r = t.tile_screen_rect(level, origin, 0, 0, x, y, false);
                [r[2], r[3]]
            };
            for oy in [0, 1, lh / 2, lh - 1].into_iter().filter(|&v| v < lh) {
                for ox in [0, 1, lw / 2, lw - 1].into_iter().filter(|&v| v < lw) {
                    let (a, b) = (corner(ox, oy), corner(ox + 1, oy + 1));
                    let level_centre = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                    // The same scan pixels at level 0: their mean centre.
                    let (sx, sy) = pn.source_of(ox, oy);
                    let (mut cx, mut cy, mut n) = (0.0f64, 0.0f64, 0.0f64);
                    for y in sy * step..((sy + 1) * step).min(scan.1) {
                        for x in sx * step..((sx + 1) * step).min(scan.0) {
                            let (px, py) = turned(x, y);
                            cx += px as f64 + 0.5;
                            cy += py as f64 + 0.5;
                            n += 1.0;
                        }
                    }
                    let base = [
                        t.offset[0] + (cx / n) as f32 * t.zoom,
                        t.offset[1] + (cy / n) as f32 * t.zoom,
                    ];
                    assert!(
                        (level_centre[0] - base[0]).abs() <= 0.5
                            && (level_centre[1] - base[1]).abs() <= 0.5,
                        "{scan:?} {trim:?}, {turns} turns, level {level}, pixel {ox},{oy}: \
                         {level_centre:?} against {base:?}"
                    );
                }
            }
            // The last real level is the first at most 512 px on a side.
            if size.0.max(size.1) <= 512 {
                break;
            }
            level += 1;
        }
    }

    /// With no trim the levels sit as they always did.
    #[test]
    fn a_level_without_a_trim_has_no_origin_shift() {
        let scan = (3001u32, 2003u32);
        for turns in 0..4u8 {
            let geometry = Geometry {
                quarter_turns: turns,
                ..Default::default()
            };
            let p0 = geometry.placed(scan, 0, scan);
            let size = (scan.0.div_ceil(4), scan.1.div_ceil(4));
            let pn = geometry.placed(scan, 2, size);
            assert_eq!(
                level_origin(&geometry, &p0, &pn, 2, [size.0, size.1]),
                [0, 0]
            );
        }
    }

    /// The visible part of a level is found from where its pixels sit, so a
    /// shifted level still covers what is on screen.
    #[test]
    fn level_rect_follows_the_origin_shift() {
        // Level 2 pixel i spans image pixels 4i + 3 up to 4i + 7.
        assert_eq!(
            level_rect([10, 0, 20, 4], 2, [1125, 750], [3, 3]),
            [1, 0, 5, 1]
        );
        // A deep level that starts before the corner is held to the level.
        assert_eq!(
            level_rect([0, 0, 4, 4], 2, [10, 10], [-3, -3]),
            [0, 0, 2, 2]
        );
    }

    #[test]
    fn a_press_off_the_image_samples_nothing() {
        let t = ViewTransform::actual_pixels([4500, 3000], [1200.0, 900.0]);
        let off = |screen| click_on_image(&t, screen, [4500, 3000], &Geometry::default(), 0);
        let corner = t.offset;
        assert_eq!(off([corner[0] - 0.5, corner[1] + 10.0]), None);
        assert_eq!(off([corner[0] + 10.0, corner[1] - 0.5]), None);
        assert_eq!(off([corner[0] + 4500.0, corner[1] + 10.0]), None);
        assert_eq!(off([corner[0] + 10.0, corner[1] + 3000.0]), None);
        // A fitted photo has a margin round it.
        let fit = ViewTransform::fit([4500, 3000], [1200.0, 900.0]);
        assert_eq!(
            click_on_image(&fit, [3.0, 3.0], [4500, 3000], &Geometry::default(), 2),
            None
        );
        assert!(
            click_on_image(&fit, [600.0, 450.0], [4500, 3000], &Geometry::default(), 2).is_some()
        );
    }

    #[test]
    fn edge_tiles_are_smaller() {
        assert_eq!(tile_size(id(0, 0, 0), [1100, 700]), [TILE, TILE]);
        assert_eq!(tile_size(id(0, 2, 1), [1100, 700]), [76, 188]);
    }

    // ------------------------------------------ before and after

    fn key_event(key: Key, pressed: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    /// One real pass with `events`: whether `\` is held after it.
    fn held_after(ctx: &Context, key: &mut HeldKey, events: Vec<Event>, typing: bool) -> bool {
        ctx.begin_pass(RawInput {
            events,
            ..RawInput::default()
        });
        let held = ctx.input(|i| key.update(i, typing));
        ctx.end_pass().textures_delta.clear();
        held
    }

    fn shift(on: bool) -> Event {
        Event::ModifiersChanged(match on {
            true => Modifiers::SHIFT,
            false => Modifiers::NONE,
        })
    }

    /// A key event as a Mac reports it: its logical key, and the physical
    /// key it came from.
    fn key_from(key: Key, physical: Option<Key>, pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: physical,
            pressed,
            repeat: false,
            modifiers,
        }
    }

    /// Holding `\` shows the before side; letting go shows the after side
    /// (or the split) in the very same frame, with nothing to wait for. It
    /// is a key held, not a command, and is ignored while typing.
    #[test]
    fn releasing_the_key_shows_after_at_once() {
        let ctx = Context::default();
        let mut key = HeldKey::default();
        let plain = Compare::default();
        let split = Compare {
            split: true,
            ..Compare::default()
        };
        assert!(!held_after(&ctx, &mut key, vec![], false));
        assert_eq!(plain.shown(false), Shown::After);

        let held = held_after(&ctx, &mut key, vec![key_event(Key::Backslash, true)], false);
        assert!(held);
        assert_eq!(plain.shown(held), Shown::Before);
        assert_eq!(split.shown(held), Shown::Before, "the whole view");
        // Still down on the next frames.
        assert!(held_after(&ctx, &mut key, vec![], false));

        let held = held_after(
            &ctx,
            &mut key,
            vec![key_event(Key::Backslash, false)],
            false,
        );
        assert!(!held);
        assert_eq!(plain.shown(held), Shown::After);
        assert_eq!(split.shown(held), Shown::Split);

        // A text field has the keyboard: the key is the field's.
        assert!(!held_after(
            &ctx,
            &mut key,
            vec![key_event(Key::Backslash, true)],
            true
        ));
        held_after(
            &ctx,
            &mut key,
            vec![key_event(Key::Backslash, false)],
            false,
        );

        // With Shift down it is the split view's key, not this one.
        let shifted = key_from(Key::Backslash, None, true, Modifiers::SHIFT);
        assert!(!held_after(
            &ctx,
            &mut key,
            vec![shift(true), shifted],
            false
        ));
        held_after(
            &ctx,
            &mut key,
            vec![key_event(Key::Backslash, false), shift(false)],
            false,
        );
    }

    /// Hold `\`, press Shift, let go of `\` (a Mac reports that release as
    /// the pipe key, so egui's own list of keys down keeps Backslash), let
    /// go of Shift: the view is back on the after picture, not stuck.
    #[test]
    fn the_key_never_sticks_when_shift_changes_the_release() {
        let ctx = Context::default();
        let mut key = HeldKey::default();
        let back = Some(Key::Backslash);
        assert!(held_after(
            &ctx,
            &mut key,
            vec![key_event(Key::Backslash, true)],
            false
        ));
        assert!(held_after(&ctx, &mut key, vec![shift(true)], false));
        let release = key_from(Key::Pipe, back, false, Modifiers::SHIFT);
        assert!(!held_after(&ctx, &mut key, vec![release], false));
        assert!(!held_after(&ctx, &mut key, vec![shift(false)], false));
        assert!(!held_after(&ctx, &mut key, vec![], false));

        // A press known only by its physical key still holds, and a release
        // by the physical key lets go.
        let press = key_from(Key::Pipe, back, true, Modifiers::NONE);
        assert!(held_after(&ctx, &mut key, vec![press], false));
        let release = key_from(Key::Backslash, back, false, Modifiers::NONE);
        assert!(!held_after(&ctx, &mut key, vec![release], false));

        // On a layout where `\` is AltGr+a key (logical Backslash, physical
        // Minus), the release may be reported as anything: the physical key
        // that started the hold lets go of it.
        let press = key_from(Key::Backslash, Some(Key::Minus), true, Modifiers::NONE);
        assert!(held_after(&ctx, &mut key, vec![press], false));
        let release = key_from(Key::Num0, Some(Key::Minus), false, Modifiers::NONE);
        assert!(!held_after(&ctx, &mut key, vec![release], false));
        // Another key's release changes nothing.
        let press = key_from(Key::Backslash, Some(Key::Minus), true, Modifiers::NONE);
        assert!(held_after(&ctx, &mut key, vec![press], false));
        let other = key_from(Key::A, Some(Key::A), false, Modifiers::NONE);
        assert!(held_after(&ctx, &mut key, vec![other], false));
        held_after(&ctx, &mut key, vec![Event::WindowFocused(false)], false);

        // The window losing focus lets go too.
        assert!(held_after(
            &ctx,
            &mut key,
            vec![key_event(Key::Backslash, true)],
            false
        ));
        assert!(!held_after(
            &ctx,
            &mut key,
            vec![Event::WindowFocused(false)],
            false
        ));
        assert!(!held_after(&ctx, &mut key, vec![], false));
    }

    /// The split view draws the left of the divider from the before
    /// stream and the right from the after stream; a held key draws the
    /// whole view from the before stream; otherwise the after stream draws
    /// it all.
    #[test]
    fn split_draws_each_side_from_its_own_stream() {
        let view = Rect::from_min_max(pos2(100.0, 20.0), pos2(1100.0, 620.0));
        let compare = Compare {
            split: true,
            ..Compare::default()
        };
        // The divider starts in the middle.
        let x = compare.divider_x(view);
        assert_eq!(x, 600.0);
        assert_eq!(
            sides(Shown::Split, view, x),
            [
                (
                    Stream::Before,
                    Rect::from_min_max(pos2(100.0, 20.0), pos2(600.0, 620.0))
                ),
                (
                    Stream::After,
                    Rect::from_min_max(pos2(600.0, 20.0), pos2(1100.0, 620.0))
                ),
            ]
        );
        assert_eq!(sides(Shown::Before, view, x), [(Stream::Before, view)]);
        assert_eq!(sides(Shown::After, view, x), [(Stream::After, view)]);

        // Dragged, the divider follows the pointer, and is kept so that
        // both sides stay visible.
        let mut compare = compare;
        compare.drag_to(400.0, view);
        assert_eq!(compare.divider_x(view), 400.0);
        compare.drag_to(-50.0, view);
        let left = compare.divider_x(view);
        assert!(left > 100.0 && left < 200.0, "{left}");
        compare.drag_to(5000.0, view);
        let right = compare.divider_x(view);
        assert!(right < 1100.0 && right > 1000.0, "{right}");
        // A narrow view: still inside it.
        let narrow = Rect::from_min_max(pos2(0.0, 0.0), pos2(30.0, 30.0));
        compare.drag_to(-9.0, narrow);
        assert!((0.0..=30.0).contains(&compare.divider_x(narrow)));
    }
}
