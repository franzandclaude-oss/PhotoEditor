//! The save queue: the only thing in the app that writes sidecars.
//!
//! One rule carries the design: **the instant the app decides to save, the
//! queue owns a complete, self-contained copy of what must be written.**
//! Nothing that happens afterwards (a slow preview, a photo switch, the
//! window closing, a reopen) can lose it or get ahead of it.
//!
//! - Ownership passes inside [`SaveQueue::submit`], on the calling thread.
//! - Order is the order of submission. The queue numbers requests itself
//!   and never looks at a request's `revision` or `photo` to decide
//!   anything.
//! - Per scan there is at most one request waiting: a newer one replaces
//!   it, which is safe because every request is the complete state.
//! - One writer thread does one whole save at a time.
//! - A save that fails is tried again three times, then held (never
//!   discarded) and listed in [`QueueStatus::failed`].

use crate::photo_state::Unsaved;
use crate::worker::PhotoId;
use pe_color::IccProfile;
use pe_engine::{LevelAt, Raster, SourceStamp};
use pe_sidecar::Sidecar;
use std::fmt;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// How many times a failed save is tried again before it is held.
const RETRIES: u32 = 3;
/// How long to wait between tries.
const RETRY_WAIT: Duration = Duration::from_secs(2);
/// The longest dropping the queue waits for the writer to finish (IH-9):
/// all retries of a failing save take about 6 seconds; a save that never
/// returns (a network drive gone away) must not keep the app open.
const SHUTDOWN_LIMIT: Duration = Duration::from_secs(20);

/// Pixels for the 256 px preview: the smallest reduced level (at most 512 px
/// a side) and the input profile. Holding it keeps about 1.5 MB alive, never
/// a scan.
#[derive(Clone, Debug)]
pub struct PreviewSource {
    pub level: Arc<Raster>,
    /// Which level that is, and the scan's size: where a trim lies on it.
    pub at: LevelAt,
    pub input: IccProfile,
}

/// Whether the request already knows the scan's whole-file hash.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Baseline {
    /// `sidecar.scan_full_hash` is set and is right for the loaded file.
    Known,
    /// The writer hashes the scan, which must still be the file `expected`
    /// describes, and writes the hash into the sidecar.
    Compute { expected: SourceStamp },
}

/// One logical save of one scan's edits. Self-contained: needs nothing from
/// the open photo once submitted.
#[derive(Clone, Debug)]
pub struct SaveRequest {
    /// The queue's key: the scan the edits belong to.
    pub scan: PathBuf,
    /// Echoed in the ack; the queue never compares them.
    pub photo: PhotoId,
    pub revision: u64,
    pub sidecar: Sidecar,
    pub baseline: Baseline,
    pub preview: Option<PreviewSource>,
    pub fallback_dir: PathBuf,
}

/// A save that reached the disk.
#[derive(Clone, Debug)]
pub struct Saved {
    pub path: PathBuf,
    pub in_fallback: bool,
    pub full_hash: String,
    /// The exact sidecar that is now on disk, including what the writer
    /// filled in (the baseline hash).
    pub written: Arc<Sidecar>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SaveFailure {
    /// The scan is no longer the file that was loaded. Never retried: a
    /// retry cannot succeed.
    SourceChanged,
    Other(String),
}

impl SaveFailure {
    /// A sentence for the user.
    pub fn text(&self) -> String {
        match self {
            SaveFailure::SourceChanged => "the scan file changed; open it to decide".into(),
            SaveFailure::Other(text) => text.clone(),
        }
    }
}

/// What became of one request.
#[derive(Clone, Debug)]
pub struct SaveAck {
    pub seq: u64,
    pub scan: PathBuf,
    pub photo: PhotoId,
    pub revision: u64,
    pub result: Result<Saved, SaveFailure>,
}

/// Does one whole save. The real one is `DiskWriter`.
pub trait SidecarWriter: Send + 'static {
    fn write(&mut self, req: &SaveRequest) -> Result<Saved, SaveFailure>;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct QueueStatus {
    /// Anything waiting, being written or awaiting a retry.
    pub busy: bool,
    /// Held after failing: the scan, and why.
    pub failed: Vec<(PathBuf, String)>,
}

#[derive(Clone)]
struct Entry {
    seq: u64,
    req: Arc<SaveRequest>,
    /// How many times it has been tried again.
    tries: u32,
}

#[derive(Default)]
struct State {
    next_seq: u64,
    /// At most one per scan, lowest `seq` first.
    waiting: Vec<Entry>,
    writing: Option<Entry>,
    /// Failed, and waiting for their next try.
    retrying: Vec<(Entry, Instant)>,
    held: Vec<(Entry, SaveFailure)>,
    acks: Vec<SaveAck>,
    shutdown: bool,
    /// The writer thread has finished.
    stopped: bool,
}

impl State {
    fn join_the_line(&mut self, entry: Entry) {
        let at = self.waiting.partition_point(|other| other.seq < entry.seq);
        self.waiting.insert(at, entry);
    }

