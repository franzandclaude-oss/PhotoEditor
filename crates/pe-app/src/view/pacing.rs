//! What the viewer does each frame with its tiles, without a window: takes
//! the tiles the worker has finished and uploads them, decides which
//! generation is being drawn, asks the worker for what is missing, and says
//! what to paint (plan, Task 9). The window ([`super::viewer`]) wraps it;
//! the tests and the redraw bench drive it headlessly, with the time passed
//! in.

use crate::before_after::{BeforeCache, BeforeUse, Stream};
use crate::debug::FrameRate;
use crate::view::gpu_tiles::{GpuTiles, TextureAlloc};
use crate::view::viewer::coarser;
use crate::worker::{TileFailure, TileRequest, Worker};
use pe_color::IccProfile;
use pe_engine::{DisplayTile, EditDoc, Overlay, Renderer, TileId};
use std::cmp::Reverse;
use std::collections::HashSet;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// Where the viewer's tiles come from: the worker, or a stand-in in tests.
pub trait TileSource {
    /// Replaces the whole wanted list.
    fn want_tiles(&self, request: &TileRequest, ids: &[TileId]);
    /// Up to `max` finished tiles of `stream`, with their generation.
    fn take_tiles(&self, stream: Stream, max: usize) -> Vec<(u64, DisplayTile)>;
    /// The tiles of the current generation of `stream` that couldn't be
    /// drawn.
    fn tile_failures(&self, stream: Stream) -> Vec<TileFailure>;
    /// `stream` is no longer wanted.
    fn stop_stream(&self, stream: Stream);
    /// How many finished tiles of `stream` are waiting to be taken.
    fn finished_waiting(&self, stream: Stream) -> usize;
}

impl TileSource for Worker {
    fn want_tiles(&self, request: &TileRequest, ids: &[TileId]) {
        Worker::want_tiles(self, request, ids);
    }

    fn take_tiles(&self, stream: Stream, max: usize) -> Vec<(u64, DisplayTile)> {
        Worker::take_tiles_of(self, stream, max)
    }

    fn tile_failures(&self, stream: Stream) -> Vec<TileFailure> {
        Worker::tile_failures_of(self, stream)
    }

    fn stop_stream(&self, stream: Stream) {
        Worker::stop_stream(self, stream);
    }

    fn finished_waiting(&self, stream: Stream) -> usize {
        Worker::finished_waiting(self, stream)
    }
}

/// What the tiles on screen are drawn for, apart from the document. When
/// any of it changes, a new generation starts at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawKey {
    /// The opening of the photo (its renderer).
    pub photo: u64,
    pub version: usize,
    /// The screen's colour profile.
    pub display: u64,
    /// Linear filtering (below 100%), else nearest.
    pub linear: bool,
    /// The clipping overlay is on (Task 12). It is part of what a tile is
    /// drawn for: when it changes, a new generation starts at once and the
    /// tiles are drawn again, with or without it.
    pub clipping: bool,
}

/// What one frame is drawn from.
pub struct FrameInput<'a> {
    pub now: Instant,
    pub key: DrawKey,
    /// The photo's document as it is now.
    pub doc: &'a Arc<EditDoc>,
    pub renderer: Weak<Renderer>,
    pub display: &'a IccProfile,
    /// Another photo, or a turn: older tiles would be in the wrong place.
    pub new_layout: bool,
    /// The view changed since the last frame (the window's size, the zoom
    /// or the pan). It starts a waiting document at once only if the zoom's
    /// level or the visible tiles changed with it.
    pub moved: bool,
    /// The level the zoom asks for.
    pub level: u8,
    /// How many levels the photo has.
    pub levels: u8,
    /// The visible tiles of a level, nearest the middle first.
    pub visible: &'a dyn Fn(u8) -> Vec<TileId>,
    /// At most this many finished tiles are uploaded this frame.
    pub uploads: usize,
    /// What is wanted of the before picture (Task 17): shown (`\` is held,
    /// or the view is split), kept while not shown, or put down, which
    /// frees its textures.
    pub before: BeforeUse,
}

/// What a frame did.
#[derive(Debug, Default)]
pub struct FrameOutcome {
    /// The tiles to paint, in order (later ones on top). Each is painted
    /// with [`TileView::texture`].
    pub draw: Vec<TileId>,
    /// The same for the before stream, painted with
    /// [`TileView::texture_of`]. Empty unless [`FrameInput::before`].
    pub draw_before: Vec<TileId>,
    /// The generations started in this frame, oldest first.
    pub started: Vec<Started>,
    /// The generation resolved in this frame, if one was.
    pub resolved: Option<Resolved>,
    /// Look again after this long even if nothing else happens: the drag
    /// may have paused, and full sharpness is due.
    pub repaint_after: Option<Duration>,
}

/// A generation that was started.
#[derive(Clone, Debug)]
pub struct Started {
    pub generation: u64,
    pub doc: Arc<EditDoc>,
    /// The level its tiles are asked for at.
    pub level: u8,
    /// It was started for an edit (a new document), not for another
    /// photo, version, screen or view.
    pub edit: bool,
}

/// A generation every visible tile of which was drawn, or failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub generation: u64,
    /// Some visible tile failed: it is not counted as drawn.
    pub failed: bool,
    /// From its start to this frame.
    pub took: Duration,
}

/// Edit generations resolved in the last second (the `--debug` readout).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditsDrawn {
    /// Every visible tile drawn.
    pub drawn: usize,
    /// Of those, drawn at the coarser level.
    pub coarse: usize,
    /// Resolved with a tile that couldn't be drawn.
    pub failed: usize,
}

/// How long a sharp redraw may take during a drag before it counts as slow
/// (S2-M2, decision 65): between two and three frames of a 60 Hz screen.
/// A redraw's time comes in whole frames (17, 33, 50 ms…), so a drag
/// whose sharp redraws land every two frames (30 a second) stays sharp,
/// and one that needs three frames or more is slow. The laptop's strip
/// with the full tone (33 ms) is two frames, one frame short of slow; the
/// Mac's strip and the laptop's with Levels alone (17 ms), and the Mac's
/// `BAD.tif` with Levels alone (52 to 56 ms), are clear of it.
pub const SLOW_REDRAW: Duration = Duration::from_millis(42);

/// How many sharp redraws in a row must be slow, during a drag, before the
/// next edits are asked for at the next coarser level (decision 65). A
/// lone slow one (a hiccup, such as a background job) is not enough.
pub const SLOW_IN_A_ROW: u32 = 2;

/// How long the document must stay the same for a drag to count as paused
/// or ended, when full sharpness comes back (S2-M2). There is no drag
/// signal yet; Task 11's drag token can replace this rule alone.
pub const DRAG_PAUSE: Duration = Duration::from_millis(150);

/// The two pacing times: [`SLOW_REDRAW`] and [`DRAG_PAUSE`] in the app.
/// Tests whose subject is not the app's own times set them: on the real
/// worker, so that a loaded machine can't change what they test; and on
/// the test clock, `a_failed_redraw_is_not_counted_as_drawn`, to keep its
/// broken tile at the zoom's level. [`SLOW_IN_A_ROW`] is not among them.
/// Not for use by the app.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PacingTimes {
    pub slow_redraw: Duration,
    pub drag_pause: Duration,
}

impl Default for PacingTimes {
    fn default() -> Self {
        PacingTimes {
            slow_redraw: SLOW_REDRAW,
            drag_pause: DRAG_PAUSE,
        }
    }
}

/// What the before stream did at the start of a frame.
struct BeforeStep {
    /// Finished tiles may still be waiting to be taken.
    more: bool,
    /// It is shown: its request and paint list are made at the end.
    shown: bool,
}

/// What the before stream's generation is drawn for. A tone change is not
/// part of it: the before document is the same through a whole drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BeforeKey {
    photo: u64,
    version: usize,
    display: u64,
    linear: bool,
    /// The before document's address; it is held alongside, so it cannot
    /// be reused by another while it is compared.
    doc: usize,
}

/// The before stream (Task 17): wanted while `\` is held or the view is
/// split. It has its own generation, which changes only when its picture
/// does, so it needs none of the after stream's pacing: it is drawn at the
/// zoom's level, and not redrawn while an edit is dragged.
#[derive(Default)]
struct BeforeSide {
    cache: BeforeCache,
    /// The stream is in use: the worker has been asked for its tiles and
    /// has not yet been told to stop.
    on: bool,
    generation: u64,
    /// What the current generation is drawn for, and its document.
    drawn_for: Option<(BeforeKey, Arc<EditDoc>)>,
    /// The tiles of the current generation that couldn't be drawn.
    failures: Vec<TileFailure>,
    /// The worker may have tiles of it wanted and not yet started.
    queued: bool,
}

impl BeforeSide {
    /// Drops everything it holds: it is no longer used.
    fn forget(&mut self) {
        self.on = false;
        self.drawn_for = None;
        self.failures.clear();
        self.queued = false;
        self.cache.clear();
    }
}

/// The generation being drawn.
struct Current {
    key: DrawKey,
    /// Held, so that its address cannot be reused by another document
    /// while it is compared.
    doc: Arc<EditDoc>,
    /// Meant to be drawn at the next coarser level than the zoom's, where
    /// there is one.
    coarse: bool,
    /// The level its tiles are asked for at, as reported in [`Started`].
    /// If the zoom moves it before the generation is resolved, the
    /// generation is started again, so the report stays true.
    level: u8,
    /// Started for an edit (counted in the readout).
    edit: bool,
    started: Instant,
    /// Every visible tile is drawn or has failed in this generation
    /// (S2-M2-R1).
    resolved: bool,
}

/// See the module's description.
///
/// **Pacing** (B1, S2-M2). A generation that has started is never
/// abandoned for an edit: a newer document waits until it is *resolved*,
/// that is until every visible tile of it is uploaded and drawn, or has
/// failed in it. At most one document waits, the latest. A tile that fails
/// therefore never holds up the next edit, which tries it again
/// (S2-M2-R1). Another photo, version, screen profile or filtering, or a
/// new layout, starts a new generation at once, as in stage 1; so does a
/// change of zoom level or of the visible tiles while a document waits
/// (not a pixel's change in the window's own layout). When more tiles have
/// finished than a frame uploads, the view asks for another frame.
///
/// **Softer only when needed** (decision 65). If [`SLOW_IN_A_ROW`] sharp
/// generations (drawn at the zoom's level) in a row each take more than
/// [`SLOW_REDRAW`] to resolve during a drag, the edits after them are
/// asked for one level coarser, never more, until the document has stayed
/// the same for [`DRAG_PAUSE`]; then the latest document is drawn at full
/// sharpness. A sharp generation that is quicker starts the count again;
/// a coarser one, fast or slow, leaves it as it is. A drag that has gone
/// coarser stays so until it pauses or another photo or version is shown:
/// only those clear the coarseness, and they clear the count too, so what
/// comes next starts sharp and counts from nothing. A sharp generation
/// that isn't an edit counts like one: the photo's opening draw, a zoom's
/// redraw, or a redraw already under way when the drag begins. So such a
/// drag can go coarser after one slow edit.
pub struct TileView<A: TextureAlloc> {
    gpu: GpuTiles<A>,
    before: BeforeSide,
    times: PacingTimes,
    generation: u64,
    current: Option<Current>,
    /// The newest document not yet started.
    waiting: Option<Arc<EditDoc>>,
    /// The latest document seen, and when it came.
    latest: Option<(Arc<EditDoc>, Instant)>,
    /// When the conversion itself last changed between two documents seen:
    /// the before side holds still only while that is within the drag
    /// pause, not for any other drag.
    conversion_changed: Option<Instant>,
    /// Sharp redraws in this drag were slow, [`SLOW_IN_A_ROW`] in a row:
    /// edits are drawn coarser until it pauses, or another photo or
    /// version is shown.
    slow: bool,
    /// How many sharp redraws in a row, up to the latest, took longer than
    /// the slow-redraw time in this drag.
    slow_streak: u32,
    /// On the last frame, every visible tile was there at the level the
    /// zoom asks for (those that failed aside).
    sharp: bool,
    drawn: FrameRate,
    coarse_drawn: FrameRate,
    failed: FrameRate,
    /// The zoom's level and its visible tiles (sorted) on the last frame.
    last_view: Option<(u8, Vec<TileId>)>,
    /// The current generation's failures, as of the last frame.
    failures: Vec<TileFailure>,
    /// The last resolved generation's failures: their places still show an
    /// older tile until a later generation is resolved.
    carried: Vec<TileFailure>,
}

