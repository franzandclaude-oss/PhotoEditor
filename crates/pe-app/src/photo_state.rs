//! Everything the app holds about one open photo's edits: the documents
//! being edited, what is known to be on disk, and whether the stored edits
//! may be trusted to belong to this scan.
//!
//! All of it is plain state with no files and no threads, except
//! [`PhotoState::open`], which reads stored edits through an
//! [`EditsStore`]. The rules about *when* things happen live in the session.

use crate::save_queue::{Baseline, PreviewSource, SaveAck, SaveRequest};
use crate::worker::PhotoId;
use pe_engine::{
    Conversion, EditDoc, FilmSetup, Fingerprint, History, InputProfileChoice, ScanHeader, ScanType,
    SourceStamp, Trim, classify,
};
use pe_io::ExportMeta;
use pe_sidecar::{Loaded, Sidecar, SidecarError, fallback_path, sidecar_path};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Whether the stored edits may be trusted to belong to this scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanMatch {
    Trusted,
    /// The whole file is being hashed to find out.
    Checking,
    Unconfirmed(Doubt),
}

/// Why edits are not trusted, which decides the answers offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doubt {
    // Answered by Keep edits / Start again.
    FingerprintDiffers,
    HashDiffers,
    NoBaseline,
    CouldNotCheck,
    /// Answered by Start again.
    EditsDamaged,
    /// Answered by Use them / Ignore.
    OrphanOffered,
    /// Answered by Reload.
    SourceChangedSinceOpen,
    /// Answered by Keep my changes / Discard them.
    CarriedOver,
}

/// Edits that exist only in memory, handed to [`PhotoState::open`].
#[derive(Clone, Debug)]
pub struct Unsaved {
    pub sidecar: Sidecar,
    /// false: the save queue owns this snapshot and will write it. true: it
    /// was carried over a *Reload* and nobody else has it.
    pub carried: bool,
    /// With carried edits: the save queue's newest snapshot for this scan,
    /// which will reach the disk before anything this opening writes. The
    /// carried edits are laid over it instead of over the disk (IH-5).
    pub over: Option<Box<Sidecar>>,
}

/// Where the worker reads sidecars from. The real one calls `pe_sidecar`;
/// tests count the calls.
pub trait EditsStore: Send + Sync {
    fn load(&self, path: &Path) -> Result<Loaded, SidecarError>;
    fn find_orphan(&self, folder: &Path, fp: &Fingerprint) -> Option<PathBuf>;
}

/// The store the app uses: the files themselves.
#[derive(Clone, Copy, Debug, Default)]
pub struct DiskStore;

impl EditsStore for DiskStore {
    fn load(&self, path: &Path) -> Result<Loaded, SidecarError> {
        pe_sidecar::load(path)
    }

    fn find_orphan(&self, folder: &Path, fp: &Fingerprint) -> Option<PathBuf> {
        pe_sidecar::find_orphan(folder, fp)
    }
}

/// What `open` found at one location.
// Made and matched on once per opening, never stored: boxing would only
// complicate the table in `choose_edits`.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, PartialEq)]
pub enum Found {
    Missing,
    Valid { sidecar: Sidecar, recovered: bool },
    TooNew,
    Unreadable(String),
    Damaged,
}

impl Found {
    fn from_load(result: Result<Loaded, SidecarError>) -> Self {
        match result {
            Ok(Loaded::Ok(sidecar)) => Found::Valid {
                sidecar,
                recovered: false,
            },
            Ok(Loaded::RecoveredFromBackup(sidecar)) => Found::Valid {
                sidecar,
                recovered: true,
            },
            Err(SidecarError::TooNew) => Found::TooNew,
            Err(SidecarError::Os(err)) if err.kind() == ErrorKind::NotFound => Found::Missing,
            // A file that exists but cannot be read is never taken for
            // absent or damaged: it may be newer than anything else.
            Err(SidecarError::Os(err)) => Found::Unreadable(err.to_string()),
            Err(SidecarError::Corrupt | SidecarError::LastVersion) => Found::Damaged,
        }
    }
}

/// Which stored edits to use, given what is beside the scan and what is in
/// the fallback folder.
// Made and matched on once per opening, never stored: boxing would only
// complicate the table in `choose_edits`.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, PartialEq)]
pub enum Chosen {
    Nothing,
    Use {
        sidecar: Sidecar,
        from_fallback: bool,
        recovered: bool,
        /// Unrelated edits exist in the other place and were left alone.
        other_ignored: bool,
    },
    NewerApp,
    Unreadable(String),
    DamagedNoBackup,
}

/// Pure: the whole rule for choosing between the two places.
pub fn choose_edits(beside_scan: Found, fallback: Found) -> Chosen {
    use Found::*;
    let single = |sidecar, recovered, from_fallback| Chosen::Use {
        sidecar,
        from_fallback,
        recovered,
        other_ignored: false,
    };
    match (beside_scan, fallback) {
        // A newer file is never bypassed for an older one.
        (TooNew, _) | (_, TooNew) => Chosen::NewerApp,
        // Nor is one that exists but cannot be read: it may be newer than
        // anything else.
        (Unreadable(why), _) | (_, Unreadable(why)) => Chosen::Unreadable(why),
        (Missing, Missing) => Chosen::Nothing,
        (Valid { sidecar, recovered }, Missing | Damaged) => single(sidecar, recovered, false),
        (Missing | Damaged, Valid { sidecar, recovered }) => single(sidecar, recovered, true),
        (
            Valid {
                sidecar: beside,
                recovered: beside_recovered,
            },
            Valid {
                sidecar: other,
                recovered: other_recovered,
            },
        ) => {
            let replaces = |new: &Sidecar, old: &Sidecar| {
                !old.lineage.is_empty() && new.supersedes.contains(&old.lineage)
            };
            let same_edits = !beside.lineage.is_empty() && beside.lineage == other.lineage;
            if replaces(&other, &beside) {
                // Made by Start again when the folder could not be written.
                single(other, other_recovered, true)
            } else if replaces(&beside, &other) {
                single(beside, beside_recovered, false)
            } else if same_edits {
                match other.save_count > beside.save_count {
                    true => single(other, other_recovered, true),
                    false => single(beside, beside_recovered, false),
                }
            } else {
                // Unrelated: `save_count` means nothing between them.
                Chosen::Use {
                    sidecar: beside,
                    from_fallback: false,
                    recovered: beside_recovered,
                    other_ignored: true,
                }
            }
        }
        (Damaged, Missing | Damaged) | (Missing, Damaged) => Chosen::DamagedNoBackup,
    }
}

/// Rules 2 to 6 of "is this still the same scan?", for edits that were
/// stored for some file: the first that applies decides.
fn match_rules(
    stored: &Sidecar,
    fingerprint: &Fingerprint,
    modified_ms: Option<i64>,
    from_queue: bool,
) -> ScanMatch {
    // A modified time the system did not give is never "the same".
    let same_time = modified_ms.is_some() && stored.scan_modified_ms == modified_ms;
    if stored.fingerprint != *fingerprint {
        // 2. Made for a file that looked different.
        ScanMatch::Unconfirmed(Doubt::FingerprintDiffers)
    } else if from_queue && same_time {
        // 3. Submitted, for this same file, by a photo that was itself
        // trusted; its whole-file hash may simply not be written yet.
        ScanMatch::Trusted
    } else if stored.scan_full_hash.is_none() {
        // 4. A missing baseline is never a match, whatever the time says.
        ScanMatch::Unconfirmed(Doubt::NoBaseline)
    } else if same_time {
        // 5. Accepted on the modified time: a heuristic, not a check.
        ScanMatch::Trusted
    } else {
        // 6. Hash the whole file to find out.
        ScanMatch::Checking
    }
}

/// How the stored edits were found. What may be done with them is
/// `scan_match` and `read_only`, not this.
#[derive(Debug, PartialEq)]
pub enum OpenOutcome {
    Fresh,
    Loaded,
    FromQueue,
    Carried,
    RecoveredFromBackup,
    /// Read by `open`, so *Use them* needs no further read.
    OrphanFound {
        path: PathBuf,
        sidecar: Box<Sidecar>,
    },
    NewerApp,
    Unreadable(String),
    DamagedNoBackup,
}

/// Something that settles, or raises, a doubt.
#[derive(Clone, Debug, PartialEq)]
pub enum Resolution {
    // From the session.
    CheckEqual { stamp: SourceStamp },
    CheckDiffers { full_hash: String },
    CheckFailed,
    SourceChanged,
    // From the user.
    KeepEdits,
    StartAgain,
    UseOrphan,
    IgnoreOrphan,
}

/// May the open photo's state be dropped right now?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    Yes,
    SubmitThenYes,
    WaitForCheck,
    NeedsDecision,
}

/// Pure: the one gate for dropping a photo's state.
pub fn may_leave(dirty: bool, scan_match: ScanMatch, read_only: bool) -> Leave {
    if !dirty || read_only {
        return Leave::Yes;
    }
    match scan_match {
        // Hand the edits to the save queue, then go at once.
        ScanMatch::Trusted => Leave::SubmitThenYes,
        ScanMatch::Checking => Leave::WaitForCheck,
        ScanMatch::Unconfirmed(_) => Leave::NeedsDecision,
    }
}

fn histories_of(sidecar: &Sidecar) -> Vec<History<EditDoc>> {
    sidecar
        .versions
        .iter()
        .map(|version| History::new(version.doc.clone()))
        .collect()
}

/// A change was refused because the edits would become too large to save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLarge;

