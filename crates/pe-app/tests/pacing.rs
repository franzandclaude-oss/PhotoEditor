//! The viewer's pacing on the real worker, with its hooks (plan, Task 9).
//! The timings are tested in `view::pacing`, on a clock the test moves;
//! these use the worker itself.
#![allow(clippy::unwrap_used)]

use pe_app::dirs::AppDirs;
use pe_app::photo_state::DiskStore;
use pe_app::test_support::NoTextures;
use pe_app::view::pacing::{DrawKey, FrameInput, FrameOutcome, Resolved, Started, TileView};
use pe_app::worker::{Done, Job, LoadedPhoto, Worker, WorkerHooks};
use pe_color::IccProfile;
use pe_engine::{EditDoc, EngineError, ScanMemory, TileCache, TileId};
use pe_testkit::{Chan, Depth, Endian, PageSpec, write_tiff};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const MIB: u64 = 1 << 20;

/// A grey strip one tile high and four tiles wide: three levels, the
/// second of two tiles.
fn strip(dir: &Path) -> PathBuf {
    let path = dir.join("strip.tif");
    let page = PageSpec::new(4 * pe_engine::TILE, pe_engine::TILE, Depth::U8, Chan::Gray);
    std::fs::write(&path, write_tiff(&[page], Endian::Little)).unwrap();
    path
}

/// The worker, with the app's folders in a temporary place.
struct Harness {
    worker: Worker,
    _home: tempfile::TempDir,
}

impl Harness {
    fn new(hooks: WorkerHooks) -> Self {
        let home = tempfile::tempdir().unwrap();
        let dirs = AppDirs {
            config: home.path().join("config"),
            cache: home.path().join("cache"),
            data: home.path().join("data"),
            documents: home.path().join("documents"),
        };
        let worker = Worker::with_hooks(
            Arc::new(TileCache::new(256 * MIB)),
            ScanMemory::new(256 * MIB),
            Arc::new(DiskStore),
            dirs,
            || {},
            hooks,
        );
        Harness {
            worker,
            _home: home,
        }
    }

    fn open(&self, path: &Path) -> LoadedPhoto {
        self.worker.submit(Job::Load {
            token: 1,
            path: path.to_path_buf(),
            unsaved: None,
        });
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            for done in self.worker.poll() {
                if let Done::Loaded { result, .. } = done {
                    return *result.unwrap();
                }
            }
            assert!(Instant::now() < deadline, "timed out waiting for the load");
            thread::sleep(Duration::from_millis(2));
        }
    }
}

fn level0_tiles(photo: &LoadedPhoto) -> Vec<TileId> {
    let doc = photo.state.doc();
    let (w, h) = photo.renderer.output_size(doc, 0);
    photo.renderer.tiles_in(doc, 0, 0, 0, w, h)
}

/// The second tile of the strip fails, as a tile past the grid would,
/// while `failing` is set; with `once` set, it fails once more and then
/// stops failing. `attempts` counts the tries.
#[derive(Clone)]
struct FailingTile {
    id: TileId,
    failing: Arc<AtomicBool>,
    once: Arc<AtomicBool>,
    attempts: Arc<AtomicUsize>,
}

impl FailingTile {
    fn hooks(&self) -> WorkerHooks {
        let this = self.clone();
        WorkerHooks {
            fail_tile: Some(Arc::new(move |id| {
                if id != this.id {
                    return Ok(());
                }
                this.attempts.fetch_add(1, Ordering::SeqCst);
                if this.failing.load(Ordering::SeqCst) {
                    if this.once.load(Ordering::SeqCst) {
                        this.failing.store(false, Ordering::SeqCst);
                    }
                    Err(EngineError::OutOfRange)
                } else {
                    Ok(())
                }
            })),
            ..WorkerHooks::default()
        }
    }

    fn attempts(&self) -> usize {
        self.attempts.load(Ordering::SeqCst)
    }
}