impl<A: TextureAlloc> TileView<A> {
    pub fn new(texture_budget: u64) -> Self {
        Self::with_times(texture_budget, PacingTimes::default())
    }

    /// `new`, with other pacing times. For tests.
    #[doc(hidden)]
    pub fn with_times(texture_budget: u64, times: PacingTimes) -> Self {
        TileView {
            gpu: GpuTiles::new(texture_budget),
            before: BeforeSide::default(),
            times,
            generation: 0,
            current: None,
            waiting: None,
            latest: None,
            conversion_changed: None,
            slow: false,
            slow_streak: 0,
            sharp: false,
            drawn: FrameRate::default(),
            coarse_drawn: FrameRate::default(),
            failed: FrameRate::default(),
            last_view: None,
            failures: Vec::new(),
            carried: Vec::new(),
        }
    }

    /// The tiles that couldn't be drawn, for the top bar, as of the last
    /// frame: the current generation's, or, until it is resolved, those of
    /// the last one resolved. Each is given the current generation.
    pub fn failures_shown(&self) -> Vec<TileFailure> {
        let list = match self.failures.is_empty() {
            false => &self.failures,
            true => &self.carried,
        };
        // The before side's too (Task 17): the top bar says so, instead of
        // a hole in the picture.
        list.iter()
            .chain(&self.before.failures)
            .map(|f| TileFailure {
                generation: self.generation,
                ..f.clone()
            })
            .collect()
    }

    /// Edit generations resolved in the second up to `now`.
    pub fn edits_drawn(&self, now: Instant) -> EditsDrawn {
        EditsDrawn {
            drawn: self.drawn.per_second(now),
            coarse: self.coarse_drawn.per_second(now),
            failed: self.failed.per_second(now),
        }
    }

    /// The generation being drawn. It goes up whenever what the tiles are
    /// drawn from changes. Not the photo's own generation (B7).
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// See [`TileView`]'s `sharp`.
    pub fn sharp(&self) -> bool {
        self.sharp
    }

    /// The texture to paint for `id` from the after stream. For tests: the
    /// app uses [`TileView::texture_of`].
    #[doc(hidden)]
    pub fn texture(&self, id: TileId) -> Option<&A::Handle> {
        self.texture_of(Stream::After, id)
    }

    /// The texture to paint for `id` from `stream`.
    pub fn texture_of(&self, stream: Stream, id: TileId) -> Option<&A::Handle> {
        let generation = match stream {
            Stream::After => self.generation,
            Stream::Before => self.before.generation,
        };
        self.gpu.best_for(stream, generation, id)
    }

    /// Whether a texture of `id` is held for `stream`, without counting it
    /// as drawn. For tests.
    #[doc(hidden)]
    pub fn holds(&self, stream: Stream, id: TileId) -> bool {
        self.gpu.newest(stream, u64::MAX, id).is_some()
    }

    /// The generation of the before stream.
    pub fn before_generation(&self) -> u64 {
        self.before.generation
    }

    /// The before document being drawn, if the before stream is in use.
    pub fn before_doc(&self) -> Option<&Arc<EditDoc>> {
        self.before.drawn_for.as_ref().map(|(_, doc)| doc)
    }

    /// How many before documents have been built.
    pub fn before_builds(&self) -> u64 {
        self.before.cache.builds()
    }

    /// No photo is open: frees every texture.
    pub fn clear(&mut self, source: &impl TileSource) {
        self.gpu.forget_older_than(Stream::After, u64::MAX);
        // The before stream goes too, and the worker is told at once.
        if self.before.on {
            source.stop_stream(Stream::Before);
            self.gpu.set_both_streams(false);
        }
        self.gpu.forget_stream(Stream::Before);
        self.before.forget();
        self.current = None;
        self.waiting = None;
        self.latest = None;
        self.conversion_changed = None;
        self.slow = false;
        self.slow_streak = 0;
        self.sharp = false;
        self.failures.clear();
        self.carried.clear();
        self.last_view = None;
    }

    /// The conversion has changed within [`DRAG_PAUSE`] of `now`.
    fn converting(&self, now: Instant) -> bool {
        self.conversion_changed
            .is_some_and(|at| now.saturating_duration_since(at) < self.times.drag_pause)
    }

    /// The document has changed within [`DRAG_PAUSE`] of `now`.
    fn dragging(&self, now: Instant) -> bool {
        self.latest
            .as_ref()
            .is_some_and(|(_, at)| now.saturating_duration_since(*at) < self.times.drag_pause)
    }

    fn start(
        &mut self,
        outcome: &mut FrameOutcome,
        input: &FrameInput<'_>,
        doc: Arc<EditDoc>,
        coarse: bool,
        edit: bool,
    ) {
        self.generation += 1;
        let level = level_of(coarse, input);
        outcome.started.push(Started {
            generation: self.generation,
            doc: Arc::clone(&doc),
            level,
            edit,
        });
        self.current = Some(Current {
            key: input.key,
            doc,
            coarse,
            level,
            edit,
            started: input.now,
            resolved: false,
        });
    }

    /// One frame: see the module's description.
    pub fn frame(
        &mut self,
        input: &FrameInput<'_>,
        source: &impl TileSource,
        alloc: &mut A,
    ) -> FrameOutcome {
        let now = input.now;
        let mut outcome = FrameOutcome::default();
        // The zoom's visible tiles, worked out once a frame.
        let fine = (input.visible)(input.level);
        // Compared as a set: a pan of a pixel can change the order of
        // tiles at the same distance from the middle.
        let mut set = fine.clone();
        set.sort_by_key(|id| (id.level, id.ty, id.tx));
        let view = (input.level, set);
        let other_tiles = input.moved && self.last_view.as_ref() != Some(&view);
        self.last_view = Some(view);
        let changed = !self
            .latest
            .as_ref()
            .is_some_and(|(doc, _)| Arc::ptr_eq(doc, input.doc));
        // Slow redraws belong to their drag: a drag that has paused, or a
        // new one, starts at full sharpness and counts them from nothing.
        if !self.dragging(now) {
            self.slow = false;
            self.slow_streak = 0;
        }
        if changed {
            if let Some((previous, _)) = &self.latest
                && previous.conversion != input.doc.conversion
            {
                self.conversion_changed = Some(now);
            }
            self.latest = Some((Arc::clone(input.doc), now));
        }
        let can_coarsen = input.level + 1 < input.levels;

        // Which generation is drawn.
        let at_once = match &self.current {
            None => true,
            Some(c) => {
                c.key != input.key || input.new_layout || (other_tiles && self.waiting.is_some())
            }
        };
        if at_once {
            // What failed is still missing from the picture of the same
            // photo and version until a later generation is resolved.
            let same_photo = self.current.as_ref().is_some_and(|c| {
                c.key.photo == input.key.photo && c.key.version == input.key.version
            });
            if !same_photo {
                self.carried.clear();
                // A slow redraw of one photo says nothing about the next:
                // another photo or version starts sharp, counting from
                // nothing.
                self.slow = false;
                self.slow_streak = 0;
            }
            self.waiting = None;
            self.start(&mut outcome, input, Arc::clone(input.doc), false, false);
        } else if changed && let Some(current) = &self.current {
            if Arc::ptr_eq(&current.doc, input.doc) {
                // Back to the document being drawn.
                self.waiting = None;
            } else if current.resolved {
                let coarse = self.slow && can_coarsen;
                self.start(&mut outcome, input, Arc::clone(input.doc), coarse, true);
            } else {
                self.waiting = Some(Arc::clone(input.doc));
            }
        }
        if input.new_layout {
            self.gpu.forget_older_than(Stream::After, self.generation);
        }

        // Take what has finished. If a frame's worth was taken, more may be
        // waiting, and the worker won't wake the window for those.
        // While the before stream has finished tiles waiting, two uploads
        // are kept for it; it also has what the after stream leaves.
        let reserve = match self.before.on {
            true => source
                .finished_waiting(Stream::Before)
                .min(BEFORE_UPLOADS)
                .min(input.uploads),
            false => 0,
        };
        let after_share = input.uploads - reserve;
        let taken = source.take_tiles(Stream::After, after_share);
        let more = after_share > 0 && taken.len() == after_share;
        let uploads_left = input.uploads - taken.len();
        // The before stream's side of the budget, and its uploads, come
        // first: they can free after textures (trimming to its half, or a
        // tile landing under least-recently-used), and the after side
        // works out what is missing from what is really there.
        let before = self.before_prepare(input, source, alloc, uploads_left);
        for (made_for, tile) in taken {
            if made_for == self.generation {
                let id = tile.id;
                self.gpu.insert(
                    Stream::After,
                    self.generation,
                    tile,
                    alloc,
                    input.key.linear,
                );
                self.gpu
                    .retire_older_than(Stream::After, self.generation, id);
            }
        }

        // Whether the generation is resolved, and so whether the next one
        // starts; then ask for what is missing.
        let dragging = self.dragging(now);
        let mut coarse_ids = None;
        loop {
            let generation = self.generation;
            let Some(current) = self.current.as_mut() else {
                break;
            };
            // The zoom moved the generation to another level (zoomed out to
            // the last level during a coarser generation, where there is
            // nothing coarser, say; or any zoom with nothing waiting): it
            // starts again there, so that what is reported is what is
            // drawn. Once resolved, it was counted, so the new one is not
            // an edit.
            let level = level_of(current.coarse, input);
            if level != current.level {
                let doc = Arc::clone(&current.doc);
                let (coarse, edit) = (current.coarse, current.edit && !current.resolved);
                self.start(&mut outcome, input, doc, coarse, edit);
                continue;
            }
            let coarse = level > input.level;
            let ids = match coarse {
                false => fine.clone(),
                true => coarse_ids
                    .get_or_insert_with(|| (input.visible)(level))
                    .clone(),
            };
            let failures: Vec<TileFailure> = source
                .tile_failures(Stream::After)
                .into_iter()
                .filter(|f| f.generation == generation)
                .collect();
            let failed: HashSet<TileId> = failures.iter().map(|f| f.id).collect();
            let missing: Vec<TileId> = ids
                .iter()
                .copied()
                .filter(|id| !self.gpu.contains(Stream::After, generation, *id))
                .collect();
            let unresolved: Vec<TileId> = missing
                .iter()
                .copied()
                .filter(|id| !failed.contains(id))
                .collect();
            if !current.resolved && unresolved.is_empty() {
                current.resolved = true;
                let resolved = Resolved {
                    generation,
                    failed: !missing.is_empty(),
                    took: now.saturating_duration_since(current.started),
                };
                if current.edit {
                    match resolved.failed {
                        false => self.drawn.tick(now),
                        true => self.failed.tick(now),
                    }
                    if !resolved.failed && coarse {
                        self.coarse_drawn.tick(now);
                    }
                }
                outcome.resolved = Some(resolved);
                self.carried.clone_from(&failures);
                // Only a sharp redraw counts; a coarser one, fast or slow,
                // changes nothing.
                if dragging && !coarse {
                    match resolved.took > self.times.slow_redraw {
                        true => self.slow_streak = self.slow_streak.saturating_add(1),
                        false => self.slow_streak = 0,
                    }
                    if self.slow_streak >= SLOW_IN_A_ROW {
                        self.slow = true;
                    }
                }
            }
            self.failures = failures;
            let resolved = current.resolved;
            if resolved {
                if let Some(next) = self.waiting.take() {
                    let coarse = self.slow && dragging && can_coarsen;
                    self.start(&mut outcome, input, next, coarse, true);
                    continue;
                }
                if coarse
                    && !dragging
                    && let Some((latest, _)) = &self.latest
                {
                    let latest = Arc::clone(latest);
                    self.start(&mut outcome, input, latest, false, false);
                    continue;
                }
            }
            self.sharp = !coarse && unresolved.is_empty();
            let doc = Arc::clone(&current.doc);
            source.want_tiles(
                &TileRequest {
                    generation,
                    renderer: input.renderer.clone(),
                    doc,
                    display: input.display.clone(),
                    overlay: Overlay {
                        clipping: current.key.clipping,
                    },
                    stream: Stream::After,
                },
                &unresolved,
            );
            break;
        }
        // Look again when the drag will count as paused, for full
        // sharpness; and at once if finished tiles are still waiting.
        if (self.slow || self.current.as_ref().is_some_and(|c| c.level > input.level))
            && let Some((_, at)) = &self.latest
        {
            let since = now.saturating_duration_since(*at);
            outcome.repaint_after = self
                .times
                .drag_pause
                .checked_sub(since)
                .map(|d| d.max(MIN_WAIT));
        }
        if more {
            outcome.repaint_after = Some(Duration::ZERO);
        }
        if before.shown {
            self.before_finish(input, source, &fine, &mut outcome);
            // A conversion drag holds the before side still: look again
            // when the drag will count as ended, to rebuild it.
            if self.before.cache.holding()
                && let Some(at) = &self.conversion_changed
            {
                let wait = self
                    .times
                    .drag_pause
                    .saturating_sub(now.saturating_duration_since(*at))
                    .max(MIN_WAIT);
                outcome.repaint_after =
                    Some(outcome.repaint_after.map_or(wait, |other| other.min(wait)));
            }
        }
        if before.more {
            outcome.repaint_after = Some(Duration::ZERO);
        }
        // After the before stream's uploads and trimming, so that nothing
        // listed here has been freed since.
        outcome.draw = self.paint_order(Stream::After, self.generation, input, &fine);
        outcome
    }

