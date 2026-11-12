//! Background work: loading a photo, and drawing the tiles the viewer wants.
//!
//! Throwing away a stale *result* is not enough: stale work must not run,
//! and must not hold memory while it waits. So:
//!
//! - **One load at a time.** A new load cancels the one in progress and
//!   starts only after that one has returned and dropped its buffers.
//! - **Memory is granted before anything is allocated.** A load asks the
//!   ledger ([`ScanMemory`]) for everything it needs at once. If it is
//!   refused, it says so ([`Done::NeedsMemory`]) and waits on the ledger
//!   itself: memory is free when the buffers have really been dropped, not
//!   when somebody says they will be.
//! - **Tiles are wanted, not queued.** There is one wanted list, replaced
//!   whole by every [`Worker::want_tiles`]. A tile is checked again when it
//!   starts, and at most [`MAX_TILES_IN_FLIGHT`] are being drawn or waiting
//!   to be taken.
//! - **Wanting a tile does not keep a photo alive.** Only a tile that is
//!   being drawn holds the renderer, and only until it has finished.

use pe_color::IccProfile;
use pe_engine::{
    DisplayTile, EditDoc, EngineError, Linearizer, LoadHooks, Notice, Progress, Renderer,
    Reservation, Scan, ScanHeader, ScanMemory, SourceFile, TileCache, TileId, classify,
    load_scan_hooked, resolve_input_profile, scan_bytes_needed,
};
use std::collections::{HashSet, VecDeque};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

/// The token of the `Load` that opened a photo. Unique for the life of the
/// process, so it tells one opening of a scan from the next.
pub type PhotoId = u64;

/// The most tiles being drawn, plus finished and waiting to be taken.
pub const MAX_TILES_IN_FLIGHT: usize = 32;

/// How long a load waits for memory another photo still holds.
const MEMORY_WAIT: Duration = Duration::from_secs(5);
/// How often it asks again.
const MEMORY_ASK_EVERY: Duration = Duration::from_millis(50);

const NO_MEMORY_YET: &str = "There isn't enough memory free to open this photo yet. \
     Try again when the export has finished.";

/// A photo that has been loaded and is ready to show.
#[derive(Debug)]
pub struct LoadedPhoto {
    pub photo: PhotoId,
    pub scan: Scan,
    pub renderer: Arc<Renderer>,
    pub doc: EditDoc,
    pub notice: Option<Notice>,
}

/// Work for the background.
#[derive(Debug)]
pub enum Job {
    /// Open the scan at `path`. Cancels a load in progress.
    Load { token: u64, path: PathBuf },
}

/// What the viewer wants drawn. Holds the renderer weakly: wanting a tile
/// never keeps a photo alive.
#[derive(Clone, Debug)]
pub struct TileRequest {
    pub generation: u64,
    pub renderer: Weak<Renderer>,
    pub doc: Arc<EditDoc>,
    pub display: IccProfile,
}

/// Something the background has to report.
#[derive(Debug)]
pub enum Done {
    LoadProgress {
        token: u64,
        fraction: f32,
    },
    Loaded {
        token: u64,
        /// Boxed: a loaded photo is far larger than the other reports.
        result: Result<Box<LoadedPhoto>, String>,
    },
    /// The memory ledger has refused this load. The load is waiting on the
    /// ledger, not on a reply to this message.
    NeedsMemory {
        token: u64,
        needed_bytes: u64,
    },
}

/// Counters for tests.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct WorkerStats {
    /// Tiles drawn.
    pub tiles_rendered: u64,
    /// Tiles that were started but found stale, and so were not drawn.
    pub tiles_skipped: u64,
}

/// How many tiles are where. For tests.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct TileCounts {
    pub wanted: usize,
    pub rendering: usize,
    pub finished: usize,
}

/// A point in a load that a test can watch or hold.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadEvent {
    Started(u64),
    /// Rows read so far.
    Band(u64, u32),
    /// The load has returned and its own buffers, if it failed, are gone.
    Finished(u64),
}

/// Places where a test can step into the worker. Not for use by the app.
#[doc(hidden)]
#[derive(Clone, Default)]
pub struct WorkerHooks {
    /// Called on the load thread. May block.
    pub on_load: Option<Arc<dyn Fn(LoadEvent) + Send + Sync>>,
    /// Called on a pool thread just before a tile is drawn. May block.
    pub before_tile: Option<Arc<dyn Fn(TileId) + Send + Sync>>,
    /// Replaces the five seconds a load waits for memory.
    pub memory_wait: Option<Duration>,
}

impl fmt::Debug for WorkerHooks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkerHooks")
            .field("memory_wait", &self.memory_wait)
            .finish_non_exhaustive()
    }
}

/// Whether a tile drawn for `result_generation` is still wanted.
pub fn is_current(result_generation: u64, current: u64) -> bool {
    result_generation == current
}

