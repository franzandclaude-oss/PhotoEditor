//! What the viewer does each frame with its tiles, without a window: takes
//! the tiles the worker has finished and uploads them, decides which
//! generation is being drawn, asks the worker for what is missing, and says
//! what to paint (plan, Task 9). The window ([`super::viewer`]) wraps it;
//! the tests and the redraw bench drive it headlessly, with the time passed
//! in.

use crate::debug::FrameRate;
use crate::view::gpu_tiles::{GpuTiles, TextureAlloc};
use crate::view::viewer::coarser;
use crate::worker::{TileFailure, TileRequest, Worker};
use pe_color::IccProfile;
use pe_engine::{DisplayTile, EditDoc, Renderer, TileId};
use std::cmp::Reverse;
use std::collections::HashSet;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// Where the viewer's tiles come from: the worker, or a stand-in in tests.
pub trait TileSource {
    /// Replaces the whole wanted list.
    fn want_tiles(&self, request: &TileRequest, ids: &[TileId]);
    /// Up to `max` finished tiles, with their generation.
    fn take_tiles(&self, max: usize) -> Vec<(u64, DisplayTile)>;
    /// The tiles of the current generation that couldn't be drawn.
    fn tile_failures(&self) -> Vec<TileFailure>;
}

impl TileSource for Worker {
    fn want_tiles(&self, request: &TileRequest, ids: &[TileId]) {
        Worker::want_tiles(self, request, ids);
    }

    fn take_tiles(&self, max: usize) -> Vec<(u64, DisplayTile)> {
        Worker::take_tiles(self, max)
    }

