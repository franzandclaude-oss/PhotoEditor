//! Every rule about what happens when. No window, no egui.
//!
//! The window turns input into [`Action`]s, calls [`Session::pump`] each
//! frame and draws [`Session::view`]. It makes **no** decisions about
//! saving, leaving, closing, reloading, rebuilding or memory: those are all
//! here, where the worker, the save queue and the open photo meet, so that
//! tests can drive the very code the app runs.
//!
//! The rules, briefly:
//!
//! - **Saving.** 500 ms after the last change, and at once when the photo
//!   is left, the save queue is handed a complete snapshot. Only if the
//!   edits are trusted to belong to the scan and the photo is not
//!   read-only.
//! - **Leaving.** Opening another photo and closing the window go through
//!   one gate ([`may_leave`]). A photo that has passed it is *frozen* (view
//!   only) until the next one lands, so nothing can be changed and then
//!   dropped unsaved.
//! - **Reload** drops nothing: unsaved changes are copied into a slot of
//!   the session's own and laid over the reopened photo, where they wait
//!   for the user's answer.
//! - **Closing** waits for every healthy save, and asks about anything that
//!   cannot be saved.

use crate::autosave::Debounce;
use crate::dirs::AppDirs;
use crate::display_profile::{DisplayProfileRead, MonitorId};
use crate::drag::DragToken;
use crate::export::folder_memory::{FolderMemory, RollSetting};
use crate::exports::{QueueAnswer, queue_answer};
use crate::photo_state::{
    Doubt, EditsWait, Leave, OpenOutcome, PhotoState, RebuildAction, RebuildState, Resolution,
    ScanMatch, Unsaved, may_leave,
};
use crate::save_queue::{PreviewSource, QueueStatus, SaveAck, SaveFailure, SaveQueue};
use crate::settings_presets::{Group, GroupValues};
use crate::tools::{LiveToolUse, SamplePurpose, ScannerSample, ToolUse};
use crate::worker::{Done, ExportFailure, Job, LoadedPhoto, PhotoId, VerifyFailure, Worker};
use pe_color::IccProfile;
use pe_engine::{
    AutoMode, AutoResult, Conversion, Destination, DestinationNow, EditDoc, EngineError,
    ExportSpec, FilmSetup, Histogram, InputProfileChoice, Notice, Renderer, Scan, ScanMemory,
    ScanType, TileCache, ToneTrace, check_export, resolve_effective_input_profile,
    resolve_input_profile,
};
use pe_io::{Channels, ExportMeta};
use pe_sidecar::Sidecar;
use std::collections::VecDeque;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

mod presets;
pub use presets::{PresetsView, PreviousPhoto};

/// How long after the last change a save is submitted.
const AUTOSAVE_DELAY: Duration = Duration::from_millis(500);

/// Something the user did.
pub enum Action {
    Open(PathBuf),
    CancelLoad,
    Edit(Box<dyn FnOnce(&mut EditDoc)>),
    /// The mouse went down on a slider or handle: a drag starts (B4).
    StartDrag(DragToken),
    /// One step of a drag: these collapse into one undo step until
    /// `EndDrag`.
    EditDrag {
        token: DragToken,
        tag: &'static str,
        edit: Box<dyn FnOnce(&mut EditDoc)>,
    },
    EndDrag(DragToken),
    /// An image tool is chosen: an eyedropper, the curve marker or a curve
    /// point (Task 12). A use of the same purpose that was live ends.
    BeginToolUse(SamplePurpose),
    /// One use of a tool ends: a curve point's release, a channel change,
    /// the pointer leaving the image.
    EndToolUse(ToolUse),
    /// Esc, or any other tool: every use of an image tool ends.
    EndImageTools,
    /// A press on the photo for a live use of a tool: sample there. The
    /// reply is an [`Effect::Sampled`], if it is still wanted when it
    /// comes.
    Sample {
        tool_use: ToolUse,
        purpose: SamplePurpose,
        level: u8,
        at: [u32; 2],
    },
    /// A conversion eyedropper turned a point down: say why on the top bar
    /// (Task 11). Not an edit; the news stays until the user does
    /// something else.
    Refused(&'static str),
    Undo,
    Redo,
    AddVersion(String),
    RenameVersion(usize, String),
    DeleteVersion(usize),
    SwitchVersion(usize),
    SetExportMeta(ExportMeta),
    /// Use a colour profile from a file as the input profile.
    ChooseProfileFile(PathBuf),
    /// An answer to a banner: `KeepEdits`, `StartAgain`, `UseOrphan` or
    /// `IgnoreOrphan`.
    Resolve(Resolution),
    DiscardUnsaved,
    /// Open the same scan again from the file as it is now. Also *Try
    /// again* where a photo's edits file could not be used.
    Reload,
    RetryFailedSaves,
    RetryRebuild,
    RequestClose,
    /// *Close without saving*, after the dialog.
    CloseAnyway,
    /// The user thought better of closing.
    CancelClose,
    /// Say what is at `dest` before exporting there, making `folder` first
    /// (S2-F1): the export window's file work, done by the worker. The
    /// answer comes back as [`Effect::DestinationChecked`].
    CheckDestination {
        folder: PathBuf,
        dest: PathBuf,
    },
    /// Export the open photo (Task 16).
    Export(ExportRequest),
    /// *Replace* in the top bar, for an export whose destination changed
    /// after it was chosen (S2-F1): check it again, then export.
    ReplaceAgain,
    /// *Cancel* there: that export is dropped.
    CancelReplaceAgain,
    /// Stop the running export and drop those waiting.
    CancelExports,
    /// The last export's result has been seen.
    DismissExportResult,
    /// Ask for the list of saved settings (Task 18); the answer lands in
    /// [`SessionView::presets`].
    ListPresets,
    /// Save the `groups` of the open photo's tone as a preset called `name`
    /// (never replacing one that is there).
    SavePreset {
        name: String,
        groups: Vec<Group>,
    },
    /// Put a preset's groups into the open photo, as one undo step named
    /// `apply settings`.
    ApplySettings(GroupValues),
    /// The Curves menu: put only the curves of a preset into the open
    /// photo, as one undo step named `curve preset` (call C11).
    ApplyCurvePreset(GroupValues),
    /// Put these groups of the previous photo's tone into the open photo,
    /// as one undo step named `copy from previous`.
    CopyFromPrevious(Vec<Group>),
    /// Auto pressed again (Task 8, call C11): the base and the points are
    /// worked out again, exposure, contrast and the balances kept. One
    /// undo step named `auto conversion`. Edits wait meanwhile.
    AutoAgain,
    /// Detect (Task 8): only the film base is worked out again. One undo
    /// step named `detect base`. Edits wait meanwhile.
    DetectBase,
    /// *Use for this roll* (Task 10, call C6): this conversion becomes the
    /// folder's roll setting, one write of the folder memory. Not an edit:
    /// nothing is undoable. Turned away while Auto works.
    UseForRoll,
}

/// An export the user asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportRequest {
    pub spec: ExportSpec,
    /// The details as filled in, stored with the photo and its folder.
    pub details: ExportMeta,
    /// Whether to write the details into the file.
    pub include_details: bool,
    pub dest: PathBuf,
    /// What the user agreed to at `dest` when choosing it (S2-F1).
    pub expected: Destination,
}

/// Where exporting stands, for the window.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ExportStatus {
    /// An export is running, and how far along it is.
    pub running: Option<f32>,
    /// How many wait behind it.
    pub queued: usize,
    /// The last one's result, until dismissed: where it went, or why not.
    pub last: Option<Result<PathBuf, String>>,
    /// An export whose destination changed after it was chosen, waiting
    /// for *Replace* or *Cancel* (S2-F1).
    pub confirm_again: Option<AskingAgain>,
    /// Exports asked about again that were dropped without being made
    /// (their photo closed, or exports cancelled), until dismissed. Kept
    /// apart from `last`, so that it never hides an export that was saved.
    pub not_exported: Option<String>,
}

/// The question in the top bar about an export whose destination changed
/// after it was chosen (S2-F1).
#[derive(Clone, Debug, PartialEq)]
pub struct AskingAgain {
    pub dest: PathBuf,
    /// The question, as shown.
    pub text: String,
}

/// The top-bar question for `dest`. `agreed_to_replace`: the user had
/// agreed to replace a file there; otherwise the name was free when chosen.
pub fn ask_again_text(dest: &Path, agreed_to_replace: bool) -> String {
    let name = file_name(dest);
    match agreed_to_replace {
        true => format!("{name} changed since you chose to replace it. Replace it now?"),
        false => format!("A file called {name} appeared before the export started. Replace it?"),
    }
}

/// Says that the exports to `dests` weren't made, and `why`: one by name,
/// several counted and named.
fn not_exported_text(dests: &[PathBuf], why: &str) -> String {
    let names: Vec<String> = dests.iter().map(|d| file_name(d)).collect();
    match names.as_slice() {
        [one] => format!("{one} wasn't exported: {why}."),
        _ => format!(
            "{} exports ({}) weren't exported: {why}.",
            names.len(),
            names.join(", ")
        ),
    }
}

/// The file name of `path`, for messages.
fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

impl fmt::Debug for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Action::Open(path) => return write!(f, "Open({path:?})"),
            Action::CancelLoad => "CancelLoad",
            Action::Edit(_) => "Edit",
            Action::StartDrag(_) => "StartDrag",
            Action::EditDrag { .. } => "EditDrag",
            Action::EndDrag(_) => "EndDrag",
            Action::BeginToolUse(_) => "BeginToolUse",
            Action::EndToolUse(_) => "EndToolUse",
            Action::EndImageTools => "EndImageTools",
            Action::Sample { .. } => "Sample",
            Action::Refused(_) => "Refused",
            Action::Undo => "Undo",
            Action::Redo => "Redo",
            Action::AddVersion(_) => "AddVersion",
            Action::RenameVersion(..) => "RenameVersion",
            Action::DeleteVersion(_) => "DeleteVersion",
            Action::SwitchVersion(_) => "SwitchVersion",
            Action::SetExportMeta(_) => "SetExportMeta",
            Action::ChooseProfileFile(_) => "ChooseProfileFile",
            Action::Resolve(resolution) => return write!(f, "Resolve({resolution:?})"),
            Action::DiscardUnsaved => "DiscardUnsaved",
            Action::Reload => "Reload",
            Action::RetryFailedSaves => "RetryFailedSaves",
            Action::RetryRebuild => "RetryRebuild",
            Action::RequestClose => "RequestClose",
            Action::CloseAnyway => "CloseAnyway",
            Action::CancelClose => "CancelClose",
            Action::CheckDestination { .. } => "CheckDestination",
            Action::Export(_) => "Export",
            Action::ReplaceAgain => "ReplaceAgain",
            Action::CancelReplaceAgain => "CancelReplaceAgain",
            Action::CancelExports => "CancelExports",
            Action::DismissExportResult => "DismissExportResult",
            Action::ListPresets => "ListPresets",
            Action::SavePreset { .. } => "SavePreset",
            Action::ApplySettings(_) => "ApplySettings",
            Action::ApplyCurvePreset(_) => "ApplyCurvePreset",
            Action::CopyFromPrevious(_) => "CopyFromPrevious",
            Action::AutoAgain => "AutoAgain",
            Action::DetectBase => "DetectBase",
            Action::UseForRoll => "UseForRoll",
        };
        f.write_str(name)
    }
}

/// Something the window must do.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Repaint,
    CloseWindow,
    /// The colour profile of `monitor`'s screen has been read (Task 13c).
    /// The window decides whether it is still wanted.
    DisplayProfileRead {
        monitor: MonitorId,
        read: DisplayProfileRead,
    },
    /// What is at `dest`, as asked by [`Action::CheckDestination`] for the
    /// open photo (S2-F1); whether a `.replaced` name is left (S2-F3).
    DestinationChecked {
        dest: PathBuf,
        result: Result<DestinationNow, String>,
        room_to_keep: bool,
    },
    /// A sample from the picture that is still wanted (Task 12): for the
    /// window to turn into an edit, against the document as it is then.
    Sampled {
        purpose: SamplePurpose,
        trace: ToneTrace,
        /// The scanner product, for the conversion eyedroppers.
        scanner: Option<Box<ScannerSample>>,
    },
}

/// What a close request should do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseStep {
    CloseNow,
    Wait,
    AskUnsaved,
    AskExports,
}

/// Pure: what a close request should do next.
///
/// `leave` is the gate's answer for the open photo, after anything that
/// could be submitted has been. *Close without saving* (`close_anyway`)
/// gives up the open photo's unsaved changes, carried edits and snapshots
/// held after failing; it never abandons a healthy save.
pub fn close_step(
    leave: Leave,
    carried_edits_held: bool,
    queue: &QueueStatus,
    exports_active: bool,
    close_anyway: bool,
) -> CloseStep {
    if !close_anyway {
        match leave {
            Leave::WaitForCheck => return CloseStep::Wait,
            Leave::NeedsDecision => return CloseStep::AskUnsaved,
            Leave::Yes | Leave::SubmitThenYes => {}
        }
        if carried_edits_held {
            return CloseStep::AskUnsaved;
        }
    }
    if exports_active {
        return CloseStep::AskExports;
    }
    if queue.busy {
        return CloseStep::Wait;
    }
    if !close_anyway && !queue.failed.is_empty() {
        return CloseStep::AskUnsaved;
    }
    CloseStep::CloseNow
}

