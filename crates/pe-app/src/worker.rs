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
//!   to be taken. A tile is handed to the pool only when one of its threads
//!   is free for it (Task 9): a tile's rows are drawn in bands on the
//!   pool's free threads, and a thread waiting for the rest of its own
//!   tile takes up whatever waits in its pool, so it would otherwise take
//!   up a whole other tile and finish its own late.
//! - **The tile pool holds tile work only.** Every other job (the scan
//!   check, rebuilds, thumbnails, profile reads, destination checks,
//!   folder memory) has a pool of its own, for the same reason: a tile
//!   thread must never find a whole-file hash waiting in its pool.
//! - **Wanting a tile does not keep a photo alive.** Only a tile that is
//!   being drawn holds the renderer, and only until it has finished.

use crate::before_after::Stream;
use crate::dirs::AppDirs;
use crate::display_profile::{DisplayProfileRead, MonitorId, ProfileSource, read_display_profile};
use crate::export::folder_memory::{
    FolderMemory, failure_note, load_folder_memory, save_folder_memory,
};
use crate::export::presets::{
    ExportPreset, load_presets as load_export_presets, save_preset as save_export_preset,
};
use crate::photo_state::{EditsStore, OpenOutcome, PhotoState, RebuildId, RebuildKey, Unsaved};
use crate::settings_presets::{SettingsPreset, list_presets, preset_folder, save_preset};
use crate::strip::listing::try_list_scans;
use crate::strip::thumbs::{Thumb, make_thumb};
use crate::tools::{ConversionDropper, PurposeKind, SamplePurpose, ScannerSample, ToolUse};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use pe_color::IccProfile;
use pe_engine::{
    AutoMode, AutoResult, Conversion, Destination, DestinationNow, DisplayTile, EditDoc,
    EngineError, ExportSpec, Histogram, InputProfileChoice, Linearizer, LoadHooks, Notice, Overlay,
    Progress, Renderer, Reservation, SCANNER_LINEAR, Scan, ScanHeader, ScanMemory, ScanType,
    ScreenPath, SourceFile, SourceStamp, TileCache, TileId, ToneTrace, build_reduced, can_keep_old,
    destination_now, export, hash_source, load_scan_hooked, reduced_bytes_needed,
    resolve_effective_input_profile, scan_bytes_needed,
};
use pe_io::ExportMeta;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::io::Read;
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
    pub state: PhotoState,
    /// How the stored edits were found.
    pub outcome: OpenOutcome,
    pub notice: Option<Notice>,
    /// What the app remembers about the scan's folder.
    pub remembered: FolderMemory,
}

/// A folder's scans as the worker listed them for the strip.
#[derive(Debug)]
pub struct Listing {
    pub folder: PathBuf,
    /// The token the listing was asked for with.
    pub token: u64,
    /// The scans in natural order, or why the folder couldn't be read.
    pub scans: Result<Vec<PathBuf>, String>,
}

/// Work for the background.
#[derive(Debug)]
pub enum Job {
    /// Open the scan at `path`. Cancels a load in progress.
    ///
    /// `unsaved`: edits for this scan that exist only in memory, if any:
    /// the save queue's newest unwritten snapshot, or changes being carried
    /// over a reload.
    Load {
        token: u64,
        path: PathBuf,
        unsaved: Option<Unsaved>,
    },
    /// Hash the whole scan, if it is still the file `expected` describes,
    /// to settle whether stored edits belong to it. Replaces a check that
    /// is running.
    VerifyScan {
        photo: PhotoId,
        path: PathBuf,
        expected: SourceStamp,
    },
    /// Build the reduced levels of `scan` again, averaged through
    /// `profile`. Reads no file. Replaces a rebuild that is running.
    Rebuild {
        photo: PhotoId,
        id: RebuildId,
        scan: Scan,
        profile: IccProfile,
        key: RebuildKey,
    },
    /// Read a colour profile the user picked from a file. `request` is
    /// handed back with the result, so that only the newest choice counts.
    ReadProfile {
        photo: PhotoId,
        request: u64,
        path: PathBuf,
    },
    /// Export `doc` applied to `scan` (level 0 only, R2-B4) to `dest`, if
    /// what is there is still what the user agreed to (`expected`, S2-F1).
    /// The session runs one at a time.
    Export {
        id: u64,
        renderer: Arc<Renderer>,
        scan: Scan,
        doc: Arc<EditDoc>,
        spec: ExportSpec,
        meta: Option<ExportMeta>,
        dest: PathBuf,
        expected: Destination,
    },
    /// Before an export is asked for: make `folder`, then say what is at
    /// `dest` (S2-F1, R-C6), so the window does no file work. `scan`
    /// (level 0 only) is the photo's, for refusing the scan itself by its
    /// identity; it is let go before the answer is sent.
    CheckDestination {
        photo: PhotoId,
        folder: PathBuf,
        dest: PathBuf,
        token: u64,
        scan: Scan,
    },
    /// Remember `memory` for the folder of scans `folder`. `seq` orders the
    /// writes: one that has been overtaken by a newer one for the same
    /// folder writes nothing.
    RememberFolder {
        folder: PathBuf,
        memory: FolderMemory,
        seq: u64,
    },
    /// Read and parse the colour profile of the screen the window is on,
    /// so that no file is read on the UI thread.
    DisplayProfile {
        monitor: MonitorId,
        source: ProfileSource,
    },
    /// Count the histogram of `doc` at `level` (the fit view's, B7), on
    /// the pool of other jobs, never the tile pool (decision 61). At most
    /// one is made at a time; a newer request replaces one that is waiting.
    /// `photo`, `opening` (the photo's own generation: its renderer),
    /// `version`, `doc` and `level` are handed back with the result, so
    /// that one no longer current can be dropped. Holds the renderer
    /// weakly, as a tile request does.
    Histogram {
        photo: PhotoId,
        opening: u64,
        version: usize,
        doc: Arc<EditDoc>,
        renderer: Weak<Renderer>,
        level: u8,
    },
    /// Sample the picture at `at` (output coordinates at `level`), a
    /// [`SAMPLE_RADIUS`] square averaged and traced through the tone stage
    /// (Task 12), on the pool of other jobs, never the tile pool (decision
    /// 61). Every field but `renderer` and `level` and `at` is handed back
    /// with the result, so that a reply that is no longer wanted can be
    /// dropped (B5, S2-M3). Holds the renderer weakly, as a tile request
    /// does.
    Sample {
        photo: PhotoId,
        opening: u64,
        version: usize,
        doc: Arc<EditDoc>,
        tool_use: ToolUse,
        seq: u64,
        renderer: Weak<Renderer>,
        level: u8,
        at: [u32; 2],
        purpose: SamplePurpose,
    },
    /// Auto (stage 3, Task 8): the film base and the black and white
    /// points of the raw negative `doc`, on the pool of other jobs. The
    /// answer carries `photo`, `opening`, `version`, `doc` and `request`,
    /// so that one that is no longer wanted can be dropped. `roll_base` and
    /// `align` are what [`pe_engine::Renderer::auto_conversion`] takes;
    /// `current` is the photo's conversion for `Again` and `DetectBase`.
    /// Holds the renderer weakly, as a tile request does. The test hook
    /// sees `request`.
    Auto {
        photo: PhotoId,
        opening: u64,
        version: usize,
        doc: Arc<EditDoc>,
        request: u64,
        mode: AutoMode,
        roll_base: Option<([f32; 3], pe_engine::BaseFrom)>,
        align: bool,
        current: Option<Box<Conversion>>,
        renderer: Weak<Renderer>,
    },
    /// List the saved settings in the Presets folder (Task 18), so that the
    /// window reads no file. `token` is handed back with the reply, so that
    /// only the newest one asked for counts.
    ListPresets { token: u64 },
    /// Write `preset` into the Presets folder, never replacing a file
    /// there. `token` is handed back with the result.
    SavePreset { token: u64, preset: SettingsPreset },
    /// List the scans in `folder` for the strip, so that the window reads no
    /// folder. The answer is kept for [`Worker::take_listings`], with
    /// `token`, so that only the newest one asked for counts.
    ListFolder { folder: PathBuf, token: u64 },
    /// List the export presets in `dir`, so that the export window reads no
    /// file. The answer is kept for [`Worker::take_export_preset_answers`].
    ListExportPresets { dir: PathBuf, token: u64 },
    /// Save `preset` in `dir` (never a built-in's name, never a spec that
    /// fails the check), and list the presets again if it was saved.
    SaveExportPreset {
        dir: PathBuf,
        token: u64,
        preset: ExportPreset,
    },
}

/// The worker's answer about export presets, for the export window.
#[derive(Debug)]
pub enum ExportPresetAnswer {
    /// The list asked for with `token`: the built-ins, then the user's.
    Listed {
        token: u64,
        presets: Result<Vec<ExportPreset>, String>,
    },
    /// The save asked for with `token`: the list as it is now, or why not.
    Saved {
        token: u64,
        result: Result<Vec<ExportPreset>, String>,
    },
}

/// The radius of a sample: a 5 × 5 average, at the level on screen.
pub const SAMPLE_RADIUS: u32 = 2;

/// Why an export wasn't written. Typed, so that the session can ask again
/// (B6).
#[derive(Clone, Debug, PartialEq)]
pub enum ExportFailure {
    /// What is at the name is not what was agreed to (S2-F1). Nothing was
    /// written.
    ConfirmAgain(PathBuf),
    /// Anything else, as a sentence for the user.
    Other(String),
}

/// Why a scan could not be checked against its stored hash.
#[derive(Clone, Debug, PartialEq)]
pub enum VerifyFailure {
    /// The file is no longer the one that was loaded.
    SourceChanged,
    Other(String),
}

/// A scan with new reduced levels, and the renderer that draws from them.
#[derive(Debug)]
pub struct Rebuilt {
    pub scan: Scan,
    pub renderer: Arc<Renderer>,
}

/// What the viewer wants drawn. Holds the renderer weakly: wanting a tile
/// never keeps a photo alive.
#[derive(Clone, Debug)]
pub struct TileRequest {
    pub generation: u64,
    pub renderer: Weak<Renderer>,
    pub doc: Arc<EditDoc>,
    pub display: IccProfile,
    /// What is drawn over each tile (Task 12). Part of the request, so a
    /// change of it is a new generation and the tiles are drawn again.
    pub overlay: Overlay,
    /// Which picture it is for (Task 17): the edited one, or the one with
    /// every tone group off. Each stream has its own generations.
    pub stream: Stream,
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
    /// The whole-file hash of the scan, or why there is none.
    ScanVerified {
        photo: PhotoId,
        result: Result<String, VerifyFailure>,
    },
    Rebuilt {
        photo: PhotoId,
        id: RebuildId,
        key: RebuildKey,
        result: Result<Box<Rebuilt>, String>,
    },
    /// The profile read from `path`, as a choice the document can hold.
    ProfileRead {
        photo: PhotoId,
        request: u64,
        path: PathBuf,
        result: Result<InputProfileChoice, String>,
    },
    ExportProgress {
        id: u64,
        fraction: f32,
    },
    /// Whether the export was written, or why it wasn't.
    Exported {
        id: u64,
        result: Result<(), ExportFailure>,
    },
    /// What is at the destination asked about with `token`; whether a
    /// `.replaced` name is left for a file there (S2-F3).
    DestinationChecked {
        photo: PhotoId,
        token: u64,
        result: Result<DestinationNow, String>,
        room_to_keep: bool,
    },
    /// The colour profile of `monitor`'s screen (sRGB when it has none,
    /// or none usable), and whether it fell back (B8).
    DisplayProfile {
        monitor: MonitorId,
        read: DisplayProfileRead,
    },
    /// The histogram asked for with `photo`, `opening`, `version`, `doc`
    /// and `level`. Boxed: it is far larger than the other reports.
    /// Nothing is reported for one that couldn't be made.
    Histogram {
        photo: PhotoId,
        opening: u64,
        version: usize,
        doc: Arc<EditDoc>,
        level: u8,
        /// The final picture's.
        histogram: Box<Histogram>,
        /// The picture going into Levels (`Histograms::levels_input`): the
        /// Levels panel's graph.
        levels_input: Box<Histogram>,
        /// The picture going into Curves (`Histograms::curves_input`): the
        /// Curves panel's graph.
        curves_input: Box<Histogram>,
    },
    /// The sample asked for with the same fields, traced. Nothing is
    /// reported for one that couldn't be taken.
    Sampled {
        photo: PhotoId,
        opening: u64,
        version: usize,
        doc: Arc<EditDoc>,
        tool_use: ToolUse,
        seq: u64,
        purpose: SamplePurpose,
        trace: ToneTrace,
        /// The scanner product (and, for the film base, the border check's
        /// median) for a conversion eyedropper; `None` for the others.
        scanner: Option<Box<ScannerSample>>,
    },
    /// Auto's answer for the job asked with the same fields: its result,
    /// or why it could not be worked out.
    Auto {
        photo: PhotoId,
        opening: u64,
        version: usize,
        doc: Arc<EditDoc>,
        request: u64,
        mode: AutoMode,
        result: Result<Box<AutoResult>, String>,
    },
    /// The saved settings asked for with `token`: each file's preset, or
    /// its name and why it can't be used.
    PresetsListed {
        token: u64,
        presets: Vec<Result<SettingsPreset, (String, String)>>,
    },
    /// The save asked for with `token`: where the file is, or why not.
    PresetSaved {
        token: u64,
        result: Result<PathBuf, String>,
    },
}