/// One open photo's edits. See the module's description.
#[derive(Debug)]
pub struct PhotoState {
    pub photo: PhotoId,
    pub scan_path: PathBuf,
    pub source: SourceStamp,
    /// What is on disk as far as this opening knows.
    pub last_saved: Sidecar,
    /// Known only after this opening's first acknowledged save, or a load
    /// from disk.
    pub saved_to: Option<PathBuf>,
    /// `histories[i].current()` is the truth for version `i`'s document.
    pub histories: Vec<History<EditDoc>>,
    /// Goes up by one on every change that must reach disk. Only ever
    /// compared with revisions of the same `PhotoId`.
    pub revision: u64,
    /// An edit changed the tone or the conversion since the session last
    /// asked ([`PhotoState::take_tone_edited`]). Auto's starting point is
    /// not an edit (it does not pass through `apply_edit`).
    tone_edited: bool,
    /// Newest revision of this `PhotoId` known to be on disk.
    pub saved_revision: u64,
    pub scan_match: ScanMatch,
    pub read_only: bool,
    /// Unrelated edits for this scan exist in the app's own folder.
    pub other_edits_ignored: bool,
    /// The fingerprint of the file that is loaded.
    fingerprint: Fingerprint,
    /// Version names, the current version, export details and lineage of
    /// the edits being worked on. Its documents are not kept up to date:
    /// the histories are.
    shell: Sidecar,
    /// The document a photo with no edits starts from.
    fresh: EditDoc,
    /// What is believed about the edits **on disk**, whatever the user has
    /// since answered: where `discard_unsaved` returns to.
    base_match: ScanMatch,
    /// The whole-file hash of the loaded file, once known.
    baseline: Option<String>,
    /// The hash a check found, when it differed from the stored one.
    actual_hash: Option<String>,
    /// `save_count` is this plus `revision`. Never lowered, and raised
    /// whenever `revision` is moved back, so that every snapshot this
    /// opening hands out has a higher `save_count` than any handed out
    /// before it, and than any it carried over or found on disk: see
    /// [`PhotoState::count_above`].
    count_base: u64,
    /// Edits found under another name, while they are on offer.
    orphan: Option<Sidecar>,
    /// `last_saved` is a snapshot this photo took back from the save queue
    /// (`take_back`) and has not yet been written: Discard returns to it
    /// but leaves it unsaved (IH-2). Cleared by the next acknowledged save.
    taken_back_unwritten: bool,
    /// `last_saved` came from the save queue, not the disk (the photo was
    /// opened from a snapshot still on its way). Cleared by an ack.
    from_queue: bool,
    /// The newest snapshot this opening has handed to the save queue and
    /// not yet seen acknowledged: what Discard returns to (decision 24).
    pending: Option<(u64, Sidecar)>,
    /// Why edits wait, if they do (stage 3, Task 8, call C10). Set and
    /// cleared by the session; the one gate is here, where edits enter the
    /// history, so no path can go round it.
    edits_wait: EditsWait,
    /// An edit was turned away by the wait since this was last taken.
    wait_refused: bool,
}

/// Why the open photo takes no edit (stage 3, Task 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditsWait {
    /// Edits are taken.
    No,
    /// Auto is working out the conversion: nothing changes, Undo and Redo
    /// included, so no answer can land on top of a choice made after
    /// asking.
    Auto,
    /// The current version is a raw negative with no conversion and no
    /// Auto is pending (the levels could not be rebuilt): the only things
    /// taken are Undo, Redo and a change of the scan type, so that
    /// Auto's answer always finds the step it belongs in.
    Unconverted,
}