/// The strip, opened by a worker whose second tile fails.
fn strip_with_a_failing_tile(dir: &Path) -> (Harness, LoadedPhoto, FailingTile) {
    let path = strip(dir);
    let probe = Harness::new(WorkerHooks::default()).open(&path);
    let failing = FailingTile {
        id: level0_tiles(&probe)[1],
        failing: Arc::new(AtomicBool::new(true)),
        once: Arc::new(AtomicBool::new(false)),
        attempts: Arc::new(AtomicUsize::new(0)),
    };
    let h = Harness::new(failing.hooks());
    let photo = h.open(&path);
    (h, photo, failing)
}

/// The viewer's tile work, frame by frame, on the real worker.
struct Viewing {
    view: TileView<NoTextures>,
    doc: Arc<EditDoc>,
    gamma: f32,
    frames: Vec<FrameOutcome>,
}

impl Viewing {
    fn new(photo: &LoadedPhoto) -> Self {
        Viewing {
            view: TileView::new(1 << 30),
            doc: Arc::clone(photo.state.doc()),
            gamma: 1.0,
            frames: Vec::new(),
        }
    }

    /// One frame at fit: level 0 of the strip, every tile visible.
    fn frame(&mut self, h: &Harness, photo: &LoadedPhoto) -> &FrameOutcome {
        let renderer = &photo.renderer;
        let doc = Arc::clone(&self.doc);
        let visible = |level: u8| {
            let (w, height) = renderer.output_size(&doc, level);
            renderer.tiles_in(&doc, level, 0, 0, w, height)
        };
        let display = IccProfile::srgb();
        let outcome = self.view.frame(
            &FrameInput {
                now: Instant::now(),
                key: DrawKey {
                    photo: 1,
                    version: 0,
                    display: display.hash(),
                    linear: true,
                },
                doc: &doc,
                renderer: Arc::downgrade(renderer),
                display: &display,
                new_layout: false,
                moved: false,
                level: 0,
                levels: photo.scan.level_count(),
                visible: &visible,
                uploads: 8,
            },
            &h.worker,
            &mut NoTextures,
        );
        self.frames.push(outcome);
        self.frames.last().unwrap()
    }

    /// A slider move: a new document.
    fn edit(&mut self) {
        self.gamma += 0.01;
        let mut doc = (*self.doc).clone();
        doc.tone.levels.master.gamma = self.gamma;
        self.doc = Arc::new(doc);
    }

    /// Frames, 2 ms apart, until `done`; up to 30 seconds.
    fn until(
        &mut self,
        h: &Harness,
        photo: &LoadedPhoto,
        what: &str,
        mut done: impl FnMut(&Viewing) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            self.frame(h, photo);
            if done(self) {
                return;
            }
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            thread::sleep(Duration::from_millis(2));
        }
    }

    fn last(&self) -> &FrameOutcome {
        self.frames.last().unwrap()
    }

    fn started(&self) -> impl Iterator<Item = &Started> {
        self.frames.iter().flat_map(|f| f.started.iter())
    }

    fn resolved(&self) -> impl Iterator<Item = &Resolved> {
        self.frames.iter().filter_map(|f| f.resolved.as_ref())
    }

    /// Whether generation `generation` has been resolved.
    fn is_resolved(&self, generation: u64) -> bool {
        self.resolved().any(|r| r.generation == generation)
    }
}

#[test]
fn a_failed_tile_does_not_hold_up_the_next_edit() {
    let dir = tempfile::tempdir().unwrap();
    let (h, photo, failing) = strip_with_a_failing_tile(dir.path());
    let mut v = Viewing::new(&photo);

    // Generation 1 is asked for; a newer document comes while it is being
    // drawn, and waits.
    h.worker.pause_tiles(true);
    v.frame(&h, &photo);
    v.edit();
    let waiting = Arc::clone(&v.doc);
    v.frame(&h, &photo);
    assert_eq!(v.view.generation(), 1, "the newer document did not wait");

    // The failing tile fails in generation 1 (and only there).
    failing.once.store(true, Ordering::SeqCst);
    h.worker.pause_tiles(false);
    v.until(&h, &photo, "the next generation", |v| {
        v.view.generation() > 1
    });
    let frame = v.last();
    // It started once generation 1's other tiles were drawn.
    assert_eq!(
        frame.resolved.map(|r| (r.generation, r.failed)),
        Some((1, true))
    );
    assert_eq!(frame.started[0].generation, 2);
    assert!(Arc::ptr_eq(&frame.started[0].doc, &waiting));
    assert_eq!(failing.attempts(), 1, "tried once in its generation");
    // The top bar says so.
    let shown = v.view.failures_shown();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].id, failing.id);
    assert_eq!(shown[0].generation, 2);

    // The hook has stopped failing: generation 2 tries the tile again and
    // is presented, with no photo switch.
    v.until(&h, &photo, "generation 2 to be resolved", |v| {
        v.is_resolved(2)
    });
    assert_eq!(
        v.last().resolved.map(|r| (r.generation, r.failed)),
        Some((2, false))
    );
    assert_eq!(failing.attempts(), 2);
    assert!(v.view.failures_shown().is_empty());
    assert!(v.view.sharp());
}

