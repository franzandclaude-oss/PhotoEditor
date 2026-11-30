//! The harness for the first milestone's end-to-end tests: a real
//! `Session` with the real worker, save queue, disk writer and sidecar
//! files, in a temporary folder, with no window.
//!
//! Time for the autosave is the test's own (`World::advance`); everything
//! that really happens on another thread is waited for (`World::settle`).

#![allow(dead_code)]

use pe_app::dirs::AppDirs;
use pe_app::disk_writer::{DiskHooks, DiskStep, DiskWriter};
use pe_app::photo_state::{DiskStore, EditsStore, PhotoState, ScanMatch};
use pe_app::save_queue::SaveQueue;
use pe_app::session::{Action, Banner, CloseStep, Effect, Refusal, Session};
use pe_app::test_support::Gate;
use pe_app::worker::{JobKind, LoadEvent, Worker, WorkerHooks};
use pe_engine::{EditDoc, Fingerprint, ScanMemory, SourceFile, SourceStamp, TileCache};
use pe_sidecar::{Loaded, Sidecar, SidecarError, sidecar_path};
use pe_testkit::{Chan, Depth, Endian, PageSpec, write_tiff};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const MIB: u64 = 1 << 20;

/// What the ledger must grant for a `width` × `height` 8-bit RGB fixture
/// with one reduced level (longer side between 513 and 1024).
pub fn rgb_bytes(width: u64, height: u64) -> u64 {
    3 * (width * height + width.div_ceil(2) * height.div_ceil(2))
}

/// Blocks or fails the real disk writer at a named step.
#[derive(Default)]
pub struct DiskControl {
    gate: Gate,
    block: Mutex<Option<(DiskStep, Option<PathBuf>)>>,
    fail: Mutex<Option<(DiskStep, String)>>,
    denied: Mutex<Vec<PathBuf>>,
}

impl DiskControl {
    /// Every save stops at `step` until `release`.
    pub fn block(&self, step: DiskStep) {
        self.gate.close();
        *self.block.lock().unwrap() = Some((step, None));
    }

    /// Saves for `scan` stop at `step` until `release`.
    pub fn block_scan(&self, step: DiskStep, scan: &Path) {
        self.gate.close();
        *self.block.lock().unwrap() = Some((step, Some(scan.to_path_buf())));
    }

    pub fn release(&self) {
        *self.block.lock().unwrap() = None;
        self.gate.open();
    }

    /// How many saves have reached a block so far.
    pub fn blocked(&self) -> usize {
        self.gate.arrived()
    }

    /// Every save fails at `step` with `why`, until `heal`.
    pub fn fail(&self, step: DiskStep, why: &str) {
        *self.fail.lock().unwrap() = Some((step, why.into()));
    }

    pub fn heal(&self) {
        *self.fail.lock().unwrap() = None;
    }

    /// Creating a file in `folder` is refused, as in a folder that cannot
    /// be written to.
    pub fn deny(&self, folder: &Path) {
        self.denied.lock().unwrap().push(folder.to_path_buf());
    }

    pub fn allow(&self, folder: &Path) {
        self.denied
            .lock()
            .unwrap()
            .retain(|denied| denied != folder);
    }

    fn hooks(self: &Arc<Self>) -> DiskHooks {
        let (at, denied) = (Arc::clone(self), Arc::clone(self));
        DiskHooks {
            at: Some(Arc::new(move |step, req| {
                let stop = matches!(&*at.block.lock().unwrap(), Some((blocked, scan))
                    if *blocked == step && scan.as_ref().is_none_or(|scan| *scan == req.scan));
                if stop {
                    at.gate.pass();
                }
                match &*at.fail.lock().unwrap() {
                    Some((failing, why)) if *failing == step => Err(why.clone()),
                    _ => Ok(()),
                }
            })),
            folder_denied: Some(Arc::new(move |folder| {
                denied.denied.lock().unwrap().iter().any(|d| d == folder)
            })),
        }
    }
}