impl PhotoState {
    /// Reads the stored edits for a scan and decides what may be done with
    /// them. Runs on the worker before the pixels are loaded (it decides
    /// the input profile), so it takes header facts.
    ///
    /// This is the **only** place stored edits are read into an open photo.
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        photo: PhotoId,
        scan_path: &Path,
        header: &ScanHeader,
        fingerprint: Fingerprint,
        source: SourceStamp,
        unsaved: Option<Unsaved>,
        store: &dyn EditsStore,
        data_dir: &Path,
        folder_default: Option<&FilmSetup>,
    ) -> (Self, OpenOutcome) {
        let fresh = EditDoc {
            film: classify(&header.meta, header.image.channels, folder_default),
            ..EditDoc::default()
        };
        let new_edits = || Sidecar::new(fingerprint.clone(), fresh.clone());
        let (queued, carried) = match unsaved {
            Some(unsaved) if unsaved.carried => {
                (unsaved.over.map(|over| *over), Some(unsaved.sidecar))
            }
            Some(unsaved) => (Some(unsaved.sidecar), None),
            None => (None, None),
        };

        struct Disk {
            sidecar: Sidecar,
            outcome: OpenOutcome,
            scan_match: ScanMatch,
            read_only: bool,
            saved_to: Option<PathBuf>,
            other_ignored: bool,
            orphan: Option<Sidecar>,
        }
        let plain = |sidecar, outcome, scan_match, read_only| Disk {
            sidecar,
            outcome,
            scan_match,
            read_only,
            saved_to: None,
            other_ignored: false,
            orphan: None,
        };

        let disk = if let Some(snapshot) = queued {
            // The save queue owns these edits and will write them: the disk
            // is not read.
            let scan_match = match_rules(&snapshot, &fingerprint, source.modified_ms, true);
            plain(snapshot, OpenOutcome::FromQueue, scan_match, false)
        } else {
            let beside = sidecar_path(scan_path);
            let in_fallback = fallback_path(data_dir, scan_path, &fingerprint);
            let chosen = choose_edits(
                Found::from_load(store.load(&beside)),
                Found::from_load(store.load(&in_fallback)),
            );
            match chosen {
                Chosen::Use {
                    sidecar,
                    from_fallback,
                    recovered,
                    other_ignored,
                } => {
                    let scan_match = match_rules(&sidecar, &fingerprint, source.modified_ms, false);
                    let outcome = match recovered {
                        true => OpenOutcome::RecoveredFromBackup,
                        false => OpenOutcome::Loaded,
                    };
                    Disk {
                        saved_to: Some(if from_fallback { in_fallback } else { beside }),
                        other_ignored,
                        ..plain(sidecar, outcome, scan_match, false)
                    }
                }
                Chosen::NewerApp => {
                    plain(new_edits(), OpenOutcome::NewerApp, ScanMatch::Trusted, true)
                }
                Chosen::Unreadable(why) => plain(
                    new_edits(),
                    OpenOutcome::Unreadable(why),
                    ScanMatch::Trusted,
                    true,
                ),
                Chosen::DamagedNoBackup => plain(
                    new_edits(),
                    OpenOutcome::DamagedNoBackup,
                    ScanMatch::Unconfirmed(Doubt::EditsDamaged),
                    false,
                ),
                Chosen::Nothing => {
                    let orphan = scan_path
                        .parent()
                        .and_then(|folder| store.find_orphan(folder, &fingerprint))
                        .and_then(|path| match store.load(&path) {
                            Ok(Loaded::Ok(sidecar)) => Some((path, sidecar)),
                            _ => None,
                        });
                    match orphan {
                        Some((path, sidecar)) => Disk {
                            orphan: Some(sidecar.clone()),
                            ..plain(
                                new_edits(),
                                OpenOutcome::OrphanFound {
                                    path,
                                    sidecar: Box::new(sidecar),
                                },
                                ScanMatch::Unconfirmed(Doubt::OrphanOffered),
                                false,
                            )
                        },
                        None => plain(new_edits(), OpenOutcome::Fresh, ScanMatch::Trusted, false),
                    }
                }
            }
        };

        let stored_edits = matches!(
            disk.outcome,
            OpenOutcome::Loaded | OpenOutcome::RecoveredFromBackup | OpenOutcome::FromQueue
        );
        let baseline = match (stored_edits, disk.scan_match) {
            (true, ScanMatch::Trusted) => disk.sidecar.scan_full_hash.clone(),
            _ => None,
        };
        let mut state = PhotoState {
            photo,
            scan_path: scan_path.to_path_buf(),
            source,
            histories: histories_of(&disk.sidecar),
            shell: disk.sidecar.clone(),
            count_base: disk.sidecar.save_count,
            last_saved: disk.sidecar,
            saved_to: disk.saved_to,
            revision: 0,
            tone_edited: false,
            saved_revision: 0,
            scan_match: disk.scan_match,
            base_match: disk.scan_match,
            read_only: disk.read_only,
            other_edits_ignored: disk.other_ignored,
            fingerprint,
            fresh,
            baseline,
            actual_hash: None,
            orphan: disk.orphan,
            taken_back_unwritten: false,
            from_queue: disk.outcome == OpenOutcome::FromQueue,
            pending: None,
            edits_wait: EditsWait::No,
            wait_refused: false,
        };
        let mut outcome = disk.outcome;

        // Edits carried over a reload are laid over what is really on disk,
        // as unsaved changes, and are never trusted without the user's
        // answer. Over a read-only photo they are not laid at all: the
        // session goes on holding them.
        if let Some(carried) = carried
            && !state.read_only
        {
            state.histories = histories_of(&carried);
            state.revision = 1;
            // Saves of these edits made before the reload may still reach
            // the disk with this count: the ones made from now on must
            // win over them.
            state.count_above(carried.save_count);
            state.shell = carried;
            state.scan_match = ScanMatch::Unconfirmed(Doubt::CarriedOver);
            state.baseline = None;
            outcome = OpenOutcome::Carried;
        }
        (state, outcome)
    }

    pub fn dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    /// True only when the edits are trusted and the photo is not read-only:
    /// the one gate for saving and exporting.
    pub fn may_persist(&self) -> bool {
        self.scan_match == ScanMatch::Trusted && !self.read_only
    }

    /// Whether the whole file has to be hashed to settle a doubt.
    pub fn needs_check(&self) -> bool {
        self.scan_match == ScanMatch::Checking || self.base_match == ScanMatch::Checking
    }

    /// The whole-file hash stored with the edits a check is about.
    pub fn stored_hash(&self) -> Option<&str> {
        match self.base_match {
            ScanMatch::Checking => self.last_saved.scan_full_hash.as_deref(),
            _ => self.shell.scan_full_hash.as_deref(),
        }
    }

    /// The fingerprint of the loaded file.
    pub fn fingerprint(&self) -> &Fingerprint {
        &self.fingerprint
    }

    /// Apply a finished save. Ignored unless it is for this opening, it
    /// succeeded, and it is not older than what is already known to be on
    /// disk. Never reads the working document, and never changes `revision`
    /// or the histories.
    pub fn acknowledge(&mut self, ack: &SaveAck) {
        let Ok(saved) = &ack.result else {
            return;
        };
        if ack.photo != self.photo || ack.revision < self.saved_revision {
            return;
        }
        self.last_saved = (*saved.written).clone();
        self.saved_to = Some(saved.path.clone());
        self.saved_revision = ack.revision;
        self.count_base = self.count_base.max(saved.written.save_count);
        self.taken_back_unwritten = false;
        self.from_queue = false;
        if self
            .pending
            .as_ref()
            .is_some_and(|(revision, _)| *revision <= ack.revision)
        {
            self.pending = None;
        }
        // This photo now has a sidecar of its own.
        self.orphan = None;
        if self.base_match != ScanMatch::Unconfirmed(Doubt::SourceChangedSinceOpen) {
            self.base_match = ScanMatch::Trusted;
            self.baseline = Some(saved.full_hash.clone());
        }
    }

    /// The edits as they stand, as a sidecar.
    pub fn current_sidecar(&self) -> Sidecar {
        let mut sidecar = self.shell.clone();
        for (version, history) in sidecar.versions.iter_mut().zip(&self.histories) {
            version.doc = (**history.current()).clone();
        }
        sidecar.fingerprint = self.fingerprint.clone();
        sidecar.scan_modified_ms = self.source.modified_ms;
        sidecar.scan_full_hash = self.baseline.clone();
        // Saturating, never wrapping: the counts read from disk are at most
        // `MAX_SAVE_COUNT`, far below where this could saturate, and a
        // count above that is refused by the save, not written.
        sidecar.save_count = self.count_base.saturating_add(self.revision);
        sidecar
    }

    /// Makes the `save_count` of what is held now higher than `count`.
    fn count_above(&mut self, count: u64) {
        let now = self.count_base.saturating_add(self.revision);
        if now <= count {
            self.count_base = count.saturating_add(1).saturating_sub(self.revision);
        }
    }

    /// Moves `revision` back to `revision` without lowering the
    /// `save_count` of what is held.
    fn rewind(&mut self, revision: u64) {
        let now = self.count_base.saturating_add(self.revision);
        self.revision = revision;
        self.count_base = now.saturating_sub(revision);
    }

    /// Whether the edits, changed by `change`, would still be small enough
    /// to save. Asked before a change that can make them much larger is
    /// accepted, so that it is refused instead of making every later save
    /// fail.
    pub fn would_fit(&self, change: impl FnOnce(&mut Sidecar)) -> bool {
        let mut sidecar = self.current_sidecar();
        change(&mut sidecar);
        sidecar.fits_in_file()
    }

    /// An owned, complete snapshot for the save queue.
    pub fn snapshot(&self, preview: Option<PreviewSource>, fallback_dir: &Path) -> SaveRequest {
        SaveRequest {
            scan: self.scan_path.clone(),
            photo: self.photo,
            revision: self.revision,
            sidecar: self.current_sidecar(),
            baseline: match self.baseline {
                Some(_) => Baseline::Known,
                None => Baseline::Compute {
                    expected: self.source,
                },
            },
            preview,
            fallback_dir: fallback_dir.to_path_buf(),
        }
    }

    fn history(&self) -> &History<EditDoc> {
        let last = self.histories.len().saturating_sub(1);
        &self.histories[self.shell.current.min(last)]
    }

    fn history_mut(&mut self) -> &mut History<EditDoc> {
        let last = self.histories.len().saturating_sub(1);
        &mut self.histories[self.shell.current.min(last)]
    }

    /// The current version's document.
    pub fn doc(&self) -> &Arc<EditDoc> {
        self.history().current()
    }

    /// Changes the current version's document. The tone, the conversion and
    /// the trim are made valid first (R-C5), so a value that isn't a number
    /// can neither be kept nor make every edit look like a change, and no
    /// edit can leave a document that a save refuses. A change that changes
    /// nothing is not an edit.
    pub fn edit(&mut self, f: impl FnOnce(&mut EditDoc)) {
        self.apply_edit(f, |history, doc| history.commit(doc));
    }

    /// The part `edit` and `edit_dragging` share: apply `f` to a copy, make
    /// the tone valid, and only if something changed note a tone edit, hand
    /// the new document to `commit` and bump the revision.
    fn apply_edit(
        &mut self,
        f: impl FnOnce(&mut EditDoc),
        commit: impl FnOnce(&mut History<EditDoc>, EditDoc),
    ) {
        if self.edits_wait == EditsWait::Auto {
            self.wait_refused = true;
            return;
        }
        let mut doc = (**self.doc()).clone();
        f(&mut doc);
        // On an unconverted negative only a change of the scan type lands.
        if self.edits_wait == EditsWait::Unconverted
            && doc.film.scan_type == self.doc().film.scan_type
        {
            self.wait_refused = true;
            return;
        }
        // To a developed scan from a raw one the trim goes in the same step
        // (call C5): developed scans have none. The conversion stays in
        // the document, unused, so changing back restores it.
        let before = self.doc().film.scan_type;
        if doc.film.scan_type == ScanType::DevelopedPositive
            && before != ScanType::DevelopedPositive
        {
            doc.geometry.trim = None;
        }
        doc.tone.make_valid();
        if let Some(conversion) = &mut doc.conversion {
            conversion.make_valid();
        }
        doc.geometry.trim = Trim::make_valid(
            doc.geometry.trim,
            self.fingerprint.width,
            self.fingerprint.height,
        );
        if doc != **self.doc() {
            self.tone_edited |=
                doc.tone != self.doc().tone || doc.conversion != self.doc().conversion;
            commit(self.history_mut(), doc);
            self.revision += 1;
        }
    }

    /// Edits wait or not (Task 8): see the field.
    pub fn set_edits_wait(&mut self, wait: EditsWait) {
        self.edits_wait = wait;
    }

    /// Why edits wait, if they do.
    pub fn edits_wait(&self) -> EditsWait {
        self.edits_wait
    }

    /// Whether an edit was turned away by the wait since this was last
    /// asked.
    pub fn take_wait_refusal(&mut self) -> bool {
        std::mem::take(&mut self.wait_refused)
    }

    /// Auto's answer becomes the photo's starting conversion, whatever the
    /// wait: made valid, and put into the starting step of the history
    /// ([`History::replace_start`]) or, right after a scan-type change to
    /// raw negative, into that change's own step
    /// ([`History::replace_newest`]), so one Undo still returns to the scan
    /// as it was. `fresh` keeps the document without a conversion, so
    /// *Start again* works Auto out again. The revision rises: the result
    /// is saved by the next save (call C17). If neither fits (nothing
    /// should reach here then) it is an ordinary step.
    pub fn start_with_auto(&mut self, mut conversion: Conversion) {
        conversion.make_valid();
        let mut doc = (**self.doc()).clone();
        doc.conversion = Some(conversion);
        // The newest step is a change to raw negative: the one before it
        // was something else (the history holds no tags).
        let flipped = !self.history().can_redo()
            && self
                .history()
                .previous()
                .is_some_and(|before| before.film.scan_type != ScanType::RawNegative);
        let history = self.history_mut();
        let replaced = match flipped {
            true => history.replace_newest(doc.clone()),
            false => history.replace_start(doc.clone()),
        };
        if !replaced {
            history.commit(doc);
        }
        // Saved by the next save, but only where the edits are this scan's:
        // on an unconfirmed photo Auto's answer is for viewing, and it is
        // the user's answer to the banner (*Keep edits*) that raises the
        // revision and so saves it. Leaving such a photo needs no decision
        // for Auto's work alone.
        if self.scan_match == ScanMatch::Trusted {
            self.revision += 1;
        }
    }

    /// The version whose tone or conversion an edit has changed since this
    /// was last asked, if any (undo, redo and version switches are not edits).
    pub fn take_tone_edited(&mut self) -> Option<usize> {
        std::mem::take(&mut self.tone_edited).then(|| self.current_version())
    }

    /// One step of a drag (Task 11): as [`PhotoState::edit`], but steps
    /// with the same `tag` share one undo step until [`PhotoState::end_drag`]
    /// (or an undo, a redo or any other edit).
    pub fn edit_dragging(&mut self, tag: &'static str, f: impl FnOnce(&mut EditDoc)) {
        self.apply_edit(f, |history, doc| history.commit_coalesced(doc, tag));
    }

    /// The drag is over: what it did stays as one undo step, or none if it
    /// ended where it began.
    pub fn end_drag(&mut self) {
        self.history_mut().end_coalesce();
    }

    /// Steps back. `Ok(false)` if there is nothing to undo. Refused, with
    /// nothing changed, if the step would make the edits too large to save
    /// (an earlier document can hold a large custom profile that other
    /// versions have since been given too).
    pub fn undo(&mut self) -> Result<bool, TooLarge> {
        if self.edits_wait == EditsWait::Auto || !self.history_mut().undo() {
            return Ok(false);
        }
        if !self.current_sidecar().fits_in_file() {
            self.history_mut().redo();
            return Err(TooLarge);
        }
        self.revision += 1;
        Ok(true)
    }

    /// Steps forward again, refused as [`PhotoState::undo`] is.
    pub fn redo(&mut self) -> Result<bool, TooLarge> {
        if self.edits_wait == EditsWait::Auto || !self.history_mut().redo() {
            return Ok(false);
        }
        if !self.current_sidecar().fits_in_file() {
            self.history_mut().undo();
            return Err(TooLarge);
        }
        self.revision += 1;
        Ok(true)
    }

    pub fn can_undo(&self) -> bool {
        self.history().can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history().can_redo()
    }

    pub fn version_names(&self) -> Vec<&str> {
        self.shell
            .versions
            .iter()
            .map(|version| version.name.as_str())
            .collect()
    }

    pub fn current_version(&self) -> usize {
        self.shell.current
    }

    pub fn switch_version(&mut self, i: usize) {
        if i < self.histories.len() && i != self.shell.current {
            self.shell.current = i;
            self.revision += 1;
        }
    }

    /// Adds a copy of the current version and makes it current.
    pub fn add_version(&mut self, name: &str) {
        if self.edits_wait != EditsWait::No {
            return;
        }
        let doc = (**self.doc()).clone();
        let current = self.shell.current;
        if let Some(version) = self.shell.versions.get_mut(current) {
            version.doc = doc.clone();
        }
        let before = self.shell.versions.len();
        self.shell.add_version(name);
        if self.shell.versions.len() > before {
            self.histories.push(History::new(doc));
            self.revision += 1;
        }
    }

    pub fn rename_version(&mut self, i: usize, name: &str) {
        let before = self.shell.versions.get(i).map(|v| v.name.clone());
        self.shell.rename_version(i, name);
        if before != self.shell.versions.get(i).map(|v| v.name.clone()) {
            self.revision += 1;
        }
    }

    /// Deletes version `i`. The last version is never deleted.
    pub fn delete_version(&mut self, i: usize) {
        if self.edits_wait == EditsWait::No
            && i < self.histories.len()
            && self.shell.delete_version(i).is_ok()
        {
            self.histories.remove(i);
            self.revision += 1;
        }
    }

    pub fn export_meta(&self) -> &ExportMeta {
        &self.shell.export_meta
    }

    pub fn set_export_meta(&mut self, meta: ExportMeta) {
        if meta != self.shell.export_meta {
            self.shell.export_meta = meta;
            self.revision += 1;
        }
    }

    /// The edits found under another name, while they are on offer.
    pub fn orphan(&self) -> Option<&Sidecar> {
        self.orphan.as_ref()
    }

    /// Settles or raises a doubt. Only changes state in memory; an answer
    /// that does not fit the present doubt changes nothing.
    pub fn resolve(&mut self, resolution: Resolution) {
        use Doubt::*;
        use ScanMatch::*;
        let keepable = matches!(
            self.scan_match,
            Unconfirmed(FingerprintDiffers | HashDiffers | NoBaseline | CouldNotCheck)
        );
        match resolution {
            Resolution::CheckEqual { .. } => {
                let stored = self.stored_hash().map(str::to_owned);
                if self.base_match == Checking {
                    self.base_match = Trusted;
                }
                if self.scan_match == Checking {
                    self.scan_match = Trusted;
                    self.baseline = stored;
                    // The stored modified time is out of date: a change to
                    // save.
                    self.revision += 1;
                }
            }
            Resolution::CheckDiffers { full_hash } => {
                self.actual_hash = Some(full_hash);
                self.check_ended(Unconfirmed(HashDiffers));
            }
            Resolution::CheckFailed => self.check_ended(Unconfirmed(CouldNotCheck)),
            Resolution::SourceChanged => {
                self.scan_match = Unconfirmed(SourceChangedSinceOpen);
                self.base_match = Unconfirmed(SourceChangedSinceOpen);
            }
            Resolution::KeepEdits => {
                if keepable || self.scan_match == Unconfirmed(CarriedOver) {
                    self.scan_match = Trusted;
                    self.fit_trims_to_the_scan();
                    // The next save records a baseline for the file as it
                    // is now.
                    self.baseline = self.actual_hash.clone();
                    self.revision += 1;
                }
            }
            Resolution::StartAgain => {
                let damaged = self.scan_match == Unconfirmed(EditsDamaged);
                if keepable || damaged {
                    let mut shell = Sidecar::new(self.fingerprint.clone(), self.fresh.clone());
                    if !damaged {
                        // What makes the new edits win over the old file if
                        // they have to be saved somewhere else.
                        let old = &self.last_saved;
                        shell.supersedes = old.supersedes.clone();
                        if !old.lineage.is_empty() {
                            shell.note_superseded(old.lineage.clone());
                        }
                    }
                    self.histories = histories_of(&shell);
                    self.shell = shell;
                    self.scan_match = Trusted;
                    self.baseline = self.actual_hash.clone();
                    self.revision += 1;
                }
            }
            Resolution::UseOrphan => {
                if self.scan_match == Unconfirmed(OrphanOffered)
                    && let Some(orphan) = self.orphan.clone()
                {
                    self.scan_match =
                        match_rules(&orphan, &self.fingerprint, self.source.modified_ms, false);
                    self.baseline = match self.scan_match {
                        Trusted => orphan.scan_full_hash.clone(),
                        _ => None,
                    };
                    self.histories = histories_of(&orphan);
                    self.fit_trims_to_the_scan();
                    // Nothing was saved under the fresh edits (they were
                    // in doubt), so only the orphan's count matters; the
                    // change below puts the next save above it.
                    self.count_base = self.count_base.max(orphan.save_count);
                    self.shell = orphan;
                    self.revision += 1;
                }
            }
            Resolution::IgnoreOrphan => {
                if self.scan_match == Unconfirmed(OrphanOffered) {
                    self.orphan = None;
                    self.scan_match = Trusted;
                    self.base_match = Trusted;
                }
            }
        }
    }

    /// Makes every trim, in every version and in everything undo and redo
    /// can bring back, fit the loaded scan ([`Trim::make_valid`]), so the
    /// fingerprint this state saves under and the trims it saves always
    /// agree. Edits kept for a scan of another size need it: the file's
    /// check refuses a trim outside the scan, and every save would fail.
    fn fit_trims_to_the_scan(&mut self) {
        let (width, height) = (self.fingerprint.width, self.fingerprint.height);
        for history in &mut self.histories {
            history.fix_all(|doc| {
                let mut fitted = doc.clone();
                // A trim the picture already draws as no trim (wholly
                // outside the scan, reversed, or empty once cut to it) goes,
                // so the picture does not change when it is fitted;
                // `make_valid` would turn it into a corner sliver.
                let scan = (width, height);
                let drawn_whole =
                    doc.geometry.placed(scan, 0, scan).kept() == (0, 0, width, height);
                fitted.geometry.trim = match doc.geometry.trim {
                    Some(trim)
                        if drawn_whole
                            && (trim.x0, trim.y0, trim.x1, trim.y1) != (0, 0, width, height) =>
                    {
                        None
                    }
                    trim => Trim::make_valid(trim, width, height),
                };
                fitted
            });
        }
    }

    fn check_ended(&mut self, verdict: ScanMatch) {
        if self.base_match == ScanMatch::Checking {
            self.base_match = verdict;
        }
        if self.scan_match == ScanMatch::Checking {
            self.scan_match = verdict;
        }
    }

    /// Throw away everything not yet saved: versions, their names, the
    /// current version, export details and histories are rebuilt from
    /// `last_saved` alone, and the doubt about what is on disk, if any,
    /// stands again.
    /// Returns to what the save queue already holds from this opening, if
    /// anything, else to what is on disk (decision 24). Either way what is
    /// on screen afterwards is what will be on disk, and the queue owns it:
    /// Discard means the same as the leave gate's "unsaved".
    pub fn discard_unsaved(&mut self) {
        if let Some((revision, sidecar)) = self.pending.clone() {
            self.histories = histories_of(&sidecar);
            self.shell = sidecar;
            self.rewind(revision);
            // It was handed out trusted, and its ack will make the edits on
            // disk trusted, unless the scan changed since opening.
            self.scan_match = match self.base_match {
                ScanMatch::Unconfirmed(Doubt::SourceChangedSinceOpen) => self.base_match,
                _ => ScanMatch::Trusted,
            };
            return;
        }
        self.shell = self.last_saved.clone();
        self.histories = histories_of(&self.last_saved);
        self.rewind(self.saved_revision);
        self.count_base = self.count_base.max(self.last_saved.save_count);
        self.scan_match = self.base_match;
        if self.scan_match != ScanMatch::Trusted {
            self.baseline = None;
        }
        if self.taken_back_unwritten {
            // What it returns to has never reached the disk: still unsaved.
            self.revision += 1;
        }
    }

    /// The queue has handed back a snapshot this photo was opened from: its
    /// edits are no longer owned by anything else, so the photo becomes
    /// dirty.
    pub fn take_back(&mut self) {
        self.revision += 1;
        self.taken_back_unwritten = true;
        self.pending = None;
    }

    /// The queue has handed back this photo's own failed snapshot: it is
    /// no longer pending. If `last_saved` itself came from the queue, it
    /// has not been written either (IH-2).
    pub fn own_snapshot_returned(&mut self) {
        self.pending = None;
        if self.from_queue {
            self.taken_back_unwritten = true;
        }
    }

    /// Records a snapshot handed to the save queue.
    pub fn handed_out(&mut self, request: &SaveRequest) {
        self.pending = Some((request.revision, request.sidecar.clone()));
    }

    /// What the reduced levels should be built for.
    pub fn rebuild_key(&self) -> RebuildKey {
        let doc = self.doc();
        // A raw negative has no input profile (stage 3): its reduced levels
        // are the same whatever is chosen, so the choice is not in its key.
        let profile = match doc.film.scan_type {
            ScanType::RawNegative => InputProfileChoice::Auto,
            _ => doc.input_profile.clone(),
        };
        (profile, doc.film.scan_type)
    }
}