/// Whether the result of the load `result_token` is the one being waited
/// for.
pub fn accept_load(result_token: u64, current_token: u64) -> bool {
    result_token == current_token
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every change made under these locks is whole before anything that
    // could panic, so the contents are usable even after a panic elsewhere.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct LoadSlot {
    /// The load to run next. A newer one replaces it.
    pending: Option<(u64, PathBuf)>,
    /// The load running now, and how to stop it.
    running: Option<Arc<AtomicBool>>,
    shutdown: bool,
}

#[derive(Default)]
struct Tiles {
    generation: u64,
    request: Option<TileRequest>,
    /// Not yet started, nearest the centre first.
    wanted: VecDeque<TileId>,
    /// Being drawn, with the generation each was started for.
    rendering: HashSet<(u64, TileId)>,
    /// Drawn for the current generation and not yet taken.
    finished: Vec<(u64, DisplayTile)>,
    paused: bool,
}

impl Tiles {
    fn in_flight(&self) -> usize {
        self.rendering.len() + self.finished.len()
    }
}

struct Shared {
    cache: Arc<TileCache>,
    mem: Arc<ScanMemory>,
    wake: Box<dyn Fn() + Send + Sync>,
    hooks: WorkerHooks,
    pool: rayon::ThreadPool,
    done: Mutex<Vec<Done>>,
    load: Mutex<LoadSlot>,
    load_wanted: Condvar,
    tiles: Mutex<Tiles>,
    tiles_rendered: AtomicU64,
    tiles_skipped: AtomicU64,
}

impl Shared {
    fn send(&self, done: Done) {
        lock(&self.done).push(done);
        (self.wake)();
    }

    fn load_event(&self, event: LoadEvent) {
        if let Some(on_load) = &self.hooks.on_load {
            on_load(event);
        }
    }
}

/// The background of the app: one thread that loads photos and a pool that
/// draws tiles. Results are collected with [`Worker::poll`] and
/// [`Worker::take_tiles`]; `wake` is called whenever there is something to
/// collect.
pub struct Worker {
    shared: Arc<Shared>,
}

impl fmt::Debug for Worker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Worker")
            .field("stats", &self.stats())
            .field("tiles", &self.tile_counts())
            .finish_non_exhaustive()
    }
}

impl Worker {
    /// `cache` is the app-wide tile cache, `mem` the ledger every
    /// whole-image buffer is counted by, and `wake` asks for a repaint.
    pub fn new(
        cache: Arc<TileCache>,
        mem: Arc<ScanMemory>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self::with_hooks(cache, mem, wake, WorkerHooks::default())
    }