    /// A request for the before stream: its own generation and document,
    /// and no overlay on the plain before picture.
    fn before_request(input: &FrameInput<'_>, generation: u64, doc: &Arc<EditDoc>) -> TileRequest {
        TileRequest {
            generation,
            renderer: input.renderer.clone(),
            doc: Arc::clone(doc),
            display: input.display.clone(),
            overlay: Overlay::default(),
            stream: Stream::Before,
        }
    }

    /// Takes up to `budget` finished tiles of the before stream and uploads
    /// those of `generation`. Returns whether the whole budget was used,
    /// so that more may be waiting.
    fn take_before(
        &mut self,
        source: &impl TileSource,
        alloc: &mut A,
        budget: usize,
        linear: bool,
    ) -> bool {
        let generation = self.before.generation;
        let taken = source.take_tiles(Stream::Before, budget);
        let more = budget > 0 && taken.len() == budget;
        for (made_for, tile) in taken {
            if made_for == generation {
                let id = tile.id;
                self.gpu
                    .insert(Stream::Before, generation, tile, alloc, linear);
                self.gpu.retire_older_than(Stream::Before, generation, id);
            }
        }
        more
    }

    /// The first part of the before stream's frame: whether it is shown,
    /// kept or put down, its generation and document, the split of the
    /// texture budget, and its uploads with what is left of the frame's
    /// (`budget`). Done before the after stream's own pacing.
    ///
    /// Once used, the stream is kept while it is not shown (`\` let go),
    /// so the next press draws from what is there; it is put down when the
    /// view says so (`Off`), or when the photo or its layout changes.
    fn before_prepare(
        &mut self,
        input: &FrameInput<'_>,
        source: &impl TileSource,
        alloc: &mut A,
        budget: usize,
    ) -> BeforeStep {
        let key = &input.key;
        let hidden = |more| BeforeStep { more, shown: false };
        if input.before != BeforeUse::Shown {
            self.before.failures.clear();
            if !self.before.on {
                return hidden(false);
            }
            let moved_on = input.new_layout
                || self
                    .before
                    .drawn_for
                    .as_ref()
                    .is_some_and(|(k, _)| k.photo != key.photo || k.version != key.version);
            if input.before == BeforeUse::Off || moved_on {
                // Put down: nothing more is asked for, and what it holds
                // is freed. The after side has the whole budget again.
                self.before.forget();
                self.gpu.forget_stream(Stream::Before);
                self.gpu.set_both_streams(false);
                source.stop_stream(Stream::Before);
                return hidden(false);
            }
            // Kept: no reserve is held for it; the one budget is shared,
            // least recently used out first, and the kept tiles are used
            // least.
            self.gpu.set_both_streams(false);
            // The tiles not yet started are dropped, once, by an empty
            // wanted list. What is in flight still lands, and the request
            // stands, so the next press finds what is there.
            if self.before.queued
                && let Some((_, doc)) = &self.before.drawn_for
            {
                self.before.queued = false;
                source.want_tiles(
                    &Self::before_request(input, self.before.generation, doc),
                    &[],
                );
            }
            return hidden(self.take_before(source, alloc, budget, key.linear));
        }
        self.before.on = true;
        // Shown: half of the budget is the before side's own again.
        self.gpu.set_both_streams(true);
        let doc = Arc::clone(self.before.cache.get(
            key.photo,
            key.version,
            input.doc,
            self.converting(input.now),
        ));
        let drawn_for = BeforeKey {
            photo: key.photo,
            version: key.version,
            display: key.display,
            linear: key.linear,
            doc: Arc::as_ptr(&doc) as usize,
        };
        let same = self
            .before
            .drawn_for
            .as_ref()
            .is_some_and(|(k, _)| *k == drawn_for);
        if !same || input.new_layout {
            self.before.generation += 1;
            if input.new_layout {
                self.gpu
                    .forget_older_than(Stream::Before, self.before.generation);
            }
            self.before.drawn_for = Some((drawn_for, doc));
        }
        BeforeStep {
            more: self.take_before(source, alloc, budget, key.linear),
            shown: true,
        }
    }

    /// The rest of a shown before stream's frame: its failures, asking for
    /// the tiles it lacks, and what to paint.
    fn before_finish(
        &mut self,
        input: &FrameInput<'_>,
        source: &impl TileSource,
        fine: &[TileId],
        outcome: &mut FrameOutcome,
    ) {
        let generation = self.before.generation;
        let Some(doc) = self
            .before
            .drawn_for
            .as_ref()
            .map(|(_, doc)| Arc::clone(doc))
        else {
            return;
        };
        self.before.failures = source
            .tile_failures(Stream::Before)
            .into_iter()
            .filter(|f| f.generation == generation)
            .collect();
        let failed: HashSet<TileId> = self.before.failures.iter().map(|f| f.id).collect();
        let missing: Vec<TileId> = fine
            .iter()
            .copied()
            .filter(|id| {
                !self.gpu.contains(Stream::Before, generation, *id) && !failed.contains(id)
            })
            .collect();
        source.want_tiles(&Self::before_request(input, generation, &doc), &missing);
        self.before.queued = true;
        outcome.draw_before = self.paint_order(Stream::Before, generation, input, fine);
    }

    /// The tiles to paint. Each place on screen (a visible tile at the
    /// zoom's level) shows the newest picture there is of it: its own
    /// texture or that of a coarser tile over it, whichever is of the
    /// newer generation, the finer if they are alike. They are painted
    /// oldest generation first, and coarser first within one, so the newest
    /// is on top wherever they overlap.
    fn paint_order(
        &self,
        stream: Stream,
        generation: u64,
        input: &FrameInput<'_>,
        fine: &[TileId],
    ) -> Vec<TileId> {
        let mut chosen: Vec<(u64, TileId)> = Vec::new();
        for &place in fine {
            let best = std::iter::once(place)
                .chain(coarser(place, input.levels))
                .filter_map(|id| self.gpu.newest(stream, generation, id).map(|g| (g, id)))
                .max_by_key(|(g, id)| (*g, Reverse(id.level)));
            if let Some(best) = best
                && !chosen.contains(&best)
            {
                chosen.push(best);
            }
        }
        chosen.sort_by_key(|(g, id)| (*g, Reverse(id.level)));
        chosen.into_iter().map(|(_, id)| id).collect()
    }
}

/// How many of a frame's uploads are kept for the before stream while it
/// has finished tiles waiting.
const BEFORE_UPLOADS: usize = 2;

/// The shortest wait before another look.
const MIN_WAIT: Duration = Duration::from_millis(1);

/// The level a generation's tiles are asked for at: the zoom's, or one
/// coarser (a generation is coarse only where there is a coarser level).
fn level_of(coarse: bool, input: &FrameInput<'_>) -> u8 {
    match coarse && input.level + 1 < input.levels {
        true => input.level + 1,
        false => input.level,
    }
}

#[cfg(test)]
mod tests {
    //! The pacing rules, on a clock the test moves (B1, S2-M2). The worker
    //! is stood in for by `FakeWorker`, which keeps the worker's rules (a
    //! new generation drops the finished and failed tiles of the old one; a
    //! tile drawn for an older generation is thrown away; a failed tile is
    //! not tried again in its generation) and takes a set time per tile
    //! (which may hang on the generation too). The tests that need the
    //! worker itself are in `worker.rs`.

    use super::*;
    use crate::worker::TileFailureKind;
    use std::cell::{Cell, RefCell};
    use std::collections::{HashMap, VecDeque};
    use std::ops::Range;

    const MS: Duration = Duration::from_millis(1);
    const FRAME: Duration = Duration::from_millis(16);

    fn id(level: u8, tx: u32, ty: u32) -> TileId {
        TileId { level, tx, ty }
    }

    /// The level the zoom asks for, and how many there are.
    const LEVEL: u8 = 1;
    const LEVELS: u8 = 4;

    /// At fit, six tiles of level 1 (three by two) are visible; two of
    /// level 2 and one of level 3 cover them. Panned right by `pan` tiles
    /// of level 1, others are.
    fn visible_panned(pan: u32, level: u8) -> Vec<TileId> {
        match level {
            1 => (0..2)
                .flat_map(|ty| (0..3).map(move |tx| id(1, tx + pan, ty)))
                .collect(),
            2 => vec![id(2, 0, 0), id(2, 1, 0)],
            _ => vec![id(3, 0, 0)],
        }
    }

    /// A place on screen and the coarser tiles over it.
    fn covering(place: TileId) -> Vec<TileId> {
        std::iter::once(place)
            .chain(coarser(place, LEVELS))
            .collect()
    }

    /// A tile's time, by the generation it is drawn for and the tile.
    type Cost = Box<dyn Fn(u64, TileId) -> Duration>;
    type Fails = Box<dyn Fn(TileId) -> bool>;

    #[derive(Default)]
    struct FakeState {
        generation: u64,
        wanted: VecDeque<TileId>,
        /// When each will be done, its generation, and the tile.
        running: Vec<(Duration, u64, TileId)>,
        finished: Vec<(u64, TileId)>,
        failed: Vec<TileId>,
        /// Tiles started and then thrown away, finished or not, because
        /// their generation had moved on.
        dropped: usize,
        attempts: HashMap<(u64, TileId), usize>,
        /// Tiles handed over to the viewer.
        taken: usize,
        /// A tile has finished since the last frame: the worker asks the
        /// window for a frame.
        woke: bool,
        /// Every level tiles were asked for at.
        asked: HashSet<u8>,
        /// How many tiles each request asked for, in order.
        wants: Vec<usize>,
    }

    /// The before stream of the stand-in: every tile is drawn at once.
    #[derive(Default)]
    struct FakeBefore {
        generation: u64,
        finished: Vec<(u64, TileId)>,
        /// Every tile drawn, with its generation.
        rendered: Vec<(u64, TileId)>,
        /// Times the stream was put down.
        stopped: usize,
        /// Requests, as (generation, whether its overlay was on).
        asked: Vec<(u64, bool)>,
        /// Tiles that failed in the current generation.
        failed: Vec<TileId>,
        /// Tiles that fail when drawn.
        breaks: Vec<TileId>,
        /// Tiles handed over to the viewer.
        taken: usize,
        /// How many tiles each request asked for, in order.
        wanted: Vec<usize>,
    }

    /// The worker, standing in: `threads` tiles at a time.
    struct FakeWorker {
        before: RefCell<FakeBefore>,
        now: Cell<Duration>,
        threads: usize,
        cost: Cost,
        fails: RefCell<Fails>,
        state: RefCell<FakeState>,
    }

    impl FakeWorker {
        fn dispatch(&self, st: &mut FakeState) {
            let now = self.now.get();
            while st.running.len() < self.threads {
                let Some(id) = st.wanted.pop_front() else {
                    break;
                };
                *st.attempts.entry((st.generation, id)).or_default() += 1;
                let cost = (self.cost)(st.generation, id);
                st.running.push((now + cost, st.generation, id));
            }
        }