// ------------------------------------------------- rebuilding reduced levels

/// What the reduced levels depend on.
pub type RebuildKey = (InputProfileChoice, ScanType);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RebuildId(pub u64);

/// Which reduced levels are on screen, which are being built, and which
/// could not be.
#[derive(Clone, Debug, PartialEq)]
pub struct RebuildState {
    /// The key the on-screen reduced levels were built for.
    pub displayed: RebuildKey,
    /// The rebuild now running.
    pub requested: Option<(RebuildId, RebuildKey)>,
    /// Remembered only while the user stays on the key that failed.
    pub failed_for: Option<RebuildKey>,
    next_id: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RebuildAction {
    Nothing,
    Start(RebuildKey),
    CancelRequested,
}

impl RebuildState {
    pub fn new(displayed: RebuildKey) -> Self {
        RebuildState {
            displayed,
            requested: None,
            failed_for: None,
            next_id: 1,
        }
    }

    /// Called after every change of the current document and after every
    /// rebuild result.
    pub fn action(&mut self, wanted: &RebuildKey) -> RebuildAction {
        // A failure is only remembered while the user stays on that key.
        if self.failed_for.as_ref() != Some(wanted) {
            self.failed_for = None;
        }
        if *wanted == self.displayed {
            return match self.requested.take() {
                Some(_) => RebuildAction::CancelRequested,
                None => RebuildAction::Nothing,
            };
        }
        let running = matches!(&self.requested, Some((_, key)) if key == wanted);
        if running || self.failed_for.is_some() {
            // Identical work is not restarted, and a failure is not retried
            // until the user asks.
            return RebuildAction::Nothing;
        }
        self.requested = Some((RebuildId(self.next_id), wanted.clone()));
        self.next_id += 1;
        RebuildAction::Start(wanted.clone())
    }

    /// A rebuild has returned. True if it is the one being waited for;
    /// any other result must be dropped with no effect at all.
    pub fn finished(&mut self, id: RebuildId, succeeded: bool) -> bool {
        match self.requested.take() {
            Some((requested, key)) if requested == id => {
                if succeeded {
                    self.displayed = key;
                } else {
                    self.failed_for = Some(key);
                }
                true
            }
            other => {
                self.requested = other;
                false
            }
        }
    }

