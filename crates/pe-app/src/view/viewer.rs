//! The tiled viewer: draws the open photo from GPU tiles, asks the worker
//! for the visible tiles it lacks, and handles zoom and pan (plan, Task
//! 13b). The arithmetic is in small functions at the top, tested without a
//! window.

use crate::session::PhotoView;
use crate::shortcuts::Command;
use crate::view::gpu_tiles::TextureAlloc;
use crate::view::pacing::{DrawKey, EditsDrawn, FrameInput, FrameOutcome, TileView};
use crate::view::transform::ViewTransform;
use crate::worker::{Job, PhotoId, TileFailure, Worker};
use eframe::egui::{self, Color32, CursorIcon, PointerButton, Rect, Sense, pos2};
use pe_color::IccProfile;
use pe_engine::{DisplayTile, EditDoc, GUTTER, Geometry, Renderer, TILE, TileId, level_for};
use std::sync::{Arc, Weak};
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
/// rectangle `image_rect` (level 0 pixels, `[x0, y0, x1, y1)`).
pub fn level_rect(image_rect: [u32; 4], level: u8, level_size: [u32; 2]) -> [u32; 4] {
    let scale = 1u32 << level;
    let [x0, y0, x1, y1] = image_rect;
    [
        (x0 / scale).min(level_size[0]),
        (y0 / scale).min(level_size[1]),
        x1.div_ceil(scale).min(level_size[0]),
        y1.div_ceil(scale).min(level_size[1]),
    ]
}

/// Sorts tiles so that those nearest the middle of the viewport come first:
/// they are drawn first.
pub fn nearest_centre_first(ids: &mut [TileId], t: &ViewTransform, viewport: [f32; 2]) {
    let middle = [viewport[0] / 2.0, viewport[1] / 2.0];
    let distance = |id: &TileId| {
        let [l, top, r, b] = t.tile_screen_rect(id.level, id.tx, id.ty, TILE, TILE, false);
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
    let [x0, y0, x1, y1] = level_rect(t.visible_image_rect(viewport, [w, h]), level, [lw, lh]);
    let mut ids = renderer.tiles_in(doc, level, x0, y0, x1, y1);
    nearest_centre_first(&mut ids, t, viewport);
    ids
}

// --------------------------------------------------------- the histogram

/// The photo on screen, as the histogram is asked for it.
struct OnScreen<'a> {
    photo: PhotoId,
    /// The photo's own generation (its renderer): a rebuild of the reduced
    /// levels asks again.
    opening: u64,
    version: usize,
    doc: &'a Arc<EditDoc>,
    renderer: Weak<Renderer>,
    fit_level: u8,
}

/// What a histogram was last asked for.
struct Asked {
    photo: PhotoId,
    opening: u64,
    version: usize,
    /// Held, so that its address cannot be reused by another document
    /// while it is compared.
    doc: Arc<EditDoc>,
    level: u8,
}

/// When to ask for the histogram (Task 10): once a generation is resolved
/// with every visible tile drawn, so it never slows the redraw (A11). It
/// is keyed by the photo, its version, the document and the fit level,
/// not by the viewer's generation (B7): zooming and panning start new
/// generations of the same document, and none of them asks again.
///
/// Not asked for: a generation resolved with a tile that failed (the
/// failure is in the top bar already; the next generation of the same
/// document to resolve cleanly asks), or one whose document is no longer
/// the photo's (its histogram would be dropped when it came).
#[derive(Default)]
struct HistogramAsk {
    /// The generation started last, and its document: the only one that
    /// can be resolved next, perhaps frames later.
    latest: Option<(u64, Arc<EditDoc>)>,
    asked: Option<Asked>,
}