/// The kinds of job, for test hooks.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobKind {
    Load,
    VerifyScan,
    Rebuild,
    ReadProfile,
    Export,
    CheckDestination,
    Histogram,
    Sample,
    Auto,
    ListPresets,
    SavePreset,
    ListFolder,
    ListExportPresets,
    SaveExportPreset,
}

type JobHook = dyn Fn(JobKind, u64) -> Result<(), String> + Send + Sync;

type TileHook = dyn Fn(TileId) -> Result<(), EngineError> + Send + Sync;

/// Counters for tests.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct WorkerStats {
    /// Tiles drawn.
    pub tiles_rendered: u64,
    /// Of those, the tiles of the before stream (Task 17).
    pub before_tiles_rendered: u64,
    /// Tiles that couldn't be drawn.
    pub tiles_failed: u64,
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
    /// Called on a pool thread as a tile's job begins, before it checks
    /// whether its generation is still the current one. May block.
    pub tile_job_starts: Option<Arc<dyn Fn(TileId) + Send + Sync>>,
    /// Called on a pool thread just before a tile is drawn. May block.
    pub before_tile: Option<Arc<dyn Fn(TileId) + Send + Sync>>,
    /// Replaces the five seconds a load waits for memory.
    pub memory_wait: Option<Duration>,
    /// Called as a job begins, on the thread that runs it, with the job's
    /// token or photo. May block. `Err` makes the job fail with that text.
    pub before_job: Option<Arc<JobHook>>,
    /// Called before a tile is drawn; `Err` makes it fail with that text
    /// instead.
    pub fail_tile: Option<Arc<TileHook>>,
    /// Draws tiles on this many threads, not one fewer than the cores.
    pub tile_threads: Option<usize>,
}

impl fmt::Debug for WorkerHooks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkerHooks")
            .field("memory_wait", &self.memory_wait)
            .finish_non_exhaustive()
    }
}

/// What kind of error a tile failed with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileFailureKind {
    /// It would fail the same way every time until something changes.
    Deterministic,
    /// There wasn't enough memory: it might work later as it is.
    Memory,
}

impl TileFailureKind {
    fn of(error: &EngineError) -> Self {
        match error {
            EngineError::TooLarge { .. } => TileFailureKind::Memory,
            _ => TileFailureKind::Deterministic,
        }
    }
}

/// A tile that couldn't be drawn, in the viewer's tile generation it was
/// asked for (B7). It is not tried again in that generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TileFailure {
    /// The stream it was asked for in (Task 17).
    pub stream: Stream,
    pub generation: u64,
    pub id: TileId,
    pub kind: TileFailureKind,
    /// Why, as a sentence for the user. Shared by every tile that failed
    /// for the same reason.
    pub message: Arc<str>,
}

/// The tiles that failed in the current generation. Each id is here once,
/// and each different reason once, shared by the ids that failed for it.
#[derive(Default)]
struct Failed {
    /// Each failed id, with where its reason is in `reasons`.
    ids: HashMap<TileId, usize>,
    reasons: Vec<(TileFailureKind, Arc<str>)>,
}

impl Failed {
    fn contains(&self, id: TileId) -> bool {
        self.ids.contains_key(&id)
    }

    fn insert(&mut self, id: TileId, error: &EngineError) {
        let kind = TileFailureKind::of(error);
        let message = error.to_string();
        let at = match self
            .reasons
            .iter()
            .position(|(k, m)| *k == kind && **m == *message)
        {
            Some(at) => at,
            None => {
                self.reasons.push((kind, message.into()));
                self.reasons.len() - 1
            }
        };
        self.ids.insert(id, at);
    }

    fn clear(&mut self) {
        self.ids.clear();
        self.reasons.clear();
    }

    /// Grouped by reason, in the order the reasons were first seen, so
    /// the top bar's lines keep their places from frame to frame.
    fn list(&self, stream: Stream, generation: u64) -> Vec<TileFailure> {
        let mut ids: Vec<(&TileId, &usize)> = self.ids.iter().collect();
        ids.sort_by_key(|(id, at)| (**at, id.level, id.ty, id.tx));
        ids.into_iter()
            .map(|(id, at)| {
                let (kind, message) = &self.reasons[*at];
                TileFailure {
                    stream,
                    generation,
                    id: *id,
                    kind: *kind,
                    message: Arc::clone(message),
                }
            })
            .collect()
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
    pending: Option<(u64, PathBuf, Option<Unsaved>)>,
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
    /// Failed in the current generation: not tried again until the next.
    failed: Failed,
}

impl Tiles {
    fn in_flight(&self) -> usize {
        self.rendering.len() + self.finished.len()
    }

    /// Something is wanted of this stream: it is in use.
    fn in_use(&self) -> bool {
        self.request.is_some()
    }
}

/// The tile state of both streams (Task 17), kept under one lock.
#[derive(Default)]
struct Streams {
    after: Tiles,
    before: Tiles,
    paused: bool,
}

impl Streams {
    fn of(&mut self, stream: Stream) -> &mut Tiles {
        match stream {
            Stream::After => &mut self.after,
            Stream::Before => &mut self.before,
        }
    }

    fn get(&self, stream: Stream) -> &Tiles {
        match stream {
            Stream::After => &self.after,
            Stream::Before => &self.before,
        }
    }

    fn rendering(&self) -> usize {
        self.after.rendering.len() + self.before.rendering.len()
    }

    /// How many tiles `stream` may have in flight: the whole of
    /// [`MAX_TILES_IN_FLIGHT`], or half while the other stream has work
    /// (tiles wanted, being drawn, or drawn and not yet taken). A stream
    /// that is wanted but has nothing to do takes nothing from the other.
    ///
    /// The halved cap only stops new work from starting. Tiles already in
    /// flight are not recalled, so when the other stream becomes busy the
    /// total can briefly exceed [`MAX_TILES_IN_FLIGHT`], and then drains.
    fn cap(&self, stream: Stream) -> usize {
        let other = self.get(match stream {
            Stream::After => Stream::Before,
            Stream::Before => Stream::After,
        });
        let busy = other.in_use() && (!other.wanted.is_empty() || other.in_flight() > 0);
        match busy {
            true => MAX_TILES_IN_FLIGHT / 2,
            false => MAX_TILES_IN_FLIGHT,
        }
    }
}

/// A histogram asked for and not yet started.
struct HistogramJob {
    photo: PhotoId,
    opening: u64,
    version: usize,
    doc: Arc<EditDoc>,
    renderer: Weak<Renderer>,
    level: u8,
}

/// Histograms: at most one made at a time; a newer request replaces the
/// one waiting.
#[derive(Default)]
struct Histograms {
    waiting: Option<HistogramJob>,
    /// One is being made: it takes the waiting one when it finishes.
    running: bool,
}

/// A median transmission, with the photo, opening and trim it is for: the
/// measured area is the trim, so a median of an older trim is not reused
/// (Task 12).
type MedianKept = ((PhotoId, u64, Option<pe_engine::Trim>), Option<[f32; 3]>);

/// A sample asked for the curve marker and not yet started.
struct SampleJob {
    photo: PhotoId,
    opening: u64,
    version: usize,
    doc: Arc<EditDoc>,
    tool_use: ToolUse,
    seq: u64,
    renderer: Weak<Renderer>,
    level: u8,
    at: [u32; 2],
    purpose: SamplePurpose,
}

/// The curve marker's samples (Task 14): at most one made at a time and at
/// most one waiting; a newer one replaces the one waiting (it has a higher
/// `seq`), so a pointer that moves faster than a sample is taken never
/// piles up work. Other samples (a press) are each their own job.
#[derive(Default)]
struct Markers {
    waiting: Option<SampleJob>,
    running: bool,
}

/// At most this many thumbnails are made at once (plan, Task 15).
const MAX_THUMB_JOBS: usize = 2;

/// A thumbnail that found the strip gate held is tried again no sooner
/// than this (R3-M1).
const THUMB_RETRY: Duration = Duration::from_millis(250);

/// The strip's thumbnails: the same rule as tiles (B6). The wanted list is
/// replaced as the strip scrolls, and a path no longer wanted is dropped
/// before it is made.
#[derive(Default)]
struct Thumbs {
    /// Not yet started, most wanted first.
    wanted: VecDeque<PathBuf>,
    /// Being made.
    making: HashSet<PathBuf>,
    /// Made and not yet taken.
    finished: Vec<(PathBuf, Thumb)>,
    /// Found the strip gate held: not to be tried again before then.
    retry_at: HashMap<PathBuf, Instant>,
    paused: bool,
}

struct Shared {
    cache: Arc<TileCache>,
    mem: Arc<ScanMemory>,
    wake: Box<dyn Fn() + Send + Sync>,
    hooks: WorkerHooks,
    store: Arc<dyn EditsStore>,
    dirs: AppDirs,
    /// How to stop the scan check that is running.
    verify: Mutex<Option<Arc<AtomicBool>>>,
    /// How to stop the rebuild that is running.
    rebuild: Mutex<Option<Arc<AtomicBool>>>,
    /// How to stop the export that is running.
    export: Mutex<Option<Arc<AtomicBool>>>,
    /// The tile pool: tiles and their bands only.
    pool: rayon::ThreadPool,
    /// Every other job of the pool's kind (the scan check, rebuilds,
    /// thumbnails, profile reads, destination checks, folder memory, the
    /// screen's profile). Kept apart so that a tile thread waiting for its
    /// own tile's last band, which takes up whatever waits in its pool,
    /// only ever finds tile work there.
    jobs: rayon::ThreadPool,
    done: Mutex<Vec<Done>>,
    load: Mutex<LoadSlot>,
    load_wanted: Condvar,
    tiles: Mutex<Streams>,
    thumbs: Mutex<Thumbs>,
    /// Folder listings made for the strip, not yet taken.
    listings: Mutex<Vec<Listing>>,
    /// Answers about export presets, not yet taken.
    export_presets: Mutex<Vec<ExportPresetAnswer>>,
    histograms: Mutex<Histograms>,
    markers: Mutex<Markers>,
    /// The film border's median transmission of the open photo's last
    /// Auto (or of one worked out for the base eyedropper), with the
    /// photo and opening it is for (Task 11). Only the newest is kept.
    median: Mutex<Option<MedianKept>>,
    /// How many times the median was worked out for the base eyedropper.
    medians_made: AtomicU64,
    tiles_rendered: AtomicU64,
    before_tiles_rendered: AtomicU64,
    tiles_failed: AtomicU64,
    tiles_skipped: AtomicU64,
    /// Which way the last tile drawn went to the screen (Task 9).
    screen_path: Mutex<Option<ScreenPath>>,
    /// The newest folder-memory write made for each folder. Held while
    /// writing, so the writes to one folder happen in order.
    folder_writes: Mutex<HashMap<PathBuf, u64>>,
    /// Held across save-or-list, then post, for export presets, so the
    /// answers are posted in the order the disk changed: a listing made
    /// before a save is never posted after that save's answer.
    export_preset_io: Mutex<()>,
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

/// The background of the app: one thread that loads photos, a pool that
/// draws tiles, and a pool for the other jobs. Results are collected with [`Worker::poll`] and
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
    /// whole-image buffer is counted by, `store` is where stored edits are
    /// read from when a photo is opened, `dirs` the app's own folders, and
    /// `wake` asks for a repaint.
    pub fn new(
        cache: Arc<TileCache>,
        mem: Arc<ScanMemory>,
        store: Arc<dyn EditsStore>,
        dirs: AppDirs,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self::with_hooks(cache, mem, store, dirs, wake, WorkerHooks::default())
    }