    /// *Try again* on the banner.
    pub fn retry(&mut self) {
        self.failed_for = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save_queue::{SaveFailure, Saved};
    use pe_engine::SourceFile;
    use pe_testkit::{Chan, Depth, Endian, PageSpec, write_tiff};
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    type Answer = Box<dyn Fn() -> Result<Loaded, SidecarError> + Send + Sync>;

    #[derive(Default)]
    struct FakeStore {
        files: Mutex<HashMap<PathBuf, Answer>>,
        orphan: Option<PathBuf>,
        loads: AtomicUsize,
    }

    impl FakeStore {
        fn put(&self, path: &Path, sidecar: &Sidecar) {
            let sidecar = sidecar.clone();
            self.files.lock().unwrap().insert(
                path.to_path_buf(),
                Box::new(move || Ok(Loaded::Ok(sidecar.clone()))),
            );
        }
    }

    impl EditsStore for FakeStore {
        fn load(&self, path: &Path) -> Result<Loaded, SidecarError> {
            self.loads.fetch_add(1, Ordering::SeqCst);
            match self.files.lock().unwrap().get(path) {
                Some(answer) => answer(),
                None => Err(SidecarError::Os(ErrorKind::NotFound.into())),
            }
        }

        fn find_orphan(&self, _folder: &Path, _fp: &Fingerprint) -> Option<PathBuf> {
            self.orphan.clone()
        }
    }

    /// A real scan file and the facts `open` is given about it.
    struct Scanned {
        dir: tempfile::TempDir,
        path: PathBuf,
        header: ScanHeader,
        fingerprint: Fingerprint,
        stamp: SourceStamp,
    }

    fn scanned() -> Scanned {
        scanned_sized(64, 48)
    }

    fn scanned_sized(width: u32, height: u32) -> Scanned {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scan.tif");
        let page = PageSpec::new(width, height, Depth::U8, Chan::Rgb);
        std::fs::write(&path, write_tiff(&[page], Endian::Little)).unwrap();
        let mut src = SourceFile::open(&path).unwrap();
        let stamp = src.stamp().unwrap();
        let header = src.header().unwrap();
        let fingerprint = src.fingerprint(width, height).unwrap();
        Scanned {
            dir,
            path,
            header,
            fingerprint,
            stamp,
        }
    }

    impl Scanned {
        fn open_with(
            &self,
            store: &FakeStore,
            unsaved: Option<Unsaved>,
        ) -> (PhotoState, OpenOutcome) {
            PhotoState::open(
                7,
                &self.path,
                &self.header,
                self.fingerprint.clone(),
                self.stamp,
                unsaved,
                store,
                &self.dir.path().join("data"),
                None,
            )
        }

        fn fresh(&self) -> PhotoState {
            self.open_with(&FakeStore::default(), None).0
        }

        /// Edits as a healthy earlier save would have left them.
        fn stored(&self) -> Sidecar {
            let mut sidecar = Sidecar::new(self.fingerprint.clone(), EditDoc::default());
            sidecar.scan_modified_ms = self.stamp.modified_ms;
            sidecar.scan_full_hash = Some("stored-hash".into());
            sidecar.save_count = 5;
            sidecar
        }

        fn beside(&self) -> PathBuf {
            sidecar_path(&self.path)
        }

        fn open_stored(&self, sidecar: &Sidecar) -> (PhotoState, OpenOutcome) {
            let store = FakeStore::default();
            store.put(&self.beside(), sidecar);
            self.open_with(&store, None)
        }
    }

    fn rotate(doc: &mut EditDoc) {
        doc.geometry = doc.geometry.rotate_cw();
    }

    fn turns(state: &PhotoState) -> u8 {
        state.doc().geometry.quarter_turns
    }

    fn ack_for(request: &SaveRequest, path: &str, in_fallback: bool) -> SaveAck {
        let mut written = request.sidecar.clone();
        written.scan_full_hash = Some("written-hash".into());
        SaveAck {
            seq: 0,
            scan: request.scan.clone(),
            photo: request.photo,
            revision: request.revision,
            result: Ok(Saved {
                path: PathBuf::from(path),
                in_fallback,
                full_hash: "written-hash".into(),
                written: Arc::new(written),
            }),
        }
    }

    fn save(state: &mut PhotoState) {
        let request = state.snapshot(None, Path::new("fallback"));
        state.acknowledge(&ack_for(&request, "scan.tif.pedit", false));
    }

    fn valid(sidecar: &Sidecar) -> Found {
        Found::Valid {
            sidecar: sidecar.clone(),
            recovered: false,
        }
    }

    fn uses(chosen: &Chosen, sidecar: &Sidecar, fallback: bool, ignored: bool) -> bool {
        matches!(chosen, Chosen::Use { sidecar: used, from_fallback, other_ignored, .. }
            if used == sidecar && *from_fallback == fallback && *other_ignored == ignored)
    }

    #[test]
    fn choose_edits_table() {
        let s = scanned();
        let a = s.stored();
        let b = s.stored();
        let unreadable = || Found::Unreadable("held".into());

        // A newer file, in either place, is never bypassed.
        assert_eq!(choose_edits(Found::TooNew, valid(&b)), Chosen::NewerApp);
        assert_eq!(choose_edits(valid(&a), Found::TooNew), Chosen::NewerApp);
        assert_eq!(choose_edits(unreadable(), Found::TooNew), Chosen::NewerApp);
        // Nor is one that exists but cannot be read.
        assert_eq!(
            choose_edits(unreadable(), valid(&b)),
            Chosen::Unreadable("held".into())
        );
        assert_eq!(
            choose_edits(valid(&a), unreadable()),
            Chosen::Unreadable("held".into())
        );
        assert_eq!(
            choose_edits(Found::Missing, unreadable()),
            Chosen::Unreadable("held".into())
        );

        assert_eq!(
            choose_edits(Found::Missing, Found::Missing),
            Chosen::Nothing
        );

        assert!(uses(
            &choose_edits(valid(&a), Found::Missing),
            &a,
            false,
            false
        ));
        assert!(uses(
            &choose_edits(valid(&a), Found::Damaged),
            &a,
            false,
            false
        ));
        assert!(uses(
            &choose_edits(Found::Missing, valid(&b)),
            &b,
            true,
            false
        ));
        assert!(uses(
            &choose_edits(Found::Damaged, valid(&b)),
            &b,
            true,
            false
        ));

        // Start again, saved where the folder could not be written.
        let mut newer = s.stored();
        newer.supersedes = vec!["x".into(), a.lineage.clone()];
        assert!(uses(
            &choose_edits(valid(&a), valid(&newer)),
            &newer,
            true,
            false
        ));
        assert!(uses(
            &choose_edits(valid(&newer), valid(&a)),
            &newer,
            false,
            false
        ));

        // The same edits in both places: the later save, beside if equal.
        let mut later = a.clone();
        later.save_count = a.save_count + 1;
        assert!(uses(
            &choose_edits(valid(&a), valid(&later)),
            &later,
            true,
            false
        ));
        assert!(uses(
            &choose_edits(valid(&later), valid(&a)),
            &later,
            false,
            false
        ));
        assert!(uses(&choose_edits(valid(&a), valid(&a)), &a, false, false));

        // Unrelated: beside the scan, and say so. Counts are not compared.
        let mut unrelated = b.clone();
        unrelated.save_count = 999;
        assert!(uses(
            &choose_edits(valid(&a), valid(&unrelated)),
            &a,
            false,
            true
        ));
        // An empty lineage is never "the same".
        let (mut old_a, mut old_b) = (a.clone(), a.clone());
        old_a.lineage.clear();
        old_b.lineage.clear();
        old_b.save_count = 999;
        assert!(uses(
            &choose_edits(valid(&old_a), valid(&old_b)),
            &old_a,
            false,
            true
        ));

        assert_eq!(
            choose_edits(Found::Damaged, Found::Missing),
            Chosen::DamagedNoBackup
        );
        assert_eq!(
            choose_edits(Found::Damaged, Found::Damaged),
            Chosen::DamagedNoBackup
        );
        assert_eq!(
            choose_edits(Found::Missing, Found::Damaged),
            Chosen::DamagedNoBackup
        );

        // A recovered file says so.
        let recovered = Found::Valid {
            sidecar: a.clone(),
            recovered: true,
        };
        assert!(matches!(
            choose_edits(recovered, Found::Missing),
            Chosen::Use {
                recovered: true,
                ..
            }
        ));
    }

    #[test]
    fn open_decision_order() {
        use Doubt::*;
        use ScanMatch::*;
        let s = scanned();
        let other_time = s.stamp.modified_ms.map(|ms| ms + 5000);
        let from_queue = |sidecar: &Sidecar| {
            let unsaved = Unsaved {
                sidecar: sidecar.clone(),
                carried: false,
                over: None,
            };
            s.open_with(&FakeStore::default(), Some(unsaved))
        };

        // 1. Nothing stored.
        let (state, outcome) = s.open_with(&FakeStore::default(), None);
        assert_eq!((outcome, state.scan_match), (OpenOutcome::Fresh, Trusted));
        assert!(!state.dirty());

        // 2. Another file's fingerprint, whatever else matches.
        let mut stored = s.stored();
        stored.fingerprint.sample_hash = "something else".into();
        let (state, outcome) = s.open_stored(&stored);
        assert_eq!(outcome, OpenOutcome::Loaded);
        assert_eq!(state.scan_match, Unconfirmed(FingerprintDiffers));
        assert_eq!(
            from_queue(&stored).0.scan_match,
            Unconfirmed(FingerprintDiffers)
        );

        // 3. From the save queue with a matching modified time: trusted,
        // even with no hash yet.
        let mut queued = s.stored();
        queued.scan_full_hash = None;
        let (state, outcome) = from_queue(&queued);
        assert_eq!(
            (outcome, state.scan_match),
            (OpenOutcome::FromQueue, Trusted)
        );
        assert!(!state.dirty());
        assert_eq!(state.last_saved, queued);
        // A queue snapshot whose modified time does not match: rule 4 or
        // later, never rule 3.
        queued.scan_modified_ms = other_time;
        assert_eq!(from_queue(&queued).0.scan_match, Unconfirmed(NoBaseline));
        queued.scan_full_hash = Some("h".into());
        assert_eq!(from_queue(&queued).0.scan_match, Checking);

        // 4. No stored hash is never a match, whatever the modified time.
        let mut stored = s.stored();
        stored.scan_full_hash = None;
        assert_eq!(s.open_stored(&stored).0.scan_match, Unconfirmed(NoBaseline));
        stored.scan_modified_ms = other_time;
        assert_eq!(s.open_stored(&stored).0.scan_match, Unconfirmed(NoBaseline));

        // 5. A hash and the same modified time.
        let (state, _) = s.open_stored(&s.stored());
        assert_eq!(state.scan_match, Trusted);
        assert_eq!(state.saved_to, Some(s.beside()));
        // 6. A hash and another modified time: find out.
        let mut stored = s.stored();
        stored.scan_modified_ms = other_time;
        let (state, _) = s.open_stored(&stored);
        assert_eq!(state.scan_match, Checking);
        assert!(state.needs_check());
        assert_eq!(state.stored_hash(), Some("stored-hash"));
    }

    #[test]
    fn open_reports_what_cannot_be_used() {
        let s = scanned();
        let answer = |answer: Answer| {
            let store = FakeStore::default();
            store.files.lock().unwrap().insert(s.beside(), answer);
            s.open_with(&store, None)
        };

        let (state, outcome) = answer(Box::new(|| Err(SidecarError::TooNew)));
        assert_eq!(outcome, OpenOutcome::NewerApp);
        assert!(state.read_only && !state.may_persist());

        let (state, outcome) = answer(Box::new(|| {
            Err(SidecarError::Os(ErrorKind::PermissionDenied.into()))
        }));
        assert!(matches!(outcome, OpenOutcome::Unreadable(_)));
        assert!(state.read_only && !state.may_persist());

        let (state, outcome) = answer(Box::new(|| Err(SidecarError::Corrupt)));
        assert_eq!(outcome, OpenOutcome::DamagedNoBackup);
        assert_eq!(
            state.scan_match,
            ScanMatch::Unconfirmed(Doubt::EditsDamaged)
        );
        assert!(!state.read_only);

        let stored = s.stored();
        let (_, outcome) = answer(Box::new(move || {
            Ok(Loaded::RecoveredFromBackup(stored.clone()))
        }));
        assert_eq!(outcome, OpenOutcome::RecoveredFromBackup);
    }

    #[test]
    fn may_leave_table() {
        use Doubt::*;
        use ScanMatch::*;
        let every = [
            Trusted,
            Checking,
            Unconfirmed(FingerprintDiffers),
            Unconfirmed(HashDiffers),
            Unconfirmed(NoBaseline),
            Unconfirmed(CouldNotCheck),
            Unconfirmed(EditsDamaged),
            Unconfirmed(OrphanOffered),
            Unconfirmed(SourceChangedSinceOpen),
            Unconfirmed(CarriedOver),
        ];
        for scan_match in every {
            // Nothing unsaved, or nothing that could be saved.
            assert_eq!(may_leave(false, scan_match, false), Leave::Yes);
            assert_eq!(may_leave(true, scan_match, true), Leave::Yes);
            let expected = match scan_match {
                Trusted => Leave::SubmitThenYes,
                Checking => Leave::WaitForCheck,
                Unconfirmed(_) => Leave::NeedsDecision,
            };
            assert_eq!(may_leave(true, scan_match, false), expected);
        }
    }

    #[test]
    fn edit_marks_dirty_and_undo_restores() {
        let s = scanned();
        let mut state = s.fresh();

        state.edit(rotate);
        assert!(state.dirty());
        assert_eq!(turns(&state), 1);
        assert_eq!(state.revision, 1);

        assert_eq!(state.undo(), Ok(true));
        assert_eq!(turns(&state), 0);
        // An undo must also reach disk.
        assert_eq!(state.revision, 2);
        assert_eq!(state.undo(), Ok(false));
        assert_eq!(state.revision, 2);
        assert_eq!(state.redo(), Ok(true));
        assert_eq!((turns(&state), state.revision), (1, 3));

        // An edit that changes nothing is not an edit.
        state.edit(|_| {});
        assert_eq!(state.revision, 3);
    }

    #[test]
    fn an_edit_is_made_valid_before_it_is_compared_or_kept() {
        // R-C5: a value that isn't a number would otherwise never equal
        // itself, so every later edit would look like a change; and the
        // edits could not be saved.
        let s = scanned();
        let mut state = s.fresh();
        state.edit(|doc| doc.tone.levels.master.gamma = f32::NAN);
        assert_eq!(state.revision, 0, "NaN gives the default: no change");
        assert_eq!(state.doc().tone.validate(), Ok(()));
        assert!(!state.can_undo());

        state.edit(|doc| doc.tone.levels.red.gamma = 50.0);
        assert_eq!(state.revision, 1);
        assert_eq!(state.doc().tone.levels.red.gamma, 9.99);
        // The same edit again changes nothing.
        state.edit(|doc| doc.tone.levels.red.gamma = 50.0);
        assert_eq!(state.revision, 1);
        state.edit(|doc| doc.tone.balance.tint = f32::INFINITY);
        assert_eq!(state.revision, 1);
        assert_eq!(state.doc().tone.validate(), Ok(()));
        assert!(state.current_sidecar().validate().is_ok());
    }

    #[test]
    fn versions_have_separate_histories() {
        let s = scanned();
        let mut state = s.fresh();

        state.edit(rotate);
        state.add_version("B&W");
        assert_eq!(state.current_version(), 1);
        assert_eq!(turns(&state), 1, "a new version starts as a copy");
        state.edit(rotate);
        state.switch_version(0);
        assert_eq!(state.undo(), Ok(true));

        assert_eq!(turns(&state), 0);
        state.switch_version(1);
        assert_eq!(turns(&state), 2);
        // Undo never crosses versions: the copy has one step of its own.
        assert_eq!(state.undo(), Ok(true));
        assert_eq!(state.undo(), Ok(false));
        assert_eq!(turns(&state), 1);
        assert_eq!(state.version_names(), ["Version 1", "B&W"]);

        let revision = state.revision;
        state.rename_version(1, "Mono");
        state.rename_version(1, "Mono");
        assert_eq!(state.revision, revision + 1);
        state.delete_version(0);
        assert_eq!(state.version_names(), ["Mono"]);
        assert_eq!((state.current_version(), turns(&state)), (0, 1));
        state.delete_version(0);
        assert_eq!(state.version_names(), ["Mono"], "the last version stays");
    }

    #[test]
    fn snapshot_reflects_current_docs() {
        let s = scanned();
        let (mut state, _) = s.open_stored(&s.stored());

        state.add_version("Two");
        state.edit(rotate);
        let request = state.snapshot(None, Path::new("fallback"));

        assert_eq!(request.sidecar.versions[1].doc, **state.doc());
        assert_eq!(request.sidecar.versions[0].doc, EditDoc::default());
        assert_eq!(request.sidecar.current, 1);
        assert_eq!(
            request.sidecar.save_count,
            state.last_saved.save_count + state.revision
        );
        assert_eq!(request.sidecar.scan_modified_ms, s.stamp.modified_ms);
        assert_eq!(request.sidecar.lineage, state.last_saved.lineage);
        assert_eq!((request.photo, request.revision), (7, 2));
        assert_eq!(request.scan, s.path);
        // The stored hash was accepted, so the writer need not hash again.
        assert_eq!(request.baseline, Baseline::Known);
        assert_eq!(
            request.sidecar.scan_full_hash.as_deref(),
            Some("stored-hash")
        );
        assert!(request.sidecar.validate().is_ok());
    }

    #[test]
    fn first_save_asks_for_a_baseline() {
        let s = scanned();
        let mut state = s.fresh();
        state.edit(rotate);

        let request = state.snapshot(None, Path::new("fallback"));

        assert_eq!(request.baseline, Baseline::Compute { expected: s.stamp });
        assert_eq!(request.sidecar.scan_full_hash, None);
    }

    #[test]
    fn acknowledge_does_not_dirty() {
        let s = scanned();
        let mut state = s.fresh();
        state.edit(rotate);
        let request = state.snapshot(None, Path::new("fallback"));

        state.acknowledge(&ack_for(&request, "scan.tif.pedit", false));

        assert!(!state.dirty());
        assert_eq!(state.revision, 1);
        assert_eq!(state.saved_to, Some(PathBuf::from("scan.tif.pedit")));
        assert_eq!(
            state.last_saved.scan_full_hash.as_deref(),
            Some("written-hash")
        );
        // The next save knows the baseline.
        state.edit(rotate);
        let request = state.snapshot(None, Path::new("fallback"));
        assert_eq!(request.baseline, Baseline::Known);
        assert_eq!(
            request.sidecar.scan_full_hash.as_deref(),
            Some("written-hash")
        );
        assert_eq!(request.sidecar.save_count, 1 + 2);

        // A failed save, or one for another opening, changes nothing.
        let failed = SaveAck {
            result: Err(SaveFailure::Other("no".into())),
            ..ack_for(&request, "x", true)
        };
        state.acknowledge(&failed);
        let elsewhere = SaveAck {
            photo: 8,
            ..ack_for(&request, "x", true)
        };
        state.acknowledge(&elsewhere);
        assert!(state.dirty());
        assert_eq!(state.saved_to, Some(PathBuf::from("scan.tif.pedit")));
    }

    #[test]
    fn stale_ack_does_not_clear_newer_edits() {
        let s = scanned();
        let mut state = s.fresh();
        let toggle = |doc: &mut EditDoc| doc.film.souped = !doc.film.souped;
        for _ in 0..4 {
            state.edit(toggle);
        }
        let four = state.snapshot(None, Path::new("f"));
        // Revision 5 is being written when the user edits again.
        state.edit(toggle);
        let five = state.snapshot(None, Path::new("f"));
        assert_eq!(five.revision, 5);
        state.edit(rotate);
        let six = state.snapshot(None, Path::new("f"));

        state.acknowledge(&ack_for(&five, "p", false));
        assert_eq!(state.saved_revision, 5);
        assert!(state.dirty());

        state.acknowledge(&ack_for(&six, "p", false));
        assert!(!state.dirty());

        state.acknowledge(&ack_for(&four, "elsewhere", true));
        assert_eq!(state.saved_revision, 6);
        assert!(!state.dirty());
        assert_eq!(state.saved_to, Some(PathBuf::from("p")));
    }

    #[test]
    fn older_ack_changes_nothing() {
        let s = scanned();
        let mut state = s.fresh();
        for _ in 0..4 {
            state.edit(|doc| doc.film.souped = !doc.film.souped);
        }
        let four = state.snapshot(None, Path::new("f"));
        state.edit(rotate);
        state.add_version("Six");
        let six = state.snapshot(None, Path::new("f"));
        assert_eq!(six.revision, 6);

        state.acknowledge(&ack_for(&six, "beside.pedit", false));
        let after_six = (
            state.last_saved.clone(),
            state.saved_to.clone(),
            state.saved_revision,
        );
        state.acknowledge(&ack_for(&four, "fallback.pedit", true));

        assert_eq!(
            (
                state.last_saved.clone(),
                state.saved_to.clone(),
                state.saved_revision
            ),
            after_six
        );
        assert_eq!(state.saved_revision, 6);
    }

    #[test]
    fn discard_returns_to_last_saved() {
        let s = scanned();
        let mut state = s.fresh();
        state.edit(rotate);
        save(&mut state);

        state.edit(rotate);
        state.edit(rotate);
        state.add_version("Extra");
        state.set_export_meta(ExportMeta {
            camera: Some("Minolta".into()),
            ..ExportMeta::default()
        });
        assert!(state.dirty());
        state.discard_unsaved();

        assert_eq!(turns(&state), 1);
        assert!(!state.dirty());
        assert_eq!(state.version_names(), ["Version 1"]);
        assert_eq!(state.export_meta(), &ExportMeta::default());
        assert!(!state.can_undo());
        assert_eq!(state.current_sidecar().versions, state.last_saved.versions);
    }

    #[test]
    fn export_is_blocked_unless_trusted() {
        let s = scanned();
        let mut state = s.fresh();
        assert!(state.may_persist());

        for doubt in [
            ScanMatch::Checking,
            ScanMatch::Unconfirmed(Doubt::NoBaseline),
        ] {
            state.scan_match = doubt;
            assert!(!state.may_persist());
        }
        state.scan_match = ScanMatch::Trusted;
        state.read_only = true;
        assert!(!state.may_persist());
    }

    #[test]
    fn a_check_always_ends_and_keep_edits_trusts() {
        use Doubt::*;
        use ScanMatch::*;
        let s = scanned();
        let mut stored = s.stored();
        stored.scan_modified_ms = Some(1);
        let checking = || s.open_stored(&stored).0;

        let mut state = checking();
        state.resolve(Resolution::CheckEqual { stamp: s.stamp });
        assert_eq!(state.scan_match, Trusted);
        assert!(!state.needs_check());
        // The stored modified time must be brought up to date.
        assert!(state.dirty());
        let request = state.snapshot(None, Path::new("f"));
        assert_eq!(request.baseline, Baseline::Known);
        assert_eq!(request.sidecar.scan_modified_ms, s.stamp.modified_ms);

        let mut state = checking();
        state.resolve(Resolution::CheckFailed);
        assert_eq!(state.scan_match, Unconfirmed(CouldNotCheck));

        let mut state = checking();
        state.resolve(Resolution::SourceChanged);
        assert_eq!(state.scan_match, Unconfirmed(SourceChangedSinceOpen));
        // Nothing but a reload answers that.
        state.resolve(Resolution::KeepEdits);
        state.resolve(Resolution::StartAgain);
        assert_eq!(state.scan_match, Unconfirmed(SourceChangedSinceOpen));

        let mut state = checking();
        state.edit(rotate);
        state.resolve(Resolution::CheckDiffers {
            full_hash: "actual".into(),
        });
        assert_eq!(state.scan_match, Unconfirmed(HashDiffers));
        assert!(!state.may_persist());
        // An answer that does not fit changes nothing.
        state.resolve(Resolution::UseOrphan);
        state.resolve(Resolution::IgnoreOrphan);
        assert_eq!(state.scan_match, Unconfirmed(HashDiffers));
        // Discarding the changes leaves the doubt about the disk standing.
        state.discard_unsaved();
        assert_eq!(state.scan_match, Unconfirmed(HashDiffers));
        assert!(!state.dirty());

        state.resolve(Resolution::KeepEdits);
        assert_eq!(state.scan_match, Trusted);
        assert!(state.dirty());
        let request = state.snapshot(None, Path::new("f"));
        // The check has already hashed the file as it is now.
        assert_eq!(request.sidecar.scan_full_hash.as_deref(), Some("actual"));
        assert_eq!(request.sidecar.lineage, stored.lineage);
    }

    #[test]
    fn start_again_with_the_list_of_replaced_edits_full_lets_the_oldest_go() {
        // IH-14: a file may remember at most MAX_SUPERSEDES replaced
        // lineages, so Start again must not make one that can't be saved.
        let s = scanned();
        let mut stored = s.stored();
        stored.scan_full_hash = None;
        stored.supersedes = (0..pe_sidecar::MAX_SUPERSEDES)
            .map(|i| format!("l{i}"))
            .collect();
        let (mut state, _) = s.open_stored(&stored);
        state.resolve(Resolution::StartAgain);
        let request = state.snapshot(None, Path::new("f"));
        let kept = &request.sidecar.supersedes;
        assert_eq!(kept.len(), pe_sidecar::MAX_SUPERSEDES);
        assert_eq!(kept.first().map(String::as_str), Some("l1"));
        assert_eq!(kept.last(), Some(&stored.lineage));
        assert!(request.sidecar.validate().is_ok());
    }

    #[test]
    fn start_again_makes_new_edits_that_supersede_the_old() {
        let s = scanned();
        let mut stored = s.stored();
        stored.scan_full_hash = None;
        stored.supersedes = vec!["older".into()];
        stored.versions[0].doc.geometry.quarter_turns = 3;
        let (mut state, _) = s.open_stored(&stored);
        assert_eq!(state.scan_match, ScanMatch::Unconfirmed(Doubt::NoBaseline));
        assert_eq!(turns(&state), 3);

        state.resolve(Resolution::StartAgain);

        assert_eq!(state.scan_match, ScanMatch::Trusted);
        assert_eq!(turns(&state), 0);
        assert!(state.dirty());
        let request = state.snapshot(None, Path::new("f"));
        assert_ne!(request.sidecar.lineage, stored.lineage);
        assert_eq!(
            request.sidecar.supersedes,
            ["older".to_string(), stored.lineage.clone()]
        );
        // The count carries on from the old edits.
        assert_eq!(request.sidecar.save_count, stored.save_count + 1);
        assert!(matches!(request.baseline, Baseline::Compute { .. }));
        // What is on disk has not changed, and discarding goes back to it.
        assert_eq!(state.last_saved, stored);
        state.discard_unsaved();
        assert_eq!(turns(&state), 3);
        assert_eq!(state.scan_match, ScanMatch::Unconfirmed(Doubt::NoBaseline));
    }

    // ------------------------------- a trim that no longer fits (C1, Task 6)

    /// Edits made for a bigger scan (400 × 300): two versions, each with a
    /// trim that reaches outside a 120 × 90 one.
    fn edits_for_a_bigger_scan(s: &Scanned) -> Sidecar {
        let mut sidecar = s.stored();
        sidecar.fingerprint.width = 400;
        sidecar.fingerprint.height = 300;
        sidecar.fingerprint.sample_hash = "the bigger scan".into();
        sidecar.versions[0].doc.geometry.trim = Some(pe_engine::Trim {
            x0: 60,
            y0: 30,
            x1: 390,
            y1: 290,
        });
        sidecar.add_version("Second");
        sidecar.versions[1].doc.geometry.trim = Some(pe_engine::Trim {
            x0: 10,
            y0: 10,
            x1: 380,
            y1: 280,
        });
        sidecar
    }

    /// Every document the state holds, in every version's history (what
    /// undo and redo can bring back), has a trim that fits the loaded scan,
    /// and what would be saved is accepted.
    fn assert_every_trim_fits(state: &PhotoState, scan: (u32, u32)) {
        assert_eq!(state.histories.len(), 2);
        for history in &state.histories {
            for doc in history.steps() {
                assert_eq!(
                    doc.geometry.trim,
                    pe_engine::Trim::make_valid(doc.geometry.trim, scan.0, scan.1)
                );
            }
        }
        let request = state.snapshot(None, Path::new("f"));
        assert!(request.sidecar.validate().is_ok());
    }

    /// Edits kept for a scan of another size are fitted to it in the same
    /// step, in every version and in what undo holds, so the file stays
    /// saveable (C1). Before the answer, a trim that doesn't fit is only
    /// clamped when drawn.
    #[test]
    fn keeping_edits_for_a_resized_scan_keeps_the_file_saveable() {
        let s = scanned_sized(120, 90);
        let (mut state, outcome) = s.open_stored(&edits_for_a_bigger_scan(&s));
        assert_eq!(outcome, OpenOutcome::Loaded);
        assert_eq!(
            state.scan_match,
            ScanMatch::Unconfirmed(Doubt::FingerprintDiffers)
        );
        // Worked on before the answer: undo holds the old trim too.
        state.switch_version(0);
        state.edit(rotate);
        state.switch_version(1);
        state.edit(rotate);
        state.switch_version(0);

        state.resolve(Resolution::KeepEdits);
        assert_eq!(state.scan_match, ScanMatch::Trusted);
        assert_every_trim_fits(&state, (120, 90));
        let request = state.snapshot(None, Path::new("f"));
        let trims: Vec<_> = request
            .sidecar
            .versions
            .iter()
            .map(|v| v.doc.geometry.trim)
            .collect();
        assert!(trims.iter().all(Option::is_some), "kept, not dropped");
        // Undo and redo bring back fitted trims, not the old ones.
        assert_eq!(state.undo(), Ok(true));
        assert_eq!(turns(&state), 0);
        assert_every_trim_fits(&state, (120, 90));
        assert!(state.doc().geometry.trim.is_some_and(|t| t.x1 <= 120));
        assert_eq!(state.redo(), Ok(true));
        assert_every_trim_fits(&state, (120, 90));
        state.switch_version(1);
        assert_eq!(state.undo(), Ok(true));
        assert!(state.doc().geometry.trim.is_some_and(|t| t.x1 <= 120));
    }

    /// A trim the picture treats as no trim (wholly outside the scan,
    /// reversed, or empty once cut to it) must not turn into a corner
    /// sliver when the user keeps the edits: the picture is the same before
    /// and after the answer.
    #[test]
    fn keeping_edits_does_not_change_the_picture_for_a_trim_that_counted_as_none() {
        let scan = (120u32, 90u32);
        for (x0, y0, x1, y1) in [(300, 200, 390, 290), (100, 80, 20, 10), (50, 50, 50, 60)] {
            let s = scanned_sized(scan.0, scan.1);
            let mut stored = edits_for_a_bigger_scan(&s);
            stored.versions[0].doc.geometry.trim = Some(pe_engine::Trim { x0, y0, x1, y1 });
            let (mut state, _) = s.open_stored(&stored);
            state.switch_version(0);
            let size =
                |state: &PhotoState| state.doc().geometry.placed(scan, 0, scan).output_size();
            let before = size(&state);
            assert_eq!(before, scan, "drawn whole before the answer");
            state.resolve(Resolution::KeepEdits);
            assert_eq!(size(&state), before, "trim {x0},{y0},{x1},{y1}");
            assert_eq!(state.doc().geometry.trim, None);
        }
    }

    /// Carried-over edits (a reload that found another size) are fitted the
    /// same way when kept.
    #[test]
    fn carried_edits_for_a_resized_scan_are_fitted_when_kept() {
        let s = scanned_sized(120, 90);
        let on_disk = s.stored();
        let mut carried = edits_for_a_bigger_scan(&s);
        carried.fingerprint = s.fingerprint.clone();
        carried.fingerprint.width = 400;
        carried.fingerprint.height = 300;
        let store = FakeStore::default();
        store.put(&s.beside(), &on_disk);
        let unsaved = Unsaved {
            sidecar: carried,
            carried: true,
            over: None,
        };
        let (mut state, outcome) = s.open_with(&store, Some(unsaved));
        assert_eq!(outcome, OpenOutcome::Carried);
        assert_eq!(state.scan_match, ScanMatch::Unconfirmed(Doubt::CarriedOver));
        state.edit(rotate);
        state.resolve(Resolution::KeepEdits);
        assert_eq!(state.scan_match, ScanMatch::Trusted);
        assert_every_trim_fits(&state, (120, 90));
        assert_eq!(state.undo(), Ok(true));
        assert_every_trim_fits(&state, (120, 90));
    }

    /// Edits found under another name, made for a scan of another size, are
    /// fitted when used.
    #[test]
    fn orphan_edits_for_a_resized_scan_are_fitted_when_used() {
        let s = scanned_sized(120, 90);
        let orphan = edits_for_a_bigger_scan(&s);
        let orphan_path = s.dir.path().join("old name.tif.pedit");
        let store = FakeStore {
            orphan: Some(orphan_path.clone()),
            ..FakeStore::default()
        };
        store.put(&orphan_path, &orphan);
        let (mut state, outcome) = s.open_with(&store, None);
        assert!(matches!(outcome, OpenOutcome::OrphanFound { .. }));
        state.resolve(Resolution::UseOrphan);
        assert_every_trim_fits(&state, (120, 90));
        // Its fingerprint differs, so it asks again; keeping saves.
        state.resolve(Resolution::KeepEdits);
        assert_eq!(state.scan_match, ScanMatch::Trusted);
        assert_every_trim_fits(&state, (120, 90));
    }

    #[test]
    fn an_orphan_is_offered_and_used_or_ignored() {
        let s = scanned();
        let mut orphan = s.stored();
        orphan.versions[0].doc.geometry.quarter_turns = 2;
        let orphan_path = s.dir.path().join("old name.tif.pedit");
        let open = || {
            let store = FakeStore {
                orphan: Some(orphan_path.clone()),
                ..FakeStore::default()
            };
            store.put(&orphan_path, &orphan);
            s.open_with(&store, None)
        };

        let (mut state, outcome) = open();
        assert!(
            matches!(&outcome, OpenOutcome::OrphanFound { path, sidecar }
            if *path == orphan_path && **sidecar == orphan)
        );
        assert_eq!(
            state.scan_match,
            ScanMatch::Unconfirmed(Doubt::OrphanOffered)
        );
        assert_eq!(turns(&state), 0, "a fresh document until answered");
        assert!(!state.may_persist());

        state.resolve(Resolution::UseOrphan);
        assert_eq!(turns(&state), 2);
        assert_eq!(state.scan_match, ScanMatch::Trusted);
        assert!(state.dirty());
        let request = state.snapshot(None, Path::new("f"));
        assert_eq!(request.sidecar.lineage, orphan.lineage);
        assert_eq!(request.sidecar.save_count, orphan.save_count + 1);
        assert_eq!(request.baseline, Baseline::Known);

        let (mut state, _) = open();
        state.resolve(Resolution::IgnoreOrphan);
        assert_eq!(state.scan_match, ScanMatch::Trusted);
        assert_eq!(turns(&state), 0);
        assert!(!state.dirty());
        assert!(state.orphan().is_none());
    }

    #[test]
    fn carried_changes_are_never_trusted_unasked() {
        let s = scanned();
        // On disk: one turn, saved for this very file.
        let mut stored = s.stored();
        stored.versions[0].doc.geometry.quarter_turns = 1;
        // Carried: three turns, fingerprint and modified time matching.
        let mut carried = stored.clone();
        carried.versions[0].doc.geometry.quarter_turns = 3;
        let store = FakeStore::default();
        store.put(&s.beside(), &stored);
        let unsaved = Unsaved {
            sidecar: carried,
            carried: true,
            over: None,
        };

        let (mut state, outcome) = s.open_with(&store, Some(unsaved.clone()));

        assert_eq!(outcome, OpenOutcome::Carried);
        assert_eq!(state.scan_match, ScanMatch::Unconfirmed(Doubt::CarriedOver));
        assert_eq!(turns(&state), 3);
        assert!(state.dirty());
        assert!(!state.may_persist());
        // The disk was read, so what is really there is known.
        assert_eq!(state.last_saved, stored);

        // Discard them: what is on disk, judged by the ordinary rules.
        state.discard_unsaved();
        assert_eq!(turns(&state), 1);
        assert_eq!(state.scan_match, ScanMatch::Trusted);
        assert!(!state.dirty());

        // Keep my changes: saved, with a baseline for the file as it is.
        let (mut state, _) = s.open_with(&store, Some(unsaved.clone()));
        state.resolve(Resolution::KeepEdits);
        assert!(state.may_persist() && state.dirty());
        let request = state.snapshot(None, Path::new("f"));
        assert!(matches!(request.baseline, Baseline::Compute { .. }));
        assert_eq!(request.sidecar.versions[0].doc.geometry.quarter_turns, 3);

        // Over a read-only photo they are not laid at all.
        let locked = FakeStore::default();
        locked.files.lock().unwrap().insert(
            s.beside(),
            Box::new(|| Err(SidecarError::Os(ErrorKind::PermissionDenied.into()))),
        );
        let (state, outcome) = s.open_with(&locked, Some(unsaved));
        assert!(matches!(outcome, OpenOutcome::Unreadable(_)));
        assert!(state.read_only && !state.dirty());
        assert_eq!(turns(&state), 0);
    }

    #[test]
    fn the_queue_snapshot_is_used_without_reading_the_disk() {
        let s = scanned();
        let mut queued = s.stored();
        queued.versions[0].doc.geometry.quarter_turns = 3;
        let store = FakeStore::default();
        store.put(&s.beside(), &s.stored());
        let unsaved = Unsaved {
            sidecar: queued,
            carried: false,
            over: None,
        };

        let (mut state, outcome) = s.open_with(&store, Some(unsaved));

        assert_eq!(outcome, OpenOutcome::FromQueue);
        assert_eq!(turns(&state), 3);
        assert_eq!(store.loads.load(Ordering::SeqCst), 0);
        assert!(!state.dirty());
        // Handed back by the queue: now the photo's own to save.
        state.take_back();
        assert!(state.dirty());
    }

    fn key(profile: InputProfileChoice) -> RebuildKey {
        (profile, ScanType::DevelopedPositive)
    }

    #[test]
    fn rebuild_action_table() {
        use InputProfileChoice::{AdobeRgb, Auto, Srgb};
        let (p1, p2, p3) = (key(Auto), key(AdobeRgb), key(Srgb));
        let mut state = RebuildState::new(p1.clone());

        // Nothing to do, nothing running.
        assert_eq!(state.action(&p1), RebuildAction::Nothing);
        // A new key starts a rebuild and records it.
        assert_eq!(state.action(&p2), RebuildAction::Start(p2.clone()));
        let (first, running) = state.requested.clone().unwrap();
        assert_eq!(running, p2);
        // An unrelated edit does not restart identical work.
        assert_eq!(state.action(&p2), RebuildAction::Nothing);
        assert_eq!(state.requested, Some((first, p2.clone())));
        // Another key replaces it, under a new id.
        assert_eq!(state.action(&p3), RebuildAction::Start(p3.clone()));
        let (second, _) = state.requested.clone().unwrap();
        assert_ne!(first, second);
        // Back to what is on screen: stop the work.
        assert_eq!(state.action(&p1), RebuildAction::CancelRequested);
        assert_eq!(state.requested, None);
        assert_eq!(state.action(&p1), RebuildAction::Nothing);

        // An obsolete result has no effect at all.
        assert_eq!(state.action(&p2), RebuildAction::Start(p2.clone()));
        let (third, _) = state.requested.clone().unwrap();
        let before = state.clone();
        assert!(!state.finished(first, true));
        assert!(!state.finished(second, false));
        assert_eq!(state, before);

        // A failure is remembered while the user stays on that key: no
        // automatic retry.
        assert!(state.finished(third, false));
        assert_eq!(state.failed_for, Some(p2.clone()));
        assert_eq!(state.displayed, p1);
        assert_eq!(state.action(&p2), RebuildAction::Nothing);
        // Try again clears it.
        state.retry();
        assert_eq!(state.action(&p2), RebuildAction::Start(p2.clone()));
        let (fourth, _) = state.requested.clone().unwrap();
        assert!(state.finished(fourth, false));
        // Leaving the key that failed forgets the failure.
        assert_eq!(state.action(&p1), RebuildAction::Nothing);
        assert_eq!(state.failed_for, None);
        assert_eq!(state.action(&p2), RebuildAction::Start(p2.clone()));
        let (fifth, _) = state.requested.clone().unwrap();
        // Success swaps the levels in.
        assert!(state.finished(fifth, true));
        assert_eq!(state.displayed, p2);
        assert_eq!(state.action(&p2), RebuildAction::Nothing);
    }

    #[test]
    fn changes_that_need_a_rebuild() {
        let s = scanned();
        let mut state = s.fresh();
        let mut rebuild = RebuildState::new(state.rebuild_key());
        // What the session does after every change: ask, and if a rebuild
        // starts, let it finish.
        let mut starts = 0;
        let mut after_change = |state: &PhotoState, rebuild: &mut RebuildState| {
            if let RebuildAction::Start(_) = rebuild.action(&state.rebuild_key()) {
                starts += 1;
                let (id, _) = rebuild.requested.clone().unwrap();
                assert!(rebuild.finished(id, true));
            }
        };
        let adobe = |doc: &mut EditDoc| doc.input_profile = InputProfileChoice::AdobeRgb;

        state.edit(rotate);
        after_change(&state, &mut rebuild);
        state.add_version("Adobe");
        after_change(&state, &mut rebuild);
        // (0 so far.) A profile change on version 1.
        state.edit(adobe);
        after_change(&state, &mut rebuild);
        // Switching to a version with a different profile.
        state.switch_version(0);
        after_change(&state, &mut rebuild);
        state.switch_version(1);
        after_change(&state, &mut rebuild);
        // Undoing the profile change, and redoing it.
        assert_eq!(state.undo(), Ok(true));
        after_change(&state, &mut rebuild);
        assert_eq!(state.redo(), Ok(true));
        after_change(&state, &mut rebuild);
        // Rotating produces none.
        state.edit(rotate);
        after_change(&state, &mut rebuild);

        assert_eq!(starts, 5);
    }

    /// A raw negative has no input profile: changing the profile asks for no
    /// rebuild of the reduced levels; flipping the scan type still does.
    #[test]
    fn a_profile_change_on_a_raw_negative_needs_no_rebuild() {
        let s = scanned();
        let mut state = s.fresh();
        state.edit(|doc: &mut EditDoc| doc.film.scan_type = ScanType::RawNegative);
        let mut rebuild = RebuildState::new(state.rebuild_key());
        let asks = |state: &PhotoState, rebuild: &mut RebuildState| {
            let start = matches!(
                rebuild.action(&state.rebuild_key()),
                RebuildAction::Start(_)
            );
            if start {
                let (id, _) = rebuild.requested.clone().unwrap();
                assert!(rebuild.finished(id, true));
            }
            start
        };
        for choice in [
            InputProfileChoice::AdobeRgb,
            InputProfileChoice::Srgb,
            InputProfileChoice::Auto,
        ] {
            state.edit(move |doc: &mut EditDoc| doc.input_profile = choice.clone());
            assert!(!asks(&state, &mut rebuild), "a profile change rebuilt");
        }
        // Leaving "Raw negative" does rebuild, and so does coming back.
        state.edit(|doc: &mut EditDoc| doc.film.scan_type = ScanType::DevelopedPositive);
        assert!(asks(&state, &mut rebuild));
        state.edit(|doc: &mut EditDoc| doc.film.scan_type = ScanType::RawNegative);
        assert!(asks(&state, &mut rebuild));
    }
}