impl HistogramAsk {
    /// After a frame: the histogram to ask the worker for, if any.
    fn after_frame(&mut self, outcome: &FrameOutcome, now: OnScreen<'_>) -> Option<Job> {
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
        if resolved.is_some_and(|r| r.failed) || !Arc::ptr_eq(&doc, now.doc) {
            return None;
        }
        let same = self.asked.as_ref().is_some_and(|a| {
            a.photo == now.photo
                && a.opening == now.opening
                && a.version == now.version
                && Arc::ptr_eq(&a.doc, &doc)
                && a.level == now.fit_level
        });
        if same {
            return None;
        }
        self.asked = Some(Asked {
            photo: now.photo,
            opening: now.opening,
            version: now.version,
            doc: Arc::clone(&doc),
            level: now.fit_level,
        });
        Some(Job::Histogram {
            photo: now.photo,
            version: now.version,
            doc,
            renderer: now.renderer,
            level: now.fit_level,
        })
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
        }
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

    /// No photo is open: frees every texture.
    pub fn clear(&mut self) {
        self.tiles.clear();
        self.placement = Placement::default();
        self.layout = None;
        self.last_view = None;
        self.fit_level = 0;
        self.histograms = HistogramAsk::default();
    }

    /// Draws `photo` in the rest of `ui`, after applying `commands` and the
    /// mouse.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        photo: &PhotoView<'_>,
        worker: &Worker,
        commands: &[Command],
    ) {
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = response.rect;
        painter.rect_filled(rect, 0.0, BACKGROUND);
        let ppp = ui.ctx().pixels_per_point();
        let viewport = [rect.width() * ppp, rect.height() * ppp];
        if viewport[0] < 1.0 || viewport[1] < 1.0 {
            return;
        }
        let doc = photo.state.doc();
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
                // The window acts on these; a turn re-fits through the layout.
                Command::Open
                | Command::RotateCw
                | Command::RotateCcw
                | Command::Undo
                | Command::Redo
                | Command::Export => {}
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
        let outcome = self.tiles.frame(
            &FrameInput {
                now: Instant::now(),
                key: DrawKey {
                    photo: photo.generation,
                    version: photo.state.current_version(),
                    display: self.display.hash(),
                    linear,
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
            },
            worker,
            &mut self.textures,
        );
        // Once the visible tiles of a document have arrived, its histogram
        // is asked for, on the worker's pool of other jobs.
        let on_screen = OnScreen {
            photo: photo.state.photo,
            opening: photo.generation,
            version: photo.state.current_version(),
            doc,
            renderer: Arc::downgrade(renderer),
            fit_level: self.fit_level,
        };
        if let Some(job) = self.histograms.after_frame(&outcome, on_screen) {
            worker.submit(job);
        }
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
        let draw = |id: TileId, handle: &egui::TextureHandle| {
            let [tw, th] = tile_size(id, level_size(id.level));
            let screen = t.tile_screen_rect(id.level, id.tx, id.ty, tw, th, false);
            let [u0, v0, u1, v1] = ViewTransform::tile_uv_rect(tw, th);
            painter.image(
                handle.id(),
                to_points(screen),
                Rect::from_min_max(pos2(u0, v0), pos2(u1, v1)),
                Color32::WHITE,
            );
        };

        for id in outcome.draw {
            if let Some(handle) = self.tiles.texture(id) {
                draw(id, handle);
            }
        }
        self.placement.transform = Some(t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            level_rect([0, 0, 4500, 3000], 2, [1125, 750]),
            [0, 0, 1125, 750]
        );
        // A part pixel at either end is included.
        assert_eq!(level_rect([5, 6, 11, 13], 2, [1125, 750]), [1, 1, 3, 4]);
        // Never past the level's own size (levels round odd sizes up).
        assert_eq!(
            level_rect([0, 0, 4501, 3001], 1, [2251, 1501]),
            [0, 0, 2251, 1501]
        );
        assert_eq!(level_rect([0, 0, 0, 0], 3, [10, 10]), [0, 0, 0, 0]);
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
        nearest_centre_first(&mut ids, &t, [1500.0, 1100.0]);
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

    fn on_screen(doc: &Arc<EditDoc>, fit_level: u8) -> OnScreen<'_> {
        OnScreen {
            photo: 7,
            opening: 1,
            version: 0,
            doc,
            renderer: Weak::new(),
            fit_level,
        }
    }

    /// The level and document a histogram was asked for, if one was.
    fn asked(job: Option<Job>) -> Option<(u8, Arc<EditDoc>)> {
        job.map(|job| match job {
            Job::Histogram {
                photo,
                version,
                doc,
                level,
                ..
            } => {
                assert_eq!((photo, version), (7, 0));
                (level, doc)
            }
            other => panic!("{other:?}"),
        })
    }

    /// The histogram is keyed by the document and the fit level, not by the
    /// viewer's generation (B7): zooming starts new generations of the same
    /// document, and none of them asks again.
    #[test]
    fn zooming_does_not_redo_the_histogram() {
        let mut ask = HistogramAsk::default();
        let a = Arc::new(EditDoc::default());
        // Asked for once the visible tiles of its document have arrived,
        // at the fit level, whatever level the view is at.
        assert_eq!(
            ask.after_frame(&frame(&[(1, &a)], None), on_screen(&a, 2))
                .map(|_| ()),
            None
        );
        let (level, doc) =
            asked(ask.after_frame(&frame(&[], Some((1, false))), on_screen(&a, 2))).unwrap();
        assert_eq!(level, 2);
        assert!(Arc::ptr_eq(&doc, &a));
        // Zoomed in, then out: new generations of the same document.
        assert!(
            ask.after_frame(&frame(&[(2, &a)], None), on_screen(&a, 2))
                .is_none()
        );
        assert!(
            ask.after_frame(&frame(&[], Some((2, false))), on_screen(&a, 2))
                .is_none()
        );
        assert!(
            ask.after_frame(&frame(&[(3, &a)], Some((3, false))), on_screen(&a, 2))
                .is_none()
        );

        // The window made smaller: the fit level changed, so it is asked
        // again.
        let (level, _) =
            asked(ask.after_frame(&frame(&[(4, &a)], Some((4, false))), on_screen(&a, 3))).unwrap();
        assert_eq!(level, 3);

        // An edit: a new document.
        let b = Arc::new(EditDoc::default());
        // Resolved with a tile that failed: not asked for, and not
        // remembered as asked, so that the next resolution of it asks.
        assert!(
            ask.after_frame(&frame(&[(5, &b)], Some((5, true))), on_screen(&b, 3))
                .is_none()
        );
        let (_, doc) =
            asked(ask.after_frame(&frame(&[(6, &b)], Some((6, false))), on_screen(&b, 3))).unwrap();
        assert!(Arc::ptr_eq(&doc, &b));

        // A generation resolved after the document moved on: its histogram
        // would be dropped on arrival, so it isn't asked for. Then, in one
        // frame, the waiting document is started and resolved.
        let c = Arc::new(EditDoc::default());
        let d = Arc::new(EditDoc::default());
        assert!(
            ask.after_frame(&frame(&[(7, &c)], None), on_screen(&c, 3))
                .is_none()
        );
        assert!(
            ask.after_frame(&frame(&[(8, &d)], Some((7, false))), on_screen(&d, 3))
                .is_none()
        );
        let (_, doc) =
            asked(ask.after_frame(&frame(&[], Some((8, false))), on_screen(&d, 3))).unwrap();
        assert!(Arc::ptr_eq(&doc, &d));

        // Another opening of the photo (a rebuild of its reduced levels):
        // asked again.
        let rebuilt = OnScreen {
            opening: 2,
            ..on_screen(&d, 3)
        };
        assert!(asked(ask.after_frame(&frame(&[(9, &d)], Some((9, false))), rebuilt)).is_some());
    }

    #[test]
    fn edge_tiles_are_smaller() {
        assert_eq!(tile_size(id(0, 0, 0), [1100, 700]), [TILE, TILE]);
        assert_eq!(tile_size(id(0, 2, 1), [1100, 700]), [76, 188]);
    }
}