    fn tile_failures(&self) -> Vec<TileFailure> {
        Worker::tile_failures(self)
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
    /// The window, zoom or pan changed since the last frame.
    pub moved: bool,
    /// The level the zoom asks for.
    pub level: u8,
    /// How many levels the photo has.
    pub levels: u8,
    /// The visible tiles of a level, nearest the middle first.
    pub visible: &'a dyn Fn(u8) -> Vec<TileId>,
    /// At most this many finished tiles are uploaded this frame.
    pub uploads: usize,
}

/// What a frame did.
#[derive(Debug, Default)]
pub struct FrameOutcome {
    /// The tiles to paint, in order (later ones on top). Each is painted
    /// with [`TileView::texture`].
    pub draw: Vec<TileId>,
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
    /// Resolved with a tile that couldn't be drawn.
    pub failed: usize,
}

/// How long a redraw may take during a drag before the next edits are
/// asked for at the next coarser level; and how long the document must
/// stay the same for a drag to count as paused, when full sharpness comes
/// back (S2-M2).
pub const SLOW_REDRAW: Duration = Duration::from_millis(150);

/// The generation being drawn.
struct Current {
    key: DrawKey,
    /// Held, so that its address cannot be reused by another document
    /// while it is compared.
    doc: Arc<EditDoc>,
    /// Asked for at the next coarser level than the zoom's.
    coarse: bool,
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
/// change of window, zoom or pan while a document waits. If a generation
/// takes more than [`SLOW_REDRAW`] to resolve during a drag, the edits
/// after it are asked for at the next coarser level, until the document
/// has stayed the same for [`SLOW_REDRAW`]; then the latest document is
/// drawn at full sharpness.
pub struct TileView<A: TextureAlloc> {
    gpu: GpuTiles<A>,
    generation: u64,
    current: Option<Current>,
    /// The newest document not yet started.
    waiting: Option<Arc<EditDoc>>,
    /// The latest document seen, and when it came.
    latest: Option<(Arc<EditDoc>, Instant)>,
    /// A redraw in this drag was slow: edits are drawn coarser until it
    /// pauses.
    slow: bool,
    /// On the last frame, every visible tile was there at the level the
    /// zoom asks for (those that failed aside).
    sharp: bool,
    drawn: FrameRate,
    failed: FrameRate,
    /// The current generation's failures, as of the last frame.
    failures: Vec<TileFailure>,
    /// The last resolved generation's failures: their places still show an
    /// older tile until a later generation is resolved.
    carried: Vec<TileFailure>,
}

impl<A: TextureAlloc> TileView<A> {
    pub fn new(texture_budget: u64) -> Self {
        TileView {
            gpu: GpuTiles::new(texture_budget),
            generation: 0,
            current: None,
            waiting: None,
            latest: None,
            slow: false,
            sharp: false,
            drawn: FrameRate::default(),
            failed: FrameRate::default(),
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
        list.iter()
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

    /// The texture to paint for `id`.
    pub fn texture(&self, id: TileId) -> Option<&A::Handle> {
        self.gpu.best_for(self.generation, id)
    }

    /// No photo is open: frees every texture.
    pub fn clear(&mut self) {
        self.gpu.forget_older_than(u64::MAX);
        self.current = None;
        self.waiting = None;
        self.latest = None;
        self.slow = false;
        self.sharp = false;
        self.failures.clear();
        self.carried.clear();
    }

    /// The document has changed within [`SLOW_REDRAW`] of `now`.
    fn dragging(&self, now: Instant) -> bool {
        self.latest
            .as_ref()
            .is_some_and(|(_, at)| now.saturating_duration_since(*at) < SLOW_REDRAW)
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
        outcome.started.push(Started {
            generation: self.generation,
            doc: Arc::clone(&doc),
            level: level_of(coarse, input),
            edit,
        });
        self.current = Some(Current {
            key: input.key,
            doc,
            coarse,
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
        let changed = !self
            .latest
            .as_ref()
            .is_some_and(|(doc, _)| Arc::ptr_eq(doc, input.doc));
        if changed {
            self.latest = Some((Arc::clone(input.doc), now));
        }
        if !self.dragging(now) {
            self.slow = false;
        }

        // Which generation is drawn.
        let at_once = match &self.current {
            None => true,
            Some(c) => {
                c.key != input.key || input.new_layout || (input.moved && self.waiting.is_some())
            }
        };
        if at_once {
            self.waiting = None;
            self.carried.clear();
            self.start(&mut outcome, input, Arc::clone(input.doc), false, false);
        } else if changed && let Some(current) = &self.current {
            if Arc::ptr_eq(&current.doc, input.doc) {
                // Back to the document being drawn.
                self.waiting = None;
            } else if current.resolved {
                let coarse = self.slow;
                self.start(&mut outcome, input, Arc::clone(input.doc), coarse, true);
            } else {
                self.waiting = Some(Arc::clone(input.doc));
            }
        }
        if input.new_layout {
            self.gpu.forget_older_than(self.generation);
        }

        // Take what has finished.
        for (made_for, tile) in source.take_tiles(input.uploads) {
            if made_for == self.generation {
                let id = tile.id;
                self.gpu
                    .insert(self.generation, tile, alloc, input.key.linear);
                self.gpu.retire_older_than(self.generation, id);
            }
        }

        // Whether the generation is resolved, and so whether the next one
        // starts; then ask for what is missing.
        let dragging = self.dragging(now);
        loop {
            let generation = self.generation;
            let Some(current) = self.current.as_mut() else {
                break;
            };
            let level = level_of(current.coarse, input);
            let ids = (input.visible)(level);
            let failures: Vec<TileFailure> = source
                .tile_failures()
                .into_iter()
                .filter(|f| f.generation == generation)
                .collect();
            let failed: HashSet<TileId> = failures.iter().map(|f| f.id).collect();
            let missing: Vec<TileId> = ids
                .iter()
                .copied()
                .filter(|id| !self.gpu.contains(generation, *id))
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
                }
                outcome.resolved = Some(resolved);
                self.carried.clone_from(&failures);
                if resolved.took > SLOW_REDRAW && dragging {
                    self.slow = true;
                }
            }
            self.failures = failures;
            let (resolved, coarse) = (current.resolved, current.coarse);
            if resolved {
                if let Some(next) = self.waiting.take() {
                    let coarse = self.slow && dragging;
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
                },
                &unresolved,
            );
            break;
        }
        if (self.slow || self.current.as_ref().is_some_and(|c| c.coarse))
            && let Some((_, at)) = &self.latest
        {
            let since = now.saturating_duration_since(*at);
            outcome.repaint_after = SLOW_REDRAW.checked_sub(since).map(|d| d.max(MIN_WAIT));
        }
        outcome.draw = self.paint_order(input);
        outcome
    }

    /// The tiles to paint. Each place on screen (a visible tile at the
    /// zoom's level) shows the newest picture there is of it: its own
    /// texture or that of a coarser tile over it, whichever is of the
    /// newer generation, the finer if they are alike. They are painted
    /// oldest generation first, and coarser first within one, so the newest
    /// is on top wherever they overlap.
    fn paint_order(&self, input: &FrameInput<'_>) -> Vec<TileId> {
        let mut chosen: Vec<(u64, TileId)> = Vec::new();
        for place in (input.visible)(input.level) {
            let best = std::iter::once(place)
                .chain(coarser(place, input.levels))
                .filter_map(|id| self.gpu.newest(self.generation, id).map(|g| (g, id)))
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

/// The shortest wait before another look.
const MIN_WAIT: Duration = Duration::from_millis(1);

/// The level a generation's tiles are asked for at.
fn level_of(coarse: bool, input: &FrameInput<'_>) -> u8 {
    match coarse {
        true => (input.level + 1).min(input.levels.saturating_sub(1)),
        false => input.level,
    }
}

#[cfg(test)]
mod tests {
    //! The pacing rules, on a clock the test moves (B1, S2-M2). The worker
    //! is stood in for by `FakeWorker`, which keeps the worker's rules (a
    //! new generation drops the finished and failed tiles of the old one; a
    //! tile drawn for an older generation is thrown away; a failed tile is
    //! not tried again in its generation) and takes a set time per tile.
    //! The tests that need the worker itself are in `worker.rs`.

    use super::*;
    use crate::worker::TileFailureKind;
    use std::cell::{Cell, RefCell};
    use std::collections::{HashMap, VecDeque};

    const MS: Duration = Duration::from_millis(1);
    const FRAME: Duration = Duration::from_millis(16);

    fn id(level: u8, tx: u32, ty: u32) -> TileId {
        TileId { level, tx, ty }
    }

    /// The level the zoom asks for, and how many there are.
    const LEVEL: u8 = 1;
    const LEVELS: u8 = 4;

    /// At fit, six tiles of level 1 (three by two) are visible; two of
    /// level 2 and one of level 3 cover them.
    fn visible(level: u8) -> Vec<TileId> {
        match level {
            1 => (0..2)
                .flat_map(|ty| (0..3).map(move |tx| id(1, tx, ty)))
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

    type Cost = Box<dyn Fn(TileId) -> Duration>;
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
    }

    /// The worker, standing in: `threads` tiles at a time.
    struct FakeWorker {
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
                st.running.push((now + (self.cost)(id), st.generation, id));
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
            let mut st = self.state.borrow_mut();
            if st.generation != request.generation {
                st.generation = request.generation;
                st.dropped += st.finished.len();
                st.finished.clear();
                st.failed.clear();
            }
            let generation = st.generation;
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

        fn take_tiles(&self, max: usize) -> Vec<(u64, DisplayTile)> {
            let mut st = self.state.borrow_mut();
            let count = max.min(st.finished.len());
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

        fn tile_failures(&self) -> Vec<TileFailure> {
            let st = self.state.borrow();
            st.failed
                .iter()
                .map(|id| TileFailure {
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
        frames: Vec<Seen>,
    }

    impl Run {
        fn new(threads: usize, cost: impl Fn(TileId) -> Duration + 'static) -> Self {
            Run {
                view: TileView::new(1 << 30),
                worker: FakeWorker {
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
                },
                doc: doc_with_gamma(1.0),
                gamma: 1.0,
                uploads: 8,
                frames: Vec::new(),
            }
        }

        fn failing(self, fails: impl Fn(TileId) -> bool + 'static) -> Self {
            *self.worker.fails.borrow_mut() = Box::new(fails);
            self
        }

        fn frame(&mut self, at: Duration, new_layout: bool) {
            self.worker.advance(at);
            let display = IccProfile::srgb();
            let outcome = self.view.frame(
                &FrameInput {
                    now: self.t0 + at,
                    key: self.key,
                    doc: &self.doc,
                    renderer: Weak::new(),
                    display: &display,
                    new_layout,
                    moved: false,
                    level: LEVEL,
                    levels: LEVELS,
                    visible: &visible,
                    uploads: self.uploads,
                },
                &self.worker,
                &mut Marked,
            );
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

        /// Frames with no edits from `from` until before `to`.
        fn idle(&mut self, from: Duration, to: Duration) {
            let mut at = from;
            while at < to {
                self.frame(at, false);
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
        // Each tile takes 200 ms, longer than the 150 ms pacing timeout.
        let mut run = Run::new(4, |_| 200 * MS);
        run.drag(Duration::ZERO, 1500 * MS);
        let presented = run.presented_by(1500 * MS);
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
        let mut run = Run::new(4, |_| 200 * MS);
        run.drag(Duration::ZERO, 500 * MS);
        let released = run.frames.len();
        let rendering = run.started().last().unwrap().1.generation;
        assert!(
            !run.resolved()
                .iter()
                .any(|(_, r)| r.generation == rendering),
            "the test needs a generation still rendering at the release"
        );
        run.idle(500 * MS, 2500 * MS);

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
        let broken = id(1, 1, 0);
        let mut run = Run::new(4, |_| 30 * MS).failing(move |id| id == broken);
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
}