/// Holds back or fails the worker's jobs, by kind, and counts them.
#[derive(Default)]
pub struct JobControl {
    gates: [Gate; 14],
    /// Holds on one job of a kind: the `n`th to start (counting from 0).
    nth_gates: Mutex<HashMap<(usize, usize), Arc<Gate>>>,
    held: Mutex<Vec<JobKind>>,
    failing: Mutex<Vec<(JobKind, String)>>,
    /// The `n`th job of a kind (counting from 0) fails, whatever else.
    failing_nth: Mutex<Vec<(JobKind, usize, String)>>,
    seen: Mutex<Vec<JobKind>>,
    /// Run once, on the load thread, after the next band of rows is read.
    at_band: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

/// How many threads the worker's pools get in tests. Not the machine's
/// cores less one: a test that holds one job and waits for another to run
/// (a list asked for, then a save) needs a second thread, and a two-core
/// machine has only one. `PE_TEST_POOL_THREADS` forces another number, to
/// show that no test needs more than it should.
fn pool_threads() -> Option<usize> {
    let forced =
        std::env::var("PE_TEST_POOL_THREADS")
            .ok()
            .map(|n| match n.trim().parse::<usize>() {
                Ok(count) if count > 0 => count,
                _ => panic!("PE_TEST_POOL_THREADS must be a whole number above 0, not {n:?}"),
            });
    Some(forced.unwrap_or(4))
}

fn slot(kind: JobKind) -> usize {
    match kind {
        JobKind::Load => 0,
        JobKind::VerifyScan => 1,
        JobKind::Rebuild => 2,
        JobKind::ReadProfile => 3,
        JobKind::Export => 4,
        JobKind::CheckDestination => 5,
        JobKind::Histogram => 6,
        JobKind::Sample => 7,
        JobKind::ListPresets => 8,
        JobKind::SavePreset => 9,
        JobKind::ListFolder => 10,
        JobKind::ListExportPresets => 11,
        JobKind::SaveExportPreset => 12,
        JobKind::Auto => 13,
    }
}

impl JobControl {
    /// Jobs of this kind wait at their start until `release`.
    pub fn hold(&self, kind: JobKind) {
        self.gates[slot(kind)].close();
        self.held.lock().unwrap().push(kind);
    }

    pub fn release(&self, kind: JobKind) {
        self.held.lock().unwrap().retain(|held| *held != kind);
        self.gates[slot(kind)].open();
    }

    /// The `n`th job of this kind to start (counting from 0) waits at its
    /// start until `release_nth`, whatever else is held or released.
    pub fn hold_nth(&self, kind: JobKind, n: usize) {
        self.nth_gates
            .lock()
            .unwrap()
            .insert((slot(kind), n), Arc::new(Gate::default()));
    }

    pub fn release_nth(&self, kind: JobKind, n: usize) {
        let gate = self
            .nth_gates
            .lock()
            .unwrap()
            .get(&(slot(kind), n))
            .cloned();
        gate.expect("that job was never held").open();
    }

    /// Whether the held `n`th job of this kind has reached its hold.
    pub fn reached_nth(&self, kind: JobKind, n: usize) -> bool {
        let gate = self
            .nth_gates
            .lock()
            .unwrap()
            .get(&(slot(kind), n))
            .cloned();
        gate.is_some_and(|gate| gate.arrived() > 0)
    }

    /// How many jobs of this kind have reached a hold so far.
    pub fn waiting(&self, kind: JobKind) -> usize {
        self.gates[slot(kind)].arrived()
    }

    /// Jobs of this kind fail with `why`, until `heal`.
    pub fn fail(&self, kind: JobKind, why: &str) {
        self.failing.lock().unwrap().push((kind, why.into()));
    }

    pub fn heal(&self, kind: JobKind) {
        self.failing.lock().unwrap().retain(|(k, _)| *k != kind);
    }

    /// Only the `n`th job of this kind to start (counting from 0) fails.
    pub fn fail_nth(&self, kind: JobKind, n: usize, why: &str) {
        self.failing_nth.lock().unwrap().push((kind, n, why.into()));
    }

    /// Runs `then` once, on the load thread, when the next load has read
    /// its first band of rows: after its memory was granted and before it
    /// looks at the file for the last time.
    pub fn at_first_band(&self, then: impl FnOnce() + Send + 'static) {
        *self.at_band.lock().unwrap() = Some(Box::new(then));
    }