/// Why the last action was not carried out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Another photo is being opened: this one is view-only until it lands.
    Frozen,
    /// The open photo has unsaved changes that need an answer first.
    NeedsDecision,
    /// Unsaved changes are being held over a reload: *Try again* or
    /// *Discard them* first.
    CarriedHeld,
    /// Nothing is open, or the action does not fit what is.
    NotNow,
    /// The edits would become too large to save. Nothing was changed.
    TooLarge,
    /// Auto is working out the conversion: edits wait (Task 8, call C10).
    Working,
    /// A conversion eyedropper turned a point down, and says why (Task 11).
    Dropper(&'static str),
    /// Part of a preset or a copy did not fit this photo and was left out;
    /// the rest was applied (Task 13).
    Preset(&'static str),
}

/// Something the user is told above the picture.
#[derive(Clone, Debug, PartialEq)]
pub enum Banner {
    /// Whether the edits belong to this scan is in doubt.
    Doubt(Doubt),
    /// The edits file cannot be used; nothing will be saved.
    ReadOnly(String),
    RecoveredFromBackup,
    OtherEditsIgnored,
    SavedInFallback,
    /// Some edits could not be saved; listed in the queue's status.
    SaveFailed,
    RebuildFailed(String),
    LoadFailed(String),
    /// Unsaved changes are being held over a reload that did not finish.
    CarriedHeld(String),
    ProfileRefused(String),
    /// The stored input profile can't be used with this scan; the scan's
    /// own (or an assumed one) is used meanwhile. The choice is unchanged.
    StoredProfileUnusable,
}

impl Banner {
    /// The sentence shown.
    pub fn text(&self) -> String {
        match self {
            Banner::Doubt(Doubt::FingerprintDiffers | Doubt::HashDiffers) => {
                "This scan may not be the one these edits were made for.".into()
            }
            Banner::Doubt(Doubt::NoBaseline) => {
                "These edits have no record of which scan they belong to.".into()
            }
            Banner::Doubt(Doubt::CouldNotCheck) => {
                "Couldn't check that these edits belong to this scan.".into()
            }
            Banner::Doubt(Doubt::EditsDamaged) => {
                "The edits file is damaged and there is no backup.".into()
            }
            Banner::Doubt(Doubt::OrphanOffered) => {
                "Edits were found for this photo under a different name.".into()
            }
            Banner::Doubt(Doubt::SourceChangedSinceOpen) => {
                "This scan file has changed on disk since it was opened.".into()
            }
            Banner::Doubt(Doubt::CarriedOver) => "The scan file changed while this photo was \
                 open. Your unsaved changes were made on the earlier version."
                .into(),
            Banner::ReadOnly(why) => {
                format!("Couldn't use this photo's edits file ({why}). Nothing will be saved.")
            }
            Banner::RecoveredFromBackup => {
                "The edits file was damaged. The last good copy was restored.".into()
            }
            Banner::OtherEditsIgnored => "Other edits for this photo exist in the app's own \
                 folder. They aren't used, and will be set aside (kept, not deleted) when this \
                 photo is next saved."
                .into(),
            Banner::SavedInFallback => "This folder can't be written to, so your edits are \
                 being kept in the app's own folder instead."
                .into(),
            Banner::SaveFailed => "Some edits could not be saved.".into(),
            Banner::RebuildFailed(why) => format!(
                "Couldn't refresh the zoomed-out view ({why}). The picture below 100% may be \
                 very slightly off; 100% and exports are exact."
            ),
            Banner::LoadFailed(why) => why.clone(),
            Banner::CarriedHeld(why) => why.clone(),
            Banner::ProfileRefused(why) => why.clone(),
            Banner::StoredProfileUnusable => "The colour profile saved with these edits \
                 can't be used with this scan, so the scan's own profile is used for now. \
                 Choose a profile to replace it."
                .into(),
        }
    }
}

/// The open photo, for drawing.
#[derive(Debug)]
pub struct PhotoView<'a> {
    pub state: &'a PhotoState,
    pub scan: &'a Scan,
    pub renderer: &'a Arc<Renderer>,
    pub outcome: &'a OpenOutcome,
    /// View-only: another photo is being opened.
    pub frozen: bool,
    /// The reduced levels are being rebuilt.
    pub rebuilding: bool,
    /// Goes up whenever the renderer is replaced.
    pub generation: u64,
    /// Why the scan is shown the way it is, when its profile was assumed
    /// or it is a raw negative. Shown as a badge in the top bar.
    pub notice: Option<Notice>,
    /// An autosave is waiting to go: the window must look again soon, or
    /// it will not fire.
    pub autosave_armed: bool,
    /// What the app remembers about the scan's folder.
    pub remembered: &'a FolderMemory,
    pub histogram: Option<&'a ShownHistogram>,
    /// The drag in progress, if any (Task 11).
    pub drag: Option<DragToken>,
    /// The uses of image tools that are live (Task 12).
    pub tool_uses: Vec<LiveToolUse>,
    /// Auto is working for this photo (Task 8): edits wait. `Start` shows
    /// "Working out the conversion…" over the grey of the empty viewer;
    /// the others leave the picture and say it in the panel.
    pub working: Option<AutoMode>,
    /// The session's own badges about the conversion (Task 8): the base
    /// was estimated, Auto could not measure, or an Auto pressed again
    /// failed.
    pub badges: Vec<String>,
}

/// The histogram to draw, and whether it is of the document on screen.
#[derive(Clone, Copy, Debug)]
pub struct ShownNow<'a> {
    pub histogram: &'a Histogram,
    /// Of this very document. When not, it is the last one made for this
    /// photo and version, and the panel draws it dimmed until the new one
    /// comes.
    pub current: bool,
}

impl PhotoView<'_> {
    /// The histogram to draw (Task 11): the kept one. Full strength while
    /// it is of this photo, opening, version and document as they are now
    /// (`current`); after an edit, dimmed until the edited document's own
    /// has been made. Never one of another photo or version.
    pub fn shown_histogram(&self) -> Option<ShownNow<'_>> {
        let shown = self.histogram?;
        let of = &shown.of;
        // Another photo's or version's is never drawn. The same photo and
        // version, but not the document or opening now on screen, is
        // stale: drawn dimmed.
        if of.photo != self.state.photo || of.version != self.state.current_version() {
            return None;
        }
        let current = of.opening == self.generation && Arc::ptr_eq(&of.doc, self.state.doc());
        Some(ShownNow {
            histogram: &shown.histogram,
            current,
        })
    }

    /// The Levels panel's graph: the kept histogram of the picture going
    /// into Levels (Ste, 17 November). As `shown_histogram`, but current
    /// whenever the document on screen sends the same picture into Levels
    /// (`EditDoc::same_levels_input`), so a Levels, Curves or saturation
    /// edit, and a whole Levels drag, leave it at full strength: those
    /// change nothing it counts. Never one of another photo or version.
    pub fn shown_levels_histogram(&self) -> Option<ShownNow<'_>> {
        let shown = self.histogram?;
        let of = &shown.of;
        if of.photo != self.state.photo || of.version != self.state.current_version() {
            return None;
        }
        let now = self.state.doc();
        let current = of.opening == self.generation
            && (Arc::ptr_eq(&of.doc, now) || of.doc.same_levels_input(now));
        Some(ShownNow {
            histogram: &shown.levels_input,
            current,
        })
    }

    /// The Curves panel's graph: the kept histogram of the picture going
    /// into Curves (Task 13). As `shown_levels_histogram`, but current
    /// whenever the document on screen sends the same picture into Curves
    /// (`EditDoc::same_curves_input`): a Curves or saturation edit, and a
    /// whole curve drag, leave it at full strength, while a Levels edit
    /// makes it stale. Never one of another photo or version.
    pub fn shown_curves_histogram(&self) -> Option<ShownNow<'_>> {
        let shown = self.histogram?;
        let of = &shown.of;
        if of.photo != self.state.photo || of.version != self.state.current_version() {
            return None;
        }
        let now = self.state.doc();
        let current = of.opening == self.generation
            && (Arc::ptr_eq(&of.doc, now) || of.doc.same_curves_input(now));
        Some(ShownNow {
            histogram: &shown.curves_input,
            current,
        })
    }
}

/// What a histogram is of (Task 10): the photo, its opening (the photo's
/// own generation, which a rebuild of the reduced levels moves on), the
/// version, the document and the level counted (the fit view's, B7).
#[derive(Clone, Debug)]
pub struct HistogramFor {
    pub photo: PhotoId,
    pub opening: u64,
    pub version: usize,
    pub doc: Arc<EditDoc>,
    pub level: u8,
}

impl HistogramFor {
    /// The same histogram: the same photo, opening, version and level,
    /// and the very same document.
    pub fn same(&self, other: &HistogramFor) -> bool {
        self.photo == other.photo
            && self.opening == other.opening
            && self.version == other.version
            && Arc::ptr_eq(&self.doc, &other.doc)
            && self.level == other.level
    }
}

/// The newest histogram of the open photo (Task 10), kept for the Levels
/// panel (Task 11), with what it is of, so the panel can tell whether it is
/// the current one.
#[derive(Debug)]
pub struct ShownHistogram {
    pub of: HistogramFor,
    /// The final picture's: the histogram at the top of the panel.
    pub histogram: Box<Histogram>,
    /// The picture going into Levels: the Levels panel's graph (Ste, 17
    /// November), which stays put under the handles as they move.
    pub levels_input: Box<Histogram>,
    /// The picture going into Curves: the Curves panel's graph (Task 13),
    /// which stays put behind the curve as its points move.
    pub curves_input: Box<Histogram>,
}

/// Everything the window draws from.
#[derive(Debug)]
pub struct SessionView<'a> {
    pub photo: Option<PhotoView<'a>>,
    /// The scan being opened, and how far along it is.
    pub loading: Option<(&'a Path, f32)>,
    pub banners: Vec<Banner>,
    /// A close has been asked for, and this is where it stands.
    pub close: Option<CloseStep>,
    pub refusal: Option<Refusal>,
    pub queue: QueueStatus,
    /// "Checking this scan…": a request is waiting for the check.
    pub waiting_for_check: bool,
    pub exports: ExportStatus,
    /// Saved settings and the previous photo (Task 18).
    pub presets: PresetsView<'a>,
}

/// Exports: the one running and those waiting behind it, all from the
/// same opening (Task 16); those whose destination changed while they
/// waited, until answered (S2-F1); and the destination checks asked for.
#[derive(Default)]
struct Exports {
    running: Option<RunningExport>,
    waiting: VecDeque<(PhotoId, ExportJob, Destination)>,
    last: Option<Result<PathBuf, String>>,
    next_id: u64,
    /// Asked again in the top bar, the first one shown. Each keeps the
    /// document as it was when the export was asked for (B6), but not the
    /// scan: only while its photo is the one open.
    asking: VecDeque<AskAgain>,
    /// The export window's newest destination check: its token and the
    /// destination. An older one's answer is dropped.
    window_check: Option<(u64, PathBuf)>,
    next_check: u64,
    /// Answers for the window, handed over at the next pump.
    checked: Vec<Effect>,
    /// Questions dropped without an export, until dismissed.
    not_exported: Option<String>,
}

impl Exports {
    fn active(&self) -> bool {
        self.running.is_some() || !self.waiting.is_empty()
    }
}

/// What an export is of, without the scan: kept so that it can be asked
/// for again with the document as it was (S2-F1, B6).
#[derive(Clone)]
struct Held {
    doc: Arc<EditDoc>,
    spec: ExportSpec,
    meta: Option<ExportMeta>,
    dest: PathBuf,
}

/// An export waiting its turn. Level 0 only, shared, never copied (R2-B4).
struct ExportJob {
    renderer: Arc<Renderer>,
    scan: Scan,
    held: Held,
}

impl ExportJob {
    /// The export of `held` from `scan`, the open photo's.
    fn new(scan: &Scan, cache: &Arc<TileCache>, held: Held) -> Self {
        let scan = scan.level0_only();
        let renderer = Arc::new(Renderer::new(scan.clone(), Arc::clone(cache)));
        ExportJob {
            renderer,
            scan,
            held,
        }
    }

    fn into_job(self, id: u64, expected: Destination) -> Job {
        Job::Export {
            id,
            renderer: self.renderer,
            scan: self.scan,
            doc: self.held.doc,
            spec: self.held.spec,
            meta: self.held.meta,
            dest: self.held.dest,
            expected,
        }
    }
}

/// The export running: only the worker holds its scan.
struct RunningExport {
    id: u64,
    photo: PhotoId,
    progress: f32,
    held: Held,
    /// The user had agreed to replace a file at its destination.
    agreed_to_replace: bool,
}