#[test]
fn release_and_undo_with_a_failed_tile_start_the_latest_document() {
    let dir = tempfile::tempdir().unwrap();
    let (h, photo, failing) = strip_with_a_failing_tile(dir.path());
    let mut v = Viewing::new(&photo);
    let before = Arc::clone(&v.doc);
    v.frame(&h, &photo);

    // A drag, then the release.
    for _ in 0..30 {
        v.edit();
        v.frame(&h, &photo);
        thread::sleep(Duration::from_millis(4));
    }
    let latest = Arc::clone(&v.doc);
    // The generation being drawn is resolved, its failed tile and all, and
    // the latest document starts straight away.
    v.until(&h, &photo, "the latest document to start", |v| {
        v.started().any(|s| Arc::ptr_eq(&s.doc, &latest))
    });
    let generation = v.view.generation();
    v.until(&h, &photo, "it to be resolved", |v| {
        v.is_resolved(generation)
    });
    assert!(v.resolved().last().unwrap().failed);
    let tried = failing.attempts();

    // Undo, back to the document before the drag: it starts in the same
    // frame, and the tile is tried again.
    v.doc = Arc::clone(&before);
    let frame = v.frame(&h, &photo);
    assert_eq!(frame.started.len(), 1);
    assert!(Arc::ptr_eq(&frame.started[0].doc, &before));
    let generation = frame.started[0].generation;
    v.until(&h, &photo, "the undo to be resolved", |v| {
        v.is_resolved(generation)
    });
    assert!(v.resolved().last().unwrap().failed);
    assert_eq!(failing.attempts(), tried + 1);
    assert_eq!(v.view.failures_shown().len(), 1);
}

#[test]
fn a_slow_drag_on_the_real_worker_drops_nothing() {
    // Every tile takes 200 ms, more than the pacing timeout, on two
    // threads whatever the machine; the document changes every 16 ms for
    // 2 s.
    let dir = tempfile::tempdir().unwrap();
    let path = strip(dir.path());
    let h = Harness::new(WorkerHooks {
        before_tile: Some(Arc::new(|_| thread::sleep(Duration::from_millis(200)))),
        tile_threads: Some(2),
        ..WorkerHooks::default()
    });
    let photo = h.open(&path);
    let mut v = Viewing::new(&photo);
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_millis(2000) {
        v.edit();
        v.frame(&h, &photo);
        thread::sleep(Duration::from_millis(16));
    }
    let edits: Vec<u64> = v
        .started()
        .filter(|s| s.edit)
        .map(|s| s.generation)
        .collect();
    let during = v
        .resolved()
        .filter(|r| !r.failed && edits.contains(&r.generation))
        .count();
    // The release: frames until the last generation started is resolved
    // and the picture is sharp.
    v.until(&h, &photo, "a sharp picture after the release", |v| {
        v.is_resolved(v.view.generation()) && v.view.sharp()
    });
    // Edits reached the screen during the drag; every generation started
    // was finished, and no tile was started and then thrown away.
    assert!(during >= 3, "{during} edits presented during the drag");
    assert_eq!(v.started().count(), v.resolved().count());
    assert_eq!(h.worker.stats().tiles_skipped, 0);
}