    /// How many jobs of this kind the worker has started.
    pub fn count(&self, kind: JobKind) -> usize {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|seen| **seen == kind)
            .count()
    }

    fn hooks(self: &Arc<Self>) -> WorkerHooks {
        let (control, bands) = (Arc::clone(self), Arc::clone(self));
        WorkerHooks {
            before_job: Some(Arc::new(move |kind, _| {
                let nth = {
                    let mut seen = control.seen.lock().unwrap();
                    seen.push(kind);
                    seen.iter().filter(|seen| **seen == kind).count() - 1
                };
                let nth_gate = control
                    .nth_gates
                    .lock()
                    .unwrap()
                    .get(&(slot(kind), nth))
                    .cloned();
                if let Some(gate) = nth_gate {
                    gate.pass();
                }
                let held = control.held.lock().unwrap().contains(&kind);
                if held {
                    control.gates[slot(kind)].pass();
                }
                let failing_nth = control.failing_nth.lock().unwrap();
                if let Some((_, _, why)) =
                    failing_nth.iter().find(|(k, n, _)| *k == kind && *n == nth)
                {
                    return Err(why.clone());
                }
                let failing = control.failing.lock().unwrap();
                match failing.iter().find(|(k, _)| *k == kind) {
                    Some((_, why)) => Err(why.clone()),
                    None => Ok(()),
                }
            })),
            on_load: Some(Arc::new(move |event| {
                if let LoadEvent::Band(..) = event {
                    let then = bands.at_band.lock().unwrap().take();
                    if let Some(then) = then {
                        then();
                    }
                }
            })),
            // A load that has to wait for memory gives up quickly.
            memory_wait: Some(Duration::from_secs(3)),
            tile_threads: pool_threads(),
            ..WorkerHooks::default()
        }
    }
}

/// The real store, counting how often each file is read.
#[derive(Default)]
pub struct CountingStore {
    loads: Mutex<HashMap<PathBuf, usize>>,
}

impl CountingStore {
    pub fn loads_of(&self, path: &Path) -> usize {
        self.loads.lock().unwrap().get(path).copied().unwrap_or(0)
    }
}

impl EditsStore for CountingStore {
    fn load(&self, path: &Path) -> Result<Loaded, SidecarError> {
        *self
            .loads
            .lock()
            .unwrap()
            .entry(path.to_path_buf())
            .or_default() += 1;
        DiskStore.load(path)
    }

    fn find_orphan(&self, folder: &Path, fp: &Fingerprint) -> Option<PathBuf> {
        DiskStore.find_orphan(folder, fp)
    }
}

/// One app, its folders and a folder of scans.
pub struct World {
    pub session: Session,
    pub store: Arc<CountingStore>,
    pub disk: Arc<DiskControl>,
    pub jobs: Arc<JobControl>,
    pub mem: Arc<ScanMemory>,
    pub now: Instant,
    /// The window has been told to close.
    pub closed: bool,
    /// Every effect but `Repaint` the session has asked of the window, in
    /// order, until a test takes them.
    pub effects: Vec<Effect>,
    budget: u64,
    /// Last, so that it is deleted after the session has stopped: fields
    /// are dropped in order, and the save queue finishes what it owns when
    /// it is dropped (IH-9).
    pub root: tempfile::TempDir,
}

impl World {
    pub fn new() -> Self {
        Self::with_budget(256 * MIB)
    }