    /// `new`, with test hooks.
    #[doc(hidden)]
    pub fn with_hooks(
        cache: Arc<TileCache>,
        mem: Arc<ScanMemory>,
        wake: impl Fn() + Send + Sync + 'static,
        hooks: WorkerHooks,
    ) -> Self {
        // One core is left for the window.
        let threads = thread::available_parallelism()
            .map_or(2, |n| n.get())
            .saturating_sub(1)
            .max(1);
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|i| format!("tiles-{i}"))
            .build()
            // Only fails if threads cannot be started at all; then one
            // thread per task, made by rayon on demand, is the best left.
            .unwrap_or_else(|_| {
                rayon::ThreadPoolBuilder::new()
                    .num_threads(1)
                    .build()
                    .unwrap_or_else(|err| panic!("no background threads can be started: {err}"))
            });
        let shared = Arc::new(Shared {
            cache,
            mem,
            wake: Box::new(wake),
            hooks,
            pool,
            done: Mutex::new(Vec::new()),
            load: Mutex::new(LoadSlot::default()),
            load_wanted: Condvar::new(),
            tiles: Mutex::new(Tiles::default()),
            tiles_rendered: AtomicU64::new(0),
            tiles_skipped: AtomicU64::new(0),
        });
        let for_loads = Arc::clone(&shared);
        // If the thread cannot be started, loads are never answered; the
        // window still opens and says nothing is loaded.
        let _ = thread::Builder::new()
            .name("loads".into())
            .spawn(move || load_loop(&for_loads));
        Worker { shared }
    }

    /// Hands over a job. A `Load` cancels the load in progress, and starts
    /// only after that one has returned and dropped its buffers.
    pub fn submit(&self, job: Job) {
        match job {
            Job::Load { token, path } => {
                let mut slot = lock(&self.shared.load);
                if let Some(cancel) = &slot.running {
                    cancel.store(true, Ordering::SeqCst);
                }
                slot.pending = Some((token, path));
                self.shared.load_wanted.notify_all();
            }
        }
    }

    /// Everything reported since the last call.
    pub fn poll(&self) -> Vec<Done> {
        std::mem::take(&mut *lock(&self.shared.done))
    }

    /// Stops the load in progress and forgets one that is waiting. Nothing
    /// is reported for either.
    pub fn cancel_load(&self) {
        let mut slot = lock(&self.shared.load);
        if let Some(cancel) = &slot.running {
            cancel.store(true, Ordering::SeqCst);
        }
        slot.pending = None;
    }

    /// Replaces the whole wanted list. Tiles no longer wanted are dropped
    /// before they run; a tile already being drawn, or finished and
    /// waiting, for the same generation is not started again.
    pub fn want_tiles(&self, request: &TileRequest, ids: &[TileId]) {
        {
            let mut tiles = lock(&self.shared.tiles);
            if tiles.request.is_none() || tiles.generation != request.generation {
                tiles.generation = request.generation;
                // Finished tiles of an older generation will never be
                // taken: they must not go on counting as in flight.
                tiles.finished.clear();
            }
            tiles.request = Some(request.clone());
            let generation = tiles.generation;
            let wanted = ids
                .iter()
                .copied()
                .filter(|id| {
                    !tiles.rendering.contains(&(generation, *id))
                        && !tiles.finished.iter().any(|(_, tile)| tile.id == *id)
                })
                .collect();
            tiles.wanted = wanted;
        }
        dispatch(&self.shared);
    }

    /// Up to `max` finished tiles, with their generation. Tiles not taken
    /// stay counted against [`MAX_TILES_IN_FLIGHT`].
    pub fn take_tiles(&self, max: usize) -> Vec<(u64, DisplayTile)> {
        let taken: Vec<_> = {
            let mut tiles = lock(&self.shared.tiles);
            let count = max.min(tiles.finished.len());
            tiles.finished.drain(..count).collect()
        };
        if !taken.is_empty() {
            dispatch(&self.shared);
        }
        taken
    }

    #[doc(hidden)]
    pub fn stats(&self) -> WorkerStats {
        WorkerStats {
            tiles_rendered: self.shared.tiles_rendered.load(Ordering::SeqCst),
            tiles_skipped: self.shared.tiles_skipped.load(Ordering::SeqCst),
        }
    }

    #[doc(hidden)]
    pub fn tile_counts(&self) -> TileCounts {
        let tiles = lock(&self.shared.tiles);
        TileCounts {
            wanted: tiles.wanted.len(),
            rendering: tiles.rendering.len(),
            finished: tiles.finished.len(),
        }
    }

    /// While paused no tile is started. For tests.
    #[doc(hidden)]
    pub fn pause_tiles(&self, paused: bool) {
        lock(&self.shared.tiles).paused = paused;
        if !paused {
            dispatch(&self.shared);
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let mut slot = lock(&self.shared.load);
        slot.shutdown = true;
        slot.pending = None;
        if let Some(cancel) = &slot.running {
            cancel.store(true, Ordering::SeqCst);
        }
        self.shared.load_wanted.notify_all();
        drop(slot);
        // Nothing more will be wanted.
        let mut tiles = lock(&self.shared.tiles);
        tiles.wanted.clear();
        tiles.request = None;
    }
}

// ------------------------------------------------------------------ loads