    fn ack(&mut self, entry: &Entry, result: Result<Saved, SaveFailure>) {
        self.acks.push(SaveAck {
            seq: entry.seq,
            scan: entry.req.scan.clone(),
            photo: entry.req.photo,
            revision: entry.req.revision,
            result,
        });
    }
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    wake: Box<dyn Fn() + Send + Sync>,
    retry_wait: Duration,
    shutdown_limit: Mutex<Duration>,
}

fn lock(shared: &Shared) -> MutexGuard<'_, State> {
    // Every change under this lock is whole before anything that could
    // panic, so the state is usable even after a panic elsewhere.
    shared.state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// See the module's description.
pub struct SaveQueue {
    shared: Arc<Shared>,
}

impl fmt::Debug for SaveQueue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SaveQueue")
            .field("status", &self.status())
            .finish_non_exhaustive()
    }
}

impl SaveQueue {
    /// `wake` is called whenever there is something to [`SaveQueue::poll`].
    pub fn new(writer: impl SidecarWriter, wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::with_retry_wait(writer, wake, RETRY_WAIT)
    }

    /// `new`, with a different wait between tries. For tests.
    #[doc(hidden)]
    pub fn with_retry_wait(
        writer: impl SidecarWriter,
        wake: impl Fn() + Send + Sync + 'static,
        retry_wait: Duration,
    ) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
            wake: Box::new(wake),
            retry_wait,
            shutdown_limit: Mutex::new(SHUTDOWN_LIMIT),
        });
        let for_writer = Arc::clone(&shared);
        let mut writer: Box<dyn SidecarWriter> = Box::new(writer);
        // If the thread cannot be started nothing is ever written, and the
        // queue stays busy, so the app says "Saving…" and will not close
        // without asking.
        let started = thread::Builder::new().name("saves".into()).spawn(move || {
            writer_loop(&for_writer, writer.as_mut());
            lock(&for_writer).stopped = true;
            for_writer.changed.notify_all();
        });
        if started.is_err() {
            lock(&shared).stopped = true;
        }
        SaveQueue { shared }
    }

    /// Takes ownership **now, on the calling thread**, before returning.
    /// Returns the request's sequence number.
    pub fn submit(&self, req: SaveRequest) -> u64 {
        let mut state = lock(&self.shared);
        let seq = state.next_seq;
        state.next_seq += 1;
        // Every request is the complete state, so a newer one replaces
        // whatever of the same scan has not started.
        state.waiting.retain(|entry| entry.req.scan != req.scan);
        state
            .retrying
            .retain(|(entry, _)| entry.req.scan != req.scan);
        state.held.retain(|(entry, _)| entry.req.scan != req.scan);
        state.waiting.push(Entry {
            seq,
            req: Arc::new(req),
            tries: 0,
        });
        self.shared.changed.notify_all();
        seq
    }

    /// How long dropping the queue waits for the writer. For tests.
    #[doc(hidden)]
    pub fn set_shutdown_limit(&self, limit: Duration) {
        *self
            .shared
            .shutdown_limit
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = limit;
    }

    /// Every save that has finished since the last call.
    pub fn poll(&self) -> Vec<SaveAck> {
        std::mem::take(&mut lock(&self.shared).acks)
    }

    /// The newest snapshot for this scan not yet confirmed written:
    /// waiting, else being written or awaiting a retry, else held.
    pub fn latest_unsaved(&self, scan: &Path) -> Option<Unsaved> {
        let state = lock(&self.shared);
        let is = |entry: &&Entry| entry.req.scan == scan;
        let newest = state
            .waiting
            .iter()
            .find(is)
            .or_else(|| state.writing.as_ref().filter(is))
            .or_else(|| state.retrying.iter().map(|(entry, _)| entry).find(is))
            .or_else(|| state.held.iter().map(|(entry, _)| entry).find(is))?;
        Some(Unsaved {
            sidecar: newest.req.sidecar.clone(),
            carried: false,
            over: None,
        })
    }

    pub fn status(&self) -> QueueStatus {
        let state = lock(&self.shared);
        QueueStatus {
            busy: !state.waiting.is_empty()
                || state.writing.is_some()
                || !state.retrying.is_empty(),
            failed: state
                .held
                .iter()
                .map(|(entry, failure)| (entry.req.scan.clone(), failure.text()))
                .collect(),
        }
    }

    /// Nothing waiting, being written, awaiting a retry or held.
    pub fn is_idle(&self) -> bool {
        let status = self.status();
        !status.busy && status.failed.is_empty()
    }

    /// Whether a snapshot for this scan is being held after failing.
    pub fn holds_failed(&self, scan: &Path) -> bool {
        lock(&self.shared)
            .held
            .iter()
            .any(|(entry, _)| entry.req.scan == scan)
    }

    /// Why the snapshot held for this scan failed, if one is held.
    pub fn held_failure(&self, scan: &Path) -> Option<SaveFailure> {
        lock(&self.shared)
            .held
            .iter()
            .find(|(entry, _)| entry.req.scan == scan)
            .map(|(_, failure)| failure.clone())
    }

    /// Tries the held snapshots again, except those that failed because
    /// their scan changed.
    pub fn retry_failed(&self) {
        let mut state = lock(&self.shared);
        let held = std::mem::take(&mut state.held);
        for (entry, failure) in held {
            if failure == SaveFailure::SourceChanged {
                state.held.push((entry, failure));
            } else {
                state.join_the_line(Entry { tries: 0, ..entry });
            }
        }
        self.shared.changed.notify_all();
    }

    /// Forgets a held snapshot, because the open photo has the same edits
    /// and has been told. True if there was one.
    pub fn take_failed(&self, scan: &Path) -> bool {
        let mut state = lock(&self.shared);
        let before = state.held.len();
        state.held.retain(|(entry, _)| entry.req.scan != scan);
        state.held.len() != before
    }

    /// Forgets every held snapshot. Only after the user has chosen "Close
    /// without saving".
    pub fn discard_failed(&self) {
        lock(&self.shared).held.clear();
    }
}