    /// An app whose memory ledger grants at most `budget` bytes.
    pub fn with_budget(budget: u64) -> Self {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("scans")).unwrap();
        let store = Arc::new(CountingStore::default());
        let disk = Arc::new(DiskControl::default());
        let jobs = Arc::new(JobControl::default());
        let (session, mem) = build(root.path(), budget, &store, &disk, &jobs);
        World {
            root,
            session,
            store,
            disk,
            jobs,
            mem,
            now: Instant::now(),
            closed: false,
            effects: Vec::new(),
            budget,
        }
    }

    /// Quits the app and starts it again: a new session over the same
    /// folders. Everything the old one was saving is written first.
    pub fn restart(&mut self) {
        self.settle("the old session's saves", |w| w.idle());
        let (session, mem) = build(
            self.root.path(),
            self.budget,
            &self.store,
            &self.disk,
            &self.jobs,
        );
        self.session = session;
        self.mem = mem;
        self.closed = false;
    }

    pub fn dirs(&self) -> AppDirs {
        dirs(self.root.path())
    }

    pub fn scans(&self) -> PathBuf {
        self.root.path().join("scans")
    }

    /// Writes an RGB scan. Each scan of a test should have its own size, so
    /// that no two have the same fingerprint.
    pub fn scan(&self, name: &str, width: u32, height: u32) -> PathBuf {
        self.scan_in(&self.scans(), name, width, height, Chan::Rgb)
    }

    pub fn scan_in(
        &self,
        folder: &Path,
        name: &str,
        width: u32,
        height: u32,
        chan: Chan,
    ) -> PathBuf {
        fs::create_dir_all(folder).unwrap();
        let path = folder.join(name);
        let page = PageSpec::new(width, height, Depth::U8, chan);
        fs::write(&path, write_tiff(&[page], Endian::Little)).unwrap();
        path
    }

    // ------------------------------------------------------------ driving

    pub fn act(&mut self, action: Action) {
        let effects = self.session.act(action, self.now);
        self.keep(effects);
    }

    pub fn pump(&mut self) {
        let effects = self.session.pump(self.now);
        if effects.contains(&Effect::CloseWindow) {
            self.closed = true;
        }
        self.keep(effects);
    }

    fn keep(&mut self, effects: Vec<Effect>) {
        let wanted = effects.into_iter().filter(|e| *e != Effect::Repaint);
        self.effects.extend(wanted);
    }

    /// Lets the autosave's clock run on by `ms`, and pumps.
    pub fn advance(&mut self, ms: u64) {
        self.now += Duration::from_millis(ms);
        self.pump();
    }

    /// Pumps, in real time, until `ready`.
    pub fn settle(&mut self, what: &str, ready: impl FnMut(&World) -> bool) {
        self.settle_with(what, ready, |_| String::new());
    }

    /// Like [`Self::settle`]; on a timeout the panic message also carries
    /// what `more` says (for a test that wants to show what it was
    /// looking at).
    pub fn settle_with(
        &mut self,
        what: &str,
        mut ready: impl FnMut(&World) -> bool,
        more: impl FnOnce(&World) -> String,
    ) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            self.pump();
            if ready(self) {
                return;
            }
            if Instant::now() >= deadline {
                let view = self.session.view();
                panic!(
                    "timed out waiting for {what}; queue: {:?}; banners: {:?}; refusal: {:?}; dirty: {:?}\n{}",
                    view.queue,
                    view.banners,
                    view.refusal,
                    view.photo.map(|p| p.state.dirty()),
                    more(self),
                );
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Pumps for `ms` of real time: for showing that something does *not*
    /// happen.
    pub fn pump_for(&mut self, ms: u64) {
        let until = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < until {
            self.pump();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Asks for `path` to be opened and waits until it is the open photo.
    pub fn open(&mut self, path: &Path) {
        self.act(Action::Open(path.to_path_buf()));
        self.settle("the photo to open", |w| w.is_open(path));
    }

    pub fn is_open(&self, path: &Path) -> bool {
        let view = self.session.view();
        view.loading.is_none()
            && view
                .photo
                .is_some_and(|photo| photo.state.scan_path == path && !photo.frozen)
    }

    pub fn rotate(&mut self) {
        self.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
            doc.geometry = doc.geometry.rotate_cw();
        })));
    }

    /// Lets the autosave fire and waits for everything to be on disk.
    pub fn save(&mut self) {
        self.advance(600);
        self.settle("the save", |w| w.idle() && !w.state().dirty());
    }

    // ---------------------------------------------------------- observing

    /// The open photo's edits.
    pub fn state(&self) -> &PhotoState {
        self.session.view().photo.expect("no photo is open").state
    }

    pub fn has_photo(&self) -> bool {
        self.session.view().photo.is_some()
    }

    pub fn turns(&self) -> u8 {
        self.state().doc().geometry.quarter_turns
    }

    pub fn scan_match(&self) -> ScanMatch {
        self.state().scan_match
    }

    /// Nothing waiting, being written, awaiting a retry or held.
    pub fn idle(&self) -> bool {
        let queue = self.session.view().queue;
        !queue.busy && queue.failed.is_empty()
    }

    pub fn busy(&self) -> bool {
        self.session.view().queue.busy
    }

    pub fn banners(&self) -> Vec<Banner> {
        self.session.view().banners
    }

    pub fn refusal(&self) -> Option<Refusal> {
        self.session.view().refusal
    }

    pub fn close_step(&self) -> Option<CloseStep> {
        self.session.view().close
    }
}