        /// Runs the tiles until `to`.
        fn advance(&self, to: Duration) {
            let mut st = self.state.borrow_mut();
            loop {
                let next = st
                    .running
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.0 <= to)
                    .min_by_key(|(_, r)| r.0)
                    .map(|(at, _)| at);
                let Some(at) = next else {
                    break;
                };
                let (end, generation, id) = st.running.remove(at);
                self.now.set(end);
                st.woke = true;
                if generation != st.generation {
                    st.dropped += 1;
                } else if (self.fails.borrow())(id) {
                    st.failed.push(id);
                } else {
                    st.finished.push((generation, id));
                }
                self.dispatch(&mut st);
            }
            self.now.set(to);
        }
    }

    impl TileSource for FakeWorker {
        fn want_tiles(&self, request: &TileRequest, ids: &[TileId]) {
            if request.stream == Stream::Before {
                let mut b = self.before.borrow_mut();
                if b.generation != request.generation {
                    b.failed.clear();
                }
                b.generation = request.generation;
                b.asked.push((request.generation, request.overlay.clipping));
                b.wanted.push(ids.len());
                let generation = b.generation;
                for id in ids {
                    if b.failed.contains(id) {
                        continue;
                    }
                    if b.breaks.contains(id) {
                        b.failed.push(*id);
                    } else if !b.finished.iter().any(|f| f.1 == *id) {
                        b.finished.push((generation, *id));
                        b.rendered.push((generation, *id));
                    }
                }
                return;
            }
            let mut st = self.state.borrow_mut();
            if st.generation != request.generation {
                st.generation = request.generation;
                st.dropped += st.finished.len();
                st.finished.clear();
                st.failed.clear();
            }
            let generation = st.generation;
            st.asked.extend(ids.iter().map(|id| id.level));
            st.wants.push(ids.len());
            let wanted = ids
                .iter()
                .copied()
                .filter(|id| {
                    !st.running.iter().any(|r| r.1 == generation && r.2 == *id)
                        && !st.finished.iter().any(|f| f.1 == *id)
                        && !st.failed.contains(id)
                })
                .collect();
            st.wanted = wanted;
            self.dispatch(&mut st);
        }

        fn take_tiles(&self, stream: Stream, max: usize) -> Vec<(u64, DisplayTile)> {
            if stream == Stream::Before {
                let mut b = self.before.borrow_mut();
                let current = b.generation;
                b.finished.retain(|f| f.0 == current);
                let count = max.min(b.finished.len());
                b.taken += count;
                return b
                    .finished
                    .drain(..count)
                    .map(|(generation, id)| {
                        // Marked apart from the after side's textures.
                        let mut rgba = vec![0u8; 36];
                        rgba[0] = 100 + generation as u8;
                        let tile = DisplayTile {
                            id,
                            width: 1,
                            height: 1,
                            rgba,
                        };
                        (generation, tile)
                    })
                    .collect();
            }
            let mut st = self.state.borrow_mut();
            let count = max.min(st.finished.len());
            st.taken += count;
            st.finished
                .drain(..count)
                .map(|(generation, id)| {
                    // The generation is not part of a tile: the textures
                    // read it back from the first byte.
                    let mut rgba = vec![0u8; 36];
                    rgba[0] = generation as u8;
                    let tile = DisplayTile {
                        id,
                        width: 1,
                        height: 1,
                        rgba,
                    };
                    (generation, tile)
                })
                .collect()
        }

        fn stop_stream(&self, stream: Stream) {
            assert_eq!(stream, Stream::Before, "the after stream is never stopped");
            let mut b = self.before.borrow_mut();
            b.stopped += 1;
            b.finished.clear();
        }

        fn finished_waiting(&self, stream: Stream) -> usize {
            match stream {
                Stream::After => self.state.borrow().finished.len(),
                Stream::Before => {
                    let b = self.before.borrow();
                    b.finished.iter().filter(|f| f.0 == b.generation).count()
                }
            }
        }

        fn tile_failures(&self, stream: Stream) -> Vec<TileFailure> {
            if stream == Stream::Before {
                let b = self.before.borrow();
                return b
                    .failed
                    .iter()
                    .map(|id| TileFailure {
                        stream,
                        generation: b.generation,
                        id: *id,
                        kind: TileFailureKind::Deterministic,
                        message: Arc::from("The before picture's tile doesn't exist."),
                    })
                    .collect();
            }
            let st = self.state.borrow();
            st.failed
                .iter()
                .map(|id| TileFailure {
                    stream: Stream::After,
                    generation: st.generation,
                    id: *id,
                    kind: TileFailureKind::Deterministic,
                    message: Arc::from("That part of the picture doesn't exist."),
                })
                .collect()
        }
    }

    /// Textures that remember the generation they were drawn for.
    struct Marked;

    impl TextureAlloc for Marked {
        type Handle = u8;

        fn upload(&mut self, tile: &DisplayTile, _linear: bool) -> u8 {
            tile.rgba[0]
        }
    }

    fn doc_with_gamma(gamma: f32) -> Arc<EditDoc> {
        let mut doc = EditDoc::default();
        doc.tone.levels.master.gamma = gamma;
        Arc::new(doc)
    }

    /// A frame, as the test saw it.
    struct Seen {
        at: Duration,
        outcome: FrameOutcome,
        /// What was painted: each tile with the generation of its texture.
        painted: Vec<(TileId, u8)>,
        /// For each place on screen, the newest texture there is of it or
        /// of a coarser tile over it.
        newest: Vec<(TileId, Option<u8>)>,
    }

    /// The viewer and the stand-in worker, frame by frame.
    struct Run {
        view: TileView<Marked>,
        worker: FakeWorker,
        t0: Instant,
        key: DrawKey,
        doc: Arc<EditDoc>,
        gamma: f32,
        uploads: usize,
        /// The zoom's level, how many levels there are, and the pan.
        level: u8,
        levels: u8,
        pan: u32,
        /// The visible tiles come nearest-first in another order (a pan
        /// of a pixel can swap tiles at the same distance).
        reversed: bool,
        /// The view changed this frame (the window's size, the zoom or the
        /// pan), as the window reports it.
        moved: bool,
        /// When the view asked to be looked at again.
        repaint_at: Option<Duration>,
        frames: Vec<Seen>,
        /// What is wanted of the before picture (Task 17).
        before: BeforeUse,
    }

    impl Run {
        fn new(threads: usize, cost: impl Fn(TileId) -> Duration + 'static) -> Self {
            Self::by_generation(threads, move |_, id| cost(id))
        }

        /// `new`, each tile's time hanging on its generation too.
        fn by_generation(threads: usize, cost: impl Fn(u64, TileId) -> Duration + 'static) -> Self {
            Run {
                view: TileView::new(1 << 30),
                before: BeforeUse::Off,
                worker: FakeWorker {
                    before: RefCell::default(),
                    now: Cell::new(Duration::ZERO),
                    threads,
                    cost: Box::new(cost),
                    fails: RefCell::new(Box::new(|_| false)),
                    state: RefCell::new(FakeState::default()),
                },
                t0: Instant::now(),
                key: DrawKey {
                    photo: 1,
                    version: 0,
                    display: 7,
                    linear: true,
                    clipping: false,
                },
                doc: doc_with_gamma(1.0),
                gamma: 1.0,
                uploads: 8,
                level: LEVEL,
                levels: LEVELS,
                pan: 0,
                reversed: false,
                moved: false,
                repaint_at: None,
                frames: Vec::new(),
            }
        }

        fn failing(self, fails: impl Fn(TileId) -> bool + 'static) -> Self {
            *self.worker.fails.borrow_mut() = Box::new(fails);
            self
        }

        /// Other pacing times than the app's. Before the first frame.
        fn timed(mut self, times: PacingTimes) -> Self {
            self.view = TileView::with_times(1 << 30, times);
            self
        }

        /// The photo on screen before a slider is touched: drawn sharp,
        /// then left alone for longer than [`DRAG_PAUSE`]. Returns when
        /// the drag may start.
        fn settle(&mut self) -> Duration {
            const SETTLED: Duration = Duration::from_millis(500);
            self.frame(Duration::ZERO, false);
            self.idle(FRAME, SETTLED);
            assert!(self.view.sharp(), "the photo was never drawn sharp");
            SETTLED
        }

        /// The photo settled, then dragged for `length`: when the drag
        /// ended, and its edits.
        fn settled_drag(&mut self, length: Duration) -> (Duration, Vec<Started>) {
            let from = self.settle();
            let seen = self.frames.len();
            self.drag(from, from + length);
            (from + length, self.edits(seen..self.frames.len()))
        }

        fn frame(&mut self, at: Duration, new_layout: bool) {
            self.worker.advance(at);
            self.worker.state.borrow_mut().woke = false;
            let display = IccProfile::srgb();
            let (pan, reversed, levels) = (self.pan, self.reversed, self.levels);
            // As the renderer does, a level the scan doesn't have has no
            // tiles.
            let visible = move |level: u8| {
                let mut ids = match level < levels {
                    true => visible_panned(pan, level),
                    false => Vec::new(),
                };
                if reversed {
                    ids.reverse();
                }
                ids
            };
            let outcome = self.view.frame(
                &FrameInput {
                    now: self.t0 + at,
                    key: self.key,
                    doc: &self.doc,
                    renderer: Weak::new(),
                    display: &display,
                    new_layout,
                    moved: std::mem::take(&mut self.moved),
                    level: self.level,
                    levels: self.levels,
                    visible: &visible,
                    uploads: self.uploads,
                    before: self.before,
                },
                &self.worker,
                &mut Marked,
            );
            self.repaint_at = outcome.repaint_after.map(|after| at + after);
            let painted = outcome
                .draw
                .iter()
                .map(|id| (*id, *self.view.texture(*id).unwrap()))
                .collect();
            let newest = visible(LEVEL)
                .into_iter()
                .map(|place| {
                    let newest = covering(place)
                        .iter()
                        .filter_map(|id| self.view.texture(*id).copied())
                        .max();
                    (place, newest)
                })
                .collect();
            self.frames.push(Seen {
                at,
                outcome,
                painted,
                newest,
            });
        }

        /// A slider move: a new document.
        fn edit(&mut self) {
            self.gamma += 0.01;
            self.doc = doc_with_gamma(self.gamma);
        }

        /// A new document every frame (16 ms) from `from` until before
        /// `to`.
        fn drag(&mut self, from: Duration, to: Duration) {
            let mut at = from;
            while at < to {
                self.edit();
                self.frame(at, false);
                at += FRAME;
            }
        }

        /// No edits from `from` until before `to`. As in the window, a
        /// frame is drawn (on a 16 ms beat) only when the worker has woken
        /// it, or when the view asked to be looked at again.
        fn idle(&mut self, from: Duration, to: Duration) {
            let mut at = from;
            while at < to {
                self.worker.advance(at);
                let woke = self.worker.state.borrow().woke;
                let due = self.repaint_at.is_some_and(|when| when <= at);
                if woke || due {
                    self.frame(at, false);
                }
                at += FRAME;
            }
        }

        fn started(&self) -> Vec<(Duration, &Started)> {
            self.frames
                .iter()
                .flat_map(|f| f.outcome.started.iter().map(move |s| (f.at, s)))
                .collect()
        }

        fn resolved(&self) -> Vec<(Duration, Resolved)> {
            self.frames
                .iter()
                .filter_map(|f| f.outcome.resolved.map(|r| (f.at, r)))
                .collect()
        }

        /// The edit generations started in `frames` (indices into
        /// `self.frames`), oldest first.
        fn edits(&self, frames: Range<usize>) -> Vec<Started> {
            self.frames[frames]
                .iter()
                .flat_map(|f| f.outcome.started.iter())
                .filter(|s| s.edit)
                .cloned()
                .collect()
        }

        /// How long `generation` took to be resolved, if it was.
        fn took(&self, generation: u64) -> Option<Duration> {
            self.resolved()
                .into_iter()
                .find(|(_, r)| r.generation == generation)
                .map(|(_, r)| r.took)
        }

        /// Edit generations presented (every visible tile drawn) by `to`.
        fn presented_by(&self, to: Duration) -> usize {
            let edits: HashSet<u64> = self
                .started()
                .iter()
                .filter(|(_, s)| s.edit)
                .map(|(_, s)| s.generation)
                .collect();
            self.resolved()
                .iter()
                .filter(|(at, r)| *at <= to && !r.failed && edits.contains(&r.generation))
                .count()
        }

        fn now(&self) -> Instant {
            self.t0 + self.frames.last().map_or(Duration::ZERO, |f| f.at)
        }
    }

    #[test]
    fn generations_faster_than_tiles_still_reach_the_screen() {
        // A document every 16 ms; each tile takes 30 ms on four threads.
        let mut run = Run::new(4, |_| 30 * MS);
        run.drag(Duration::ZERO, 1000 * MS);
        let presented = run.presented_by(1000 * MS);
        assert!(presented >= 3, "{presented} generations presented in 1 s");
        assert_eq!(run.view.edits_drawn(run.now()).drawn, presented);
    }

    #[test]
    fn a_tile_slower_than_the_timeout_still_reaches_the_screen() {
        // Each tile takes 200 ms, far longer than a redraw may take before
        // it counts as slow (`SLOW_REDRAW`). The photo is on screen first,
        // as in the app, so the count doesn't rest on its opening draw: the
        // drag's own first two edits are the two slow sharp redraws (400 ms
        // each), then a coarser one comes every 208 ms. That presents 5 in
        // the 1.5 s, one more than the plan's 4.
        let mut run = Run::new(4, |_| 200 * MS);
        let from = run.settle();
        run.drag(from, from + 1500 * MS);
        let presented = run.presented_by(from + 1500 * MS);
        assert!(presented >= 4, "{presented} generations presented in 1.5 s");
        // None started is dropped: every one is resolved but the one still
        // being drawn, and no tile was drawn and thrown away.
        let (started, resolved) = (run.started().len(), run.resolved().len());
        assert!(
            started <= resolved + 1,
            "{started} started, {resolved} resolved"
        );
        assert_eq!(run.worker.state.borrow().dropped, 0);
    }

    #[test]
    fn mixed_fast_and_slow_tiles_make_progress() {
        let slow = id(1, 0, 0);
        let mut run = Run::new(4, move |id| if id == slow { 200 * MS } else { 5 * MS });
        run.drag(Duration::ZERO, 1500 * MS);
        let presented = run.presented_by(1500 * MS);
        assert!(presented >= 4, "{presented} generations presented in 1.5 s");
        // They keep coming: never more than 250 ms without one, after the
        // first.
        let times: Vec<Duration> = run.resolved().iter().map(|(at, _)| *at).collect();
        let longest = times.windows(2).map(|w| w[1] - w[0]).max().unwrap();
        assert!(longest <= 250 * MS, "{longest:?} without a new picture");
        assert!(*times.last().unwrap() >= 1250 * MS);
    }

    #[test]
    fn an_upload_backlog_does_not_count_as_presented() {
        let mut run = Run::new(8, |_| 5 * MS);
        run.uploads = 0;
        run.drag(Duration::ZERO, 200 * MS);
        // Every tile of the first generation has arrived from the worker,
        // but none is uploaded: it is not presented, and no other starts.
        assert_eq!(run.worker.state.borrow().finished.len(), 6);
        assert_eq!(run.started().len(), 1, "a new generation started");
        assert!(run.resolved().is_empty());
        assert_eq!(run.view.edits_drawn(run.now()), EditsDrawn::default());
        // Uploaded and drawn: now it is presented, and the latest document
        // starts.
        run.uploads = 8;
        run.frame(200 * MS, false);
        let last = run.frames.last().unwrap();
        assert_eq!(last.outcome.resolved.map(|r| r.generation), Some(1));
        assert_eq!(last.outcome.started.len(), 1);
        assert!(Arc::ptr_eq(&last.outcome.started[0].doc, &run.doc));
    }

    #[test]
    fn release_during_rendering_draws_the_latest_document() {
        // Long enough for two slow sharp redraws (400 ms each), so the
        // drag has gone coarser by the release.
        let mut run = Run::new(4, |_| 200 * MS);
        run.drag(Duration::ZERO, 1000 * MS);
        let released = run.frames.len();
        let (level, rendering) = run
            .started()
            .last()
            .map(|(_, s)| (s.level, s.generation))
            .unwrap();
        assert!(
            level > LEVEL,
            "the test needs a coarser generation rendering at the release"
        );
        assert!(
            !run.resolved()
                .iter()
                .any(|(_, r)| r.generation == rendering),
            "the test needs a generation still rendering at the release"
        );
        run.idle(1000 * MS, 3000 * MS);

        // The generation being drawn at the release is finished...
        assert!(
            run.resolved()
                .iter()
                .any(|(_, r)| r.generation == rendering)
        );
        // ...and the last one is the latest document, at full sharpness,
        // and on screen.
        let (_, last) = *run.started().last().unwrap();
        assert!(Arc::ptr_eq(&last.doc, &run.doc));
        assert_eq!(last.level, LEVEL);
        let last_gen = last.generation;
        assert!(run.frames[released..].iter().any(|f| {
            f.outcome
                .resolved
                .is_some_and(|r| r.generation == last_gen && !r.failed)
        }));
        assert!(run.view.sharp());
        assert_eq!(run.worker.state.borrow().dropped, 0);
    }

    #[test]
    fn a_photo_switch_during_a_drag_starts_at_once() {
        let mut run = Run::new(4, |_| 200 * MS);
        run.drag(Duration::ZERO, 300 * MS);
        let before = run.view.generation();
        assert!(
            !run.resolved().iter().any(|(_, r)| r.generation == before),
            "the test needs a generation still rendering"
        );
        // Another photo: started in the same frame, not after the one
        // being drawn.
        run.key.photo = 2;
        run.edit();
        run.frame(300 * MS, true);
        let started = &run.frames.last().unwrap().outcome.started;
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].generation, before + 1);
        assert!(Arc::ptr_eq(&started[0].doc, &run.doc));
        // So does another version of the same photo.
        run.drag(316 * MS, 400 * MS);
        let before = run.view.generation();
        run.key.version = 1;
        run.edit();
        run.frame(400 * MS, false);
        let started = &run.frames.last().unwrap().outcome.started;
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].generation, before + 1);
    }

    #[test]
    fn a_failed_redraw_is_not_counted_as_drawn() {
        // Never coarser: the broken tile is at the zoom's level, and the
        // coarser level doesn't have it. (These redraws take 64 ms, which
        // the app's times would soon draw coarser.)
        let broken = id(1, 1, 0);
        let mut run = Run::new(4, |_| 30 * MS)
            .failing(move |id| id == broken)
            .timed(PacingTimes {
                slow_redraw: Duration::from_secs(3600),
                ..PacingTimes::default()
            });
        run.drag(Duration::ZERO, 1000 * MS);
        let counts = run.view.edits_drawn(run.now());
        assert_eq!(counts.drawn, 0, "a redraw with a tile missing was counted");
        assert!(counts.failed >= 3, "{counts:?}");
        assert_eq!(run.presented_by(1000 * MS), 0);
    }

    #[test]
    fn newer_coarse_tiles_are_drawn_over_older_fine_ones() {
        // Slow tiles: the drag goes to the coarser level, then back to full
        // sharpness after the release.
        let mut run = Run::new(4, |_| 200 * MS);
        run.drag(Duration::ZERO, 1000 * MS);
        run.idle(1000 * MS, 2500 * MS);
        let coarse = run
            .started()
            .iter()
            .filter(|(_, s)| s.level > LEVEL)
            .count();
        assert!(coarse > 0, "no generation was drawn coarser");

        // In every frame, each place on screen shows the newest picture
        // there is of it: what is painted last over a place is the newest
        // texture of it or of a coarser tile over it.
        for frame in &run.frames {
            for (place, newest) in &frame.newest {
                let covering = covering(*place);
                let top = frame
                    .painted
                    .iter()
                    .rev()
                    .find(|(id, _)| covering.contains(id))
                    .map(|(_, g)| *g);
                assert_eq!(top, *newest, "at {:?}, {place:?}", frame.at);
            }
        }
    }

    #[test]
    fn an_upload_backlog_is_drawn_without_another_wake() {
        // Six tiles finish together; four are uploaded a frame. No tile
        // finishes after that, so the worker never wakes the window again:
        // the view must ask for the frame that uploads the rest.
        let mut run = Run::new(8, |_| 5 * MS);
        run.uploads = 4;
        run.frame(Duration::ZERO, false);
        run.idle(16 * MS, 500 * MS);
        assert!(
            run.resolved()
                .iter()
                .any(|(_, r)| r.generation == 1 && !r.failed),
            "the last two tiles were never uploaded"
        );
        assert!(run.view.sharp());
    }

    #[test]
    fn a_small_resize_while_a_document_waits_keeps_the_generation() {
        // The window's own layout moves the view by a pixel (the top bar
        // wrapping when a message appears): the same tiles are visible.
        let mut run = Run::new(4, |_| 200 * MS);
        run.drag(Duration::ZERO, 100 * MS);
        let drawing = run.view.generation();
        run.edit();
        run.moved = true;
        run.frame(100 * MS, false);
        assert!(run.frames.last().unwrap().outcome.started.is_empty());
        assert_eq!(run.view.generation(), drawing, "the generation was left");
        run.drag(116 * MS, 1000 * MS);
        assert_eq!(run.worker.state.borrow().dropped, 0);
    }

    #[test]
    fn a_zoom_or_pan_starts_the_waiting_document_at_once() {
        let mut run = Run::new(4, |_| 200 * MS);
        run.drag(Duration::ZERO, 100 * MS);
        // A pan that brings other tiles into view.
        let before = run.view.generation();
        run.edit();
        run.pan = 1;
        run.moved = true;
        run.frame(100 * MS, false);
        let started = &run.frames.last().unwrap().outcome.started;
        assert_eq!(
            started.len(),
            1,
            "the pan did not start the waiting document"
        );
        assert_eq!(started[0].generation, before + 1);
        assert!(Arc::ptr_eq(&started[0].doc, &run.doc));
        // A zoom to another level.
        run.drag(116 * MS, 200 * MS);
        let before = run.view.generation();
        run.edit();
        run.level = 2;
        run.moved = true;
        run.frame(200 * MS, false);
        let started = &run.frames.last().unwrap().outcome.started;
        assert_eq!(
            started.len(),
            1,
            "the zoom did not start the waiting document"
        );
        assert_eq!(started[0].generation, before + 1);
    }

    #[test]
    fn a_slow_drag_goes_one_level_coarser_never_more() {
        let mut run = Run::new(4, |_| 200 * MS);
        run.drag(Duration::ZERO, 3000 * MS);
        let levels: HashSet<u8> = run.started().iter().map(|(_, s)| s.level).collect();
        assert!(levels.contains(&(LEVEL + 1)), "never coarser: {levels:?}");
        // The readout counts them among those drawn, and apart.
        let counts = run.view.edits_drawn(run.now());
        assert!(
            counts.coarse > 0 && counts.coarse <= counts.drawn,
            "{counts:?}"
        );
        assert!(
            levels.iter().all(|l| *l == LEVEL || *l == LEVEL + 1),
            "{levels:?}"
        );
    }

    #[test]
    fn returning_to_the_document_being_drawn_clears_the_wait() {
        let mut run = Run::new(4, |_| 200 * MS);
        run.frame(Duration::ZERO, false);
        let drawing = Arc::clone(&run.doc);
        // A slider moved and moved back before the redraw finished.
        run.edit();
        run.frame(16 * MS, false);
        run.doc = Arc::clone(&drawing);
        run.frame(32 * MS, false);
        run.idle(48 * MS, 2000 * MS);
        assert_eq!(run.resolved().len(), 1);
        assert_eq!(run.started().len(), 1, "the same document was drawn again");
    }

    #[test]
    fn at_the_coarsest_level_a_slow_drag_stays_sharp() {
        // The zoom's level is the last: there is nothing coarser, so every
        // generation is already sharp, and no document is drawn a second
        // time for sharpness after the release. The drag is long enough for
        // two slow sharp redraws (200 ms each), and more.
        let mut run = Run::new(4, |_| 100 * MS);
        run.levels = LEVEL + 1;
        run.drag(Duration::ZERO, 600 * MS);
        assert!(run.view.slow, "the test needs a drag that went slow");
        run.idle(600 * MS, 2000 * MS);
        assert!(run.started().iter().all(|(_, s)| s.level == LEVEL));
        let started = run.started();
        for (i, (at, s)) in started.iter().enumerate() {
            assert!(
                !started[..i]
                    .iter()
                    .any(|(_, t)| Arc::ptr_eq(&t.doc, &s.doc)),
                "at {at:?} a document already drawn was drawn again"
            );
        }
        assert!(run.view.sharp());
    }

    #[test]
    fn a_new_drag_starts_at_full_sharpness() {
        let mut run = Run::new(4, |_| 200 * MS);
        run.drag(Duration::ZERO, 1000 * MS);
        assert!(run.started().iter().any(|(_, s)| s.level > LEVEL));
        run.idle(1000 * MS, 3000 * MS);
        let seen = run.frames.len();
        run.drag(3000 * MS, 3100 * MS);
        let first = run.frames[seen..]
            .iter()
            .find_map(|f| f.outcome.started.first())
            .unwrap();
        assert_eq!(first.level, LEVEL, "the new drag began coarser");
    }

    #[test]
    fn the_same_tiles_in_another_order_keep_the_generation() {
        let mut run = Run::new(4, |_| 200 * MS);
        run.drag(Duration::ZERO, 100 * MS);
        let drawing = run.view.generation();
        // A pan of a pixel: the same tiles, nearest the middle in another
        // order.
        run.edit();
        run.reversed = true;
        run.moved = true;
        run.frame(100 * MS, false);
        assert!(run.frames.last().unwrap().outcome.started.is_empty());
        assert_eq!(run.view.generation(), drawing, "the generation was left");
    }

    #[test]
    fn zooming_to_the_coarsest_level_mid_drag_draws_real_tiles() {
        // A slow drag, stopped in the frame where a coarser generation
        // starts with the latest document: it is being drawn, and nothing
        // waits.
        let mut run = Run::new(4, |_| 200 * MS);
        run.drag(Duration::ZERO, 600 * MS);
        let mut at = 600 * MS;
        let coarser = loop {
            run.edit();
            run.frame(at, false);
            at += FRAME;
            let started = &run.frames.last().unwrap().outcome.started;
            if let Some(s) = started.last()
                && s.level > LEVEL
                && Arc::ptr_eq(&s.doc, &run.doc)
            {
                break s.generation;
            }
            assert!(at < 5000 * MS, "no coarser generation started");
        };
        // Zoomed out to the last level: there is nothing coarser, so the
        // document is drawn there (in a generation started again at that
        // level), and counted as drawn only once it is.
        run.level = LEVELS - 1;
        run.moved = true;
        run.idle(at, at + 2000 * MS);
        let drawing = run
            .started()
            .iter()
            .find(|(_, s)| s.generation > coarser && Arc::ptr_eq(&s.doc, &run.doc))
            .map(|(_, s)| {
                assert_eq!(s.level, LEVELS - 1);
                s.generation
            })
            .unwrap();
        assert!(
            run.resolved()
                .iter()
                .any(|(_, r)| r.generation == drawing && !r.failed)
        );
        assert!(
            run.worker
                .state
                .borrow()
                .attempts
                .contains_key(&(drawing, id(3, 0, 0))),
            "resolved with nothing drawn"
        );
        assert!(run.view.sharp());
    }

    #[test]
    fn a_generation_is_reported_at_the_level_it_is_drawn() {
        // A slow drag, stopped in the frame where a coarser generation
        // starts with the latest document; nothing waits.
        let mut run = Run::new(4, |_| 200 * MS);
        run.drag(Duration::ZERO, 600 * MS);
        let mut at = 600 * MS;
        loop {
            run.edit();
            run.frame(at, false);
            at += FRAME;
            let started = &run.frames.last().unwrap().outcome.started;
            if started
                .last()
                .is_some_and(|s| s.level > LEVEL && Arc::ptr_eq(&s.doc, &run.doc))
            {
                break;
            }
            assert!(at < 5000 * MS, "no coarser generation started");
        }
        // Zoomed out to the last level for two frames, then back in before
        // anything is resolved.
        run.level = LEVELS - 1;
        run.moved = true;
        run.frame(at, false);
        run.frame(at + FRAME, false);
        run.level = LEVEL;
        run.frame(at + 2 * FRAME, false);
        run.idle(at + 3 * FRAME, at + 3000 * MS);
        // Every generation resolved was reported at the level of the tiles
        // it was drawn with (the bench counts the coarser ones by it).
        let started: HashMap<u64, u8> = run
            .started()
            .iter()
            .map(|(_, s)| (s.generation, s.level))
            .collect();
        let st = run.worker.state.borrow();
        let mut checked = 0;
        for (_, r) in run.resolved() {
            let level = started[&r.generation];
            let drawn: HashSet<u8> = st
                .attempts
                .keys()
                .filter(|(g, _)| *g == r.generation)
                .map(|(_, id)| id.level)
                .collect();
            assert_eq!(
                drawn,
                HashSet::from([level]),
                "generation {} reported at level {level}",
                r.generation
            );
            checked += 1;
        }
        assert!(checked >= 2, "{checked} generations resolved");
    }

    /// A zoom to another level after a generation is resolved, with
    /// nothing waiting, starts a generation at the new level (not an edit):
    /// tiles are never asked for at a level other than their generation's
    /// (review M4).
    #[test]
    fn a_zoom_after_a_redraw_starts_a_generation_at_the_new_level() {
        let mut run = Run::new(4, |_| 5 * MS);
        run.frame(Duration::ZERO, false);
        run.idle(FRAME, 500 * MS);
        assert!(run.view.sharp());
        run.level = LEVEL + 1;
        run.moved = true;
        run.frame(500 * MS, false);
        run.idle(500 * MS + FRAME, 1000 * MS);
        assert!(run.view.sharp());
        let started: HashMap<u64, (u8, bool)> = run
            .started()
            .iter()
            .map(|(_, s)| (s.generation, (s.level, s.edit)))
            .collect();
        assert!(
            started
                .values()
                .any(|&(level, edit)| level == LEVEL + 1 && !edit),
            "{started:?}"
        );
        let st = run.worker.state.borrow();
        for (generation, id) in st.attempts.keys() {
            assert_eq!(id.level, started[generation].0, "generation {generation}");
        }
    }

    // Softer only when needed (decision 65). On the test's 16 ms beat a
    // redraw is resolved two frames (32 ms) or three frames (48 ms) after
    // it starts, the nearest just under and just over `SLOW_REDRAW`, as on
    // a 60 Hz screen. With eight threads, the six tiles of a sharp redraw
    // are drawn at once: tiles of 20 or 30 ms give 32 ms, tiles of 40 ms
    // give 48 ms.

    #[test]
    fn sharp_redraws_just_over_the_threshold_make_the_drag_coarser() {
        let mut run = Run::new(8, |_| 40 * MS);
        let (_, edits) = run.settled_drag(500 * MS);
        // The first two edits were sharp; from the third, every edit of the
        // drag was one level coarser.
        let levels: Vec<u8> = edits.iter().map(|s| s.level).collect();
        assert!(
            levels.len() >= 8
                && levels[..2] == [LEVEL, LEVEL]
                && levels[2..].iter().all(|l| *l == LEVEL + 1),
            "{levels:?}"
        );
        // Those two sharp redraws were just over the threshold.
        for s in &edits[..2] {
            let took = run.took(s.generation).unwrap();
            assert!(took == 48 * MS && took > SLOW_REDRAW, "{took:?}");
        }
    }

    #[test]
    fn one_slow_sharp_redraw_among_fast_ones_keeps_the_drag_sharp() {
        // By turns: the even generations' tiles take 40 ms (48 ms, slow),
        // the odd ones' 20 ms (32 ms, fast). The drag's first edit is the
        // second generation, so its redraws go slow, fast, slow, fast…
        let mut run = Run::by_generation(8, |generation, _| match generation % 2 {
            0 => 40 * MS,
            _ => 20 * MS,
        });
        let (_, edits) = run.settled_drag(1000 * MS);
        let levels: Vec<u8> = edits.iter().map(|s| s.level).collect();
        assert!(
            levels.iter().all(|l| *l == LEVEL),
            "the drag went coarser: {levels:?}"
        );
        // It was slow, fast, slow, fast… all the drag (the last edit is
        // still being drawn).
        let took: Vec<Duration> = edits
            .iter()
            .filter_map(|s| run.took(s.generation))
            .collect();
        assert!(took.len() >= 20, "{took:?}");
        for (i, took) in took.iter().enumerate() {
            match i % 2 {
                0 => assert!(*took == 48 * MS && *took > SLOW_REDRAW, "{i}: {took:?}"),
                _ => assert!(*took == 32 * MS && *took <= SLOW_REDRAW, "{i}: {took:?}"),
            }
        }
    }

    #[test]
    fn sharp_redraws_just_under_the_threshold_stay_sharp_all_drag() {
        let mut run = Run::new(8, |_| 30 * MS);
        let from = run.settle();
        let seen = run.frames.len();
        run.drag(from, from + 2000 * MS);
        let dragged = run.frames.len();
        run.idle(from + 2000 * MS, from + 2500 * MS);
        // Nothing coarser, through the drag and its release.
        let started: Vec<u8> = run.frames[seen..]
            .iter()
            .flat_map(|f| f.outcome.started.iter().map(|s| s.level))
            .collect();
        assert!(
            started.iter().all(|l| *l == LEVEL),
            "the drag went coarser: {started:?}"
        );
        // Every redraw of the drag was just under the threshold.
        let took: Vec<Duration> = run.frames[seen..dragged]
            .iter()
            .filter_map(|f| f.outcome.resolved.map(|r| r.took))
            .collect();
        assert!(took.len() >= 50, "{took:?}");
        assert!(
            took.iter().all(|t| *t == 32 * MS && *t <= SLOW_REDRAW),
            "{took:?}"
        );
        assert!(run.view.sharp());
    }

    #[test]
    fn a_fast_coarser_redraw_does_not_bring_sharpness_back_mid_drag() {
        // Sharp redraws just over the threshold (48 ms); the coarser
        // level's tiles take 5 ms, so a coarser redraw is fast (one frame).
        let mut run = Run::new(8, |id| match id.level {
            LEVEL => 40 * MS,
            _ => 5 * MS,
        });
        let (_, edits) = run.settled_drag(1000 * MS);
        let levels: Vec<u8> = edits.iter().map(|s| s.level).collect();
        let coarser = levels
            .iter()
            .position(|l| *l > LEVEL)
            .expect("the drag never went coarser");
        // Once coarser, every edit of the drag is coarser.
        assert!(
            levels[coarser..].iter().all(|l| *l == LEVEL + 1),
            "sharp again mid-drag: {levels:?}"
        );
        // Those redraws were fast, well under the threshold.
        let took: Vec<Duration> = edits[coarser..]
            .iter()
            .filter_map(|s| run.took(s.generation))
            .collect();
        assert!(took.len() >= 20, "{took:?}");
        assert!(
            took.iter().all(|t| *t == FRAME && *t <= SLOW_REDRAW),
            "{took:?}"
        );
    }

    #[test]
    fn after_a_pause_the_next_drag_needs_two_slow_redraws_again() {
        let mut run = Run::new(8, |_| 40 * MS);
        let (ended, first) = run.settled_drag(500 * MS);
        run.idle(ended, ended + 500 * MS);
        // The pause brought sharpness back: the latest document, drawn at
        // the zoom's level.
        let (_, last) = *run.started().last().unwrap();
        assert!(Arc::ptr_eq(&last.doc, &run.doc));
        assert_eq!(last.level, LEVEL);
        assert!(run.view.sharp());
        let seen = run.frames.len();
        run.drag(ended + 500 * MS, ended + 1000 * MS);
        let second = run.edits(seen..run.frames.len());

        // Each drag: two sharp edits, each just over the threshold, then
        // one level coarser. The second drag counted from nothing.
        for (which, edits) in [("first", &first), ("second", &second)] {
            let levels: Vec<u8> = edits.iter().map(|s| s.level).collect();
            assert!(
                levels.len() > 3 && levels[..3] == [LEVEL, LEVEL, LEVEL + 1],
                "{which} drag: {levels:?}"
            );
            for s in &edits[..2] {
                let took = run.took(s.generation).unwrap();
                assert!(
                    took == 48 * MS && took > SLOW_REDRAW,
                    "{which} drag: {took:?}"
                );
            }
        }
    }

    #[test]
    fn a_slow_coarser_redraw_adds_nothing_to_the_count() {
        // Sharp redraws just over the threshold (48 ms); the coarser
        // level's tiles take 200 ms, so a coarser redraw is slow (208 ms).
        let mut run = Run::new(8, |id| match id.level {
            LEVEL => 40 * MS,
            _ => 200 * MS,
        });
        // Seven frames: two sharp edits, and the coarser one they bring
        // starts in the last.
        let (ended, first) = run.settled_drag(7 * FRAME);
        let levels: Vec<u8> = first.iter().map(|s| s.level).collect();
        assert_eq!(levels, [LEVEL, LEVEL, LEVEL + 1]);
        let coarser = first[2].generation;
        // A pause (ten frames, longer than `DRAG_PAUSE`) while it is still
        // being drawn; it is resolved during the next drag.
        run.idle(ended, ended + 10 * FRAME);
        let seen = run.frames.len();
        run.drag(ended + 10 * FRAME, ended + 10 * FRAME + 500 * MS);
        let resolved_in_second = run.frames[seen..]
            .iter()
            .any(|f| f.outcome.resolved.is_some_and(|r| r.generation == coarser));
        assert!(resolved_in_second, "the test needs it resolved in the drag");
        let took = run.took(coarser).unwrap();
        assert!(took == 208 * MS && took > SLOW_REDRAW, "{took:?}");

        // It counted for nothing: the second drag still needed two slow
        // sharp redraws of its own.
        let second = run.edits(seen..run.frames.len());
        let levels: Vec<u8> = second.iter().map(|s| s.level).collect();
        assert!(
            levels.len() > 3 && levels[..3] == [LEVEL, LEVEL, LEVEL + 1],
            "{levels:?}"
        );
        for s in &second[..2] {
            let took = run.took(s.generation).unwrap();
            assert!(took == 48 * MS && took > SLOW_REDRAW, "{took:?}");
        }
    }

    #[test]
    fn another_photo_mid_drag_starts_sharp_and_counts_from_nothing() {
        let mut run = Run::new(8, |_| 40 * MS);
        let (ended, _) = run.settled_drag(500 * MS);
        assert!(run.view.slow, "the test needs a drag gone coarser");
        // Another photo, and the drag goes on.
        let seen = run.frames.len();
        run.key.photo = 2;
        run.edit();
        run.frame(ended, true);
        run.drag(ended + FRAME, ended + 500 * MS);
        // The new photo's first redraw (not an edit) counts like an edit:
        // it and the first edit, sharp and each just over the threshold,
        // make the drag coarser from the second edit.
        let started: Vec<Started> = run.frames[seen..]
            .iter()
            .flat_map(|f| f.outcome.started.iter().cloned())
            .collect();
        assert!(!started[0].edit);
        let levels: Vec<u8> = started.iter().map(|s| s.level).collect();
        assert!(
            levels.len() > 3 && levels[..3] == [LEVEL, LEVEL, LEVEL + 1],
            "{levels:?}"
        );
        for s in &started[..2] {
            let took = run.took(s.generation).unwrap();
            assert!(took == 48 * MS && took > SLOW_REDRAW, "{took:?}");
        }
    }

    // ------------------------------------------------- before and after

    /// Every tile of the zoom's level on screen, as it is drawn.
    const VISIBLE: usize = 6;

    /// A run with the before picture wanted, settled.
    fn run_with_before() -> Run {
        let mut run = Run::new(4, |_| 5 * MS);
        run.before = BeforeUse::Shown;
        run.settle();
        run
    }

    fn before_drawn(run: &Run) -> usize {
        run.worker.before.borrow().rendered.len()
    }

    /// A whole tone drag in the split view (100 documents) uses the one
    /// before document and the one before generation, and draws no before
    /// tile again after the first full draw: the before side is built
    /// once, not once per after document.
    #[test]
    fn the_before_document_is_built_once() {
        let mut run = run_with_before();
        assert_eq!(before_drawn(&run), VISIBLE, "the first full draw");
        let first = Arc::clone(run.view.before_doc().expect("a before document"));
        let generation = run.view.before_generation();
        assert!(generation > 0);
        let after_generation = run.view.generation();
        let mut at = Duration::from_millis(600);
        for _ in 0..100 {
            run.edit();
            run.frame(at, false);
            at += FRAME;
        }
        run.idle(at, at + Duration::from_millis(600));
        // A hundred after documents were made, and drawn.
        assert!(run.view.generation() > after_generation + 10);
        // The before side never moved.
        assert!(Arc::ptr_eq(run.view.before_doc().unwrap(), &first));
        assert_eq!(run.view.before_generation(), generation);
        assert_eq!(run.view.before_builds(), 1);
        assert_eq!(
            before_drawn(&run),
            VISIBLE,
            "no before tile was drawn again"
        );
        // The before picture is the document with the tone off.
        assert_eq!(first.tone, pe_engine::Tone::default());
    }

    fn doc_with_exposure(exposure: f32) -> Arc<EditDoc> {
        let mut doc = EditDoc::default();
        doc.film.scan_type = pe_engine::ScanType::RawNegative;
        doc.conversion = Some(pe_engine::Conversion {
            exposure,
            ..Default::default()
        });
        Arc::new(doc)
    }

    /// A conversion drag in the split view: the before side holds still
    /// through it (the same document, no tile drawn again), then follows
    /// the conversion once the drag has ended, without another edit.
    #[test]
    fn the_before_side_holds_through_a_conversion_drag_and_follows_after() {
        let mut run = run_with_before();
        run.doc = doc_with_exposure(0.0);
        let mut at = Duration::from_millis(600);
        run.frame(at, false);
        run.idle(at + FRAME, at + Duration::from_millis(400));
        at += Duration::from_millis(400);
        let first = Arc::clone(run.view.before_doc().unwrap());
        let gen0 = run.view.before_generation();
        let drawn0 = before_drawn(&run);
        for i in 1..=30 {
            run.doc = doc_with_exposure(i as f32 * 0.02);
            run.frame(at, false);
            at += FRAME;
            assert!(Arc::ptr_eq(run.view.before_doc().unwrap(), &first));
        }
        assert_eq!(run.view.before_generation(), gen0);
        assert_eq!(before_drawn(&run), drawn0);
        run.idle(at, at + Duration::from_millis(600));
        let after = run.view.before_doc().unwrap();
        assert!(!Arc::ptr_eq(after, &first), "rebuilt once the drag ended");
        assert_eq!(after.conversion, run.doc.conversion);
        assert!(run.view.before_generation() > gen0);
        assert_eq!(before_drawn(&run), drawn0 + VISIBLE);
    }

    /// A conversion change followed at once by a tone drag: the before side
    /// follows the new conversion during the tone drag (once the
    /// conversion's own pause is over), not after the whole drag.
    #[test]
    fn a_tone_drag_after_a_conversion_change_does_not_hold_the_before_side() {
        let mut run = run_with_before();
        run.doc = doc_with_exposure(0.0);
        let mut at = Duration::from_millis(600);
        run.frame(at, false);
        run.idle(at + FRAME, at + Duration::from_millis(400));
        at += Duration::from_millis(400);
        let first = Arc::clone(run.view.before_doc().unwrap());
        // The conversion changes, then tone drags on without a pause.
        run.doc = doc_with_exposure(1.0);
        run.frame(at, false);
        at += FRAME;
        let new_conversion = run.doc.conversion.clone();
        for i in 0..40 {
            let mut doc = (*run.doc).clone();
            doc.tone.levels.master.gamma = 1.0 + i as f32 * 0.01;
            run.doc = Arc::new(doc);
            run.frame(at, false);
            at += FRAME;
        }
        let during = run.view.before_doc().unwrap();
        assert!(!Arc::ptr_eq(during, &first), "still the old conversion");
        assert_eq!(during.conversion, new_conversion);
    }

    /// The before side was shown, put away, the conversion changed while it
    /// was away, and a tone drag is on when it is shown again: it is built
    /// from the current conversion at once.
    #[test]
    fn a_before_side_shown_mid_tone_drag_is_not_stale() {
        let mut run = run_with_before();
        run.doc = doc_with_exposure(0.0);
        let mut at = Duration::from_millis(600);
        run.frame(at, false);
        run.before = BeforeUse::Kept;
        run.idle(at + FRAME, at + Duration::from_millis(400));
        at += Duration::from_millis(400);
        run.doc = doc_with_exposure(1.0);
        run.frame(at, false);
        at += Duration::from_millis(400);
        run.before = BeforeUse::Kept;
        for i in 0..10 {
            let mut doc = (*run.doc).clone();
            doc.tone.levels.master.gamma = 1.0 + i as f32 * 0.01;
            run.doc = Arc::new(doc);
            run.frame(at, false);
            at += FRAME;
        }
        run.before = BeforeUse::Shown;
        run.doc = Arc::new((*run.doc).clone());
        run.frame(at, false);
        assert_eq!(
            run.view.before_doc().unwrap().conversion,
            run.doc.conversion
        );
    }

    /// A change of anything the before side shows builds a new one and
    /// draws it again; a tone change doesn't; a change of the screen's
    /// profile draws both sides again.
    #[test]
    fn the_before_document_follows_film_profile_and_turns() {
        let mut run = run_with_before();
        let mut at = Duration::from_millis(600);
        let mut next = |run: &mut Run, new_layout: bool| {
            at += Duration::from_millis(100);
            run.frame(at, new_layout);
            run.idle(at + FRAME, at + Duration::from_millis(100));
            at += Duration::from_millis(100);
        };
        let state = |run: &Run| {
            (
                Arc::clone(run.view.before_doc().unwrap()),
                run.view.before_generation(),
                run.view.generation(),
                before_drawn(run),
            )
        };

        let (doc0, gen0, _, drawn0) = state(&run);
        // The film setup.
        let mut doc = (*run.doc).clone();
        doc.film.souped = true;
        run.doc = Arc::new(doc);
        next(&mut run, false);
        let (doc1, gen1, _, drawn1) = state(&run);
        assert!(!Arc::ptr_eq(&doc0, &doc1) && gen1 > gen0);
        assert!(doc1.film.souped);
        assert_eq!(drawn1, drawn0 + VISIBLE, "drawn again");

        // The input profile.
        let mut doc = (*run.doc).clone();
        doc.input_profile = pe_engine::InputProfileChoice::AdobeRgb;
        run.doc = Arc::new(doc);
        next(&mut run, false);
        let (doc2, gen2, _, drawn2) = state(&run);
        assert!(!Arc::ptr_eq(&doc1, &doc2) && gen2 > gen1);
        assert_eq!(doc2.input_profile, pe_engine::InputProfileChoice::AdobeRgb);
        assert_eq!(drawn2, drawn1 + VISIBLE);

        // A turn (which is a new layout).
        let mut doc = (*run.doc).clone();
        doc.geometry = pe_engine::Geometry {
            quarter_turns: 1,
            ..Default::default()
        };
        run.doc = Arc::new(doc);
        next(&mut run, true);
        let (doc3, gen3, _, drawn3) = state(&run);
        assert!(!Arc::ptr_eq(&doc2, &doc3) && gen3 > gen2);
        assert_eq!(doc3.geometry.quarter_turns, 1);
        assert_eq!(drawn3, drawn2 + VISIBLE);

        // A tone change leaves the before side alone.
        let mut doc = (*run.doc).clone();
        doc.tone.levels.master.gamma = 1.9;
        run.doc = Arc::new(doc);
        next(&mut run, false);
        let (doc4, gen4, _, drawn4) = state(&run);
        assert!(Arc::ptr_eq(&doc3, &doc4) && gen4 == gen3 && drawn4 == drawn3);

        // Another photo, or version, is a new one too.
        run.key.version = 1;
        next(&mut run, false);
        let (doc5, gen5, _, drawn5) = state(&run);
        assert!(!Arc::ptr_eq(&doc4, &doc5) && gen5 > gen4);
        assert_eq!(drawn5, drawn4 + VISIBLE);

        // The screen's profile: both sides are drawn again.
        let after_gen = run.view.generation();
        run.key.display += 1;
        next(&mut run, false);
        let (doc6, gen6, after6, drawn6) = state(&run);
        assert!(after6 > after_gen, "the after side starts again");
        assert!(gen6 > gen5, "and so does the before side");
        assert!(Arc::ptr_eq(&doc5, &doc6), "from the same document");
        assert_eq!(drawn6, drawn5 + VISIBLE);
    }

    /// Each stream paints its own textures, and a before tile that hasn't
    /// come is not painted from the after side.
    #[test]
    fn each_stream_paints_its_own_textures() {
        let run = run_with_before();
        let last = run.frames.last().unwrap();
        assert_eq!(last.outcome.draw.len(), VISIBLE);
        assert_eq!(last.outcome.draw_before.len(), VISIBLE);
        for id in &last.outcome.draw {
            let after = *run.view.texture_of(Stream::After, *id).unwrap();
            assert!(after < 100, "an after texture: {after}");
        }
        for id in &last.outcome.draw_before {
            let before = *run.view.texture_of(Stream::Before, *id).unwrap();
            assert!(before >= 100, "a before texture: {before}");
        }
        // A tile nobody asked for in either stream has no texture.
        assert!(run.view.texture_of(Stream::Before, id(0, 9, 9)).is_none());
    }

    /// Closing the split (or letting go of the key): the before stream is
    /// put down and its textures freed; the after picture, still all
    /// there, is shown at once, with nothing asked of the worker.
    #[test]
    fn releasing_the_before_view_shows_after_at_once() {
        let mut run = run_with_before();
        let started = run.started().len();
        let drawn = run.frames.last().unwrap().outcome.draw.clone();
        run.before = BeforeUse::Off;
        run.frame(Duration::from_millis(700), false);
        let last = run.frames.last().unwrap();
        assert_eq!(run.worker.before.borrow().stopped, 1);
        assert!(last.outcome.draw_before.is_empty());
        assert!(run.view.texture_of(Stream::Before, drawn[0]).is_none());
        assert_eq!(last.outcome.draw, drawn, "the after picture is all there");
        assert_eq!(run.started().len(), started, "no new generation");
        assert!(last.painted.iter().all(|(_, g)| *g < 100));
        // It is put down once, not every frame.
        run.frame(Duration::from_millis(720), false);
        assert_eq!(run.worker.before.borrow().stopped, 1);
    }

    /// The before side has no clipping overlay, whatever the after side
    /// has.
    #[test]
    fn the_before_stream_never_has_the_clipping_overlay() {
        let mut run = Run::new(4, |_| 5 * MS);
        run.before = BeforeUse::Shown;
        run.key.clipping = true;
        run.settle();
        let asked = run.worker.before.borrow().asked.clone();
        assert!(!asked.is_empty());
        assert!(asked.iter().all(|(_, clipping)| !clipping), "{asked:?}");
    }

    /// A before tile that can't be drawn is reported through the top bar's
    /// line, like an after one, and is gone with the before view.
    #[test]
    fn a_failed_before_tile_is_reported_in_the_top_bar() {
        let mut run = Run::new(4, |_| 5 * MS);
        run.worker.before.borrow_mut().breaks.push(id(1, 1, 0));
        run.before = BeforeUse::Shown;
        run.settle();
        assert!(
            run.view
                .failures_shown()
                .iter()
                .all(|f| f.stream == Stream::Before)
        );
        let shown = run.view.failures_shown();
        assert_eq!(shown.len(), 1, "{shown:?}");
        assert_eq!(shown[0].id, id(1, 1, 0));
        assert_eq!(shown[0].generation, run.view.generation());
        // The picture without it was still drawn.
        assert_eq!(
            run.frames.last().unwrap().outcome.draw_before.len(),
            VISIBLE - 1
        );
        // Closing the before view clears it.
        run.before = BeforeUse::Off;
        run.frame(Duration::from_millis(700), false);
        assert!(run.view.failures_shown().is_empty());
    }

    /// Letting go of the key keeps the before side: its tiles, its request
    /// and its document. Pressing again, after a few tone edits, shows it
    /// at once, with no new generation and no tile drawn again. It goes
    /// when the split is closed (not held), when the photo changes, or
    /// when the photo is closed.
    #[test]
    fn letting_go_of_the_key_keeps_the_before_side() {
        let mut run = run_with_before();
        let doc = Arc::clone(run.view.before_doc().unwrap());
        let generation = run.view.before_generation();
        let drawn = run.frames.last().unwrap().outcome.draw_before.clone();
        assert_eq!(before_drawn(&run), VISIBLE);

        // Let go: nothing is dropped.
        run.before = BeforeUse::Kept;
        let mut at = Duration::from_millis(700);
        run.frame(at, false);
        assert_eq!(run.worker.before.borrow().stopped, 0);
        assert!(run.view.texture_of(Stream::Before, drawn[0]).is_some());
        // A few tone edits in between.
        for gamma in [1.2, 1.4, 1.6] {
            let mut edited = (*run.doc).clone();
            edited.tone.levels.master.gamma = gamma;
            run.doc = Arc::new(edited);
            at += FRAME;
            run.frame(at, false);
        }
        // Press again: shown in that very frame, from the same generation.
        run.before = BeforeUse::Shown;
        at += FRAME;
        run.frame(at, false);
        assert_eq!(run.frames.last().unwrap().outcome.draw_before, drawn);
        assert!(Arc::ptr_eq(run.view.before_doc().unwrap(), &doc));
        assert_eq!(run.view.before_generation(), generation);
        assert_eq!(before_drawn(&run), VISIBLE, "no before tile drawn again");
        assert_eq!(run.worker.before.borrow().stopped, 0);

        // Another photo while it is kept: dropped, as is its request.
        run.before = BeforeUse::Kept;
        run.key.photo = 2;
        at += FRAME;
        run.frame(at, true);
        assert_eq!(run.worker.before.borrow().stopped, 1);
        assert!(run.view.texture_of(Stream::Before, drawn[0]).is_none());
    }

    /// Closing the photo stops the before stream at once, and frees its
    /// textures; the next frame, which doesn't want it, does not stop it
    /// again.
    #[test]
    fn closing_the_photo_stops_the_before_stream_at_once() {
        let mut run = run_with_before();
        run.view.clear(&run.worker);
        assert_eq!(run.worker.before.borrow().stopped, 1);
        assert!(run.view.before_doc().is_none());
        let first = run.frames.last().unwrap().outcome.draw_before[0];
        assert!(run.view.texture_of(Stream::Before, first).is_none());
        // Not stopped again by the next frame that doesn't want it.
        run.before = BeforeUse::Off;
        run.frame(Duration::from_millis(800), true);
        assert_eq!(run.worker.before.borrow().stopped, 1);
    }

    /// One upload budget a frame is shared by the two streams: the after
    /// stream takes first, the before stream what is left; a frame that
    /// used it all asks for another at once.
    #[test]
    fn the_two_streams_share_one_upload_budget() {
        let mut run = Run::new(8, |_| Duration::ZERO);
        run.before = BeforeUse::Shown;
        run.frame(Duration::ZERO, false);
        // Both streams now have all six visible tiles finished.
        run.frame(FRAME, false);
        let taken = |run: &Run| run.worker.state.borrow().taken + run.worker.before.borrow().taken;
        assert_eq!(taken(&run), 8, "six after tiles and two before ones");
        assert_eq!(run.worker.before.borrow().taken, 2);
        assert_eq!(
            run.frames.last().unwrap().outcome.repaint_after,
            Some(Duration::ZERO)
        );
        run.frame(2 * FRAME, false);
        assert_eq!(taken(&run), 12);
    }

    /// Let go of the key: the tiles not yet started are dropped, once, by
    /// an empty wanted list; the request stands and the stream is kept.
    #[test]
    fn keeping_the_before_side_empties_its_queue_once() {
        let mut run = run_with_before();
        let asks = run.worker.before.borrow().wanted.len();
        run.before = BeforeUse::Kept;
        run.frame(Duration::from_millis(700), false);
        run.frame(Duration::from_millis(720), false);
        let wanted = run.worker.before.borrow().wanted.clone();
        assert_eq!(wanted.len(), asks + 1, "asked once on letting go");
        assert_eq!(wanted.last(), Some(&0));
        assert_eq!(run.worker.before.borrow().stopped, 0);
    }

    /// While the before stream has finished tiles waiting, two of a
    /// frame's uploads are kept for it, so a long after backlog can't
    /// starve it; the after stream has the rest, and what the before
    /// stream leaves.
    #[test]
    fn the_after_backlog_cannot_starve_the_before_stream() {
        let mut run = Run::new(8, |_| Duration::ZERO);
        run.uploads = 4;
        run.before = BeforeUse::Shown;
        run.frame(Duration::ZERO, false);
        // Six tiles of each are finished; four uploads a frame.
        run.frame(FRAME, false);
        assert_eq!(run.worker.state.borrow().taken, 2, "after: the rest");
        assert_eq!(run.worker.before.borrow().taken, 2, "before: its two");
        // With nothing of the before side waiting, the after side has all.
        let mut run = Run::new(8, |_| Duration::ZERO);
        run.uploads = 4;
        run.frame(Duration::ZERO, false);
        run.frame(FRAME, false);
        assert_eq!(run.worker.state.borrow().taken, 4);
    }

    /// While the before side is only kept (the key is up), it holds no
    /// reserve: one budget is shared, the least recently used out first,
    /// so what is on screen (drawn every frame) is never trimmed for it.
    #[test]
    fn a_kept_before_side_is_the_first_to_go_when_space_runs_short() {
        let side = u64::from(1 + 2 * pe_engine::GUTTER);
        let one = side * side * 4;
        let mut run = Run::new(4, |_| 5 * MS);
        // Room for twelve tiles: six of each side, exactly, while both
        // are shown.
        run.view = TileView::new(12 * one);
        run.before = BeforeUse::Shown;
        run.settle();
        let before_ids = visible_panned(0, LEVEL);
        let kept = |run: &Run| {
            before_ids
                .iter()
                .filter(|id| run.view.holds(Stream::Before, **id))
                .count()
        };
        assert_eq!(kept(&run), VISIBLE);

        // The key is let go; the after side then pans to six new tiles,
        // which with its six old ones fill the whole budget.
        run.before = BeforeUse::Kept;
        let mut at = Duration::from_millis(600);
        run.frame(at, false);
        assert_eq!(kept(&run), VISIBLE, "nothing is trimmed by letting go");
        run.pan = 3;
        run.moved = true;
        at += FRAME;
        run.frame(at, false);
        run.idle(at + FRAME, at + Duration::from_millis(400));
        let new_after = visible_panned(3, LEVEL)
            .iter()
            .filter(|id| run.view.texture_of(Stream::After, **id).is_some())
            .count();
        assert_eq!(new_after, VISIBLE, "the after side has what it needs");
        assert_eq!(kept(&run), 0, "the kept before tiles went first");
        assert!(run.view.texture_of(Stream::After, before_ids[0]).is_some());

        // Pressing again: the worker is asked for what is missing, in the
        // same before generation.
        let generation = run.view.before_generation();
        run.before = BeforeUse::Shown;
        run.frame(at + Duration::from_millis(500), false);
        assert_eq!(run.view.before_generation(), generation);
    }

    /// The before stream's start of use (or a return from Kept) trims the
    /// after side to its half of the budget. That is done before the after
    /// side works out what is missing, so a trimmed on-screen tile is
    /// reported missing and asked for again in that very frame, not
    /// counted as present and then found gone.
    #[test]
    fn trimming_for_the_before_stream_is_seen_by_the_after_pacing() {
        let side = u64::from(1 + 2 * pe_engine::GUTTER);
        let one = side * side * 4;
        let mut run = Run::new(4, |_| 5 * MS);
        // Room for ten: the six on-screen after tiles are more than half.
        run.view = TileView::new(10 * one);
        run.settle();
        assert!(run.view.sharp());
        run.before = BeforeUse::Shown;
        run.frame(Duration::from_millis(600), false);
        assert!(!run.view.sharp(), "a tile was trimmed, so it is missing");
        assert_eq!(run.worker.state.borrow().wants.last(), Some(&1));
        let drawn = run.frames.last().unwrap().outcome.draw.len();
        assert!(drawn < VISIBLE, "it can't be painted either: {drawn}");
    }
}