impl Drop for SaveQueue {
    /// The writer finishes what it owns (what is waiting, the save under
    /// way, and saves awaiting a retry, at their time), then stops; this
    /// waits for that, up to a limit (IH-9). Held saves stay held: the
    /// close gate has already asked about them.
    fn drop(&mut self) {
        let limit = *self
            .shared
            .shutdown_limit
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let deadline = Instant::now() + limit;
        let mut state = lock(&self.shared);
        state.shutdown = true;
        self.shared.changed.notify_all();
        while !state.stopped {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            state = self
                .shared
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

fn writer_loop(shared: &Shared, writer: &mut dyn SidecarWriter) {
    loop {
        let entry = {
            let mut state = lock(shared);
            loop {
                // Those whose wait is over rejoin the line, in their place.
                let now = Instant::now();
                let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.retrying)
                    .into_iter()
                    .partition(|(_, at)| *at <= now);
                state.retrying = later;
                for (entry, _) in due {
                    state.join_the_line(entry);
                }

                if !state.waiting.is_empty() {
                    let entry = state.waiting.remove(0);
                    state.writing = Some(entry.clone());
                    break entry;
                }
                // Saves awaiting a retry are still owned: wait for them.
                if state.shutdown && state.retrying.is_empty() {
                    return;
                }
                let next_retry = state.retrying.iter().map(|(_, at)| *at).min();
                state = match next_retry {
                    Some(at) => {
                        shared
                            .changed
                            .wait_timeout(state, at.saturating_duration_since(now))
                            .unwrap_or_else(PoisonError::into_inner)
                            .0
                    }
                    None => shared
                        .changed
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner),
                };
            }
        };

        // A write that panics is a failed save, retried and then held like
        // any other, so the queue is never left saying "Saving…" for ever
        // (IH-9). The writer keeps no state between saves.
        let result = panic::catch_unwind(AssertUnwindSafe(|| writer.write(&entry.req)))
            .unwrap_or_else(|_| {
                Err(SaveFailure::Other(
                    "Something went wrong while saving. Your edits are kept.".into(),
                ))
            });

        let mut state = lock(shared);
        state.writing = None;
        match result {
            Ok(saved) => state.ack(&entry, Ok(saved)),
            Err(failure) => {
                let newer_waiting = state
                    .waiting
                    .iter()
                    .any(|other| other.req.scan == entry.req.scan);
                let try_again = failure != SaveFailure::SourceChanged && entry.tries < RETRIES;
                if newer_waiting {
                    // The newer request is the complete state: this one
                    // gives way to it and nothing is reported.
                } else if try_again {
                    let again = Entry {
                        tries: entry.tries + 1,
                        ..entry
                    };
                    state
                        .retrying
                        .push((again, Instant::now() + shared.retry_wait));
                } else {
                    // Held, never discarded.
                    state.ack(&entry, Err(failure.clone()));
                    state.held.push((entry, failure));
                }
            }
        }
        drop(state);
        (shared.wake)();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Gate, wait_until};
    use pe_engine::{EditDoc, Fingerprint};
    use std::collections::VecDeque;

    #[derive(Clone, Default)]
    struct Fake {
        /// The revision of every request written, in order.
        log: Arc<Mutex<Vec<(PathBuf, u64)>>>,
        /// What the next writes answer; `Ok` when empty.
        script: Arc<Mutex<VecDeque<SaveFailure>>>,
        /// Holds the first write only.
        gate: Option<Arc<Gate>>,
        /// How many of the next writes panic.
        panics: Arc<Mutex<usize>>,
        /// Writes that have returned.
        finished: Arc<Mutex<usize>>,
    }

    impl Fake {
        fn calls(&self) -> Vec<u64> {
            self.log.lock().unwrap().iter().map(|(_, r)| *r).collect()
        }

        fn fail_next(&self, failures: impl IntoIterator<Item = SaveFailure>) {
            self.script.lock().unwrap().extend(failures);
        }
    }

    impl SidecarWriter for Fake {
        fn write(&mut self, req: &SaveRequest) -> Result<Saved, SaveFailure> {
            let first = {
                let mut log = self.log.lock().unwrap();
                log.push((req.scan.clone(), req.revision));
                log.len() == 1
            };
            if let (true, Some(gate)) = (first, &self.gate) {
                gate.pass();
            }
            let panic_now = {
                let mut panics = self.panics.lock().unwrap();
                let now = *panics > 0;
                *panics = panics.saturating_sub(1);
                now
            };
            assert!(!panic_now, "a writer that panics (test)");
            *self.finished.lock().unwrap() += 1;
            if let Some(failure) = self.script.lock().unwrap().pop_front() {
                return Err(failure);
            }
            Ok(Saved {
                path: req.scan.with_extension("pedit"),
                in_fallback: false,
                full_hash: "hash".into(),
                written: Arc::new(req.sidecar.clone()),
            })
        }
    }

    fn request(scan: &str, revision: u64) -> SaveRequest {
        let fingerprint = Fingerprint {
            file_len: 1,
            width: 1,
            height: 1,
            sample_hash: "s".into(),
        };
        let mut sidecar = Sidecar::new(fingerprint, EditDoc::default());
        sidecar.save_count = revision;
        SaveRequest {
            scan: PathBuf::from(scan),
            photo: 1,
            revision,
            sidecar,
            baseline: Baseline::Known,
            preview: None,
            fallback_dir: PathBuf::from("fallback"),
        }
    }

    fn queue(fake: &Fake) -> SaveQueue {
        SaveQueue::with_retry_wait(fake.clone(), || {}, Duration::from_millis(10))
    }

    fn other() -> SaveFailure {
        SaveFailure::Other("The disk is full.".into())
    }

    #[test]
    fn submit_owns_the_snapshot_before_returning() {
        let gate = Arc::new(Gate::default());
        let fake = Fake {
            gate: Some(Arc::clone(&gate)),
            ..Fake::default()
        };
        let q = queue(&fake);
        let req = request("a.tif", 1);
        let sidecar = req.sidecar.clone();

        q.submit(req);

        assert!(!q.is_idle());
        let unsaved = q.latest_unsaved(Path::new("a.tif")).unwrap();
        assert_eq!(unsaved.sidecar, sidecar);
        assert!(!unsaved.carried);
        assert!(q.latest_unsaved(Path::new("b.tif")).is_none());

        gate.open();
        wait_until("the queue to go idle", || q.is_idle());
        assert!(q.latest_unsaved(Path::new("a.tif")).is_none());
        let acks = q.poll();
        assert_eq!(acks.len(), 1);
        assert_eq!((acks[0].photo, acks[0].revision), (1, 1));
        assert!(acks[0].result.is_ok());
    }

    #[test]
    fn saves_for_one_scan_run_in_submission_order() {
        let gate = Arc::new(Gate::default());
        let fake = Fake {
            gate: Some(Arc::clone(&gate)),
            ..Fake::default()
        };
        let q = queue(&fake);

        let first = q.submit(request("a.tif", 1));
        wait_until("the first write to start", || gate.arrived() == 1);
        q.submit(request("a.tif", 2));
        let third = q.submit(request("a.tif", 3));
        // The newest waiting one is what a reopen would be given.
        assert_eq!(
            q.latest_unsaved(Path::new("a.tif"))
                .unwrap()
                .sidecar
                .save_count,
            3
        );
        gate.open();
        wait_until("the queue to go idle", || q.is_idle());

        // The second was replaced while it waited.
        assert_eq!(fake.calls(), [1, 3]);
        let seqs: Vec<u64> = q.poll().iter().map(|ack| ack.seq).collect();
        assert_eq!(seqs, [first, third]);
    }

    #[test]
    fn scans_are_written_in_submission_order() {
        let gate = Arc::new(Gate::default());
        let fake = Fake {
            gate: Some(Arc::clone(&gate)),
            ..Fake::default()
        };
        let q = queue(&fake);

        q.submit(request("a.tif", 1));
        wait_until("the first write to start", || gate.arrived() == 1);
        q.submit(request("c.tif", 7));
        q.submit(request("b.tif", 4));
        q.submit(request("c.tif", 8));
        gate.open();
        wait_until("the queue to go idle", || q.is_idle());

        let log = fake.log.lock().unwrap().clone();
        let names: Vec<_> = log
            .iter()
            .map(|(scan, revision)| (scan.to_str().unwrap(), *revision))
            .collect();
        assert_eq!(names, [("a.tif", 1), ("b.tif", 4), ("c.tif", 8)]);
    }

    #[test]
    fn failed_save_is_kept_and_retried() {
        let fake = Fake::default();
        let q = queue(&fake);
        let scan = Path::new("a.tif");

        // The first try and all three retries fail.
        fake.fail_next([other(), other(), other(), other()]);
        q.submit(request("a.tif", 1));
        wait_until("the save to be held", || q.holds_failed(scan));

        assert_eq!(fake.calls(), [1, 1, 1, 1]);
        let status = q.status();
        assert!(!status.busy);
        assert_eq!(
            status.failed,
            [(scan.to_path_buf(), "The disk is full.".to_string())]
        );
        // Still there for a reopen to use.
        assert!(q.latest_unsaved(scan).is_some());
        let acks = q.poll();
        assert_eq!(acks.len(), 1, "one report, when it is finally held");
        assert_eq!(acks[0].result.clone().unwrap_err(), other());

        // With the writer healthy again.
        q.retry_failed();
        wait_until("the queue to go idle", || q.is_idle());
        let acks = q.poll();
        assert_eq!(acks.len(), 1);
        assert!(acks[0].result.is_ok());

        // A newer submit for the same scan clears a held one.
        fake.fail_next([other(), other(), other(), other()]);
        q.submit(request("a.tif", 2));
        wait_until("the save to be held", || q.holds_failed(scan));
        q.poll();
        q.submit(request("a.tif", 3));
        assert!(!q.holds_failed(scan));
        wait_until("the queue to go idle", || q.is_idle());
        let acks = q.poll();
        assert_eq!(acks.len(), 1);
        assert_eq!(acks[0].revision, 3);
        assert!(acks[0].result.is_ok());
    }

    #[test]
    fn source_changed_failures_are_not_retried() {
        let fake = Fake::default();
        let q = queue(&fake);
        let scan = Path::new("a.tif");

        fake.fail_next([SaveFailure::SourceChanged]);
        q.submit(request("a.tif", 1));
        wait_until("the save to be held", || q.holds_failed(scan));
        assert_eq!(fake.calls(), [1], "it was tried again");

        q.retry_failed();
        thread::sleep(Duration::from_millis(60));
        assert!(q.holds_failed(scan));
        assert_eq!(fake.calls(), [1]);
        assert!(!q.is_idle());

        assert!(q.take_failed(scan));
        assert!(q.is_idle());
        assert!(!q.take_failed(scan));
    }

    #[test]
    fn a_failed_save_gives_way_to_a_newer_one() {
        let gate = Arc::new(Gate::default());
        let fake = Fake {
            gate: Some(Arc::clone(&gate)),
            ..Fake::default()
        };
        let q = queue(&fake);

        fake.fail_next([other()]);
        q.submit(request("a.tif", 1));
        wait_until("the first write to start", || gate.arrived() == 1);
        q.submit(request("a.tif", 2));
        gate.open();
        wait_until("the queue to go idle", || q.is_idle());

        // The failed one was not tried again: the newer one is the whole
        // state.
        assert_eq!(fake.calls(), [1, 2]);
        let acks = q.poll();
        assert_eq!(acks.len(), 1);
        assert_eq!(acks[0].revision, 2);
        assert!(acks[0].result.is_ok());
    }

    #[test]
    fn discard_failed_forgets_only_what_is_held() {
        let fake = Fake::default();
        let q = queue(&fake);

        fake.fail_next([SaveFailure::SourceChanged]);
        q.submit(request("a.tif", 1));
        wait_until("the save to be held", || q.holds_failed(Path::new("a.tif")));
        q.discard_failed();

        assert!(q.is_idle());
    }

    // ------------------------------------- shutting down and panics (IH-9)

    #[test]
    fn dropping_the_queue_waits_for_a_save_being_written() {
        let gate = Arc::new(Gate::default());
        let fake = Fake {
            gate: Some(Arc::clone(&gate)),
            ..Fake::default()
        };
        let q = queue(&fake);
        q.submit(request("a.tif", 1));
        wait_until("the write to start", || gate.arrived() == 1);

        let dropping = thread::spawn(move || drop(q));
        thread::sleep(Duration::from_millis(100));
        assert!(
            !dropping.is_finished(),
            "drop returned with a write under way"
        );
        gate.open();
        dropping.join().unwrap();
        assert_eq!(*fake.finished.lock().unwrap(), 1);
    }

    #[test]
    fn dropping_the_queue_waits_for_a_save_awaiting_a_retry() {
        let fake = Fake::default();
        fake.fail_next([other()]);
        let q = SaveQueue::with_retry_wait(fake.clone(), || {}, Duration::from_millis(200));
        q.submit(request("a.tif", 1));
        wait_until("the first try to fail", || {
            fake.calls().len() == 1 && lock(&q.shared).writing.is_none()
        });
        drop(q);
        // The retry was made, and succeeded, before drop returned.
        assert_eq!(fake.calls(), [1, 1]);
        assert_eq!(*fake.finished.lock().unwrap(), 2);
    }

    #[test]
    fn a_panicking_write_is_a_failure_not_a_stuck_queue() {
        let fake = Fake::default();
        // Every try panics: the first and all the retries.
        *fake.panics.lock().unwrap() = 1 + RETRIES as usize;
        let q = queue(&fake);
        q.submit(request("a.tif", 1));
        wait_until("the save to be held", || !q.status().failed.is_empty());

        let status = q.status();
        assert!(!status.busy, "the queue says it is still saving");
        assert_eq!(status.failed.len(), 1);
        let acks = q.poll();
        assert_eq!(acks.len(), 1);
        assert!(acks[0].result.is_err());
        assert_eq!(fake.calls().len(), 1 + RETRIES as usize);

        // The writer is still alive: the next save is written.
        q.submit(request("a.tif", 2));
        wait_until("the next save", || q.is_idle());
        assert!(q.poll()[0].result.is_ok());
    }

    #[test]
    fn a_save_that_never_returns_does_not_keep_the_app_open() {
        let gate = Arc::new(Gate::default());
        let fake = Fake {
            gate: Some(Arc::clone(&gate)),
            ..Fake::default()
        };
        let q = queue(&fake);
        q.set_shutdown_limit(Duration::from_millis(200));
        q.submit(request("a.tif", 1));
        wait_until("the write to start", || gate.arrived() == 1);
        let started = Instant::now();
        drop(q);
        assert!(started.elapsed() < Duration::from_secs(5));
        gate.open();
    }
}