fn dirs(root: &Path) -> AppDirs {
    let app = root.join("app");
    AppDirs {
        config: app.join("config"),
        cache: app.join("cache"),
        data: app.join("data"),
        documents: app.join("documents"),
    }
}

fn build(
    root: &Path,
    budget: u64,
    store: &Arc<CountingStore>,
    disk: &Arc<DiskControl>,
    jobs: &Arc<JobControl>,
) -> (Session, Arc<ScanMemory>) {
    let cache = Arc::new(TileCache::new(64 * MIB));
    let mem = ScanMemory::new(budget);
    let worker = Worker::with_hooks(
        Arc::clone(&cache),
        Arc::clone(&mem),
        Arc::clone(store) as Arc<dyn EditsStore>,
        dirs(root),
        || {},
        jobs.hooks(),
    );
    let queue = SaveQueue::with_retry_wait(
        DiskWriter::with_hooks(disk.hooks()),
        || {},
        Duration::from_millis(20),
    );
    let session = Session::new(worker, queue, cache, Arc::clone(&mem), dirs(root));
    (session, mem)
}

// ------------------------------------------------------------------- files

/// The sidecar beside `scan`, which must be there and whole.
pub fn stored(scan: &Path) -> Sidecar {
    stored_at(&sidecar_path(scan))
}

pub fn stored_at(path: &Path) -> Sidecar {
    match pe_sidecar::load(path) {
        Ok(Loaded::Ok(sidecar)) => sidecar,
        other => panic!("{}: {other:?}", path.display()),
    }
}

/// Quarter turns of the current version in the sidecar beside `scan`.
pub fn stored_turns(scan: &Path) -> u8 {
    stored(scan).current_doc().geometry.quarter_turns
}

pub fn has_sidecar(scan: &Path) -> bool {
    sidecar_path(scan).exists()
}

/// The names of everything in `folder`, sorted.
pub fn listing(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The facts about a scan file as the app would read them now.
pub fn facts(scan: &Path) -> (Fingerprint, SourceStamp) {
    let mut src = SourceFile::open(scan).unwrap();
    let stamp = src.stamp().unwrap();
    let header = src.header().unwrap();
    let fingerprint = src
        .fingerprint(header.image.width, header.image.height)
        .unwrap();
    (fingerprint, stamp)
}

/// The whole-file hash of a scan as it is now.
pub fn full_hash(scan: &Path) -> String {
    let (_, stamp) = facts(scan);
    pe_engine::hash_source(scan, stamp, &AtomicBool::new(false))
        .unwrap()
        .unwrap()
}

/// Edits for `scan` as a healthy earlier save would have left them, with
/// `turns` quarter turns. Not yet on disk.
pub fn edits_for(scan: &Path, turns: u8) -> Sidecar {
    let (fingerprint, stamp) = facts(scan);
    let mut doc = EditDoc::default();
    doc.geometry.quarter_turns = turns;
    let mut sidecar = Sidecar::new(fingerprint, doc);
    sidecar.scan_modified_ms = stamp.modified_ms;
    sidecar.scan_full_hash = Some(full_hash(scan));
    sidecar.save_count = 1;
    sidecar
}

/// Puts `sidecar` on disk beside `scan`.
pub fn store_beside(scan: &Path, sidecar: &Sidecar) {
    pe_sidecar::save(&sidecar_path(scan), sidecar, None).unwrap();
}