/// An export refused because its destination changed after it was chosen
/// (S2-F1). `check`: the token of the check *Replace* started, if any.
struct AskAgain {
    photo: PhotoId,
    held: Held,
    agreed_to_replace: bool,
    check: Option<u64>,
}

struct OpenPhoto {
    scan: Scan,
    renderer: Arc<Renderer>,
    state: PhotoState,
    outcome: OpenOutcome,
    notice: Option<Notice>,
    /// The choices `notice` was worked out for: the input profile and the
    /// scan type are what decide it.
    notice_for: (InputProfileChoice, ScanType),
    /// What the app remembers about the scan's folder.
    remembered: FolderMemory,
    rebuild: RebuildState,
    rebuild_error: Option<String>,
    debounce: Debounce,
    /// The revision the autosave's wait was last started for.
    armed: u64,
    frozen: bool,
    /// The newest revision handed to the save queue.
    submitted: u64,
    /// A check of the scan has been asked for and not yet answered.
    checking: bool,
    saved_in_fallback: bool,
    profile_error: Option<String>,
    /// The profile file being read for the user's newest choice, if any.
    profile_request: Option<ProfileRequest>,
    /// *Close without saving*: its unsaved changes have been given up.
    abandoned: bool,
    generation: u64,
    /// The newest histogram that was current when it came (Task 10). It
    /// stays until a newer current one replaces it: one that can't be
    /// made leaves it as it is.
    histogram: Option<ShownHistogram>,
    /// The histogram asked for last, until its reply comes (used or
    /// dropped). One that can't be made sends none, so it stays asked: it
    /// isn't asked for again until another has been.
    histogram_asked: Option<HistogramFor>,
    /// The drag in progress, if any (Task 11, B4): the one `EditDrag` and
    /// `EndDrag` are taken from. It goes with the photo.
    drag: Option<DragToken>,
    /// The uses of image tools that are live (Task 12): they go with the
    /// photo, and each ends as its purpose says.
    tool_uses: Vec<LiveUse>,
    /// Auto is working for the current version: edits wait.
    starting: Option<Starting>,
    /// An Auto pressed again that could not measure, and the version it was
    /// for: said in the top bar while that version is shown, until the
    /// next one.
    auto_note: Option<(usize, String)>,
    /// *Use for this roll* was pressed for this version's document: said in
    /// the top bar while that document is on screen.
    roll_note: Option<(usize, Arc<EditDoc>)>,
}

/// The wait for Auto (stage 3, Task 8): while it is set, edits wait. Owned
/// by `(photo, opening, version, request)` and the document it was asked
/// for (rule R3): only that owner's answer, or that owner being cancelled,
/// ends it. Switching version or photo, freezing, or any change of the
/// document cancels the owner; coming back starts a new one with a new
/// request.
struct Starting {
    version: usize,
    doc: Arc<EditDoc>,
    mode: AutoMode,
    /// `(opening, request)` once asked of the worker. Not asked while the
    /// reduced levels are being rebuilt (a scan-type change): Auto reads
    /// them, and until the rebuild lands they are the developed scan's.
    asked: Option<(u64, u64)>,
}

/// A live use of an image tool, and the order of its samples (S2-M3).
struct LiveUse {
    live: LiveToolUse,
    /// The number the next sample asked for gets. Only the reply to the
    /// newest sample asked for counts (decision 101).
    next_seq: u64,
}

/// A reply to a sample, taken in by the worker's results and judged only
/// when the pump is over (decision 101): nothing a later result of the same
/// pump does to the document, the photo or the tool use can then be missed.
struct PendingSample {
    photo: PhotoId,
    opening: u64,
    version: usize,
    doc: Arc<EditDoc>,
    tool_use: ToolUse,
    seq: u64,
    purpose: SamplePurpose,
    trace: ToneTrace,
    scanner: Option<Box<ScannerSample>>,
}

/// A profile file the user chose, being read. Its result is used only if
/// it is still this one, the same version is current, and the version's
/// profile has not been changed some other way in the meantime.
struct ProfileRequest {
    token: u64,
    version: usize,
    profile_before: InputProfileChoice,
}

struct Loading {
    token: u64,
    path: PathBuf,
    /// Carrying edits over a reload.
    reload: bool,
    /// Opening the previous photo again after a load that failed.
    reopening_previous: bool,
    /// The photo that was open was let go to make room: its scan.
    released: Option<PathBuf>,
    fraction: f32,
}

/// Unsaved changes copied out of a photo that is being reloaded.
struct Carried {
    scan: PathBuf,
    sidecar: Sidecar,
    /// Why they are still here, when a reload has not taken them.
    held_because: Option<String>,
    /// The open photo still holds these same changes: they were copied
    /// from it for the reload under way. False once they are held apart
    /// from it (over a read-only photo, or after it was let go), when this
    /// is the only copy (IH-1).
    in_open_photo: bool,
}

fn channels_of(scan: &Scan) -> Channels {
    match scan.level0.channels {
        1 => Channels::Gray,
        _ => Channels::Rgb,
    }
}

/// The profile the open photo is drawn with under `doc`: the renderer's,
/// which lets a stored choice this scan cannot use give way to `Auto`, as
/// opening does (R5-M2).
fn shown_profile(renderer: &Renderer, doc: &EditDoc) -> Result<IccProfile, String> {
    renderer
        .effective_input_profile(doc)
        .map(|(profile, _)| profile)
        .map_err(|err| err.to_string())
}

/// The conversion a raw negative starts with (Task 8, call C6): Auto's, or
/// for special film (souped, redscaled, cross-processed: Auto found the
/// base only) the roll setting if it fits the film, ticks and channel
/// count, whole, base included.
fn starting_conversion(open: &OpenPhoto, answer: AutoResult) -> Conversion {
    let doc = open.state.doc();
    if doc.film.colour_intended()
        && let Some(roll) = open
            .remembered
            .roll
            .as_ref()
            .filter(|roll| roll.fits(&doc.film, open.scan.level0.channels))
    {
        return Conversion {
            base_from: roll.conversion.base_from.as_rolled(),
            ..roll.conversion.clone()
        };
    }
    answer.conversion
}

/// What decides the notice: the document's input profile and scan type.
fn notice_key(state: &PhotoState) -> (InputProfileChoice, ScanType) {
    let doc = state.doc();
    (doc.input_profile.clone(), doc.film.scan_type)
}

impl OpenPhoto {
    /// Ends every use of an image tool: its replies are no longer wanted.
    fn end_tool_uses(&mut self) {
        self.tool_uses.clear();
    }

    /// Ends the open drag, if there is one: what it did stays as one undo
    /// step, and its token is no longer taken.
    fn end_drag(&mut self) {
        if self.drag.take().is_some() {
            self.state.end_drag();
        }
    }

    /// The session's badges about the conversion: from what is stored (so
    /// they come back with the photo), and the note of a failed Auto
    /// pressed again.
    fn conversion_badges(&self) -> Vec<String> {
        let mut badges = crate::notices::conversion_badges(self.state.doc());
        // Once: a default base already says it (`conversion_badges`).
        if let Some((version, note)) = &self.auto_note
            && *version == self.state.current_version()
            && !badges.contains(note)
        {
            badges.push(note.clone());
        }
        if let Some((version, doc)) = &self.roll_note
            && *version == self.state.current_version()
            && Arc::ptr_eq(doc, self.state.doc())
        {
            badges.push(crate::notices::ROLL_SAVED_TEXT.to_string());
        }
        badges
    }

    /// Works the notice out again when the choices that decide it have
    /// changed (an edit, an undo, a version switch): a profile the user
    /// chose is not "assumed", and a scan marked as a raw negative says so.
    fn update_notice(&mut self) {
        let key = notice_key(&self.state);
        if key == self.notice_for {
            return;
        }
        let resolved = resolve_effective_input_profile(
            &self.scan.meta,
            channels_of(&self.scan),
            self.state.doc(),
        );
        // A profile that can't be used at all leaves the notice as it was;
        // drawing reports that problem itself.
        if let Ok((_, notice, _)) = resolved {
            self.notice = notice;
        }
        self.notice_for = key;
    }
}

/// Whether `doc`'s profile can be used with `scan` as it is: the check for a
/// choice being made, which is refused, not replaced, if it cannot.
fn profile_for(scan: &Scan, doc: &EditDoc) -> Result<IccProfile, String> {
    resolve_input_profile(&scan.meta, channels_of(scan), doc)
        .map(|(profile, _)| profile)
        .map_err(|err| err.to_string())
}

/// "Couldn't open a.tif (why)." The reason's own full stop is dropped, so
/// the sentence does not end ".).".
fn couldnt_open(name: &str, why: &str) -> String {
    format!("Couldn't open {name} ({}).", why.trim_end_matches('.'))
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// See the module's description.
pub struct Session {
    worker: Worker,
    queue: SaveQueue,
    cache: Arc<TileCache>,
    mem: Arc<ScanMemory>,
    dirs: AppDirs,
    open: Option<OpenPhoto>,
    loading: Option<Loading>,
    carried: Option<Carried>,
    /// An `Open` that is waiting for the scan check to finish.
    pending_open: Option<PathBuf>,
    /// A close has been asked for; `true` after *Close without saving*.
    closing: Option<bool>,
    close_step: Option<CloseStep>,
    load_error: Option<String>,
    refusal: Option<Refusal>,
    next_token: u64,
    next_drag: u64,
    next_generation: u64,
    next_profile_request: u64,
    /// How many profile reads have come back, used or not.
    profile_results: u64,
    /// How many histograms have come back, used or not.
    histogram_results: u64,
    /// How many samples have come back, used or not.
    sample_results: u64,
    /// How many Auto answers have come back, used or not.
    auto_results: u64,
    /// The numbers tool uses are given.
    next_tool_use: u64,
    /// Samples that are still wanted, for the window at the next pump.
    sampled: Vec<PendingSample>,
    /// The numbers Auto's requests are given: unique in the session.
    next_auto_request: u64,
    /// Orders the folder-memory writes.
    next_folder_write: u64,
    exports: Exports,
    /// Display profiles read by the worker, for the window.
    display_reads: Vec<(MonitorId, DisplayProfileRead)>,
    /// Tests: `Some(None)` saves without a preview, `Some(Some(p))` makes
    /// the preview with profile `p`.
    preview_override: Option<Option<IccProfile>>,
    /// Saved settings, and the previous photo (Task 18).
    presets: presets::Presets,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("open", &self.open.as_ref().map(|p| &p.state.scan_path))
            .field("loading", &self.loading.as_ref().map(|l| &l.path))
            .field("queue", &self.queue)
            .finish_non_exhaustive()
    }
}

impl Session {
    pub fn new(
        worker: Worker,
        queue: SaveQueue,
        cache: Arc<TileCache>,
        mem: Arc<ScanMemory>,
        dirs: AppDirs,
    ) -> Self {
        Session {
            worker,
            queue,
            cache,
            mem,
            dirs,
            open: None,
            loading: None,
            carried: None,
            pending_open: None,
            closing: None,
            close_step: None,
            load_error: None,
            refusal: None,
            next_token: 1,
            next_drag: 1,
            next_generation: 1,
            next_profile_request: 1,
            profile_results: 0,
            histogram_results: 0,
            sample_results: 0,
            auto_results: 0,
            next_tool_use: 1,
            sampled: Vec::new(),
            next_auto_request: 1,
            next_folder_write: 0,
            exports: Exports::default(),
            display_reads: Vec::new(),
            preview_override: None,
            presets: presets::Presets::default(),
        }
    }

    /// Tests: how many profile reads have come back, whether or not their
    /// result was used. A checkpoint for showing that a late one was
    /// ignored.
    #[doc(hidden)]
    pub fn profile_results(&self) -> u64 {
        self.profile_results
    }