fn load_loop(shared: &Arc<Shared>) {
    loop {
        let (token, path, cancel) = {
            let mut slot = lock(&shared.load);
            loop {
                if slot.shutdown {
                    return;
                }
                if let Some((token, path)) = slot.pending.take() {
                    let cancel = Arc::new(AtomicBool::new(false));
                    slot.running = Some(Arc::clone(&cancel));
                    break (token, path, cancel);
                }
                slot = shared
                    .load_wanted
                    .wait(slot)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        shared.load_event(LoadEvent::Started(token));
        let result = run_load(shared, token, &path, &cancel).map(Box::new);
        // A load that was told to stop is never reported, and whatever it
        // had loaded goes before the next one starts.
        let result = (!cancel.load(Ordering::SeqCst)).then_some(result);
        shared.load_event(LoadEvent::Finished(token));
        lock(&shared.load).running = None;
        if let Some(result) = result {
            shared.send(Done::Loaded { token, result });
        }
    }
}

/// The open sequence, through one handle on the file.
fn run_load(
    shared: &Shared,
    token: u64,
    path: &Path,
    cancel: &AtomicBool,
) -> Result<LoadedPhoto, String> {
    let text = |err: EngineError| err.to_string();
    let mut src = SourceFile::open(path).map_err(text)?;
    let opened = src.stamp().map_err(|err| text(err.into()))?;
    let header = src.header().map_err(text)?;
    let channels = header.image.channels;

    let doc = EditDoc {
        film: classify(&header.meta, channels, None),
        ..EditDoc::default()
    };
    let (profile, notice) = resolve_input_profile(&header.meta, channels, &doc).map_err(text)?;
    let lin = Linearizer::from_profile(&profile);

    // Everything the load will allocate is granted here, before the first
    // buffer, so it can never be refused part-way through.
    let grant = grant_memory(shared, token, &header, cancel)?;

    let last_percent = AtomicU32::new(0);
    let report = |fraction: f32| {
        let percent = (fraction.clamp(0.0, 1.0) * 100.0) as u32;
        let went_up = last_percent.fetch_max(percent, Ordering::SeqCst) < percent;
        if went_up && !cancel.load(Ordering::SeqCst) {
            shared.send(Done::LoadProgress { token, fraction });
        }
    };
    let progress = Progress {
        report: &report,
        cancel,
    };
    let after_band = |rows: u32| shared.load_event(LoadEvent::Band(token, rows));
    let hooks = LoadHooks {
        after_band: Some(&after_band),
        ..LoadHooks::default()
    };
    let scan = load_scan_hooked(
        &mut src,
        opened,
        &lin,
        profile.hash(),
        grant,
        &progress,
        &hooks,
    )
    .map_err(text)?;
    // The worker does not touch the tile cache: the session names the scan
    // there when it installs the photo, so a load that fails or is
    // cancelled has thrown nothing away.
    let renderer = Arc::new(Renderer::new(scan.clone(), Arc::clone(&shared.cache)));
    Ok(LoadedPhoto {
        photo: token,
        scan,
        renderer,
        doc,
        notice,
    })
}

/// The whole of what loading this scan needs, from the ledger.
///
/// Bigger than the whole budget: fails at once. Refused for now: says so
/// with [`Done::NeedsMemory`], then asks again every 50 ms for up to five
/// seconds, allocating nothing meanwhile.
fn grant_memory(
    shared: &Shared,
    token: u64,
    header: &ScanHeader,
    cancel: &AtomicBool,
) -> Result<Reservation, String> {
    let too_large = |bytes: u64| {
        EngineError::TooLarge {
            needed_mb: bytes.div_ceil(1 << 20),
        }
        .to_string()
    };
    let needed = scan_bytes_needed(header).ok_or_else(|| too_large(u64::MAX))?;
    if !shared.mem.could_ever_fit(needed) {
        return Err(too_large(needed));
    }
    if let Some(grant) = shared.mem.reserve(needed) {
        return Ok(grant);
    }
    shared.send(Done::NeedsMemory {
        token,
        needed_bytes: needed,
    });
    let deadline = Instant::now() + shared.hooks.memory_wait.unwrap_or(MEMORY_WAIT);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        thread::sleep(MEMORY_ASK_EVERY.min(left));
        if cancel.load(Ordering::SeqCst) {
            return Err(EngineError::Cancelled.to_string());
        }
        if let Some(grant) = shared.mem.reserve(needed) {
            return Ok(grant);
        }
        if Instant::now() >= deadline {
            return Err(NO_MEMORY_YET.into());
        }
    }
}

// ------------------------------------------------------------------ tiles

/// Starts wanted tiles while there is room for them.
fn dispatch(shared: &Arc<Shared>) {
    loop {
        let (generation, id) = {
            let mut tiles = lock(&shared.tiles);
            if tiles.paused || tiles.in_flight() >= MAX_TILES_IN_FLIGHT {
                return;
            }
            let Some(id) = tiles.wanted.pop_front() else {
                return;
            };
            let generation = tiles.generation;
            tiles.rendering.insert((generation, id));
            (generation, id)
        };
        let for_tile = Arc::clone(shared);
        shared
            .pool
            .spawn(move || render_tile(&for_tile, generation, id));
    }
}

/// Draws one tile, unless it has gone stale since it was handed to the
/// pool: then it returns at once, and is never drawn and thrown away.
fn render_tile(shared: &Arc<Shared>, generation: u64, id: TileId) {
    let request = {
        let tiles = lock(&shared.tiles);
        (tiles.generation == generation)
            .then(|| tiles.request.clone())
            .flatten()
    };
    // Only from here until the tile is drawn is the photo held.
    let renderer = request
        .as_ref()
        .and_then(|request| request.renderer.upgrade());
    let tile = match (&request, renderer) {
        (Some(request), Some(renderer)) => {
            if let Some(before_tile) = &shared.hooks.before_tile {
                before_tile(id);
            }
            shared.tiles_rendered.fetch_add(1, Ordering::SeqCst);
            renderer
                .display_tile(&request.doc, id, &request.display)
                .ok()
        }
        _ => {
            shared.tiles_skipped.fetch_add(1, Ordering::SeqCst);
            None
        }
    };
    {
        let mut tiles = lock(&shared.tiles);
        tiles.rendering.remove(&(generation, id));
        if let Some(tile) = tile
            && tiles.generation == generation
        {
            tiles.finished.push((generation, tile));
        }
    }
    dispatch(shared);
    (shared.wake)();
}

#[cfg(test)]
mod tests {
    use super::*;
    use pe_testkit::{Chan, Depth, Endian, PageSpec, write_tiff};
    use std::fs;
    use std::sync::atomic::AtomicUsize;

    const MIB: u64 = 1 << 20;

    /// Lets a hook hold a thread until the test says go.
    #[derive(Default)]
    struct Gate {
        state: Mutex<(bool, usize)>,
        changed: Condvar,
    }

    impl Gate {
        /// Blocks until the gate is open.
        fn pass(&self) {
            let mut state = self.state.lock().unwrap();
            state.1 += 1;
            self.changed.notify_all();
            while !state.0 {
                state = self.changed.wait(state).unwrap();
            }
        }

        fn open(&self) {
            self.state.lock().unwrap().0 = true;
            self.changed.notify_all();
        }

        /// How many threads have reached the gate so far.
        fn arrived(&self) -> usize {
            self.state.lock().unwrap().1
        }
    }

    struct Harness {
        worker: Worker,
        cache: Arc<TileCache>,
        mem: Arc<ScanMemory>,
        seen: Vec<Done>,
    }

    impl Harness {
        fn new(budget: u64) -> Self {
            Self::with_hooks(budget, WorkerHooks::default())
        }

        fn with_hooks(budget: u64, hooks: WorkerHooks) -> Self {
            let cache = Arc::new(TileCache::new(256 * MIB));
            let mem = ScanMemory::new(budget);
            let worker = Worker::with_hooks(Arc::clone(&cache), Arc::clone(&mem), || {}, hooks);
            Harness {
                worker,
                cache,
                mem,
                seen: Vec::new(),
            }
        }

        fn pump(&mut self) {
            self.seen.extend(self.worker.poll());
        }

        fn wait(&mut self, what: &str, mut ready: impl FnMut(&Harness) -> bool) {
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                self.pump();
                if ready(self) {
                    return;
                }
                assert!(Instant::now() < deadline, "timed out waiting for {what}");
                thread::sleep(Duration::from_millis(2));
            }
        }

        fn has_loaded(&self, token: u64) -> bool {
            self.seen
                .iter()
                .any(|done| matches!(done, Done::Loaded { token: t, .. } if *t == token))
        }

        fn needs_memory(&self, token: u64) -> bool {
            self.seen
                .iter()
                .any(|done| matches!(done, Done::NeedsMemory { token: t, .. } if *t == token))
        }

        fn progress_seen(&self, token: u64) -> bool {
            self.seen
                .iter()
                .any(|done| matches!(done, Done::LoadProgress { token: t, .. } if *t == token))
        }

        /// Waits for the result of load `token` and takes it.
        fn loaded(&mut self, token: u64) -> Result<LoadedPhoto, String> {
            self.wait("a load to finish", |h| h.has_loaded(token));
            let at = self
                .seen
                .iter()
                .position(|done| matches!(done, Done::Loaded { token: t, .. } if *t == token))
                .unwrap();
            match self.seen.remove(at) {
                Done::Loaded { result, .. } => result.map(|photo| *photo),
                _ => unreachable!(),
            }
        }

        fn load(&mut self, token: u64, path: &Path) {
            self.worker.submit(Job::Load {
                token,
                path: path.to_path_buf(),
            });
        }

        fn open(&mut self, token: u64, path: &Path) -> LoadedPhoto {
            self.load(token, path);
            self.loaded(token).unwrap()
        }

        fn wait_for_tiles_to_settle(&mut self, finished: usize) {
            self.wait("the tiles to settle", |h| {
                let counts = h.worker.tile_counts();
                counts.rendering == 0 && counts.finished == finished
            });
        }
    }

    fn fixture(dir: &Path, name: &str, width: u32, height: u32, chan: Chan) -> PathBuf {
        let path = dir.join(name);
        let page = PageSpec::new(width, height, Depth::U8, chan);
        fs::write(&path, write_tiff(&[page], Endian::Little)).unwrap();
        path
    }

    fn rgb(dir: &Path, name: &str, width: u32, height: u32) -> PathBuf {
        fixture(dir, name, width, height, Chan::Rgb)
    }

    /// A grey strip one tile high and `tiles` tiles wide.
    fn strip_of_tiles(dir: &Path, tiles: u32) -> PathBuf {
        fixture(
            dir,
            "strip.tif",
            tiles * pe_engine::TILE,
            pe_engine::TILE,
            Chan::Gray,
        )
    }

    /// What the ledger must grant to load the scan at `path`.
    fn needed(path: &Path) -> u64 {
        let header = SourceFile::open(path).unwrap().header().unwrap();
        scan_bytes_needed(&header).unwrap()
    }

    fn request(photo: &LoadedPhoto, generation: u64) -> TileRequest {
        TileRequest {
            generation,
            renderer: Arc::downgrade(&photo.renderer),
            doc: Arc::new(photo.doc.clone()),
            display: IccProfile::srgb(),
        }
    }

    fn all_tiles(photo: &LoadedPhoto) -> Vec<TileId> {
        let (width, height) = photo.renderer.output_size(&photo.doc, 0);
        photo.renderer.tiles_in(&photo.doc, 0, 0, 0, width, height)
    }

    #[test]
    fn stale_generation_is_dropped() {
        assert!(!is_current(3, 4));
        assert!(is_current(4, 4));
    }

    #[test]
    fn stale_load_token_is_dropped() {
        assert!(!accept_load(1, 2));
        assert!(accept_load(2, 2));
    }

    #[test]
    fn load_job_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = rgb(dir.path(), "a.tif", 600, 400);
        let mut h = Harness::new(64 * MIB);

        let photo = h.open(1, &path);

        assert_eq!(photo.photo, 1);
        assert_eq!(photo.notice, Some(Notice::AssumedSrgb));
        assert_eq!(
            (photo.scan.level0.width, photo.scan.level0.height),
            (600, 400)
        );
        assert!(h.progress_seen(1), "no progress was reported");
    }

    #[test]
    fn load_of_garbage_reports_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.tif");
        fs::write(&path, "This is not a picture at all.").unwrap();
        let expected = SourceFile::open(&path)
            .unwrap()
            .header()
            .unwrap_err()
            .to_string();
        let mut h = Harness::new(64 * MIB);

        h.load(1, &path);

        assert_eq!(h.loaded(1).unwrap_err(), expected);
        assert_eq!(h.mem.used(), 0);
    }

    #[test]
    fn stale_tile_requests_are_skipped_not_rendered() {
        let dir = tempfile::tempdir().unwrap();
        let path = strip_of_tiles(dir.path(), 40);
        let mut h = Harness::new(256 * MIB);
        let photo = h.open(1, &path);
        let ids = all_tiles(&photo);
        assert_eq!(ids.len(), 40);

        h.worker.pause_tiles(true);
        h.worker.want_tiles(&request(&photo, 1), &ids);
        h.worker.want_tiles(&request(&photo, 2), &ids[..4]);
        h.worker.pause_tiles(false);
        h.wait_for_tiles_to_settle(4);

        assert_eq!(h.worker.stats().tiles_rendered, 4);
        let taken = h.worker.take_tiles(usize::MAX);
        assert_eq!(taken.len(), 4);
        assert!(taken.iter().all(|(generation, _)| *generation == 2));
    }

    #[test]
    fn a_tile_started_for_an_old_generation_is_not_drawn() {
        let dir = tempfile::tempdir().unwrap();
        let path = strip_of_tiles(dir.path(), 40);
        let gate = Arc::new(Gate::default());
        let hooks = WorkerHooks {
            before_tile: Some({
                let gate = Arc::clone(&gate);
                Arc::new(move |_| gate.pass())
            }),
            ..WorkerHooks::default()
        };
        let mut h = Harness::with_hooks(256 * MIB, hooks);
        let photo = h.open(1, &path);
        let ids = all_tiles(&photo);

        // Generation 1 fills the pool and the cap; some of its tiles are
        // dispatched but have not started when generation 2 arrives.
        h.worker.want_tiles(&request(&photo, 1), &ids);
        h.wait("a tile to start", |_| gate.arrived() > 0);
        h.worker.want_tiles(&request(&photo, 2), &ids[..2]);
        gate.open();
        h.wait_for_tiles_to_settle(2);

        let taken = h.worker.take_tiles(usize::MAX);
        assert!(taken.iter().all(|(generation, _)| *generation == 2));
        let stats = h.worker.stats();
        // Whatever had been handed to the pool for generation 1 and had not
        // begun was skipped, not drawn.
        assert_eq!(
            stats.tiles_rendered + stats.tiles_skipped,
            MAX_TILES_IN_FLIGHT as u64 + 2
        );
        assert!(stats.tiles_skipped > 0, "{stats:?}");
    }

    #[test]
    fn duplicate_wants_run_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = strip_of_tiles(dir.path(), 40);
        let gate = Arc::new(Gate::default());
        let hooks = WorkerHooks {
            before_tile: Some({
                let gate = Arc::clone(&gate);
                Arc::new(move |_| gate.pass())
            }),
            ..WorkerHooks::default()
        };
        let mut h = Harness::with_hooks(256 * MIB, hooks);
        let photo = h.open(1, &path);
        let ids = all_tiles(&photo);
        let wanted = request(&photo, 1);

        for _ in 0..10 {
            h.worker.want_tiles(&wanted, &ids[..4]);
            thread::sleep(Duration::from_millis(2));
        }
        gate.open();
        h.wait_for_tiles_to_settle(4);
        // Finished and waiting: still not started again.
        for _ in 0..10 {
            h.worker.want_tiles(&wanted, &ids[..4]);
        }
        h.wait_for_tiles_to_settle(4);

        assert_eq!(h.worker.stats().tiles_rendered, 4);
    }

    #[test]
    fn in_flight_cap_holds() {
        let dir = tempfile::tempdir().unwrap();
        let path = strip_of_tiles(dir.path(), 64);
        let mut h = Harness::new(256 * MIB);
        let photo = h.open(1, &path);
        let ids = all_tiles(&photo);
        assert_eq!(ids.len(), 64);

        h.worker.want_tiles(&request(&photo, 1), &ids);
        h.wait_for_tiles_to_settle(MAX_TILES_IN_FLIGHT);
        thread::sleep(Duration::from_millis(50));
        assert_eq!(h.worker.stats().tiles_rendered, MAX_TILES_IN_FLIGHT as u64);

        assert_eq!(h.worker.take_tiles(8).len(), 8);
        h.wait_for_tiles_to_settle(MAX_TILES_IN_FLIGHT);
        thread::sleep(Duration::from_millis(50));
        assert_eq!(
            h.worker.stats().tiles_rendered,
            MAX_TILES_IN_FLIGHT as u64 + 8
        );
    }

    #[test]
    fn dropping_a_photo_frees_its_scan() {
        let dir = tempfile::tempdir().unwrap();
        let path = strip_of_tiles(dir.path(), 64);
        let mut h = Harness::new(256 * MIB);
        let photo = h.open(1, &path);
        assert_eq!(h.mem.used(), needed(&path));
        let wanted = request(&photo, 1);
        let ids = all_tiles(&photo);

        h.worker.want_tiles(&wanted, &ids);
        drop(photo);
        h.wait("the pool to go idle", |h| {
            h.worker.tile_counts().rendering == 0
        });

        // The wanted list was never cleared, and still frees nothing.
        assert_eq!(h.mem.used(), 0);
    }

    #[test]
    fn second_load_waits_for_the_first_to_stop() {
        let dir = tempfile::tempdir().unwrap();
        let a = rgb(dir.path(), "a.tif", 600, 400);
        let b = rgb(dir.path(), "b.tif", 500, 300);
        let gate = Arc::new(Gate::default());
        let live = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let hooks = WorkerHooks {
            on_load: Some({
                let (gate, live, most) = (Arc::clone(&gate), Arc::clone(&live), Arc::clone(&most));
                Arc::new(move |event| match event {
                    LoadEvent::Started(_) => {
                        let now = live.fetch_add(1, Ordering::SeqCst) + 1;
                        most.fetch_max(now, Ordering::SeqCst);
                    }
                    // Hold the first load part-way through its rows.
                    LoadEvent::Band(1, _) => gate.pass(),
                    LoadEvent::Band(..) => {}
                    LoadEvent::Finished(_) => {
                        live.fetch_sub(1, Ordering::SeqCst);
                    }
                })
            }),
            ..WorkerHooks::default()
        };
        let mut h = Harness::with_hooks(64 * MIB, hooks);

        h.load(1, &a);
        h.wait("the first load to be part-way", |_| gate.arrived() > 0);
        h.load(2, &b);
        thread::sleep(Duration::from_millis(100));
        h.pump();
        // The second has not begun while the first still holds its buffers.
        assert_eq!(h.mem.used(), needed(&a));
        assert!(!h.progress_seen(2));
        gate.open();

        let photo = h.loaded(2).unwrap();
        assert_eq!(photo.scan.level0.width, 500);
        thread::sleep(Duration::from_millis(50));
        h.pump();
        assert!(!h.has_loaded(1), "the cancelled load was reported");
        assert_eq!(most.load(Ordering::SeqCst), 1);
        assert_eq!(h.mem.used(), needed(&b));
    }

    #[test]
    fn load_waits_until_memory_is_really_free() {
        let dir = tempfile::tempdir().unwrap();
        let a = rgb(dir.path(), "a.tif", 600, 400);
        let b = rgb(dir.path(), "b.tif", 600, 400);
        // Room for one of them, not two.
        let mut h = Harness::new(needed(&a) * 3 / 2);
        let photo = h.open(1, &a);

        h.load(2, &b);
        h.wait("the load to ask for memory", |h| h.needs_memory(2));
        // Nobody reacts for a while: the load holds nothing and has
        // allocated nothing.
        let until = Instant::now() + Duration::from_millis(300);
        while Instant::now() < until {
            h.pump();
            assert_eq!(h.mem.used(), needed(&a));
            assert!(!h.progress_seen(2));
            assert!(!h.has_loaded(2));
            thread::sleep(Duration::from_millis(10));
        }
        drop(photo);

        let photo = h.loaded(2).unwrap();
        assert_eq!(photo.photo, 2);
        assert_eq!(h.mem.used(), needed(&b));
    }

    #[test]
    fn scan_bigger_than_the_budget_fails_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let a = rgb(dir.path(), "a.tif", 100, 100);
        let big = rgb(dir.path(), "big.tif", 600, 400);
        let mut h = Harness::new(needed(&big) - 1);
        let photo = h.open(1, &a);

        h.load(2, &big);
        let message = h.loaded(2).unwrap_err();

        assert!(message.contains("enough memory"), "{message}");
        assert!(!h.needs_memory(2));
        // The open photo is untouched.
        assert_eq!(h.mem.used(), needed(&a));
        assert_eq!(photo.scan.level0.width, 100);
    }

    #[test]
    fn failed_load_does_not_empty_the_cache() {
        let dir = tempfile::tempdir().unwrap();
        let a = rgb(dir.path(), "a.tif", 1100, 700);
        let garbage = dir.path().join("garbage.tif");
        fs::write(&garbage, [7u8; 300]).unwrap();
        let mut h = Harness::new(64 * MIB);
        let photo = h.open(1, &a);
        // What the session does when it installs a photo.
        h.cache.set_scan(photo.scan.id);
        let display = IccProfile::srgb();
        let draw = |photo: &LoadedPhoto| {
            for id in all_tiles(photo) {
                photo
                    .renderer
                    .display_tile(&photo.doc, id, &display)
                    .unwrap();
            }
        };
        draw(&photo);
        let made = photo.renderer.stats().working_tiles_made;
        assert!(made > 0);

        h.load(2, &garbage);
        assert!(h.loaded(2).is_err());

        draw(&photo);
        assert_eq!(photo.renderer.stats().working_tiles_made, made);
    }

    #[test]
    fn load_gives_up_if_memory_is_never_freed() {
        let dir = tempfile::tempdir().unwrap();
        let a = rgb(dir.path(), "a.tif", 600, 400);
        let b = rgb(dir.path(), "b.tif", 600, 400);
        let hooks = WorkerHooks {
            memory_wait: Some(Duration::from_millis(200)),
            ..WorkerHooks::default()
        };
        let mut h = Harness::with_hooks(needed(&a) * 3 / 2, hooks);
        let photo = h.open(1, &a);

        h.load(2, &b);
        let message = h.loaded(2).unwrap_err();

        assert_eq!(message, NO_MEMORY_YET);
        assert!(h.needs_memory(2));
        assert_eq!(h.mem.used(), needed(&a));
        drop(photo);
    }

    #[test]
    fn tile_in_flight_delays_release_not_correctness() {
        let dir = tempfile::tempdir().unwrap();
        let a = rgb(dir.path(), "a.tif", 600, 400);
        let b = rgb(dir.path(), "b.tif", 600, 400);
        let gate = Arc::new(Gate::default());
        let hooks = WorkerHooks {
            before_tile: Some({
                let gate = Arc::clone(&gate);
                Arc::new(move |_| gate.pass())
            }),
            ..WorkerHooks::default()
        };
        let mut h = Harness::with_hooks(needed(&a) * 3 / 2, hooks);
        let photo = h.open(1, &a);
        let ids = all_tiles(&photo);

        h.worker.want_tiles(&request(&photo, 1), &ids[..1]);
        h.wait("the tile to start", |_| gate.arrived() > 0);
        drop(photo);
        h.load(2, &b);
        h.wait("the load to ask for memory", |h| h.needs_memory(2));
        thread::sleep(Duration::from_millis(200));
        h.pump();
        // The tile being drawn still holds the scan, so the load waits.
        assert_eq!(h.mem.used(), needed(&a));
        assert!(!h.has_loaded(2));

        gate.open();
        let photo = h.loaded(2).unwrap();
        assert_eq!(photo.photo, 2);
        assert_eq!(h.mem.used(), needed(&b));
    }

    #[test]
    fn cancel_load_reports_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let a = rgb(dir.path(), "a.tif", 600, 400);
        let gate = Arc::new(Gate::default());
        let hooks = WorkerHooks {
            on_load: Some({
                let gate = Arc::clone(&gate);
                Arc::new(move |event| {
                    if matches!(event, LoadEvent::Band(..)) {
                        gate.pass();
                    }
                })
            }),
            ..WorkerHooks::default()
        };
        let mut h = Harness::with_hooks(64 * MIB, hooks);

        h.load(1, &a);
        h.wait("the load to be part-way", |_| gate.arrived() > 0);
        h.worker.cancel_load();
        gate.open();
        h.wait("the load to let go", |h| h.mem.used() == 0);
        thread::sleep(Duration::from_millis(50));
        h.pump();

        assert!(!h.has_loaded(1));
    }
}