    /// `new`, with test hooks.
    #[doc(hidden)]
    pub fn with_hooks(
        cache: Arc<TileCache>,
        mem: Arc<ScanMemory>,
        store: Arc<dyn EditsStore>,
        dirs: AppDirs,
        wake: impl Fn() + Send + Sync + 'static,
        hooks: WorkerHooks,
    ) -> Self {
        // One core is left for the window.
        let threads = hooks.tile_threads.unwrap_or_else(|| {
            thread::available_parallelism()
                .map_or(2, |n| n.get())
                .saturating_sub(1)
                .max(1)
        });
        let pool = make_pool(threads, "tiles");
        let jobs = make_pool(threads, "jobs");
        let shared = Arc::new(Shared {
            cache,
            mem,
            wake: Box::new(wake),
            hooks,
            store,
            dirs,
            verify: Mutex::new(None),
            rebuild: Mutex::new(None),
            export: Mutex::new(None),
            pool,
            jobs,
            done: Mutex::new(Vec::new()),
            load: Mutex::new(LoadSlot::default()),
            load_wanted: Condvar::new(),
            tiles: Mutex::new(Streams::default()),
            thumbs: Mutex::new(Thumbs::default()),
            listings: Mutex::new(Vec::new()),
            export_presets: Mutex::new(Vec::new()),
            histograms: Mutex::new(Histograms::default()),
            markers: Mutex::new(Markers::default()),
            median: Mutex::new(None),
            medians_made: AtomicU64::new(0),
            tiles_rendered: AtomicU64::new(0),
            before_tiles_rendered: AtomicU64::new(0),
            tiles_failed: AtomicU64::new(0),
            tiles_skipped: AtomicU64::new(0),
            screen_path: Mutex::new(None),
            folder_writes: Mutex::new(HashMap::new()),
            export_preset_io: Mutex::new(()),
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
            Job::Load {
                token,
                path,
                unsaved,
            } => {
                let mut slot = lock(&self.shared.load);
                if let Some(cancel) = &slot.running {
                    cancel.store(true, Ordering::SeqCst);
                }
                slot.pending = Some((token, path, unsaved));
                self.shared.load_wanted.notify_all();
            }
            Job::VerifyScan {
                photo,
                path,
                expected,
            } => {
                let cancel = replace_running(&self.shared.verify);
                let shared = Arc::clone(&self.shared);
                self.shared.jobs.spawn(move || {
                    let result = verify_scan(&shared, photo, &path, expected, &cancel);
                    if let (Some(result), false) = (result, cancel.load(Ordering::SeqCst)) {
                        shared.send(Done::ScanVerified { photo, result });
                    }
                });
            }
            Job::Rebuild {
                photo,
                id,
                scan,
                profile,
                key,
            } => {
                let cancel = replace_running(&self.shared.rebuild);
                let shared = Arc::clone(&self.shared);
                self.shared.jobs.spawn(move || {
                    let raw_negative = key.1 == ScanType::RawNegative;
                    let result = rebuild(&shared, photo, &scan, &profile, raw_negative, &cancel);
                    // Level 0 is let go before anything is reported.
                    drop(scan);
                    if !cancel.load(Ordering::SeqCst) {
                        let result = result.map(Box::new);
                        shared.send(Done::Rebuilt {
                            photo,
                            id,
                            key,
                            result,
                        });
                    }
                });
            }
            Job::ReadProfile {
                photo,
                request,
                path,
            } => {
                let shared = Arc::clone(&self.shared);
                self.shared.jobs.spawn(move || {
                    let result = shared
                        .before_job(JobKind::ReadProfile, photo)
                        .and_then(|()| read_profile(&path));
                    shared.send(Done::ProfileRead {
                        photo,
                        request,
                        path,
                        result,
                    });
                });
            }
            Job::Export {
                id,
                renderer,
                scan,
                doc,
                spec,
                meta,
                dest,
                expected,
            } => {
                let cancel = Arc::new(AtomicBool::new(false));
                *lock(&self.shared.export) = Some(Arc::clone(&cancel));
                let shared = Arc::clone(&self.shared);
                // Its own thread: an export takes minutes, and must not
                // hold a pool thread that tiles need. It renders its bands
                // on the pool itself.
                let spawned = thread::Builder::new().name("export".into()).spawn(move || {
                    let result = shared
                        .before_job(JobKind::Export, id)
                        .map_err(ExportFailure::Other)
                        .and_then(|()| {
                            let report = |fraction: f32| {
                                shared.send(Done::ExportProgress { id, fraction });
                            };
                            let p = Progress {
                                report: &report,
                                cancel: &cancel,
                            };
                            let meta = meta.as_ref();
                            let (mem, dest) = (&shared.mem, dest.as_path());
                            export(&renderer, &scan, &doc, &spec, meta, dest, expected, mem, &p)
                                .map_err(|err| match err {
                                    EngineError::ConfirmAgain(at) => {
                                        ExportFailure::ConfirmAgain(at)
                                    }
                                    err => ExportFailure::Other(err.to_string()),
                                })
                        });
                    // Level 0 is let go before the result is reported.
                    drop((renderer, scan, doc));
                    *lock(&shared.export) = None;
                    shared.send(Done::Exported { id, result });
                });
                if spawned.is_err() {
                    *lock(&self.shared.export) = None;
                    self.shared.send(Done::Exported {
                        id,
                        result: Err(ExportFailure::Other("Couldn't start the export.".into())),
                    });
                }
            }
            Job::CheckDestination {
                photo,
                folder,
                dest,
                token,
                scan,
            } => {
                let shared = Arc::clone(&self.shared);
                self.shared.jobs.spawn(move || {
                    let result = shared
                        .before_job(JobKind::CheckDestination, photo)
                        .and_then(|()| check_destination(&folder, &dest, &scan));
                    // Level 0 is let go before the answer is sent.
                    drop(scan);
                    let room_to_keep =
                        !matches!(result, Ok(DestinationNow::Present(_))) || can_keep_old(&dest);
                    shared.send(Done::DestinationChecked {
                        photo,
                        token,
                        result,
                        room_to_keep,
                    });
                });
            }
            Job::RememberFolder {
                folder,
                memory,
                seq,
            } => {
                let shared = Arc::clone(&self.shared);
                self.shared.jobs.spawn(move || {
                    let mut written = lock(&shared.folder_writes);
                    let newest = written.get(&folder).copied();
                    if newest.is_some_and(|newest| newest >= seq) {
                        return;
                    }
                    // Not being remembered is no reason to bother the
                    // user: the folder simply starts from the defaults.
                    // It goes in the log, so it isn't lost without a trace.
                    match save_folder_memory(&shared.dirs.config, &folder, &memory) {
                        Ok(()) => {
                            written.insert(folder, seq);
                        }
                        Err(err) => eprintln!("{}", failure_note(&folder, &err)),
                    }
                });
            }
            Job::Histogram {
                photo,
                opening,
                version,
                doc,
                renderer,
                level,
            } => {
                let job = HistogramJob {
                    photo,
                    opening,
                    version,
                    doc,
                    renderer,
                    level,
                };
                let start = {
                    let mut histograms = lock(&self.shared.histograms);
                    histograms.waiting = Some(job);
                    !std::mem::replace(&mut histograms.running, true)
                };
                if start {
                    let shared = Arc::clone(&self.shared);
                    self.shared.jobs.spawn(move || make_histograms(&shared));
                }
            }
            Job::Sample {
                photo,
                opening,
                version,
                doc,
                tool_use,
                seq,
                renderer,
                level,
                at,
                purpose,
            } => {
                let job = SampleJob {
                    photo,
                    opening,
                    version,
                    doc,
                    tool_use,
                    seq,
                    renderer,
                    level,
                    at,
                    purpose,
                };
                let shared = Arc::clone(&self.shared);
                match purpose.kind() {
                    PurposeKind::CurveMarker => {
                        let start = {
                            let mut markers = lock(&self.shared.markers);
                            markers.waiting = Some(job);
                            !std::mem::replace(&mut markers.running, true)
                        };
                        if start {
                            self.shared.jobs.spawn(move || make_marker_samples(&shared));
                        }
                    }
                    _ => self.shared.jobs.spawn(move || {
                        if let Some(done) = make_sample(&shared, job) {
                            shared.send(done);
                        }
                    }),
                }
            }
            Job::Auto {
                photo,
                opening,
                version,
                doc,
                request,
                mode,
                roll_base,
                align,
                current,
                renderer,
            } => {
                let shared = Arc::clone(&self.shared);
                self.shared.jobs.spawn(move || {
                    // A photo that has been let go has nobody to answer to.
                    let result = shared.before_job(JobKind::Auto, request).and_then(|()| {
                        let renderer = renderer.upgrade().ok_or("the photo was closed")?;
                        renderer
                            .auto_conversion(&doc, mode, roll_base, align, current.as_deref())
                            .inspect(|answer| {
                                *lock(&shared.median) = Some((
                                    (photo, opening, doc.geometry.trim),
                                    Some(answer.median_transmission),
                                ));
                            })
                            .map(Box::new)
                            .map_err(|err| err.to_string())
                    });
                    shared.send(Done::Auto {
                        photo,
                        opening,
                        version,
                        doc,
                        request,
                        mode,
                        result,
                    });
                });
            }
            Job::ListPresets { token } => {
                let shared = Arc::clone(&self.shared);
                self.shared.jobs.spawn(move || {
                    let presets = match shared.before_job(JobKind::ListPresets, token) {
                        Ok(()) => list_presets(&preset_folder(&shared.dirs)),
                        Err(why) => vec![Err((String::new(), why))],
                    };
                    shared.send(Done::PresetsListed { token, presets });
                });
            }
            Job::SavePreset { token, preset } => {
                let shared = Arc::clone(&self.shared);
                self.shared.jobs.spawn(move || {
                    let result = shared
                        .before_job(JobKind::SavePreset, token)
                        .and_then(|()| save_preset(&preset_folder(&shared.dirs), &preset));
                    shared.send(Done::PresetSaved { token, result });
                });
            }
            Job::ListFolder { folder, token } => {
                let shared = Arc::clone(&self.shared);
                self.shared.jobs.spawn(move || {
                    let scans = shared
                        .before_job(JobKind::ListFolder, token)
                        .and_then(|()| {
                            // Edits files that came in visible are hidden
                            // again (copied by the Drive website's zip, or
                            // saved before they were hidden).
                            pe_sidecar::hide_edits_files_in(&folder);
                            try_list_scans(&folder).map_err(|err| err.to_string())
                        });
                    lock(&shared.listings).push(Listing {
                        folder,
                        token,
                        scans,
                    });
                    (shared.wake)();
                });
            }
            Job::ListExportPresets { dir, token } => {
                let shared = Arc::clone(&self.shared);
                self.shared.jobs.spawn(move || {
                    let held = shared.before_job(JobKind::ListExportPresets, token);
                    // One lock from listing to posting (after any test
                    // hold, which must not stop other jobs).
                    let _order = lock(&shared.export_preset_io);
                    let presets = held.map(|()| load_export_presets(&dir));
                    lock(&shared.export_presets)
                        .push(ExportPresetAnswer::Listed { token, presets });
                    (shared.wake)();
                });
            }
            Job::SaveExportPreset { dir, token, preset } => {
                let shared = Arc::clone(&self.shared);
                self.shared.jobs.spawn(move || {
                    let held = shared.before_job(JobKind::SaveExportPreset, token);
                    // One lock from writing to posting, so a slower save
                    // cannot post its older list after a newer answer.
                    let _order = lock(&shared.export_preset_io);
                    let result = held
                        .and_then(|()| save_export_preset(&dir, &preset).map_err(|e| e.to_string()))
                        .map(|()| load_export_presets(&dir));
                    lock(&shared.export_presets).push(ExportPresetAnswer::Saved { token, result });
                    (shared.wake)();
                });
            }
            Job::DisplayProfile { monitor, source } => {
                let shared = Arc::clone(&self.shared);
                self.shared.jobs.spawn(move || {
                    let read = read_display_profile(source);
                    shared.send(Done::DisplayProfile { monitor, read });
                });
            }
        }
    }

    /// Stops the scan check that is running. Nothing is reported for it.
    pub fn cancel_verify(&self) {
        if let Some(cancel) = lock(&self.shared.verify).take() {
            cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Stops the rebuild that is running. Nothing is reported for it.
    /// Stops the export that is running: it reports `Cancelled`, and its
    /// temporary file is deleted.
    pub fn cancel_export(&self) {
        if let Some(cancel) = lock(&self.shared.export).as_ref() {
            cancel.store(true, Ordering::SeqCst);
        }
    }

    pub fn cancel_rebuild(&self) {
        if let Some(cancel) = lock(&self.shared.rebuild).take() {
            cancel.store(true, Ordering::SeqCst);
        }
    }

    /// How many results are waiting for the next `poll`. A checkpoint for
    /// tests that need a result to arrive in a particular pump.
    #[doc(hidden)]
    pub fn results_waiting(&self) -> usize {
        lock(&self.shared.done).len()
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

    /// Replaces the whole wanted list of the request's stream, and of that
    /// stream only. Tiles no longer wanted are dropped before they run; a
    /// tile already being drawn, finished and waiting, or failed, for the
    /// same generation is not started again.
    pub fn want_tiles(&self, request: &TileRequest, ids: &[TileId]) {
        {
            let mut streams = lock(&self.shared.tiles);
            let tiles = streams.of(request.stream);
            if tiles.request.is_none() || tiles.generation != request.generation {
                tiles.generation = request.generation;
                // Finished tiles of an older generation will never be
                // taken: they must not go on counting as in flight.
                tiles.finished.clear();
                // Something the tiles depend on has changed: a tile that
                // failed is tried again.
                tiles.failed.clear();
            }
            tiles.request = Some(request.clone());
            let generation = tiles.generation;
            let wanted = ids
                .iter()
                .copied()
                .filter(|id| {
                    !tiles.rendering.contains(&(generation, *id))
                        && !tiles.finished.iter().any(|(_, tile)| tile.id == *id)
                        && !tiles.failed.contains(*id)
                })
                .collect();
            tiles.wanted = wanted;
        }
        dispatch(&self.shared);
    }

    /// Up to `max` finished tiles of the after stream, with their
    /// generation. Tiles not taken stay counted against the after
    /// stream's share of [`MAX_TILES_IN_FLIGHT`]. The after stream only:
    /// the app uses [`Worker::take_tiles_of`].
    #[doc(hidden)]
    pub fn take_tiles(&self, max: usize) -> Vec<(u64, DisplayTile)> {
        self.take_tiles_of(Stream::After, max)
    }

    /// Up to `max` finished tiles of `stream`, with their generation.
    pub fn take_tiles_of(&self, stream: Stream, max: usize) -> Vec<(u64, DisplayTile)> {
        let taken: Vec<_> = {
            let mut streams = lock(&self.shared.tiles);
            let tiles = streams.of(stream);
            let count = max.min(tiles.finished.len());
            tiles.finished.drain(..count).collect()
        };
        if !taken.is_empty() {
            dispatch(&self.shared);
        }
        taken
    }

    /// How many finished tiles of `stream` are waiting to be taken.
    pub fn finished_waiting(&self, stream: Stream) -> usize {
        lock(&self.shared.tiles).get(stream).finished.len()
    }

    /// `stream` is no longer wanted: what it has waiting is dropped, what
    /// is being drawn for it is thrown away when done, and the other
    /// stream has the whole of the in-flight cap again.
    pub fn stop_stream(&self, stream: Stream) {
        {
            let mut streams = lock(&self.shared.tiles);
            let tiles = streams.of(stream);
            tiles.wanted.clear();
            tiles.finished.clear();
            tiles.failed.clear();
            tiles.request = None;
        }
        dispatch(&self.shared);
    }

    #[doc(hidden)]
    /// Tests: how many times the film border's median was worked out for
    /// the base eyedropper (not counting Auto's own).
    #[doc(hidden)]
    pub fn medians_worked_out(&self) -> u64 {
        self.shared.medians_made.load(Ordering::Relaxed)
    }

    pub fn stats(&self) -> WorkerStats {
        WorkerStats {
            tiles_rendered: self.shared.tiles_rendered.load(Ordering::SeqCst),
            before_tiles_rendered: self.shared.before_tiles_rendered.load(Ordering::SeqCst),
            tiles_failed: self.shared.tiles_failed.load(Ordering::SeqCst),
            tiles_skipped: self.shared.tiles_skipped.load(Ordering::SeqCst),
        }
    }

    /// The tiles of the current tile generation that couldn't be drawn.
    /// One entry per failed tile, grouped by reason in the order the
    /// reasons were first seen. The after stream only: the app uses
    /// [`Worker::tile_failures_of`].
    #[doc(hidden)]
    pub fn tile_failures(&self) -> Vec<TileFailure> {
        self.tile_failures_of(Stream::After)
    }

    /// [`Worker::tile_failures`] for one stream.
    pub fn tile_failures_of(&self, stream: Stream) -> Vec<TileFailure> {
        let streams = lock(&self.shared.tiles);
        let tiles = streams.get(stream);
        tiles.failed.list(stream, tiles.generation)
    }

    /// Which way the last tile drawn went to the screen (Task 9): `None`
    /// until a tile has been drawn.
    pub fn screen_path(&self) -> Option<ScreenPath> {
        lock(&self.shared.screen_path).clone()
    }

    #[doc(hidden)]
    pub fn tile_counts(&self) -> TileCounts {
        let streams = lock(&self.shared.tiles);
        let (a, b) = (&streams.after, &streams.before);
        TileCounts {
            wanted: a.wanted.len() + b.wanted.len(),
            rendering: a.rendering.len() + b.rendering.len(),
            finished: a.finished.len() + b.finished.len(),
        }
    }

    /// The thumbnails the strip wants, most wanted first: those in view,
    /// then a screenful either side. Replaces the last list.
    pub fn want_thumbs(&self, paths: &[PathBuf]) {
        {
            let mut thumbs = lock(&self.shared.thumbs);
            let wanted: VecDeque<PathBuf> = paths
                .iter()
                .filter(|p| {
                    !thumbs.making.contains(*p) && !thumbs.finished.iter().any(|(f, _)| f == *p)
                })
                .cloned()
                .collect();
            // A busy path that is no longer wanted is forgotten.
            thumbs.retry_at.retain(|p, _| wanted.contains(p));
            thumbs.wanted = wanted;
        }
        dispatch_thumbs(&self.shared);
    }

    /// The export-preset answers made since last asked.
    pub fn take_export_preset_answers(&self) -> Vec<ExportPresetAnswer> {
        std::mem::take(&mut lock(&self.shared.export_presets))
    }

    /// The folder listings made since last asked.
    pub fn take_listings(&self) -> Vec<Listing> {
        std::mem::take(&mut lock(&self.shared.listings))
    }

    /// The thumbnails made since last asked.
    pub fn take_thumbs(&self) -> Vec<(PathBuf, Thumb)> {
        std::mem::take(&mut lock(&self.shared.thumbs).finished)
    }

    /// Some wanted thumbnail is waiting to be tried again, because another
    /// large file was being read: the strip should ask again shortly.
    pub fn thumbs_waiting(&self) -> bool {
        !lock(&self.shared.thumbs).retry_at.is_empty()
    }

    /// Tests: stops new thumbnails from being started.
    #[doc(hidden)]
    pub fn pause_thumbs(&self, paused: bool) {
        lock(&self.shared.thumbs).paused = paused;
        if !paused {
            dispatch_thumbs(&self.shared);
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
        let mut streams = lock(&self.shared.tiles);
        for stream in [Stream::After, Stream::Before] {
            let tiles = streams.of(stream);
            tiles.wanted.clear();
            tiles.request = None;
        }
    }
}

// ------------------------------------------------------------------ loads

fn load_loop(shared: &Arc<Shared>) {
    loop {
        let (token, path, unsaved, cancel) = {
            let mut slot = lock(&shared.load);
            loop {
                if slot.shutdown {
                    return;
                }
                if let Some((token, path, unsaved)) = slot.pending.take() {
                    let cancel = Arc::new(AtomicBool::new(false));
                    slot.running = Some(Arc::clone(&cancel));
                    break (token, path, unsaved, cancel);
                }
                slot = shared
                    .load_wanted
                    .wait(slot)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        shared.load_event(LoadEvent::Started(token));
        let result = run_load(shared, token, &path, unsaved, &cancel).map(Box::new);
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
    unsaved: Option<Unsaved>,
    cancel: &AtomicBool,
) -> Result<LoadedPhoto, String> {
    shared.before_job(JobKind::Load, token)?;
    let text = |err: EngineError| err.to_string();
    let mut src = SourceFile::open(path).map_err(text)?;
    let opened = src.stamp().map_err(|err| text(err.into()))?;
    let header = src.header().map_err(text)?;
    let channels = header.image.channels;
    let fingerprint = src
        .fingerprint(header.image.width, header.image.height)
        .map_err(|err| text(err.into()))?;

    // The stored edits come first: they decide the input profile, and so
    // how the reduced levels are averaged.
    let folder = path.parent().unwrap_or(Path::new("."));
    let remembered = load_folder_memory(&shared.dirs.config, folder);
    let (state, outcome) = PhotoState::open(
        token,
        path,
        &header,
        fingerprint,
        opened,
        unsaved,
        shared.store.as_ref(),
        &shared.dirs.data,
        remembered.film.as_ref(),
    );
    // Stored edits that name a profile this scan cannot use (they may have
    // been made for another file) must not stop the photo opening. The
    // renderer applies the same rule, so what opens can also be drawn.
    let (profile, notice, _) =
        resolve_effective_input_profile(&header.meta, channels, state.doc()).map_err(text)?;
    // A raw negative's levels are averaged as whole scanner steps, whatever
    // profile is embedded or chosen: it has no input profile.
    let raw_negative = state.doc().is_raw_negative();
    let lin = linearizer_for(&profile, raw_negative);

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
        built_for(&profile, raw_negative),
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
        state,
        outcome,
        notice,
        remembered,
    })
}

// ------------------------------------------------------------- other jobs

impl Shared {
    fn before_job(&self, kind: JobKind, id: u64) -> Result<(), String> {
        match &self.hooks.before_job {
            Some(before_job) => before_job(kind, id),
            None => Ok(()),
        }
    }
}

/// A pool of `threads` threads named `name-0`, `name-1`, …
fn make_pool(threads: usize, name: &'static str) -> rayon::ThreadPool {
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(move |i| format!("{name}-{i}"))
        .build()
        // Only fails if threads cannot be started at all; then one
        // thread per task, made by rayon on demand, is the best left.
        .unwrap_or_else(|_| {
            rayon::ThreadPoolBuilder::new()
                .num_threads(1)
                .build()
                .unwrap_or_else(|err| panic!("no background threads can be started: {err}"))
        })
}

/// Makes a new stop flag the running one, and stops the one it replaces.
fn replace_running(slot: &Mutex<Option<Arc<AtomicBool>>>) -> Arc<AtomicBool> {
    let cancel = Arc::new(AtomicBool::new(false));
    if let Some(old) = lock(slot).replace(Arc::clone(&cancel)) {
        old.store(true, Ordering::SeqCst);
    }
    cancel
}

/// Makes the waiting histogram, then the one that replaced it meanwhile,
/// if any, until none waits. Runs on the pool of other jobs, one at a time.
fn make_histograms(shared: &Arc<Shared>) {
    loop {
        let job = {
            let mut histograms = lock(&shared.histograms);
            match histograms.waiting.take() {
                Some(job) => job,
                None => {
                    histograms.running = false;
                    return;
                }
            }
        };
        if let Some(done) = make_histogram(shared, job) {
            shared.send(done);
        }
    }
}

/// One histogram, or nothing if it can't be made: its photo has been let
/// go, or a working tile failed (those are reported in the top bar as the
/// tiles fail; the last histogram made stays).
fn make_histogram(shared: &Shared, job: HistogramJob) -> Option<Done> {
    shared.before_job(JobKind::Histogram, job.photo).ok()?;
    let made = {
        // Only while counting is the photo held.
        let renderer = job.renderer.upgrade()?;
        renderer.histograms(&job.doc, job.level).ok()?
    };
    Some(Done::Histogram {
        photo: job.photo,
        opening: job.opening,
        version: job.version,
        doc: job.doc,
        level: job.level,
        histogram: Box::new(made.picture),
        levels_input: Box::new(made.levels_input),
        curves_input: Box::new(made.curves_input),
    })
}

/// Makes the waiting marker sample, then the one that replaced it
/// meanwhile, if any, until none waits (the histogram's way, decision 61).
fn make_marker_samples(shared: &Arc<Shared>) {
    loop {
        let job = {
            let mut markers = lock(&shared.markers);
            match markers.waiting.take() {
                Some(job) => job,
                None => {
                    markers.running = false;
                    return;
                }
            }
        };
        if let Some(done) = make_sample(shared, job) {
            shared.send(done);
        }
    }
}

/// One sample, or nothing if it can't be taken: its photo has been let go,
/// the level isn't there, or a working tile failed. Only while sampling is
/// the photo held.
fn make_sample(shared: &Shared, job: SampleJob) -> Option<Done> {
    shared.before_job(JobKind::Sample, job.photo).ok()?;
    let renderer = job.renderer.upgrade()?;
    let base = job.purpose == SamplePurpose::Conversion(ConversionDropper::Base);
    // The film base is picked on the whole scan, untrimmed and unturned, at
    // level 0: the click is a level 0 source pixel (Task 11). The reply is
    // still for the photo's own document, which is what judges it.
    let whole;
    let (doc, level) = if base {
        whole = Arc::new(EditDoc {
            geometry: pe_engine::Geometry::default(),
            ..(*job.doc).clone()
        });
        (&whole, 0)
    } else {
        (&job.doc, job.level)
    };
    let conversion = matches!(job.purpose, SamplePurpose::Conversion(_));
    let products = match renderer.sample_both(doc, level, job.at[0], job.at[1], SAMPLE_RADIUS) {
        Ok(products) => products,
        // A conversion eyedropper is told, not left waiting: a reply with
        // no scanner sample, which the window turns into a message.
        Err(_) if conversion => {
            let zero = [0.0f32; 3];
            return Some(Done::Sampled {
                photo: job.photo,
                opening: job.opening,
                version: job.version,
                doc: job.doc,
                tool_use: job.tool_use,
                seq: job.seq,
                purpose: job.purpose,
                trace: pe_engine::ToneTrace {
                    levels_in: zero,
                    levels_in_exact: [0.0; 3],
                    curves_in: zero,
                    curves_in_exact: [0.0; 3],
                    out: zero,
                },
                scanner: None,
            });
        }
        Err(_) => return None,
    };
    let scanner = match job.purpose {
        SamplePurpose::Conversion(_) => {
            let median = match base {
                // Never on the window's thread: kept from this opening's
                // last Auto, or worked out once, by Auto's own measurement
                // without applying anything.
                true => median_of(shared, &renderer, &job),
                false => None,
            };
            Some(Box::new(ScannerSample {
                scanner: products.scanner,
                conversion: products.conversion,
                median,
            }))
        }
        _ => None,
    };
    Some(Done::Sampled {
        photo: job.photo,
        opening: job.opening,
        version: job.version,
        doc: job.doc,
        tool_use: job.tool_use,
        seq: job.seq,
        purpose: job.purpose,
        trace: products.tone,
        scanner,
    })
}

/// The 50th percentile of transmission of the film border check, for the
/// photo and opening of `job`.
fn median_of(shared: &Shared, renderer: &Renderer, job: &SampleJob) -> Option<[f32; 3]> {
    let key = (job.photo, job.opening, job.doc.geometry.trim);
    // Kept, a failure too: repeated clicks do not measure again.
    if let Some((kept, median)) = *lock(&shared.median)
        && kept == key
    {
        return median;
    }
    let median = renderer
        .auto_conversion(&job.doc, AutoMode::Start, None, false, None)
        .ok()
        .map(|answer| answer.median_transmission);
    shared.medians_made.fetch_add(1, Ordering::Relaxed);
    *lock(&shared.median) = Some((key, median));
    median
}

/// The scan's whole-file hash. `None` if the check was stopped.
fn verify_scan(
    shared: &Shared,
    photo: PhotoId,
    path: &Path,
    expected: SourceStamp,
    cancel: &AtomicBool,
) -> Option<Result<String, VerifyFailure>> {
    if let Err(why) = shared.before_job(JobKind::VerifyScan, photo) {
        return Some(Err(VerifyFailure::Other(why)));
    }
    match hash_source(path, expected, cancel) {
        Ok(Some(hash)) => Some(Ok(hash)),
        Ok(None) => None,
        Err(EngineError::SourceChanged) => Some(Err(VerifyFailure::SourceChanged)),
        Err(err) => Some(Err(VerifyFailure::Other(err.to_string()))),
    }
}

/// How the reduced levels are averaged: through the profile's curves, or
/// for a raw negative (which has no input profile) as whole scanner steps.
fn linearizer_for(profile: &IccProfile, raw_negative: bool) -> Linearizer {
    if raw_negative {
        Linearizer::identity()
    } else {
        Linearizer::from_profile(profile)
    }
}

/// What the reduced levels are said to be built for: the profile's hash, or
/// for a raw negative [`SCANNER_LINEAR`], the same whatever the profile.
fn built_for(profile: &IccProfile, raw_negative: bool) -> u64 {
    if raw_negative {
        SCANNER_LINEAR
    } else {
        profile.hash()
    }
}

/// New reduced levels for `scan`, from level 0 in memory.
fn rebuild(
    shared: &Shared,
    photo: PhotoId,
    scan: &Scan,
    profile: &IccProfile,
    raw_negative: bool,
    cancel: &AtomicBool,
) -> Result<Rebuilt, String> {
    shared.before_job(JobKind::Rebuild, photo)?;
    let level0 = &scan.level0;
    let too_large = |bytes: u64| {
        EngineError::TooLarge {
            needed_mb: bytes.div_ceil(1 << 20),
        }
        .to_string()
    };
    let needed = reduced_bytes_needed(level0.width, level0.height, level0.channels, level0.depth())
        .ok_or_else(|| too_large(u64::MAX))?;
    // The old levels stay on screen until the new ones are ready, so for a
    // moment both exist; the ledger has to have room for that.
    let grant = shared
        .mem
        .reserve(needed)
        .ok_or_else(|| too_large(needed))?;
    let lin = linearizer_for(profile, raw_negative);
    let progress = Progress {
        report: &|_| {},
        cancel,
    };
    let reduced = build_reduced(
        level0,
        &lin,
        built_for(profile, raw_negative),
        grant,
        &progress,
    )
    .map_err(|err| err.to_string())?;
    let scan = scan.with_reduced(reduced);
    let renderer = Arc::new(Renderer::new(scan.clone(), Arc::clone(&shared.cache)));
    Ok(Rebuilt { scan, renderer })
}

/// Makes `folder`, then says what is at `dest`: the file work the export
/// window used to do itself (R-C6).
fn check_destination(folder: &Path, dest: &Path, scan: &Scan) -> Result<DestinationNow, String> {
    std::fs::create_dir_all(folder).map_err(|err| format!("Couldn't make the folder: {err}."))?;
    Ok(destination_now(dest, scan))
}

/// A colour profile from a file, as a choice the document can hold.
fn read_profile(path: &Path) -> Result<InputProfileChoice, String> {
    /// The most a stored profile may be (the sidecar's own limit).
    const MAX_BYTES: u64 = 16 << 20;
    let unreadable = |err: std::io::Error| format!("Couldn't read that profile ({err}).");
    let file = std::fs::File::open(path).map_err(unreadable)?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("That file is too large to be a colour profile.".into());
    }
    let profile = IccProfile::from_bytes(&bytes).map_err(|err| err.to_string())?;
    let name = match profile.description().trim() {
        "" => path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Custom profile".into()),
        description => description.to_string(),
    };
    Ok(InputProfileChoice::Custom {
        name,
        icc_base64: STANDARD.encode(&bytes).into(),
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
/// Starts wanted thumbnails, up to [`MAX_THUMB_JOBS`] at once, skipping
/// any whose retry time has not come.
fn dispatch_thumbs(shared: &Arc<Shared>) {
    loop {
        let path = {
            let mut thumbs = lock(&shared.thumbs);
            if thumbs.paused || thumbs.making.len() >= MAX_THUMB_JOBS {
                return;
            }
            let now = Instant::now();
            let due =
                |thumbs: &Thumbs, p: &PathBuf| thumbs.retry_at.get(p).is_none_or(|at| *at <= now);
            let Some(at) = thumbs.wanted.iter().position(|p| due(&thumbs, p)) else {
                return;
            };
            let Some(path) = thumbs.wanted.remove(at) else {
                return;
            };
            thumbs.making.insert(path.clone());
            path
        };
        let shared_for_job = Arc::clone(shared);
        shared
            .jobs
            .spawn(move || make_one_thumb(&shared_for_job, path));
    }
}

/// Makes one thumbnail. A busy one goes back on the wanted list, if it is
/// still wanted, to be tried again later; nothing of it is kept.
fn make_one_thumb(shared: &Arc<Shared>, path: PathBuf) {
    let thumb = make_thumb(&path, &shared.dirs.cache);
    {
        let mut thumbs = lock(&shared.thumbs);
        thumbs.making.remove(&path);
        if thumb == Thumb::Busy {
            thumbs
                .retry_at
                .insert(path.clone(), Instant::now() + THUMB_RETRY);
            thumbs.wanted.push_back(path);
        } else {
            thumbs.retry_at.remove(&path);
            thumbs.finished.push((path, thumb));
        }
    }
    (shared.wake)();
    dispatch_thumbs(shared);
}

fn dispatch(shared: &Arc<Shared>) {
    loop {
        let (stream, generation, id) = {
            let mut streams = lock(&shared.tiles);
            // Only when a thread is free for it: see the module's notes.
            if streams.paused || streams.rendering() >= shared.pool.current_num_threads() {
                return;
            }
            // The stream with fewer tiles being drawn goes first, the
            // after stream when they are level, so neither starves the
            // other; a stream is skipped when it has nothing wanted or has
            // reached its share of the cap.
            let mut order = [Stream::After, Stream::Before];
            order.sort_by_key(|s| streams.get(*s).rendering.len());
            let Some(stream) = order.into_iter().find(|s| {
                let tiles = streams.get(*s);
                !tiles.wanted.is_empty() && tiles.in_flight() < streams.cap(*s)
            }) else {
                return;
            };
            let tiles = streams.of(stream);
            let Some(id) = tiles.wanted.pop_front() else {
                return;
            };
            let generation = tiles.generation;
            tiles.rendering.insert((generation, id));
            (stream, generation, id)
        };
        let for_tile = Arc::clone(shared);
        shared
            .pool
            .spawn(move || render_tile(&for_tile, stream, generation, id));
    }
}

/// Draws one tile, unless it has gone stale since it was handed to the
/// pool: then it returns at once, and is never drawn and thrown away.
fn render_tile(shared: &Arc<Shared>, stream: Stream, generation: u64, id: TileId) {
    if let Some(starts) = &shared.hooks.tile_job_starts {
        starts(id);
    }
    let request = {
        let streams = lock(&shared.tiles);
        let tiles = streams.get(stream);
        (tiles.generation == generation)
            .then(|| tiles.request.clone())
            .flatten()
    };
    // Only from here until the tile is drawn is the photo held.
    let renderer = request
        .as_ref()
        .and_then(|request| request.renderer.upgrade());
    let drawn = match (&request, renderer) {
        (Some(request), Some(renderer)) => {
            if let Some(before_tile) = &shared.hooks.before_tile {
                before_tile(id);
            }
            let failed = shared.hooks.fail_tile.as_ref().map(|fail| fail(id));
            let drawn = match failed {
                Some(Err(error)) => Err(error),
                _ => renderer
                    .display_tile_and_path_with(&request.doc, id, &request.display, request.overlay)
                    .map(|(tile, path)| {
                        *lock(&shared.screen_path) = Some(path);
                        tile
                    }),
            };
            if drawn.is_ok() && stream == Stream::Before {
                shared.before_tiles_rendered.fetch_add(1, Ordering::SeqCst);
            }
            let count = match drawn {
                Ok(_) => &shared.tiles_rendered,
                Err(_) => &shared.tiles_failed,
            };
            count.fetch_add(1, Ordering::SeqCst);
            Some(drawn)
        }
        _ => {
            shared.tiles_skipped.fetch_add(1, Ordering::SeqCst);
            None
        }
    };
    {
        let mut streams = lock(&shared.tiles);
        let tiles = streams.of(stream);
        tiles.rendering.remove(&(generation, id));
        // A result for an older generation is nobody's: neither kept nor
        // reported. Nor is one for a stream that has been put down.
        if tiles.generation == generation && tiles.in_use() {
            match drawn {
                Some(Ok(tile)) => tiles.finished.push((generation, tile)),
                Some(Err(error)) => tiles.failed.insert(id, &error),
                None => {}
            }
        }
    }
    dispatch(shared);
    (shared.wake)();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Gate;
    use pe_testkit::{Chan, Depth, Endian, PageSpec, write_tiff};
    use std::fs;
    use std::sync::atomic::AtomicUsize;

    const MIB: u64 = 1 << 20;

    struct Harness {
        worker: Worker,
        cache: Arc<TileCache>,
        mem: Arc<ScanMemory>,
        seen: Vec<Done>,
        /// The app's own folders, for the life of the test.
        home: tempfile::TempDir,
    }

    impl Harness {
        fn new(budget: u64) -> Self {
            Self::with_hooks(budget, WorkerHooks::default())
        }

        fn with_hooks(budget: u64, hooks: WorkerHooks) -> Self {
            let cache = Arc::new(TileCache::new(256 * MIB));
            let mem = ScanMemory::new(budget);
            let home = tempfile::tempdir().unwrap();
            let dirs = AppDirs {
                config: home.path().join("config"),
                cache: home.path().join("cache"),
                data: home.path().join("data"),
                documents: home.path().join("documents"),
            };
            let worker = Worker::with_hooks(
                Arc::clone(&cache),
                Arc::clone(&mem),
                Arc::new(crate::photo_state::DiskStore),
                dirs,
                || {},
                hooks,
            );
            Harness {
                worker,
                cache,
                mem,
                seen: Vec::new(),
                home,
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
                unsaved: None,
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
            doc: Arc::clone(photo.state.doc()),
            display: IccProfile::srgb(),
            overlay: Overlay::default(),
            stream: Stream::After,
        }
    }

    /// A request for the before picture of `photo`.
    fn before_request(photo: &LoadedPhoto, generation: u64) -> TileRequest {
        TileRequest {
            doc: Arc::new(crate::before_after::before_doc(photo.state.doc())),
            stream: Stream::Before,
            ..request(photo, generation)
        }
    }

    fn all_tiles(photo: &LoadedPhoto) -> Vec<TileId> {
        let (width, height) = photo.renderer.output_size(photo.state.doc(), 0);
        photo
            .renderer
            .tiles_in(photo.state.doc(), 0, 0, 0, width, height)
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

    /// A tile is handed to the pool only when one of its threads is free
    /// for it (Task 9 step 4): none waits in the pool behind busy threads,
    /// where a thread waiting for the rest of its own tile's rows would
    /// take it up and finish its own tile late. So when a new generation
    /// comes, an old one's tiles not yet started are simply never handed
    /// over, and never drawn.
    #[test]
    fn tiles_wait_for_a_free_thread_and_an_old_generation_is_not_drawn() {
        let dir = tempfile::tempdir().unwrap();
        let path = strip_of_tiles(dir.path(), 40);
        let gate = Arc::new(Gate::default());
        let hooks = WorkerHooks {
            before_tile: Some({
                let gate = Arc::clone(&gate);
                Arc::new(move |_| gate.pass())
            }),
            tile_threads: Some(3),
            ..WorkerHooks::default()
        };
        let mut h = Harness::with_hooks(256 * MIB, hooks);
        let photo = h.open(1, &path);
        let ids = all_tiles(&photo);

        // Generation 1 fills the three threads, and no more is handed over.
        h.worker.want_tiles(&request(&photo, 1), &ids);
        h.wait("three tiles to start", |_| gate.arrived() == 3);
        thread::sleep(Duration::from_millis(20));
        assert_eq!(h.worker.tile_counts().rendering, 3);
        h.worker.want_tiles(&request(&photo, 2), &ids[..2]);
        gate.open();
        h.wait_for_tiles_to_settle(2);

        let taken = h.worker.take_tiles(usize::MAX);
        assert!(taken.iter().all(|(generation, _)| *generation == 2));
        let stats = h.worker.stats();
        // The three started were drawn (and thrown away); the rest of
        // generation 1 never was.
        assert_eq!(stats.tiles_rendered, 3 + 2, "{stats:?}");
    }

    /// A tile handed to the pool whose generation moves on before its job
    /// begins is skipped: counted, never drawn, never delivered.
    #[test]
    fn a_tile_whose_generation_moved_on_before_it_began_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let path = strip_of_tiles(dir.path(), 40);
        let gate = Arc::new(Gate::default());
        let hooks = WorkerHooks {
            tile_job_starts: Some({
                let gate = Arc::clone(&gate);
                Arc::new(move |_| gate.pass())
            }),
            tile_threads: Some(3),
            ..WorkerHooks::default()
        };
        let mut h = Harness::with_hooks(256 * MIB, hooks);
        let photo = h.open(1, &path);
        let ids = all_tiles(&photo);

        // Three tiles of generation 1 are handed over, and held before
        // they look at their generation.
        h.worker.want_tiles(&request(&photo, 1), &ids);
        h.wait("three tile jobs to begin", |_| gate.arrived() == 3);
        h.worker.want_tiles(&request(&photo, 2), &ids[..2]);
        gate.open();
        h.wait_for_tiles_to_settle(2);

        let taken = h.worker.take_tiles(usize::MAX);
        assert_eq!(taken.len(), 2);
        assert!(taken.iter().all(|(generation, _)| *generation == 2));
        let stats = h.worker.stats();
        assert_eq!(stats.tiles_skipped, 3, "{stats:?}");
        assert_eq!(stats.tiles_rendered, 2, "{stats:?}");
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

    /// The two streams are kept apart (Task 17): a request for one never
    /// cancels, clears or renumbers the other's, however they are
    /// interleaved, and each hands over its own tiles under its own
    /// generation.
    #[test]
    fn two_streams_never_cancel_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let path = strip_of_tiles(dir.path(), 40);
        let mut h = Harness::new(256 * MIB);
        let photo = h.open(1, &path);
        let ids = all_tiles(&photo);

        h.worker.pause_tiles(true);
        // Both streams ask, turn and turn about, each in its own
        // generation numbers (both start at 1: they do not meet).
        h.worker.want_tiles(&request(&photo, 1), &ids[..6]);
        h.worker
            .want_tiles(&before_request(&photo, 1), &ids[10..16]);
        h.worker.want_tiles(&request(&photo, 1), &ids[..6]);
        h.worker.want_tiles(&request(&photo, 2), &ids[..6]);
        h.worker
            .want_tiles(&before_request(&photo, 1), &ids[10..16]);
        h.worker.want_tiles(&request(&photo, 3), &ids[..6]);
        h.worker.pause_tiles(false);
        h.wait_for_tiles_to_settle(12);

        let after = h.worker.take_tiles_of(Stream::After, usize::MAX);
        let before = h.worker.take_tiles_of(Stream::Before, usize::MAX);
        assert_eq!(after.len(), 6, "after: {after:?}");
        assert!(after.iter().all(|(generation, _)| *generation == 3));
        assert_eq!(before.len(), 6, "before: {before:?}");
        assert!(before.iter().all(|(generation, _)| *generation == 1));
        let mut got: Vec<_> = before.iter().map(|(_, tile)| tile.id).collect();
        got.sort_by_key(|id| id.tx);
        assert_eq!(got, ids[10..16]);
        // A newer generation of one does not touch the other.
        h.worker
            .want_tiles(&before_request(&photo, 2), &ids[10..12]);
        h.worker.want_tiles(&request(&photo, 4), &ids[..2]);
        h.wait_for_tiles_to_settle(4);
        assert_eq!(h.worker.take_tiles_of(Stream::Before, usize::MAX).len(), 2);
        assert_eq!(h.worker.take_tiles_of(Stream::After, usize::MAX).len(), 2);
    }

    /// Three tile threads, so a test's counts never depend on the cores.
    fn three_threads() -> WorkerHooks {
        WorkerHooks {
            tile_threads: Some(3),
            ..WorkerHooks::default()
        }
    }

    /// While both streams are wanted each may have half of the in-flight
    /// cap; with only the after stream wanted it has all of it, as before.
    #[test]
    fn the_in_flight_cap_is_split_while_both_streams_are_wanted() {
        let dir = tempfile::tempdir().unwrap();
        let path = strip_of_tiles(dir.path(), 64);
        let mut h = Harness::with_hooks(256 * MIB, three_threads());
        let photo = h.open(1, &path);
        let ids = all_tiles(&photo);

        // Both asked for before either starts, whatever the core count.
        h.worker.pause_tiles(true);
        h.worker.want_tiles(&request(&photo, 1), &ids);
        h.worker.want_tiles(&before_request(&photo, 1), &ids);
        h.worker.pause_tiles(false);
        h.wait_for_tiles_to_settle(MAX_TILES_IN_FLIGHT);
        thread::sleep(Duration::from_millis(50));
        assert_eq!(h.worker.stats().tiles_rendered, MAX_TILES_IN_FLIGHT as u64);
        let half = MAX_TILES_IN_FLIGHT / 2;
        assert_eq!(
            h.worker.take_tiles_of(Stream::After, usize::MAX).len(),
            half
        );
        assert_eq!(
            h.worker.take_tiles_of(Stream::Before, usize::MAX).len(),
            half
        );

        // The before stream is put down: the after stream has the whole
        // cap again.
        h.worker.stop_stream(Stream::Before);
        h.worker.want_tiles(&request(&photo, 2), &ids);
        h.wait_for_tiles_to_settle(MAX_TILES_IN_FLIGHT);
        assert_eq!(
            h.worker.take_tiles_of(Stream::After, usize::MAX).len(),
            MAX_TILES_IN_FLIGHT
        );
    }

    /// The cap is halved only while the other stream has work: once the
    /// before side is drawn and taken, the after side has all of it.
    #[test]
    fn an_idle_stream_does_not_halve_the_cap() {
        let dir = tempfile::tempdir().unwrap();
        let path = strip_of_tiles(dir.path(), 64);
        let mut h = Harness::with_hooks(256 * MIB, three_threads());
        let photo = h.open(1, &path);
        let ids = all_tiles(&photo);

        h.worker.pause_tiles(true);
        h.worker.want_tiles(&before_request(&photo, 1), &ids[..4]);
        h.worker.pause_tiles(false);
        h.wait_for_tiles_to_settle(4);
        assert_eq!(h.worker.take_tiles_of(Stream::Before, usize::MAX).len(), 4);
        // The before stream is still wanted (its request stands) but idle.
        h.worker.pause_tiles(true);
        h.worker.want_tiles(&request(&photo, 1), &ids);
        h.worker.pause_tiles(false);
        h.wait_for_tiles_to_settle(MAX_TILES_IN_FLIGHT);
        thread::sleep(Duration::from_millis(50));
        assert_eq!(
            h.worker.take_tiles_of(Stream::After, usize::MAX).len(),
            MAX_TILES_IN_FLIGHT
        );
    }

    /// A stream put down while one of its tiles is being drawn: that tile
    /// is thrown away when done, neither finished nor failed, and the
    /// other stream has the whole cap afterwards. Held at the hook, so
    /// nothing depends on timing.
    #[test]
    fn a_stream_put_down_mid_tile_delivers_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = strip_of_tiles(dir.path(), 64);
        let gate = Arc::new(Gate::default());
        let hooks = WorkerHooks {
            before_tile: Some({
                let gate = Arc::clone(&gate);
                Arc::new(move |_| gate.pass())
            }),
            tile_threads: Some(3),
            ..WorkerHooks::default()
        };
        let mut h = Harness::with_hooks(256 * MIB, hooks);
        let photo = h.open(1, &path);
        let ids = all_tiles(&photo);

        h.worker.want_tiles(&before_request(&photo, 1), &ids[..3]);
        h.wait("three before tiles to be mid-draw", |_| gate.arrived() == 3);
        h.worker.stop_stream(Stream::Before);
        gate.open();
        h.wait("the pool to go idle", |h| {
            h.worker.tile_counts().rendering == 0
        });
        assert_eq!(h.worker.tile_counts().finished, 0);
        assert!(
            h.worker
                .take_tiles_of(Stream::Before, usize::MAX)
                .is_empty()
        );
        assert!(h.worker.tile_failures_of(Stream::Before).is_empty());

        h.worker.want_tiles(&request(&photo, 1), &ids);
        h.wait_for_tiles_to_settle(MAX_TILES_IN_FLIGHT);
        assert_eq!(
            h.worker.take_tiles_of(Stream::After, usize::MAX).len(),
            MAX_TILES_IN_FLIGHT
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

    /// A tile that fails with `error`, as many times as it is tried, while
    /// `failing` is set; `attempts` counts the tries.
    struct FailingTile {
        id: TileId,
        error: fn() -> EngineError,
        failing: Arc<AtomicBool>,
        attempts: Arc<AtomicUsize>,
    }

    impl FailingTile {
        fn new(id: TileId, error: fn() -> EngineError) -> Self {
            FailingTile {
                id,
                error,
                failing: Arc::new(AtomicBool::new(true)),
                attempts: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn hooks(&self) -> WorkerHooks {
            let (target, error, failing, attempts) = (
                self.id,
                self.error,
                Arc::clone(&self.failing),
                Arc::clone(&self.attempts),
            );
            WorkerHooks {
                fail_tile: Some(Arc::new(move |id| {
                    if id != target {
                        return Ok(());
                    }
                    attempts.fetch_add(1, Ordering::SeqCst);
                    if failing.load(Ordering::SeqCst) {
                        Err(error())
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

    /// A strip of four tiles, the second of which fails as one that is
    /// asked for but doesn't exist would.
    fn four_tiles_one_failing(dir: &Path) -> (Harness, LoadedPhoto, Vec<TileId>, FailingTile) {
        four_tiles_one_failing_with(dir, || EngineError::OutOfRange)
    }

    fn four_tiles_one_failing_with(
        dir: &Path,
        error: fn() -> EngineError,
    ) -> (Harness, LoadedPhoto, Vec<TileId>, FailingTile) {
        let path = strip_of_tiles(dir, 4);
        let probe = {
            let mut h = Harness::new(256 * MIB);
            let photo = h.open(1, &path);
            all_tiles(&photo)
        };
        let failing = FailingTile::new(probe[1], error);
        let mut h = Harness::with_hooks(256 * MIB, failing.hooks());
        let photo = h.open(1, &path);
        let ids = all_tiles(&photo);
        assert_eq!(ids, probe);
        (h, photo, ids, failing)
    }

    #[test]
    fn a_failing_tile_is_not_retried_in_its_generation() {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, photo, ids, failing) = four_tiles_one_failing(dir.path());

        h.worker.want_tiles(&request(&photo, 1), &ids);
        h.wait_for_tiles_to_settle(3);
        assert_eq!(failing.attempts(), 1);
        // The viewer goes on asking for the tile it hasn't got, every
        // frame. It is not drawn again in this generation.
        for _ in 0..10 {
            h.worker.want_tiles(&request(&photo, 1), &[ids[1]]);
            h.wait_for_tiles_to_settle(3);
        }
        assert_eq!(failing.attempts(), 1);
        assert_eq!(h.worker.tile_counts().wanted, 0);
        let stats = h.worker.stats();
        assert_eq!((stats.tiles_rendered, stats.tiles_failed), (3, 1));
    }

    #[test]
    fn a_new_generation_tries_it_again() {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, photo, ids, failing) = four_tiles_one_failing(dir.path());
        h.worker.want_tiles(&request(&photo, 1), &ids);
        h.wait_for_tiles_to_settle(3);
        for _ in 0..5 {
            h.worker.want_tiles(&request(&photo, 1), &[ids[1]]);
            h.wait_for_tiles_to_settle(3);
        }
        assert_eq!(failing.attempts(), 1, "bounded in its generation");
        assert_eq!(h.worker.take_tiles(usize::MAX).len(), 3);

        // Something changes (an edit, the screen, the zoom): a new
        // generation, and this time the tile can be drawn.
        failing.failing.store(false, Ordering::SeqCst);
        h.worker.want_tiles(&request(&photo, 2), &[ids[1]]);
        h.wait_for_tiles_to_settle(1);
        assert_eq!(failing.attempts(), 2);
        let taken = h.worker.take_tiles(usize::MAX);
        assert_eq!(taken.len(), 1);
        assert_eq!((taken[0].0, taken[0].1.id), (2, ids[1]));
        assert!(h.worker.tile_failures().is_empty());
    }

    #[test]
    fn the_failure_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, photo, ids, _failing) = four_tiles_one_failing(dir.path());
        assert!(h.worker.tile_failures().is_empty());

        h.worker.want_tiles(&request(&photo, 1), &ids);
        h.wait_for_tiles_to_settle(3);
        assert_eq!(
            h.worker.tile_failures(),
            vec![TileFailure {
                stream: Stream::After,
                generation: 1,
                id: ids[1],
                kind: TileFailureKind::Deterministic,
                message: "That part of the picture doesn't exist.".into(),
            }]
        );
        // Only the current generation's are reported: generation 1's
        // failure is not generation 2's.
        h.worker.want_tiles(&request(&photo, 2), &ids[..1]);
        h.wait_for_tiles_to_settle(1);
        assert!(h.worker.tile_failures().is_empty());
    }

    /// The worker says which way the last tile drawn went to the screen,
    /// for the `--debug` readout (Task 9): the fast display path, or why
    /// not.
    #[test]
    fn the_screen_path_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = rgb(dir.path(), "a.tif", 300, 200);
        let mut h = Harness::new(256 * MIB);
        let photo = h.open(1, &path);
        let ids = all_tiles(&photo);
        assert_eq!(h.worker.screen_path(), None, "nothing drawn yet");

        h.worker.want_tiles(&request(&photo, 1), &ids);
        h.wait_for_tiles_to_settle(ids.len());
        assert_eq!(h.worker.screen_path(), Some(ScreenPath::Fast));

        let lifted = TileRequest {
            display: pe_color::test_profiles::lifted_black(),
            ..request(&photo, 2)
        };
        h.worker.want_tiles(&lifted, &ids);
        h.wait_for_tiles_to_settle(ids.len());
        assert_eq!(
            h.worker.screen_path(),
            Some(ScreenPath::Refused(pe_color::Refusal::BlackNotZero))
        );
    }

    #[test]
    fn two_reasons_keep_their_order() {
        let id = |tx| TileId {
            level: 0,
            tx,
            ty: 0,
        };
        let mut failed = Failed::default();
        failed.insert(id(0), &EngineError::OutOfRange);
        let reasons = |failed: &Failed| {
            let mut seen: Vec<Arc<str>> = Vec::new();
            for failure in failed.list(Stream::After, 1) {
                if !seen.contains(&failure.message) {
                    seen.push(failure.message);
                }
            }
            seen
        };
        let first: Arc<str> = EngineError::OutOfRange.to_string().into();
        let second: Arc<str> = EngineError::TooLarge { needed_mb: 1 }.to_string().into();
        // More tiles fail, frame after frame: the reason seen first stays
        // first, so the top bar's lines never swap places.
        for tx in 1..60 {
            failed.insert(id(tx), &EngineError::TooLarge { needed_mb: 1 });
            for _ in 0..3 {
                assert_eq!(
                    reasons(&failed),
                    [first.clone(), second.clone()],
                    "after {tx}"
                );
            }
        }
    }

    #[test]
    fn a_memory_failure_is_kept_as_one() {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, photo, ids, _failing) =
            four_tiles_one_failing_with(dir.path(), || EngineError::TooLarge { needed_mb: 7 });
        h.worker.want_tiles(&request(&photo, 1), &ids);
        h.wait_for_tiles_to_settle(3);
        let failures = h.worker.tile_failures();
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].kind, TileFailureKind::Memory);
        assert_eq!(
            &*failures[0].message,
            "There isn't enough memory free for this (7 MB needed)."
        );
    }

    #[test]
    fn a_real_engine_error_is_reported() {
        // No hook: the engine itself refuses a tile past the edge.
        let dir = tempfile::tempdir().unwrap();
        let path = strip_of_tiles(dir.path(), 4);
        let mut h = Harness::new(256 * MIB);
        let photo = h.open(1, &path);
        let past = TileId {
            level: 0,
            tx: 99,
            ty: 0,
        };
        h.worker.want_tiles(&request(&photo, 1), &[past]);
        h.wait_for_tiles_to_settle(0);
        assert_eq!(
            h.worker.tile_failures(),
            vec![TileFailure {
                stream: Stream::After,
                generation: 1,
                id: past,
                kind: TileFailureKind::Deterministic,
                message: EngineError::OutOfRange.to_string().into(),
            }]
        );
        assert_eq!(
            &*h.worker.tile_failures()[0].message,
            "That part of the picture doesn't exist."
        );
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
                    .display_tile(photo.state.doc(), id, &display)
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

    impl Harness {
        /// Waits for a report that `pick` accepts and takes it.
        fn take(&mut self, what: &str, pick: impl Fn(&Done) -> bool) -> Done {
            self.wait(what, |h| h.seen.iter().any(&pick));
            let at = self.seen.iter().position(&pick).unwrap();
            self.seen.remove(at)
        }

        fn verified(&mut self) -> Result<String, VerifyFailure> {
            match self.take("the scan check", |d| matches!(d, Done::ScanVerified { .. })) {
                Done::ScanVerified { result, .. } => result,
                _ => unreachable!(),
            }
        }

        fn rebuilt(&mut self) -> (RebuildId, Result<Box<Rebuilt>, String>) {
            match self.take("the rebuild", |d| matches!(d, Done::Rebuilt { .. })) {
                Done::Rebuilt { id, result, .. } => (id, result),
                _ => unreachable!(),
            }
        }

        fn profile_read(&mut self) -> Result<InputProfileChoice, String> {
            match self.take("the profile", |d| matches!(d, Done::ProfileRead { .. })) {
                Done::ProfileRead { result, .. } => result,
                _ => unreachable!(),
            }
        }
    }

    /// The histogram of `photo`'s document at `level`, labelled `version`.
    fn histogram_job(photo: &LoadedPhoto, version: usize, level: u8) -> Job {
        Job::Histogram {
            photo: photo.photo,
            opening: 1,
            version,
            doc: Arc::clone(photo.state.doc()),
            renderer: Arc::downgrade(&photo.renderer),
            level,
        }
    }

    /// The versions of the histograms reported so far, in order.
    fn histograms_seen(h: &Harness) -> Vec<usize> {
        h.seen
            .iter()
            .filter_map(|done| match done {
                Done::Histogram { version, .. } => Some(*version),
                _ => None,
            })
            .collect()
    }

    /// At most one histogram is made at a time, and a newer request
    /// replaces one that is waiting: of three asked for while the first is
    /// being made, the second is never made.
    #[test]
    fn only_the_latest_histogram_is_made() {
        let dir = tempfile::tempdir().unwrap();
        let path = rgb(dir.path(), "a.tif", 1100, 700);
        let gate = Arc::new(Gate::default());
        let hooks = WorkerHooks {
            before_job: Some({
                let gate = Arc::clone(&gate);
                Arc::new(move |kind, _| {
                    if kind == JobKind::Histogram {
                        gate.pass();
                    }
                    Ok(())
                })
            }),
            ..WorkerHooks::default()
        };
        let mut h = Harness::with_hooks(64 * MIB, hooks);
        let photo = h.open(1, &path);

        h.worker.submit(histogram_job(&photo, 1, 1));
        h.wait("the first histogram to start", |_| gate.arrived() == 1);
        h.worker.submit(histogram_job(&photo, 2, 1));
        h.worker.submit(histogram_job(&photo, 3, 1));
        thread::sleep(Duration::from_millis(50));
        assert_eq!(gate.arrived(), 1, "two were made at once");
        gate.open();
        h.wait("the last histogram", |h| histograms_seen(h).contains(&3));
        thread::sleep(Duration::from_millis(50));
        h.pump();
        assert_eq!(histograms_seen(&h), [1, 3]);
        assert_eq!(gate.arrived(), 2);
        // Every pixel of level 1 (550 × 350), with the request's document.
        match h.take("a histogram", |d| matches!(d, Done::Histogram { .. })) {
            Done::Histogram {
                photo: from,
                doc,
                histogram,
                ..
            } => {
                assert_eq!(from, 1);
                assert!(Arc::ptr_eq(&doc, photo.state.doc()));
                assert_eq!(histogram.pixels, 550 * 350);
            }
            _ => unreachable!(),
        }
    }

    /// A histogram that can't be made reports nothing (the last one made
    /// stays), and doesn't stop the next.
    #[test]
    fn a_histogram_that_cant_be_made_reports_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = rgb(dir.path(), "a.tif", 600, 400);
        let started = Arc::new(AtomicUsize::new(0));
        let hooks = WorkerHooks {
            before_job: Some({
                let started = Arc::clone(&started);
                Arc::new(move |kind, _| {
                    if kind != JobKind::Histogram {
                        return Ok(());
                    }
                    // The first fails (a working tile, say), whenever it runs.
                    match started.fetch_add(1, Ordering::SeqCst) {
                        0 => Err("no histogram".into()),
                        _ => Ok(()),
                    }
                })
            }),
            ..WorkerHooks::default()
        };
        let mut h = Harness::with_hooks(64 * MIB, hooks);
        let photo = h.open(1, &path);
        // Each is let finish before the next is asked for, so none is
        // replaced while waiting.
        let ask = |h: &mut Harness, job: Job, n: usize| {
            h.worker.submit(job);
            h.wait("the histogram to start", |_| {
                started.load(Ordering::SeqCst) == n
            });
            thread::sleep(Duration::from_millis(20));
        };
        // The first fails.
        ask(&mut h, histogram_job(&photo, 1, 0), 1);
        // A level the scan doesn't have.
        ask(&mut h, histogram_job(&photo, 2, 9), 2);
        // A photo that has been let go.
        let gone = Job::Histogram {
            photo: 1,
            opening: 1,
            version: 3,
            doc: Arc::clone(photo.state.doc()),
            renderer: Weak::new(),
            level: 0,
        };
        ask(&mut h, gone, 3);
        ask(&mut h, histogram_job(&photo, 4, 0), 4);
        h.wait("the histogram that can be made", |h| {
            histograms_seen(h).contains(&4)
        });
        assert_eq!(histograms_seen(&h), [4]);
    }

    fn rebuild_job(photo: &LoadedPhoto, id: u64, profile: &IccProfile) -> Job {
        Job::Rebuild {
            photo: photo.photo,
            id: RebuildId(id),
            scan: photo.scan.clone(),
            profile: profile.clone(),
            key: photo.state.rebuild_key(),
        }
    }

    #[test]
    fn load_reads_the_stored_edits() {
        use crate::photo_state::ScanMatch;
        use crate::save_queue::SidecarWriter;
        let dir = tempfile::tempdir().unwrap();
        let path = rgb(dir.path(), "a.tif", 600, 400);
        let mut h = Harness::new(64 * MIB);

        let LoadedPhoto {
            mut state, outcome, ..
        } = h.open(1, &path);
        assert_eq!(outcome, OpenOutcome::Fresh);
        assert_eq!(state.photo, 1);

        // Edits saved the way the app saves them.
        state.edit(|doc| doc.geometry = doc.geometry.rotate_cw());
        let request = state.snapshot(None, &h.home.path().join("data"));
        crate::disk_writer::DiskWriter::new()
            .write(&request)
            .unwrap();
        let photo = h.open(2, &path);
        assert_eq!(photo.outcome, OpenOutcome::Loaded);
        assert_eq!(photo.state.doc().geometry.quarter_turns, 1);
        assert_eq!(photo.state.scan_match, ScanMatch::Trusted);
        drop(photo);

        // Edits that exist only in memory are used instead of the disk.
        let mut newer = request.sidecar.clone();
        newer.versions[0].doc.geometry.quarter_turns = 3;
        h.worker.submit(Job::Load {
            token: 3,
            path: path.clone(),
            unsaved: Some(Unsaved {
                sidecar: newer,
                carried: false,
                over: None,
            }),
        });
        let photo = h.loaded(3).unwrap();
        assert_eq!(photo.outcome, OpenOutcome::FromQueue);
        assert_eq!(photo.state.doc().geometry.quarter_turns, 3);
    }

    #[test]
    fn verify_reports_the_hash_or_why_not() {
        let dir = tempfile::tempdir().unwrap();
        let path = rgb(dir.path(), "a.tif", 600, 400);
        let mut h = Harness::new(64 * MIB);
        let photo = h.open(1, &path);
        let expected = photo.scan.source;
        let check = |h: &Harness| {
            h.worker.submit(Job::VerifyScan {
                photo: 1,
                path: path.clone(),
                expected,
            })
        };

        check(&h);
        let hash = hash_source(&path, expected, &AtomicBool::new(false))
            .unwrap()
            .unwrap();
        assert_eq!(h.verified(), Ok(hash));

        // The file is no longer the one that was loaded.
        let mut bytes = fs::read(&path).unwrap();
        bytes.extend_from_slice(b"more");
        fs::write(&path, bytes).unwrap();
        check(&h);
        assert_eq!(h.verified(), Err(VerifyFailure::SourceChanged));

        // The file has gone.
        fs::remove_file(&path).unwrap();
        check(&h);
        assert!(matches!(h.verified(), Err(VerifyFailure::Other(_))));
    }

    #[test]
    fn a_stopped_check_reports_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = rgb(dir.path(), "a.tif", 600, 400);
        let gate = Arc::new(Gate::default());
        let hooks = WorkerHooks {
            before_job: Some({
                let gate = Arc::clone(&gate);
                Arc::new(move |kind, _| {
                    if kind == JobKind::VerifyScan {
                        gate.pass();
                    }
                    Ok(())
                })
            }),
            ..WorkerHooks::default()
        };
        let mut h = Harness::with_hooks(64 * MIB, hooks);
        let photo = h.open(1, &path);

        h.worker.submit(Job::VerifyScan {
            photo: 1,
            path: path.clone(),
            expected: photo.scan.source,
        });
        h.wait("the check to start", |_| gate.arrived() > 0);
        h.worker.cancel_verify();
        gate.open();
        thread::sleep(Duration::from_millis(100));
        h.pump();

        assert!(
            !h.seen
                .iter()
                .any(|done| matches!(done, Done::ScanVerified { .. }))
        );
    }

    #[test]
    fn rebuild_makes_new_levels_for_the_same_pixels() {
        let dir = tempfile::tempdir().unwrap();
        let path = rgb(dir.path(), "a.tif", 1100, 700);
        let mut h = Harness::new(64 * MIB);
        let photo = h.open(1, &path);
        let adobe = IccProfile::adobe_rgb();
        let reduced_bytes: u64 = 3 * (550 * 350 + 275 * 175);

        h.worker.submit(rebuild_job(&photo, 5, &adobe));
        let (id, result) = h.rebuilt();
        let rebuilt = result.unwrap();

        assert_eq!(id, RebuildId(5));
        assert_eq!(rebuilt.scan.id, photo.scan.id);
        assert!(Arc::ptr_eq(&rebuilt.scan.level0, &photo.scan.level0));
        assert_eq!(rebuilt.scan.reduced.built_for, adobe.hash());
        assert_ne!(photo.scan.reduced.built_for, adobe.hash());
        assert_eq!(rebuilt.scan.level_count(), photo.scan.level_count());
        // Old and new levels both exist until the old photo is let go.
        assert_eq!(h.mem.used(), needed(&path) + reduced_bytes);
        drop(photo);
        assert_eq!(h.mem.used(), needed(&path));
    }

    /// A raw negative has no input profile: it is loaded, and its levels
    /// rebuilt, as whole scanner steps (the identity linearizer) and said to
    /// be built for the scanner's values, whatever profile is chosen.
    #[test]
    fn a_raw_negative_is_loaded_and_rebuilt_as_scanner_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("neg.tif");
        std::fs::write(&path, pe_testkit::hdri_raw(1100, 700)).unwrap();
        let mut h = Harness::new(64 * MIB);
        let photo = h.open(1, &path);
        assert_eq!(photo.state.doc().film.scan_type, ScanType::RawNegative);
        assert_eq!(photo.scan.reduced.built_for, SCANNER_LINEAR);
        assert!(photo.scan.level_count() > 1);

        h.worker
            .submit(rebuild_job(&photo, 1, &IccProfile::adobe_rgb()));
        let (_, result) = h.rebuilt();
        let rebuilt = result.unwrap();
        assert_eq!(rebuilt.scan.reduced.built_for, SCANNER_LINEAR);
        // The same whole-step levels either way.
        for (a, b) in photo
            .scan
            .reduced
            .levels
            .iter()
            .zip(&rebuilt.scan.reduced.levels)
        {
            assert_eq!(a.samples, b.samples);
        }
    }

    #[test]
    fn a_rebuild_that_is_replaced_or_stopped_reports_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = rgb(dir.path(), "a.tif", 1100, 700);
        let gate = Arc::new(Gate::default());
        let hooks = WorkerHooks {
            before_job: Some({
                let gate = Arc::clone(&gate);
                Arc::new(move |kind, _| {
                    if kind == JobKind::Rebuild {
                        gate.pass();
                    }
                    Ok(())
                })
            }),
            ..WorkerHooks::default()
        };
        let mut h = Harness::with_hooks(64 * MIB, hooks);
        let photo = h.open(1, &path);

        h.worker
            .submit(rebuild_job(&photo, 1, &IccProfile::adobe_rgb()));
        h.wait("the first rebuild to start", |_| gate.arrived() == 1);
        h.worker
            .submit(rebuild_job(&photo, 2, &IccProfile::prophoto()));
        gate.open();
        let (id, result) = h.rebuilt();
        assert_eq!(id, RebuildId(2));
        assert!(result.is_ok());

        gate.close();
        h.worker
            .submit(rebuild_job(&photo, 3, &IccProfile::adobe_rgb()));
        h.wait("the third rebuild to start", |_| gate.arrived() == 3);
        h.worker.cancel_rebuild();
        gate.open();
        // Everything it held is let go, and nothing is said.
        drop(result);
        h.wait("the rebuild to let go", |h| h.mem.used() == needed(&path));
        thread::sleep(Duration::from_millis(50));
        h.pump();
        assert!(
            !h.seen
                .iter()
                .any(|done| matches!(done, Done::Rebuilt { .. }))
        );
    }

    #[test]
    fn a_rebuild_with_no_memory_fails_and_holds_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = rgb(dir.path(), "a.tif", 1100, 700);
        let mut h = Harness::new(needed(&path));
        let photo = h.open(1, &path);

        h.worker
            .submit(rebuild_job(&photo, 1, &IccProfile::adobe_rgb()));
        let (_, result) = h.rebuilt();

        let message = result.unwrap_err();
        assert!(message.contains("enough memory"), "{message}");
        assert_eq!(h.mem.used(), needed(&path));
    }

    /// Jobs other than tiles run on their own threads, never on the tile
    /// pool's: a tile thread waiting for its own tile's last band takes up
    /// whatever else waits in its pool, and a whole-file check or a rebuild
    /// there would hold the tile (and the drag) until it ended.
    #[test]
    fn other_jobs_never_run_on_the_tile_threads() {
        let dir = tempfile::tempdir().unwrap();
        let path = rgb(dir.path(), "a.tif", 600, 400);
        let profile = dir.path().join("adobe.icc");
        fs::write(&profile, IccProfile::adobe_rgb().bytes()).unwrap();
        let ran_on = Arc::new(Mutex::new(Vec::new()));
        let hooks = WorkerHooks {
            before_job: Some({
                let ran_on = Arc::clone(&ran_on);
                Arc::new(move |kind, _| {
                    let name = thread::current().name().unwrap_or("").to_string();
                    lock(&ran_on).push((kind, name));
                    Ok(())
                })
            }),
            ..WorkerHooks::default()
        };
        let mut h = Harness::with_hooks(64 * MIB, hooks);
        let photo = h.open(1, &path);
        h.worker.submit(Job::VerifyScan {
            photo: 1,
            path: path.clone(),
            expected: photo.scan.source,
        });
        assert!(h.verified().is_ok());
        h.worker.submit(Job::ReadProfile {
            photo: 1,
            request: 1,
            path: profile,
        });
        assert!(h.profile_read().is_ok());
        h.worker.submit(histogram_job(&photo, 0, 0));
        h.take("the histogram", |d| matches!(d, Done::Histogram { .. }));
        // Samples are the pool of other jobs' too (Task 12), and report
        // what they were asked with.
        h.worker.submit(Job::Sample {
            photo: photo.photo,
            opening: 1,
            version: 0,
            doc: Arc::clone(photo.state.doc()),
            tool_use: ToolUse(7),
            seq: 3,
            renderer: Arc::downgrade(&photo.renderer),
            level: 0,
            at: [10, 20],
            purpose: SamplePurpose::CurveMarker(crate::tools::CurveChannel::Master),
        });
        match h.take("the sample", |d| matches!(d, Done::Sampled { .. })) {
            Done::Sampled {
                tool_use,
                seq,
                version,
                purpose,
                trace,
                ..
            } => {
                assert_eq!((tool_use, seq, version), (ToolUse(7), 3, 0));
                assert_eq!(
                    purpose,
                    SamplePurpose::CurveMarker(crate::tools::CurveChannel::Master)
                );
                assert!(trace.levels_in.iter().all(|v| v.is_finite()));
            }
            other => panic!("{other:?}"),
        }
        let ran_on = lock(&ran_on).clone();
        for kind in [
            JobKind::VerifyScan,
            JobKind::ReadProfile,
            JobKind::Histogram,
            JobKind::Sample,
        ] {
            assert!(ran_on.iter().any(|(k, _)| *k == kind), "{kind:?} never ran");
        }
        for (kind, name) in &ran_on {
            assert!(!name.starts_with("tiles-"), "{kind:?} ran on {name}");
        }
    }

    #[test]
    fn read_profile_gives_a_choice_the_document_can_hold() {
        let dir = tempfile::tempdir().unwrap();
        let adobe = IccProfile::adobe_rgb();
        let good = dir.path().join("adobe.icc");
        fs::write(&good, adobe.bytes()).unwrap();
        let garbage = dir.path().join("garbage.icc");
        fs::write(&garbage, [3u8; 500]).unwrap();
        let mut h = Harness::new(MIB);
        let read = |h: &Harness, path: &Path| {
            h.worker.submit(Job::ReadProfile {
                photo: 1,
                request: 1,
                path: path.to_path_buf(),
            })
        };

        read(&h, &good);
        match h.profile_read().unwrap() {
            InputProfileChoice::Custom { name, icc_base64 } => {
                assert!(name.contains("Adobe RGB"), "{name}");
                assert_eq!(STANDARD.decode(&*icc_base64).unwrap(), adobe.bytes());
            }
            other => panic!("{other:?}"),
        }

        read(&h, &garbage);
        assert!(h.profile_read().is_err());
        read(&h, &dir.path().join("missing.icc"));
        let message = h.profile_read().unwrap_err();
        assert!(
            message.starts_with("Couldn't read that profile"),
            "{message}"
        );
    }

    /// Takes finished thumbnails until `want` paths have one.
    fn thumbs_for(h: &mut Harness, want: usize) -> Vec<(PathBuf, Thumb)> {
        let mut got = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(30);
        while got.len() < want {
            got.extend(h.worker.take_thumbs());
            assert!(Instant::now() < deadline, "only {} thumbnails", got.len());
            thread::sleep(Duration::from_millis(2));
        }
        got
    }

    #[test]
    fn thumb_wanted_list_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let paths: Vec<PathBuf> = (1..=40)
            .map(|i| rgb(dir.path(), &format!("s{i}.tif"), 64, 48))
            .collect();
        let mut h = Harness::new(MIB);
        h.worker.pause_thumbs(true);
        h.worker.want_thumbs(&paths[0..20]);
        h.worker.want_thumbs(&paths[29..40]);
        h.worker.pause_thumbs(false);
        let got = thumbs_for(&mut h, 11);
        thread::sleep(Duration::from_millis(50));
        let late = h.worker.take_thumbs();
        assert!(late.is_empty(), "{} more", late.len());
        let mut made: Vec<&PathBuf> = got.iter().map(|(p, _)| p).collect();
        made.sort();
        let mut wanted: Vec<&PathBuf> = paths[29..40].iter().collect();
        wanted.sort();
        assert_eq!(made, wanted);
        assert!(got.iter().all(|(_, t)| matches!(t, Thumb::Ready { .. })));
    }

    #[test]
    fn display_profile_is_read_off_the_ui_thread() {
        let mut h = Harness::new(MIB);
        let p3 = IccProfile::display_p3();
        h.worker.submit(Job::DisplayProfile {
            monitor: MonitorId(7),
            source: ProfileSource::Bytes(p3.bytes().to_vec()),
        });
        match h.take("the display profile", |d| {
            matches!(d, Done::DisplayProfile { .. })
        }) {
            Done::DisplayProfile { monitor, read } => {
                assert_eq!(monitor, MonitorId(7));
                assert_eq!(read.profile, p3);
                assert_eq!(read.fell_back, None);
            }
            _ => unreachable!(),
        }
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