    /// The window would like the histogram `of` (Task 10): the visible
    /// tiles of its document have just arrived. It is asked of the worker
    /// unless it is not the open photo's now, is the one kept, or is the
    /// one already asked for and not yet answered: so zooming and panning,
    /// which draw the same document again, don't ask again (B7), while a
    /// document come back to (an undo) does if its histogram was never
    /// kept.
    pub fn want_histogram(&mut self, of: HistogramFor) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let current = open.state.photo == of.photo
            && open.generation == of.opening
            && open.state.current_version() == of.version
            && Arc::ptr_eq(open.state.doc(), &of.doc);
        let kept = open
            .histogram
            .as_ref()
            .is_some_and(|shown| shown.of.same(&of));
        let asked = open
            .histogram_asked
            .as_ref()
            .is_some_and(|asked| asked.same(&of));
        if !current || kept || asked {
            return;
        }
        self.worker.submit(Job::Histogram {
            photo: of.photo,
            opening: of.opening,
            version: of.version,
            doc: Arc::clone(&of.doc),
            renderer: Arc::downgrade(&open.renderer),
            level: of.level,
        });
        open.histogram_asked = Some(of);
    }

    /// Tests: how many histograms have come back.
    #[doc(hidden)]
    pub fn histogram_results(&self) -> u64 {
        self.histogram_results
    }

    /// Tests: how many samples have come back, whether or not they were
    /// used. A checkpoint for showing that a late one was ignored.
    #[doc(hidden)]
    pub fn sample_results(&self) -> u64 {
        self.sample_results
    }

    /// Tests: how many Auto answers have come back, whether or not they
    /// were used. A checkpoint for showing that a late one was ignored.
    #[doc(hidden)]
    pub fn auto_results(&self) -> u64 {
        self.auto_results
    }

    /// A token for a new drag of the open photo and version, or none when
    /// no photo is open (or it is view-only).
    pub fn drag_token(&mut self) -> Option<DragToken> {
        let photo = self.open.as_ref().filter(|photo| !photo.frozen)?;
        let id = self.next_drag;
        self.next_drag += 1;
        Some(DragToken {
            photo: photo.state.photo,
            version: photo.state.current_version(),
            id,
        })
    }

    /// Something the user did.
    pub fn act(&mut self, action: Action, now: Instant) -> Vec<Effect> {
        // News stays until the user does something: the curve marker's
        // samples follow the pointer and are not that (Task 14).
        if !matches!(
            action,
            Action::BeginToolUse(_)
                | Action::EndToolUse(_)
                | Action::Sample { .. }
                | Action::Refused(_)
        ) {
            self.refusal = None;
        }
        // Going back or forward through the history, or throwing changes
        // away, overtakes a profile choice still being read.
        if matches!(action, Action::Undo | Action::Redo | Action::DiscardUnsaved)
            && let Some(photo) = &mut self.open
            && !photo.frozen
        {
            photo.profile_request = None;
        }
        // A profile choice still being read is for the version that was
        // current, and is the newest profile decision. Any accepted action
        // that changes either overtakes it: a version added, deleted or
        // switched, or the profile changed some other way (even if it is
        // later changed back). An unrelated edit does not.
        let versions_before = self.version_context();
        let doc_before = self
            .open
            .as_ref()
            .map(|photo| Arc::clone(photo.state.doc()));
        let effects = self.act_inner(action, now);
        self.drop_questions_for_closed_photos();
        if let Some(photo) = &mut self.open {
            let profile_changed = doc_before
                .is_some_and(|before| before.input_profile != photo.state.doc().input_profile);
            let versions_after = Some((
                photo.state.current_version(),
                photo.state.version_names().len(),
            ));
            if profile_changed || versions_after != versions_before {
                photo.profile_request = None;
            }
        }
        effects
    }

    /// The current version and the number of versions of the open photo.
    fn version_context(&self) -> Option<(usize, usize)> {
        self.open.as_ref().map(|photo| {
            (
                photo.state.current_version(),
                photo.state.version_names().len(),
            )
        })
    }

    fn act_inner(&mut self, action: Action, now: Instant) -> Vec<Effect> {
        // While Auto works edits wait (Task 8, call C10): everything that
        // would change the document, the history or the versions, and
        // everything that would lead to such a change later, or put the
        // unconverted negative to use (an export, the export details and
        // the folder memory they write, a saved preset), is turned away.
        // The gate for changes itself is in `PhotoState`, where edits enter
        // the history; this says why. Switching photo or version, renaming,
        // closing and the answers to banners still work.
        //
        // The same holds on a raw negative with no conversion that Auto
        // can't be asked about (its levels could not be rebuilt), except
        // that Undo and Redo go through, and so does a change of the scan
        // type (`PhotoState` lets only that edit in): one of the two always
        // holds for Auto's answer to find its step (decision 210).
        let wait = self.open.as_ref().map(|photo| photo.state.edits_wait());
        let held = |action: &Action| {
            matches!(
                action,
                Action::StartDrag(_)
                    | Action::EditDrag { .. }
                    | Action::BeginToolUse(_)
                    | Action::Sample { .. }
                    | Action::AddVersion(_)
                    | Action::DeleteVersion(_)
                    | Action::ChooseProfileFile(_)
                    | Action::ApplySettings(_)
                    | Action::ApplyCurvePreset(_)
                    | Action::CopyFromPrevious(_)
                    | Action::AutoAgain
                    | Action::DetectBase
                    | Action::UseForRoll
                    | Action::Export(_)
                    | Action::SetExportMeta(_)
                    | Action::SavePreset { .. }
            )
        };
        let turned_away = match wait {
            Some(EditsWait::Auto) => {
                held(&action) || matches!(action, Action::Edit(_) | Action::Undo | Action::Redo)
            }
            Some(EditsWait::Unconverted) => held(&action),
            _ => false,
        };
        if turned_away {
            self.refusal = Some(Refusal::Working);
            return vec![Effect::Repaint];
        }
        // Anything that changes what a drag is of, or ends the pointer's
        // hold on it, ends the drag first and cancels its token (B4,
        // R-C11): going back or forward, any other edit, another photo or
        // version, closing. A step the held button reports afterwards is
        // refused.
        if matches!(
            action,
            Action::Open(_)
                | Action::Edit(_)
                | Action::Undo
                | Action::Redo
                | Action::AddVersion(_)
                | Action::DeleteVersion(_)
                | Action::SwitchVersion(_)
                | Action::Resolve(_)
                | Action::DiscardUnsaved
                | Action::Reload
                | Action::RequestClose
                | Action::CloseAnyway
                | Action::ApplySettings(_)
                | Action::ApplyCurvePreset(_)
                | Action::CopyFromPrevious(_)
        ) && let Some(photo) = &mut self.open
        {
            photo.end_drag();
        }
        // Anything that changes the photo, the version or the history, or
        // closes, ends every use of an image tool (S2-M3): a late sample
        // is never turned into an edit of something else. A plain edit
        // doesn't: an eyedropper's own click is one, and the next click is
        // still wanted.
        if matches!(
            action,
            Action::Open(_)
                | Action::Undo
                | Action::Redo
                | Action::AddVersion(_)
                | Action::DeleteVersion(_)
                | Action::SwitchVersion(_)
                | Action::Resolve(_)
                | Action::DiscardUnsaved
                | Action::Reload
                | Action::RequestClose
                | Action::CloseAnyway
        ) && let Some(photo) = &mut self.open
        {
            photo.end_tool_uses();
        }
        match action {
            Action::Open(path) => self.open_photo(path),
            Action::CancelLoad => self.cancel_load(now),
            Action::Edit(edit) => {
                let before = self.open.as_ref().map(|p| p.state.doc().film.clone());
                self.change(now, |state| state.edit(edit));
                self.remember_film(before);
                if self
                    .open
                    .as_mut()
                    .is_some_and(|photo| photo.state.take_wait_refusal())
                {
                    self.refusal = Some(Refusal::Working);
                }
            }
            Action::StartDrag(token) => {
                // Only for the open photo and version as they are now, and
                // not while another photo is being opened. A drag already
                // open (its end was lost) ends first: two drags never
                // merge.
                if let Some(photo) = &mut self.open
                    && !photo.frozen
                    && token.is_for(photo.state.photo, photo.state.current_version())
                {
                    photo.end_drag();
                    photo.drag = Some(token);
                }
            }
            Action::EditDrag { token, tag, edit } => {
                // A step that is not the open drag's (it ended, or another
                // began), or whose photo or version is no longer the open
                // one's, is dropped without a word: nothing in it is the
                // user's doing now. (Both are checked: ending a drag on any
                // switch means the second can't fail today, and must not
                // be left to that.)
                if self.open.as_ref().is_some_and(|photo| {
                    photo.drag == Some(token)
                        && token.is_for(photo.state.photo, photo.state.current_version())
                }) {
                    let before = self.open.as_ref().map(|p| p.state.doc().film.clone());
                    self.change(now, |state| state.edit_dragging(tag, edit));
                    self.remember_film(before);
                }
            }
            Action::EndDrag(token) => {
                if let Some(photo) = &mut self.open
                    && photo.drag == Some(token)
                    && token.is_for(photo.state.photo, photo.state.current_version())
                {
                    photo.end_drag();
                }
            }
            Action::BeginToolUse(purpose) => {
                // Not while another photo is being opened: it is view-only.
                if let Some(photo) = self.open.as_mut().filter(|photo| !photo.frozen)
                    // The trim tool is not offered on a scan with a side
                    // under the smallest trim, nor while Auto works.
                    && (purpose != SamplePurpose::Trim
                        || (photo.starting.is_none()
                            && photo.state.doc().film.scan_type
                                != pe_engine::ScanType::DevelopedPositive
                            && crate::trim_tool::offered((
                                photo.scan.level0.width,
                                photo.scan.level0.height,
                            ))))
                {
                    let id = ToolUse(self.next_tool_use);
                    self.next_tool_use += 1;
                    // At most one live use of each purpose.
                    photo
                        .tool_uses
                        .retain(|used| used.live.purpose.kind() != purpose.kind());
                    photo.tool_uses.push(LiveUse {
                        live: LiveToolUse { id, purpose },
                        next_seq: 1,
                    });
                }
            }
            Action::Refused(why) => self.refusal = Some(Refusal::Dropper(why)),
            Action::EndToolUse(id) => {
                if let Some(photo) = &mut self.open {
                    photo.tool_uses.retain(|used| used.live.id != id);
                }
            }
            Action::EndImageTools => {
                if let Some(photo) = &mut self.open {
                    photo.end_tool_uses();
                }
            }
            Action::Sample {
                tool_use,
                purpose,
                level,
                at,
            } => {
                // Only for a use that is live and was begun for this
                // purpose, on a photo that can still be edited.
                if let Some(photo) = self.open.as_mut().filter(|photo| !photo.frozen)
                    && let Some(used) = photo
                        .tool_uses
                        .iter_mut()
                        .find(|used| used.live.id == tool_use && used.live.purpose == purpose)
                {
                    let seq = used.next_seq;
                    used.next_seq += 1;
                    self.worker.submit(Job::Sample {
                        photo: photo.state.photo,
                        opening: photo.generation,
                        version: photo.state.current_version(),
                        doc: Arc::clone(photo.state.doc()),
                        tool_use,
                        seq,
                        renderer: Arc::downgrade(&photo.renderer),
                        level,
                        at,
                        purpose,
                    });
                }
            }
            Action::Undo | Action::Redo => {
                let undo = matches!(action, Action::Undo);
                let mut refused = false;
                self.change(now, |state| {
                    let step = match undo {
                        true => state.undo(),
                        false => state.redo(),
                    };
                    refused = step.is_err();
                });
                if refused {
                    self.refusal = Some(Refusal::TooLarge);
                }
            }
            Action::AddVersion(name) => {
                let fits = self.open.as_ref().is_none_or(|photo| {
                    photo.state.would_fit(|sidecar| {
                        sidecar.add_version(&name);
                    })
                });
                if let Some(photo) = &mut self.open {
                    photo.auto_note = None;
                }
                match fits {
                    true => self.change(now, |state| state.add_version(&name)),
                    false => self.refusal = Some(Refusal::TooLarge),
                }
            }
            Action::RenameVersion(i, name) => {
                self.change(now, |state| state.rename_version(i, &name));
            }
            Action::DeleteVersion(i) => {
                let count = self.open.as_ref().map(|p| p.state.histories.len());
                if let Some(photo) = &mut self.open {
                    photo.auto_note = None;
                }
                self.change(now, |state| state.delete_version(i));
                // The later versions moved down one place: the version
                // remembered as edited moves with them (B-2).
                if let Some(photo) = &self.open
                    && Some(photo.state.histories.len()) != count
                    && let Some(kept) = self.presets.edited.get_mut(&photo.state.scan_path)
                {
                    match (*kept).cmp(&i) {
                        std::cmp::Ordering::Greater => *kept -= 1,
                        std::cmp::Ordering::Equal => *kept = photo.state.current_version(),
                        std::cmp::Ordering::Less => {}
                    }
                }
            }
            Action::SwitchVersion(i) => {
                self.change(now, |state| state.switch_version(i));
                // Leaving a version is a moment to save.
                self.submit_now();
            }
            Action::SetExportMeta(meta) => self.change(now, |state| state.set_export_meta(meta)),
            Action::ChooseProfileFile(path) => match &mut self.open {
                Some(photo) if !photo.frozen => {
                    photo.profile_error = None;
                    let token = self.next_profile_request;
                    self.next_profile_request += 1;
                    // Replaces any earlier choice still being read.
                    photo.profile_request = Some(ProfileRequest {
                        token,
                        version: photo.state.current_version(),
                        profile_before: photo.state.doc().input_profile.clone(),
                    });
                    self.worker.submit(Job::ReadProfile {
                        photo: photo.state.photo,
                        request: token,
                        path,
                    });
                }
                Some(_) => self.refusal = Some(Refusal::Frozen),
                None => self.refusal = Some(Refusal::NotNow),
            },
            Action::Resolve(resolution) => {
                let from_the_user = matches!(
                    resolution,
                    Resolution::KeepEdits
                        | Resolution::StartAgain
                        | Resolution::UseOrphan
                        | Resolution::IgnoreOrphan
                );
                match from_the_user {
                    true => self.change(now, |state| state.resolve(resolution)),
                    false => self.refusal = Some(Refusal::NotNow),
                }
            }
            Action::AutoAgain => self.ask_again(AutoMode::Again),
            Action::DetectBase => self.ask_again(AutoMode::DetectBase),
            Action::UseForRoll => self.use_for_roll(),
            Action::DiscardUnsaved => self.discard(now),
            Action::Reload => self.reload(),
            Action::RetryFailedSaves => self.queue.retry_failed(),
            Action::RetryRebuild => {
                if let Some(photo) = &mut self.open {
                    photo.rebuild.retry();
                    photo.rebuild_error = None;
                    self.after_change(now);
                }
            }
            Action::RequestClose => {
                self.closing.get_or_insert(false);
            }
            Action::CloseAnyway => {
                if self.closing.is_some() {
                    self.closing = Some(true);
                    // Exactly three things are given up: the open photo's
                    // unsaved changes, carried edits, and snapshots held
                    // after failing. Healthy saves are still written. The
                    // last two go only when the window really closes, so
                    // thinking better of it gives nothing up (IH-6).
                    if let Some(photo) = &mut self.open {
                        photo.abandoned = true;
                    }
                }
            }
            Action::CheckDestination { folder, dest } => self.check_destination(folder, dest),
            Action::Export(request) => self.export(request, now),
            Action::ReplaceAgain => self.replace_again(),
            Action::CancelReplaceAgain => {
                // A check already under way is answered to nobody.
                self.exports.asking.pop_front();
            }
            Action::CancelExports => {
                self.exports.waiting.clear();
                self.worker.cancel_export();
                let dropped: Vec<PathBuf> = self
                    .exports
                    .asking
                    .drain(..)
                    .map(|asking| asking.held.dest)
                    .collect();
                if !dropped.is_empty() {
                    let text = not_exported_text(&dropped, "exports were cancelled");
                    self.exports.not_exported = Some(text);
                }
            }
            Action::DismissExportResult => {
                self.exports.last = None;
                self.exports.not_exported = None;
            }
            Action::ListPresets => self.list_presets(),
            Action::SavePreset { name, groups } => self.save_preset(name, &groups),
            Action::ApplySettings(groups) => {
                self.apply_settings(now, crate::settings_presets::APPLY_NAME, groups)
            }
            Action::ApplyCurvePreset(groups) => self.apply_curve_preset(now, groups),
            Action::CopyFromPrevious(groups) => self.copy_from_previous(now, &groups),
            Action::CancelClose => {
                self.closing = None;
                self.close_step = None;
                if let Some(photo) = &mut self.open {
                    photo.abandoned = false;
                }
            }
        }
        vec![Effect::Repaint]
    }

    /// Call every frame: takes in what the worker and the save queue have
    /// finished, fires the autosave, and advances a pending close.
    pub fn pump(&mut self, now: Instant) -> Vec<Effect> {
        let mut changed = false;
        for done in self.worker.poll() {
            changed = true;
            self.worker_done(done, now);
        }
        for ack in self.queue.poll() {
            changed = true;
            self.save_done(&ack, now);
        }
        if let Some(photo) = &mut self.open
            && !photo.frozen
            && photo.debounce.due(now)
        {
            changed = true;
            self.submit_now();
        }
        if let Some(path) = self.pending_open.clone()
            && self.leave() != Leave::WaitForCheck
        {
            changed = true;
            self.open_photo(path);
        }
        let mut effects: Vec<Effect> = self
            .display_reads
            .drain(..)
            .map(|(monitor, read)| Effect::DisplayProfileRead { monitor, read })
            .collect();
        self.drop_questions_for_closed_photos();
        effects.append(&mut self.exports.checked);
        let wanted = self.wanted_samples();
        effects.extend(wanted);
        if self.advance_close() {
            effects.push(Effect::CloseWindow);
        }
        if changed {
            effects.push(Effect::Repaint);
        }
        effects
    }

    /// The replies to samples that are still wanted, as effects, once the
    /// pump has taken in everything (B5, S2-M3, decisions 95 and 101). A
    /// reply is wanted only if everything it was asked for is still so as
    /// the window will find it: the photo, its opening, the version and the
    /// document (by pointer) are the open photo's and it is not frozen; its
    /// tool use is live, by its purpose's lifetime; it is the reply to the
    /// newest sample asked for that use; and, for a curve point, its drag is
    /// still open. A reply never opens a drag.
    fn wanted_samples(&mut self) -> Vec<Effect> {
        let pending = std::mem::take(&mut self.sampled);
        let Some(open) = self.open.as_ref().filter(|open| !open.frozen) else {
            return Vec::new();
        };
        pending
            .into_iter()
            .filter(|reply| {
                let current = open.state.photo == reply.photo
                    && open.generation == reply.opening
                    && open.state.current_version() == reply.version
                    && Arc::ptr_eq(open.state.doc(), &reply.doc);
                let drag_open = match reply.purpose {
                    SamplePurpose::CurvePoint { drag, .. } => open.drag == Some(drag),
                    _ => true,
                };
                let newest = open.tool_uses.iter().any(|used| {
                    used.live.id == reply.tool_use
                        && used.live.purpose.kind() == reply.purpose.kind()
                        && used.next_seq == reply.seq + 1
                });
                current && drag_open && newest
            })
            .map(|reply| Effect::Sampled {
                purpose: reply.purpose,
                trace: reply.trace,
                scanner: reply.scanner,
            })
            .collect()
    }

    /// Everything the window draws from.
    pub fn view(&self) -> SessionView<'_> {
        let queue = self.queue.status();
        let mut banners = Vec::new();
        if let Some(why) = &self.load_error {
            banners.push(Banner::LoadFailed(why.clone()));
        }
        if let Some(Carried {
            held_because: Some(why),
            ..
        }) = &self.carried
        {
            banners.push(Banner::CarriedHeld(why.clone()));
        }
        if let Some(photo) = &self.open {
            match &photo.outcome {
                OpenOutcome::NewerApp => banners.push(Banner::ReadOnly(
                    pe_sidecar::SidecarError::TooNew.to_string(),
                )),
                OpenOutcome::Unreadable(why) => banners.push(Banner::ReadOnly(why.clone())),
                OpenOutcome::RecoveredFromBackup => banners.push(Banner::RecoveredFromBackup),
                _ => {}
            }
            if let ScanMatch::Unconfirmed(doubt) = photo.state.scan_match {
                banners.push(Banner::Doubt(doubt));
            }
            if photo.state.other_edits_ignored {
                banners.push(Banner::OtherEditsIgnored);
            }
            let fell_back = photo
                .renderer
                .effective_input_profile(photo.state.doc())
                .is_ok_and(|(_, fell_back)| fell_back);
            if fell_back {
                banners.push(Banner::StoredProfileUnusable);
            }
            if photo.saved_in_fallback {
                banners.push(Banner::SavedInFallback);
            }
            if let Some(why) = &photo.rebuild_error {
                banners.push(Banner::RebuildFailed(why.clone()));
            }
            if let Some(why) = &photo.profile_error {
                banners.push(Banner::ProfileRefused(why.clone()));
            }
        }
        if !queue.failed.is_empty() {
            banners.push(Banner::SaveFailed);
        }
        SessionView {
            photo: self.open.as_ref().map(|photo| PhotoView {
                state: &photo.state,
                scan: &photo.scan,
                renderer: &photo.renderer,
                outcome: &photo.outcome,
                frozen: photo.frozen,
                rebuilding: photo.rebuild.requested.is_some(),
                generation: photo.generation,
                notice: photo.notice,
                autosave_armed: photo.debounce.pending(),
                remembered: &photo.remembered,
                histogram: photo.histogram.as_ref(),
                drag: photo.drag,
                tool_uses: photo.tool_uses.iter().map(|used| used.live).collect(),
                working: photo.starting.as_ref().map(|starting| starting.mode),
                badges: photo.conversion_badges(),
            }),
            loading: self
                .loading
                .as_ref()
                .map(|loading| (loading.path.as_path(), loading.fraction)),
            banners,
            close: self.close_step,
            refusal: self.refusal.clone(),
            queue,
            waiting_for_check: self.pending_open.is_some()
                || self.close_step == Some(CloseStep::Wait) && self.leave() == Leave::WaitForCheck,
            exports: ExportStatus {
                running: self.exports.running.as_ref().map(|r| r.progress),
                queued: self.exports.waiting.len(),
                last: self.exports.last.clone(),
                confirm_again: self.exports.asking.front().map(|a| AskingAgain {
                    dest: a.held.dest.clone(),
                    text: ask_again_text(&a.held.dest, a.agreed_to_replace),
                }),
                not_exported: self.exports.not_exported.clone(),
            },
            presets: self.presets_view(),
        }
    }

    /// Tests: the top bar's news about the last export.
    #[cfg(test)]
    pub(crate) fn set_last_export_for_test(&mut self, last: Option<Result<PathBuf, String>>) {
        self.exports.last = last;
    }

    /// Queues an export of the open photo, or says why not (Task 16).
    fn export(&mut self, request: ExportRequest, now: Instant) {
        if let Err(why) = self.may_export() {
            self.exports.last = Some(Err(why));
            return;
        }
        let Some(photo) = self.open.as_mut() else {
            return;
        };
        if photo.frozen {
            self.refusal = Some(Refusal::Frozen);
            return;
        }
        let id = photo.state.photo;
        let running = self.exports.running.as_ref().map(|r| r.photo);
        match queue_answer(running, self.exports.waiting.len(), id) {
            QueueAnswer::Refuse(why) => {
                self.exports.last = Some(Err(why.text().into()));
                return;
            }
            QueueAnswer::Start | QueueAnswer::Queue => {}
        }
        // Checked now as well as when it runs (R2-M3), with the channels
        // after tone (A2).
        let doc = Arc::clone(photo.state.doc());
        if let Err(err) = check_export(&request.spec, &photo.scan, &doc) {
            self.exports.last = Some(Err(err.to_string()));
            return;
        }
        // The details are kept with the photo and its folder, with the
        // folder exported to.
        photo.state.set_export_meta(request.details.clone());
        photo.remembered.meta = request.details.clone();
        photo.remembered.last_export_folder = request.dest.parent().map(Path::to_path_buf);
        if let Some(folder) = photo.state.scan_path.parent() {
            self.next_folder_write += 1;
            self.worker.submit(Job::RememberFolder {
                folder: folder.to_path_buf(),
                memory: photo.remembered.clone(),
                seq: self.next_folder_write,
            });
        }
        let held = Held {
            doc,
            spec: request.spec,
            meta: request.include_details.then_some(request.details),
            dest: request.dest,
        };
        let export = ExportJob::new(&photo.scan, &self.cache, held);
        self.exports
            .waiting
            .push_back((id, export, request.expected));
        if self.exports.running.is_none() {
            self.start_next_export();
        }
        self.after_change(now);
    }

    fn start_next_export(&mut self) {
        let Some((photo, export, expected)) = self.exports.waiting.pop_front() else {
            return;
        };
        self.exports.next_id += 1;
        let id = self.exports.next_id;
        let held = export.held.clone();
        self.worker.submit(export.into_job(id, expected));
        self.exports.running = Some(RunningExport {
            id,
            photo,
            progress: 0.0,
            held,
            agreed_to_replace: matches!(expected, Destination::Confirmed(_)),
        });
    }

    /// Questions in the top bar are only for the photo open: one whose
    /// photo has gone (another opened, or let go for memory) is dropped,
    /// and said so.
    fn drop_questions_for_closed_photos(&mut self) {
        let open = self.open.as_ref().map(|o| o.state.photo);
        let mut dropped = Vec::new();
        // Replace had been pressed for one: the user did answer.
        let mut answered = false;
        self.exports.asking.retain(|asking| {
            let keep = Some(asking.photo) == open;
            if !keep {
                dropped.push(asking.held.dest.clone());
                answered |= asking.check.is_some();
            }
            keep
        });
        if !dropped.is_empty() {
            let why = match (answered, dropped.len()) {
                (true, 1) => "the photo was closed before it could be exported",
                _ => "the photo was closed before you answered",
            };
            self.exports.not_exported = Some(not_exported_text(&dropped, why));
        }
    }

    /// Asks the worker what is at `dest`, for the export window, making
    /// `folder` first (S2-F1, R-C6). The answer is for the open photo only.
    fn check_destination(&mut self, folder: PathBuf, dest: PathBuf) {
        let Some(photo) = &self.open else {
            return;
        };
        self.exports.next_check += 1;
        let token = self.exports.next_check;
        self.exports.window_check = Some((token, dest.clone()));
        self.worker.submit(Job::CheckDestination {
            photo: photo.state.photo,
            folder,
            dest,
            token,
            scan: photo.scan.level0_only(),
        });
    }

    /// *Replace*, for the export asked about in the top bar: its
    /// destination is checked again before it runs again (S2-F1, B6).
    fn replace_again(&mut self) {
        self.exports.next_check += 1;
        let token = self.exports.next_check;
        let (Some(asking), Some(open)) = (self.exports.asking.front_mut(), &self.open) else {
            return;
        };
        // Only ever the open photo's (`drop_questions_for_closed_photos`).
        if asking.check.is_some() || asking.photo != open.state.photo {
            return;
        }
        asking.check = Some(token);
        let dest = asking.held.dest.clone();
        self.worker.submit(Job::CheckDestination {
            photo: asking.photo,
            folder: dest.parent().map(Path::to_path_buf).unwrap_or_default(),
            dest,
            token,
            scan: open.scan.level0_only(),
        });
    }

    /// The worker's answer about a destination: for the window, if it is
    /// the window's newest check and the photo is still the one open; for
    /// the export asked about in the top bar, if it is that one's check.
    fn destination_checked(
        &mut self,
        photo: PhotoId,
        token: u64,
        result: Result<DestinationNow, String>,
        room_to_keep: bool,
    ) {
        if let Some((_, dest)) = self.exports.window_check.take_if(|(t, _)| *t == token) {
            if self.open.as_ref().is_some_and(|o| o.state.photo == photo) {
                self.exports.checked.push(Effect::DestinationChecked {
                    dest,
                    result,
                    room_to_keep,
                });
            }
            return;
        }
        // The question's own check, while its photo is the one open.
        let open = self.open.as_ref().map(|o| o.state.photo);
        let asked = |a: &AskAgain| a.check == Some(token) && a.photo == photo;
        if open != Some(photo) || !self.exports.asking.front().is_some_and(asked) {
            return;
        }
        let (Some(asking), Some(open)) = (self.exports.asking.pop_front(), &self.open) else {
            return;
        };
        let expected = match result {
            // The name is free now: no question to ask.
            Ok(DestinationNow::Absent) => Destination::Absent,
            Ok(DestinationNow::Present(stamp)) if room_to_keep => Destination::Confirmed(stamp),
            Ok(DestinationNow::Present(_)) => {
                let full = EngineError::TooManyKept(asking.held.dest);
                self.exports.last = Some(Err(full.to_string()));
                return;
            }
            Ok(DestinationNow::Unusable(why)) | Err(why) => {
                self.exports.last = Some(Err(why));
                return;
            }
        };
        // The same export, of the document as it was, from the photo open,
        // by the queue's usual rules.
        let running = self.exports.running.as_ref().map(|r| r.photo);
        if let QueueAnswer::Refuse(why) = queue_answer(running, self.exports.waiting.len(), photo) {
            self.exports.last = Some(Err(why.text().into()));
            return;
        }
        let export = ExportJob::new(&open.scan, &self.cache, asking.held);
        self.exports.waiting.push_back((photo, export, expected));
        if self.exports.running.is_none() {
            self.start_next_export();
        }
    }

    /// Whether the open photo may be exported, and if not, why.
    pub fn may_export(&self) -> Result<(), String> {
        match &self.open {
            None => Err("No photo is open.".into()),
            Some(photo) if photo.state.read_only => {
                Err("This photo's edits file can't be used, so it can't be exported.".into())
            }
            Some(photo) => match photo.state.scan_match {
                ScanMatch::Trusted => Ok(()),
                ScanMatch::Checking => Err("Checking this scan…".into()),
                ScanMatch::Unconfirmed(doubt) => Err(Banner::Doubt(doubt).text()),
            },
        }
    }

    /// The app's own folders.
    pub fn dirs(&self) -> &AppDirs {
        &self.dirs
    }

    /// The ledger every whole-image buffer is counted by.
    pub fn memory(&self) -> &Arc<ScanMemory> {
        &self.mem
    }

    /// The worker, for the viewer's tile requests.
    pub fn worker(&self) -> &Worker {
        &self.worker
    }

    /// Whether unsaved changes are being held over a reload.
    pub fn carried_held(&self) -> bool {
        self.carried.is_some()
    }

    /// Tests: `Some(None)` saves without a preview; `Some(Some(profile))`
    /// makes the preview with that profile.
    #[doc(hidden)]
    pub fn override_preview(&mut self, with: Option<Option<IccProfile>>) {
        self.preview_override = with;
    }

    // ------------------------------------------------------------ changes

    /// A change to the open photo's edits, unless it is frozen.
    /// After an edit: when the film or any of the three colour ticks has
    /// changed, the scan's folder remembers it, as the starting point for
    /// its other scans. Written by the worker, so nothing is written on the
    /// UI thread.
    fn remember_film(&mut self, before: Option<FilmSetup>) {
        let (Some(photo), Some(before)) = (&mut self.open, before) else {
            return;
        };
        let film = &photo.state.doc().film;
        let changed = before.film != film.film
            || before.souped != film.souped
            || before.redscale != film.redscale
            || before.cross_processed != film.cross_processed;
        let folder = photo.state.scan_path.parent();
        let (Some(folder), true) = (folder, changed) else {
            return;
        };
        photo.remembered.film = Some(film.clone());
        self.next_folder_write += 1;
        self.worker.submit(Job::RememberFolder {
            folder: folder.to_path_buf(),
            memory: photo.remembered.clone(),
            seq: self.next_folder_write,
        });
    }

    fn change(&mut self, now: Instant, change: impl FnOnce(&mut PhotoState)) {
        match &mut self.open {
            Some(photo) if photo.frozen => self.refusal = Some(Refusal::Frozen),
            Some(photo) => {
                change(&mut photo.state);
                self.note_edited();
                self.after_change(now);
            }
            None => self.refusal = Some(Refusal::NotNow),
        }
    }

    /// A scan whose tone or conversion an edit changed is "edited in this
    /// session", even if it is undone later (B-2). Auto's starting point
    /// is not an edit. Called wherever a committed edit passes through.
    fn note_edited(&mut self) {
        if let Some(photo) = &mut self.open
            && let Some(version) = photo.state.take_tone_edited()
        {
            self.presets
                .edited
                .insert(photo.state.scan_path.clone(), version);
        }
    }

    /// After every change of the open photo's state: arm the autosave,
    /// see whether the reduced levels still fit the document, and start a
    /// check if the change calls for one.
    fn after_change(&mut self, now: Instant) {
        self.after_change_inner(now);
        self.auto_housekeeping();
    }

    fn after_change_inner(&mut self, now: Instant) {
        let Some(photo) = &mut self.open else {
            return;
        };
        photo.update_notice();
        // The wait starts again only for a new edit. Anything else (a job
        // finishing, a check answered) only arms it if it is not already
        // waiting, so it cannot keep pushing a due save back.
        let revision = photo.state.revision;
        if photo.state.dirty()
            && revision != photo.submitted
            && (revision != photo.armed || !photo.debounce.pending())
        {
            photo.debounce.touch(now);
            photo.armed = revision;
        }
        if photo.state.needs_check() && !photo.checking {
            photo.checking = true;
            self.worker.submit(Job::VerifyScan {
                photo: photo.state.photo,
                path: photo.state.scan_path.clone(),
                expected: photo.state.source,
            });
        }
        match photo.rebuild.action(&photo.state.rebuild_key()) {
            RebuildAction::Nothing => {}
            RebuildAction::CancelRequested => self.worker.cancel_rebuild(),
            RebuildAction::Start(key) => {
                let Some((id, _)) = photo.rebuild.requested.clone() else {
                    return;
                };
                match shown_profile(&photo.renderer, photo.state.doc()) {
                    Ok(profile) => self.worker.submit(Job::Rebuild {
                        photo: photo.state.photo,
                        id,
                        scan: photo.scan.clone(),
                        profile,
                        key,
                    }),
                    Err(why) => {
                        photo.rebuild.finished(id, false);
                        photo.rebuild_error = Some(why);
                    }
                }
            }
        }
    }

    /// Hands the open photo's edits to the save queue, if they may be
    /// saved and the queue does not already have them.
    fn submit_now(&mut self) {
        let Some(photo) = &mut self.open else {
            return;
        };
        let state = &photo.state;
        if !state.may_persist() || !state.dirty() || state.revision == photo.submitted {
            return;
        }
        let input = match &self.preview_override {
            Some(with) => with.clone(),
            None => shown_profile(&photo.renderer, state.doc()).ok(),
        };
        let preview = input.map(|input| PreviewSource {
            level: photo.scan.smallest_level(),
            at: photo.scan.smallest_level_at(),
            input,
        });
        let request = state.snapshot(preview, &self.dirs.data);
        photo.state.handed_out(&request);
        photo.submitted = photo.state.revision;
        self.queue.submit(request);
        photo.debounce.clear();
    }

    fn discard(&mut self, now: Instant) {
        // A reload carrying a copy of the held changes is loading: letting
        // them go here would not stop that copy landing (IH-7). Refused, as
        // any action on a photo being reloaded is.
        let carried_reload =
            self.carried.is_some() && self.loading.as_ref().is_some_and(|loading| loading.reload);
        if carried_reload {
            self.refusal = Some(Refusal::Frozen);
            return;
        }
        // "Discard them", where carried changes are being held and are not
        // part of the photo on screen.
        let held_apart =
            self.carried.is_some() && self.open.as_ref().is_none_or(|photo| photo.state.read_only);
        if held_apart {
            self.carried = None;
            return;
        }
        match &mut self.open {
            Some(photo) if photo.frozen => self.refusal = Some(Refusal::Frozen),
            Some(photo) => {
                // Back to what the queue holds from this opening, or the
                // disk: nothing to submit afterwards (decision 24).
                photo.state.discard_unsaved();
                photo.debounce.clear();
                self.after_change(now);
            }
            None => self.refusal = Some(Refusal::NotNow),
        }
    }

    // ------------------------------------------------- opening and leaving

    /// The gate's answer for the open photo. Edits the save queue already
    /// has are not "unsaved" here: the queue owns them.
    fn leave(&self) -> Leave {
        match &self.open {
            Some(photo) if !photo.abandoned => {
                let unsent = photo.state.dirty() && photo.state.revision != photo.submitted;
                may_leave(unsent, photo.state.scan_match, photo.state.read_only)
            }
            _ => Leave::Yes,
        }
    }

    fn open_photo(&mut self, path: PathBuf) {
        self.pending_open = None;
        if self.carried.is_some() {
            // Carried changes are never dropped as a side effect.
            self.refusal = Some(Refusal::CarriedHeld);
            return;
        }
        // A photo that is frozen has already passed the gate.
        let frozen = self.open.as_ref().is_some_and(|photo| photo.frozen);
        if !frozen {
            match self.leave() {
                Leave::Yes => {}
                Leave::SubmitThenYes => self.submit_now(),
                Leave::WaitForCheck => {
                    self.pending_open = Some(path);
                    return;
                }
                Leave::NeedsDecision => {
                    self.refusal = Some(Refusal::NeedsDecision);
                    return;
                }
            }
        }
        let released = self.loading.take().and_then(|loading| loading.released);
        self.start_load(path, false, false, released);
    }

    fn start_load(
        &mut self,
        path: PathBuf,
        reload: bool,
        reopening_previous: bool,
        released: Option<PathBuf>,
    ) {
        let token = self.next_token;
        self.next_token += 1;
        if let Some(photo) = &mut self.open {
            photo.end_drag();
            photo.end_tool_uses();
            photo.frozen = true;
            photo.debounce.clear();
            // A frozen photo is never asked, and its wait is over.
            photo.starting = None;
            photo.state.set_edits_wait(EditsWait::No);
        }
        self.load_error = None;
        // Edits that exist only in memory: those carried over a reload, or
        // else the save queue's newest unwritten snapshot, so that a
        // reopened photo never shows stale disk state.
        let unsaved = match (&self.carried, reload) {
            (Some(carried), true) => Some(Unsaved {
                sidecar: carried.sidecar.clone(),
                carried: true,
                over: self
                    .queue
                    .latest_unsaved(&path)
                    .map(|queued| Box::new(queued.sidecar)),
            }),
            _ => self.queue.latest_unsaved(&path),
        };
        self.worker.submit(Job::Load {
            token,
            path: path.clone(),
            unsaved,
        });
        self.loading = Some(Loading {
            token,
            path,
            reload,
            reopening_previous,
            released,
            fraction: 0.0,
        });
    }

    fn reload(&mut self) {
        let path = match (&self.open, &self.carried) {
            (Some(photo), _) if photo.frozen => {
                self.refusal = Some(Refusal::Frozen);
                return;
            }
            (Some(photo), _) => photo.state.scan_path.clone(),
            (None, Some(carried)) => carried.scan.clone(),
            (None, None) => {
                self.refusal = Some(Refusal::NotNow);
                return;
            }
        };
        // Reload drops nothing, so it does not go through the gate: unsaved
        // changes are copied here first. Changes made to a read-only photo
        // are not kept, as its banner has said from the start.
        if let Some(photo) = &self.open
            && self.carried.is_none()
            && photo.state.dirty()
            && !photo.state.read_only
        {
            self.carried = Some(Carried {
                scan: path.clone(),
                sidecar: photo.state.current_sidecar(),
                held_because: None,
                in_open_photo: true,
            });
        }
        if let Some(carried) = &mut self.carried {
            carried.held_because = None;
        }
        let reload = self.carried.is_some();
        self.start_load(path, reload, false, None);
    }

    fn cancel_load(&mut self, now: Instant) {
        let Some(loading) = self.loading.take() else {
            return;
        };
        self.worker.cancel_load();
        self.pending_open = None;
        self.load_did_not_land(loading, None, now);
    }

    /// The open photo, if it is still there, is editable again.
    fn unfreeze(&mut self, now: Instant) {
        if let Some(photo) = &mut self.open {
            photo.frozen = false;
        }
        self.reclaim_held(true, now);
        self.after_change(now);
    }

    /// A snapshot for the open photo's scan is being held after failing:
    /// the photo has the same edits, so it takes them back, and the queue
    /// forgets the snapshot. A held snapshot can therefore never sit beside
    /// an open photo of the same scan with nothing to click.
    fn reclaim_held(&mut self, source_may_have_changed: bool, now: Instant) {
        let Some(photo) = &mut self.open else {
            return;
        };
        if photo.frozen {
            // About to be dropped: it can no longer be answered for.
            return;
        }
        let Some(failure) = self.queue.held_failure(&photo.state.scan_path) else {
            return;
        };
        self.queue.take_failed(&photo.state.scan_path);
        if photo.state.dirty() {
            // Its own snapshot came back: nothing is in the queue any more.
            photo.submitted = photo.state.saved_revision;
            photo.state.own_snapshot_returned();
        } else {
            // It was opened from that snapshot and believed the queue
            // would write it.
            photo.state.take_back();
        }
        if failure == SaveFailure::SourceChanged && source_may_have_changed {
            photo.state.resolve(Resolution::SourceChanged);
        }
        if photo.state.dirty() {
            photo.debounce.touch(now);
            photo.armed = photo.state.revision;
        }
    }

    // --------------------------------------------------------- the worker

    fn worker_done(&mut self, done: Done, now: Instant) {
        match done {
            Done::ExportProgress { id, fraction } => {
                if let Some(running) = self.exports.running.as_mut().filter(|r| r.id == id) {
                    running.progress = fraction;
                }
            }
            Done::Exported { id, result } => {
                if let Some(running) = self.exports.running.take_if(|r| r.id == id) {
                    match result {
                        Ok(()) => self.exports.last = Some(Ok(running.held.dest)),
                        // Kept, to be asked about in the top bar (B6).
                        // Its photo has gone: nothing to ask about.
                        Err(ExportFailure::ConfirmAgain(_))
                            if self.open.as_ref().map(|o| o.state.photo) != Some(running.photo) =>
                        {
                            let name = file_name(&running.held.dest);
                            self.exports.last = Some(Err(format!(
                                "{name} wasn't exported: a file with that name changed after you \
                                 chose it, and the photo is no longer open."
                            )));
                        }
                        Err(ExportFailure::ConfirmAgain(_)) => {
                            self.exports.asking.push_back(AskAgain {
                                photo: running.photo,
                                held: running.held,
                                agreed_to_replace: running.agreed_to_replace,
                                check: None,
                            });
                        }
                        Err(ExportFailure::Other(why)) => self.exports.last = Some(Err(why)),
                    }
                    self.start_next_export();
                }
            }
            Done::DestinationChecked {
                photo,
                token,
                result,
                room_to_keep,
            } => self.destination_checked(photo, token, result, room_to_keep),
            Done::DisplayProfile { monitor, read } => {
                self.display_reads.push((monitor, read));
            }
            Done::PresetsListed { token, presets } => self.presets_listed(token, presets),
            Done::PresetSaved { token, result } => self.preset_saved(token, result),
            Done::Sampled {
                photo,
                opening,
                version,
                doc,
                tool_use,
                seq,
                purpose,
                trace,
                scanner,
            } => {
                self.sample_results += 1;
                self.sampled.push(PendingSample {
                    photo,
                    opening,
                    version,
                    doc,
                    tool_use,
                    seq,
                    purpose,
                    trace,
                    scanner,
                });
            }
            Done::Auto {
                photo,
                opening,
                version,
                doc,
                request,
                mode,
                result,
            } => {
                self.auto_results += 1;
                self.auto_done(photo, (opening, version, doc, request, mode), result, now);
            }
            Done::Histogram {
                photo,
                opening,
                version,
                doc,
                level,
                histogram,
                levels_input,
                curves_input,
            } => {
                self.histogram_results += 1;
                let of = HistogramFor {
                    photo,
                    opening,
                    version,
                    doc,
                    level,
                };
                let Some(open) = self.open.as_mut().filter(|open| open.state.photo == photo) else {
                    return;
                };
                if open
                    .histogram_asked
                    .as_ref()
                    .is_some_and(|asked| asked.same(&of))
                {
                    open.histogram_asked = None;
                }
                // A late reply never lands on the wrong photo, opening,
                // version or document: it must be the very one on screen.
                let current = open.generation == opening
                    && open.state.current_version() == version
                    && Arc::ptr_eq(open.state.doc(), &of.doc);
                if current {
                    open.histogram = Some(ShownHistogram {
                        of,
                        histogram,
                        levels_input,
                        curves_input,
                    });
                }
            }
            Done::LoadProgress { token, fraction } => {
                if let Some(loading) = &mut self.loading
                    && loading.token == token
                {
                    loading.fraction = fraction;
                }
            }
            Done::NeedsMemory { token, .. } => {
                // The load is waiting on the ledger itself. The photo on
                // screen has passed the gate and has not changed since, so
                // it can go at once.
                if let Some(loading) = &mut self.loading
                    && loading.token == token
                    && let Some(photo) = self.open.take()
                {
                    loading.released = Some(photo.state.scan_path.clone());
                    // It is gone before its replacement lands, so what
                    // there is to remember of it is kept now.
                    self.presets.released = PreviousPhoto::of(&photo, &self.presets.edited);
                    if let Some(carried) = &mut self.carried {
                        carried.in_open_photo = false;
                    }
                    self.worker.cancel_verify();
                    self.worker.cancel_rebuild();
                    drop(photo);
                }
            }
            Done::Loaded { token, result } => {
                let Some(loading) = self.loading.take_if(|loading| loading.token == token) else {
                    return;
                };
                match result {
                    Ok(photo) => self.install(*photo, &loading, now),
                    Err(why) => self.load_did_not_land(loading, Some(why), now),
                }
            }
            Done::ScanVerified { photo, result } => {
                let Some(open) = self.open.as_mut().filter(|open| open.state.photo == photo) else {
                    return;
                };
                open.checking = false;
                if !open.state.needs_check() {
                    return;
                }
                // Every possible result leaves `Checking`.
                let resolution = match result {
                    Ok(hash) if open.state.stored_hash() == Some(hash.as_str()) => {
                        Resolution::CheckEqual {
                            stamp: open.state.source,
                        }
                    }
                    Ok(hash) => Resolution::CheckDiffers { full_hash: hash },
                    Err(VerifyFailure::SourceChanged) => Resolution::SourceChanged,
                    Err(VerifyFailure::Other(_)) => Resolution::CheckFailed,
                };
                open.state.resolve(resolution);
                self.after_change(now);
            }
            Done::Rebuilt {
                photo, id, result, ..
            } => {
                let Some(open) = self.open.as_mut().filter(|open| open.state.photo == photo) else {
                    return;
                };
                // Any result but the one being waited for is dropped with
                // no effect at all. A current one never touches the
                // document, the histories or the revisions.
                if !open.rebuild.finished(id, result.is_ok()) {
                    return;
                }
                match result {
                    Ok(rebuilt) => {
                        open.scan = rebuilt.scan;
                        open.renderer = rebuilt.renderer;
                        open.generation = self.next_generation;
                        self.next_generation += 1;
                        open.rebuild_error = None;
                        // The opening has changed: an Auto asked before is
                        // not this renderer's. It is asked again.
                        if let Some(starting) = &mut open.starting {
                            starting.asked = None;
                        }
                    }
                    Err(why) => open.rebuild_error = Some(why),
                }
                self.after_change(now);
            }
            Done::ProfileRead {
                photo,
                request,
                result,
                ..
            } => {
                self.profile_results += 1;
                let Some(open) = self.open.as_mut().filter(|open| open.state.photo == photo) else {
                    return;
                };
                if open.frozen {
                    return;
                }
                // Only the newest choice counts, and only while nothing has
                // overtaken it: another choice, undo, a version switch.
                let still_wanted = open.profile_request.as_ref().is_some_and(|wanted| {
                    wanted.token == request
                        && wanted.version == open.state.current_version()
                        && wanted.profile_before == open.state.doc().input_profile
                });
                if !still_wanted {
                    return;
                }
                open.profile_request = None;
                // An unusable choice is refused before it becomes an edit.
                let usable = result.and_then(|choice| {
                    let with_it = EditDoc {
                        input_profile: choice.clone(),
                        ..(**open.state.doc()).clone()
                    };
                    profile_for(&open.scan, &with_it).map(|_| choice)
                });
                // As is one that would make the edits too large to save.
                let usable = usable.and_then(|choice| {
                    let fits = open.state.would_fit(|sidecar| {
                        let current = sidecar.current.min(sidecar.versions.len() - 1);
                        sidecar.versions[current].doc.input_profile = choice.clone();
                    });
                    match fits {
                        true => Ok(choice),
                        false => Err("This profile is too large to keep with this photo's \
                             edits, so it was not used."
                            .to_string()),
                    }
                });
                match usable {
                    Ok(choice) => {
                        open.end_drag();
                        open.state.edit(|doc| doc.input_profile = choice);
                        self.after_change(now);
                    }
                    Err(why) => open.profile_error = Some(why),
                }
            }
        }
    }

    /// A finished load becomes the open photo.
    fn install(&mut self, loaded: LoadedPhoto, loading: &Loading, now: Instant) {
        // The old photo goes, and with it any work that was for it. If it
        // is a different scan from the new one and its tone was edited, it
        // becomes the previous photo (B10); a reload of the same scan does
        // not.
        let outgoing = self.open.take();
        if outgoing.is_some() {
            self.worker.cancel_verify();
            self.worker.cancel_rebuild();
        }
        let outgoing = outgoing
            .as_ref()
            .and_then(|photo| PreviousPhoto::of(photo, &self.presets.edited))
            .or_else(|| self.presets.released.take());
        self.presets.released = None;
        self.remember_outgoing(outgoing, &loaded.state.scan_path);
        // From here on, late work for the old photo cannot refill the
        // cache.
        self.cache.set_scan(loaded.scan.id);

        if let Some(carried) = &mut self.carried {
            if loaded.outcome == OpenOutcome::Carried {
                // They live in the new photo now.
                self.carried = None;
            } else {
                // The photo is read-only at the moment: they stay here.
                carried.in_open_photo = false;
                let reason = match &loaded.outcome {
                    OpenOutcome::NewerApp => pe_sidecar::SidecarError::TooNew.to_string(),
                    OpenOutcome::Unreadable(why) => why.clone(),
                    _ => "it could not be read".into(),
                };
                carried.held_because = Some(format!(
                    "Your unsaved changes are being held, but this photo's edits file can't \
                     be used right now ({reason})."
                ));
            }
        }

        let generation = self.next_generation;
        self.next_generation += 1;
        let LoadedPhoto {
            scan,
            renderer,
            state,
            outcome,
            notice,
            remembered,
            ..
        } = loaded;
        let notice_for = notice_key(&state);
        self.open = Some(OpenPhoto {
            rebuild: RebuildState::new(state.rebuild_key()),
            rebuild_error: None,
            debounce: Debounce::new(AUTOSAVE_DELAY),
            armed: state.saved_revision,
            frozen: false,
            submitted: state.saved_revision,
            checking: false,
            saved_in_fallback: false,
            profile_error: None,
            profile_request: None,
            abandoned: false,
            generation,
            histogram: None,
            histogram_asked: None,
            tool_uses: Vec::new(),
            drag: None,
            starting: None,
            auto_note: None,
            roll_note: None,
            scan,
            renderer,
            state,
            outcome,
            notice_for,
            notice,
            remembered,
        });
        let _ = loading;
        // A snapshot held for this scan after a failure is taken over by
        // the photo that has just been opened from it. The file has just
        // been read afresh, so a "scan changed" failure is not a doubt
        // about this opening.
        self.reclaim_held(false, now);
        self.after_change(now);
    }

    /// A load failed or was cancelled.
    fn load_did_not_land(&mut self, loading: Loading, why: Option<String>, now: Instant) {
        let name = name_of(&loading.path);
        if self.open.is_some() {
            // The photo that was open is still there, still holding
            // whatever it had: it is simply editable again. Changes held
            // apart from it (it is read-only) stay held: they are the only
            // copy.
            match &mut self.carried {
                Some(carried) if loading.reload && carried.in_open_photo => self.carried = None,
                Some(carried) => {
                    carried.held_because = Some(match &why {
                        Some(why) => format!(
                            "Couldn't reopen {name} ({why}). Your unsaved changes are being held."
                        ),
                        None => "Your unsaved changes are being held, but this photo's edits \
                                 file can't be used right now."
                            .into(),
                    });
                }
                None => {}
            }
            if let Some(why) = why {
                self.load_error = Some(couldnt_open(&name, &why));
            }
            self.unfreeze(now);
            return;
        }
        if loading.reload {
            // The old photo had to be let go for memory. Its unsaved
            // changes are still in the slot, and stay there.
            let why = why.unwrap_or_else(|| "it was cancelled".into());
            if let Some(carried) = &mut self.carried {
                carried.held_because = Some(format!(
                    "Couldn't reopen {name} ({why}). Your unsaved changes are being held."
                ));
            }
            return;
        }
        match loading.released {
            // The photo that was let go had passed the gate, so everything
            // of its own is in the save queue or on disk: open it again.
            Some(previous) if !loading.reopening_previous => {
                self.start_load(previous, false, true, None);
                if let Some(why) = why {
                    self.load_error = Some(couldnt_open(&name, &why));
                }
            }
            _ => {
                if let Some(why) = why {
                    self.load_error = Some(couldnt_open(&name, &why));
                }
            }
        }
    }

    // ------------------------------------------------------------- Auto

    /// Keeps Auto's wait right after every change (Task 8): ends a wait
    /// whose owner is no longer what is current, starts one when the
    /// current version is a raw negative with no conversion (not frozen,
    /// and not when its levels could not be rebuilt), asks the worker once
    /// the levels are ready, and tells the state whether edits wait.
    fn auto_housekeeping(&mut self) {
        let Some(photo) = &mut self.open else {
            return;
        };
        let version = photo.state.current_version();
        let doc = Arc::clone(photo.state.doc());
        if photo.starting.as_ref().is_some_and(|starting| {
            photo.frozen || starting.version != version || !Arc::ptr_eq(&starting.doc, &doc)
        }) {
            photo.starting = None;
        }
        let wanted = photo.state.rebuild_key();
        // Auto reads the reduced levels: not before they are the scan's own.
        let ready = photo.rebuild.displayed == wanted;
        let failed = photo.rebuild.failed_for.as_ref() == Some(&wanted);
        if photo.starting.is_none()
            && !photo.frozen
            && !failed
            && doc.is_raw_negative()
            && doc.conversion.is_none()
        {
            photo.starting = Some(Starting {
                version,
                doc: Arc::clone(&doc),
                mode: AutoMode::Start,
                asked: None,
            });
        }
        // Auto can't be asked: edits still wait (only Undo, Redo and a
        // change of the scan type go through), so that its answer, once the
        // levels are rebuilt, finds the step it belongs in (decision 210).
        let unconverted = !photo.frozen && doc.is_raw_negative() && doc.conversion.is_none();
        if failed {
            photo.starting = None;
        }
        if let Some(starting) = &mut photo.starting
            && starting.asked.is_none()
            && ready
        {
            let request = self.next_auto_request;
            self.next_auto_request += 1;
            starting.asked = Some((photo.generation, request));
            let channels = photo.scan.level0.channels;
            let roll_base = photo
                .remembered
                .roll
                .as_ref()
                .filter(|roll| roll.base_fits(&doc.film, channels))
                .map(|roll| (roll.conversion.base, roll.conversion.base_from));
            let current = match starting.mode {
                AutoMode::Start => None,
                _ => doc.conversion.clone().map(Box::new),
            };
            self.worker.submit(Job::Auto {
                photo: photo.state.photo,
                opening: photo.generation,
                version,
                doc: Arc::clone(&doc),
                request,
                mode: starting.mode,
                roll_base,
                // Opening skips alignment for special film; *Auto* pressed is
                // the user's own choice and aligns (S3-ENG-1, design 7).
                align: starting.mode == AutoMode::Again || !doc.film.colour_intended(),
                current,
                renderer: Arc::downgrade(&photo.renderer),
            });
        }
        // The conversion eyedroppers are off while Auto works (Task 11): one
        // armed when it starts is put down.
        if photo.starting.is_some() {
            photo.tool_uses.retain(|used| {
                !matches!(
                    used.live.purpose,
                    SamplePurpose::Conversion(_) | SamplePurpose::Trim
                )
            });
        }
        photo
            .state
            .set_edits_wait(match (&photo.starting, unconverted) {
                (Some(_), _) => EditsWait::Auto,
                (None, true) => EditsWait::Unconverted,
                (None, false) => EditsWait::No,
            });
    }

    /// *Auto* pressed again or *Detect*: the same job and the same wait as
    /// the first Auto, and its answer an ordinary undo step.
    fn ask_again(&mut self, mode: AutoMode) {
        let Some(photo) = &mut self.open else {
            self.refusal = Some(Refusal::NotNow);
            return;
        };
        if photo.frozen {
            self.refusal = Some(Refusal::Frozen);
            return;
        }
        let doc = Arc::clone(photo.state.doc());
        if !doc.is_raw_negative() || doc.conversion.is_none() {
            self.refusal = Some(Refusal::NotNow);
            return;
        }
        photo.auto_note = None;
        photo.starting = Some(Starting {
            version: photo.state.current_version(),
            doc,
            mode,
            asked: None,
        });
        self.auto_housekeeping();
    }

    /// *Use for this roll*: the open version's conversion, with the film
    /// kind, ticks and channel count it was made for, becomes the folder's
    /// roll setting (Task 8's `RollSetting`), written once by the worker.
    fn use_for_roll(&mut self) {
        let Some(photo) = &mut self.open else {
            self.refusal = Some(Refusal::NotNow);
            return;
        };
        if photo.frozen {
            self.refusal = Some(Refusal::Frozen);
            return;
        }
        let doc = Arc::clone(photo.state.doc());
        let (Some(conversion), true, Some(folder)) = (
            doc.conversion.clone(),
            doc.is_raw_negative(),
            photo.state.scan_path.parent().map(Path::to_path_buf),
        ) else {
            self.refusal = Some(Refusal::NotNow);
            return;
        };
        photo.remembered.roll = Some(RollSetting {
            // Stored on: the roll setting is a conversion to use, whatever
            // the switch said when it was stored.
            conversion: Conversion {
                on: true,
                ..conversion
            },
            film: doc.film.film,
            ticks: (doc.film.souped, doc.film.redscale, doc.film.cross_processed),
            channels: photo.scan.level0.channels,
        });
        photo.roll_note = Some((photo.state.current_version(), doc));
        self.next_folder_write += 1;
        self.worker.submit(Job::RememberFolder {
            folder,
            memory: photo.remembered.clone(),
            seq: self.next_folder_write,
        });
    }

    /// An answer from Auto. Judged first, before it counts as a success or
    /// a failure (rule R3): unless its opening, version, document and
    /// request are the current owner's, and the photo is not frozen, it is
    /// ignored and changes nothing, not even the wait.
    fn auto_done(
        &mut self,
        photo: PhotoId,
        asked: (u64, usize, Arc<EditDoc>, u64, AutoMode),
        result: Result<Box<AutoResult>, String>,
        now: Instant,
    ) {
        let (opening, version, doc, request, mode) = asked;
        let Some(open) = self.open.as_mut().filter(|open| open.state.photo == photo) else {
            return;
        };
        let owns = !open.frozen
            && open.generation == opening
            && open.state.current_version() == version
            && Arc::ptr_eq(open.state.doc(), &doc)
            && open.starting.as_ref().is_some_and(|starting| {
                starting.version == version
                    && starting.mode == mode
                    && Arc::ptr_eq(&starting.doc, &doc)
                    && starting.asked == Some((opening, request))
            });
        if !owns {
            return;
        }
        open.starting = None;
        open.state.set_edits_wait(EditsWait::No);
        open.end_drag();
        match (mode, result) {
            (AutoMode::Start, Ok(answer)) => {
                let conversion = starting_conversion(open, *answer);
                open.state.start_with_auto(conversion);
                open.auto_note = None;
            }
            // Auto could not measure: the plain defaults are the starting
            // point (saved, so it is not asked again on every open), and
            // the badge says so.
            (AutoMode::Start, Err(_)) => open.state.start_with_auto(Conversion::default()),
            (_, Ok(answer)) => {
                open.state
                    .edit(|doc| doc.conversion = Some(answer.conversion));
                open.auto_note = None;
            }
            (_, Err(_)) => {
                open.auto_note = Some((version, crate::notices::AUTO_FAILED_TEXT.to_string()));
            }
        }
        // Pressing Auto again or Detect base is the user's own edit.
        self.note_edited();
        self.after_change(now);
    }

    // ------------------------------------------------------ the save queue

    fn save_done(&mut self, ack: &SaveAck, now: Instant) {
        let Some(photo) = self
            .open
            .as_mut()
            .filter(|photo| photo.state.scan_path == ack.scan)
        else {
            // Not open: a failure stays held and is listed.
            return;
        };
        match &ack.result {
            Ok(saved) => {
                // Scoped to one opening: ignored if it is for another.
                photo.state.acknowledge(ack);
                if ack.photo == photo.state.photo {
                    photo.saved_in_fallback = saved.in_fallback;
                }
            }
            // A frozen photo counts as not open: the snapshot stays held.
            Err(_) if photo.frozen => {}
            Err(SaveFailure::SourceChanged) => self.reclaim_held(true, now),
            // Held, listed, and offered again with *Try again*.
            Err(SaveFailure::Other(_)) => {}
        }
    }

    // ------------------------------------------------------------- closing

    /// Advances a pending close. True when the window should close.
    fn advance_close(&mut self) -> bool {
        let Some(anyway) = self.closing else {
            self.close_step = None;
            return false;
        };
        if !anyway && self.leave() == Leave::SubmitThenYes {
            self.submit_now();
        }
        let step = close_step(
            self.leave(),
            self.carried.is_some(),
            &self.queue.status(),
            self.exports.active(),
            anyway,
        );
        self.close_step = Some(step);
        if step == CloseStep::CloseNow {
            if anyway {
                self.carried = None;
                self.queue.discard_failed();
            }
            self.closing = None;
            return true;
        }
        false
    }

    /// How many writes of the folder memory have been asked for, for tests
    /// (*Use for this roll* is one, a drag none).
    #[doc(hidden)]
    pub fn folder_writes_asked(&self) -> u64 {
        self.next_folder_write
    }

    /// The open photo's id, for tests and the window's own bookkeeping.
    pub fn open_photo_id(&self) -> Option<PhotoId> {
        self.open.as_ref().map(|photo| photo.state.photo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(busy: bool, failed: bool) -> QueueStatus {
        QueueStatus {
            busy,
            failed: match failed {
                true => vec![(PathBuf::from("a.tif"), "The disk is full.".into())],
                false => Vec::new(),
            },
        }
    }

    #[test]
    fn close_step_table() {
        use CloseStep::*;
        let idle = status(false, false);

        // 1. The open photo.
        assert_eq!(
            close_step(Leave::WaitForCheck, false, &idle, false, false),
            Wait
        );
        assert_eq!(
            close_step(Leave::NeedsDecision, false, &idle, false, false),
            AskUnsaved
        );
        assert_eq!(
            close_step(Leave::Yes, true, &idle, false, false),
            AskUnsaved
        );
        // A check comes before the question about carried edits.
        assert_eq!(
            close_step(Leave::WaitForCheck, true, &idle, false, false),
            Wait
        );
        // 2. Exports.
        assert_eq!(
            close_step(Leave::Yes, false, &idle, true, false),
            AskExports
        );
        assert_eq!(
            close_step(Leave::Yes, false, &status(true, true), true, false),
            AskExports
        );
        // 3. Saves on their way.
        assert_eq!(
            close_step(Leave::Yes, false, &status(true, false), false, false),
            Wait
        );
        assert_eq!(
            close_step(
                Leave::SubmitThenYes,
                false,
                &status(true, true),
                false,
                false
            ),
            Wait
        );
        // 4. Saves that failed.
        assert_eq!(
            close_step(Leave::Yes, false, &status(false, true), false, false),
            AskUnsaved
        );
        // 5. Nothing left.
        assert_eq!(close_step(Leave::Yes, false, &idle, false, false), CloseNow);
        assert_eq!(
            close_step(Leave::SubmitThenYes, false, &idle, false, false),
            CloseNow
        );

        // Close without saving gives up what cannot be saved…
        assert_eq!(
            close_step(
                Leave::NeedsDecision,
                true,
                &status(false, true),
                false,
                true
            ),
            CloseNow
        );
        // …but still waits for a healthy request, then closes.
        assert_eq!(
            close_step(
                Leave::NeedsDecision,
                true,
                &status(true, false),
                false,
                true
            ),
            Wait
        );
        assert_eq!(
            close_step(Leave::NeedsDecision, true, &idle, false, true),
            CloseNow
        );
    }

    #[test]
    fn every_banner_has_something_to_say() {
        let doubts = [
            Doubt::FingerprintDiffers,
            Doubt::HashDiffers,
            Doubt::NoBaseline,
            Doubt::CouldNotCheck,
            Doubt::EditsDamaged,
            Doubt::OrphanOffered,
            Doubt::SourceChangedSinceOpen,
            Doubt::CarriedOver,
        ];
        for doubt in doubts {
            assert!(Banner::Doubt(doubt).text().ends_with('.'));
        }
        assert!(Banner::ReadOnly("held".into()).text().contains("held"));
        assert!(
            Banner::RebuildFailed("no room".into())
                .text()
                .contains("no room")
        );
    }
}
