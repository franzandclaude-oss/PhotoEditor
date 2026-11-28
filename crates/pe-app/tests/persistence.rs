//! The first milestone, end to end: open → edit → save → close → reopen.
//!
//! Every test drives a real `Session` (the app's own decision code) with
//! the real worker, save queue, disk writer and sidecar files in a
//! temporary folder. There is no window. The hooks only hold back or fail a
//! step that really runs.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use pe_app::disk_writer::{DiskStep, DiskWriter};
use pe_app::drag::DragToken;
use pe_app::photo_state::{Doubt, OpenOutcome, Resolution, ScanMatch};
use pe_app::save_queue::{Baseline, SaveRequest, SidecarWriter};
use pe_app::session::{Action, Banner, CloseStep, Refusal};
use pe_app::worker::JobKind;
use pe_color::IccProfile;
use pe_engine::{EditDoc, InputProfileChoice};
use pe_io::ExportMeta;
use pe_sidecar::{Sidecar, fallback_path, load_preview, sidecar_path};
use pe_testkit::Chan;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use Doubt::*;
use ScanMatch::{Checking, Trusted, Unconfirmed};

// ----------------------------------------------------------------- helpers

/// An app with two scans of different sizes, neither yet opened.
fn world_ab() -> (World, PathBuf, PathBuf) {
    let w = World::new();
    let a = w.scan("a.tif", 700, 500);
    let b = w.scan("b.tif", 720, 500);
    (w, a, b)
}

fn bytes(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap()
}

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Makes the scan file longer, as a re-scan to the same name would.
fn append(scan: &Path) {
    let mut file = fs::OpenOptions::new().append(true).open(scan).unwrap();
    file.write_all(b"more").unwrap();
}

/// Gives the file a modified time ten seconds on.
fn modified_later(path: &Path) {
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(10))
        .unwrap();
}

/// Healthy stored edits whose recorded modified time is not the file's, so
/// that opening them has to hash the whole file to be sure.
fn needing_check(scan: &Path, turns: u8) -> Sidecar {
    let mut sidecar = edits_for(scan, turns);
    sidecar.scan_modified_ms = sidecar.scan_modified_ms.map(|ms| ms - 5_000);
    sidecar
}

fn wrong_hash() -> Option<String> {
    Some("0".repeat(64))
}

fn outcome(w: &World) -> &OpenOutcome {
    w.session.view().photo.expect("no photo is open").outcome
}

fn frozen(w: &World) -> bool {
    w.session.view().photo.expect("no photo is open").frozen
}

fn rebuilding(w: &World) -> bool {
    w.session.view().photo.expect("no photo is open").rebuilding
}

/// Goes up each time the picture's levels are replaced.
fn generation(w: &World) -> u64 {
    w.session.view().photo.expect("no photo is open").generation
}

/// The profile the reduced levels on screen were averaged through.
fn built_for(w: &World) -> u64 {
    let photo = w.session.view().photo.expect("no photo is open");
    photo.scan.reduced.built_for
}

fn has_banner(w: &World, wanted: impl Fn(&Banner) -> bool) -> bool {
    w.banners().iter().any(wanted)
}

fn failed(w: &World) -> Vec<PathBuf> {
    let queue = w.session.view().queue;
    queue.failed.into_iter().map(|(scan, _)| scan).collect()
}

fn loading(w: &World) -> bool {
    w.session.view().loading.is_some()
}

fn doc(w: &World) -> EditDoc {
    (**w.state().doc()).clone()
}

fn choose(w: &mut World, profile: InputProfileChoice) {
    w.act(Action::Edit(Box::new(move |doc: &mut EditDoc| {
        doc.input_profile = profile;
    })));
}

fn fallback_of(w: &World, scan: &Path) -> PathBuf {
    fallback_path(&w.dirs().data, scan, &facts(scan).0)
}

/// Asks for the window to be closed and says where that stands after one
/// frame.
fn ask_to_close(w: &mut World) -> Option<CloseStep> {
    w.act(Action::RequestClose);
    w.pump();
    w.close_step()
}

/// A zip with these entries: a sidecar's container, with any content.
fn zip_with(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in entries {
        zip.start_file(*name, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// A file that cannot be read for as long as this is alive: held by another
/// program (Windows), or with no permission to read it (elsewhere).
struct Locked {
    #[cfg(windows)]
    _held: fs::File,
    #[cfg(not(windows))]
    path: PathBuf,
}

#[cfg(windows)]
fn lock_file(path: &Path) -> Locked {
    use std::os::windows::fs::OpenOptionsExt;
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(path)
        .unwrap();
    Locked { _held: held }
}

#[cfg(not(windows))]
fn lock_file(path: &Path) -> Locked {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
    Locked {
        path: path.to_path_buf(),
    }
}

#[cfg(not(windows))]
impl Drop for Locked {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(0o644));
    }
}

// ------------------------------------------------------------------- state

#[test]
fn fresh_open_writes_nothing() {
    let (mut w, a, _) = world_ab();
    let before = listing(&w.scans());

    w.open(&a);

    assert_eq!(*outcome(&w), OpenOutcome::Fresh);
    assert_eq!(w.scan_match(), Trusted);
    assert!(!w.state().dirty());
    // Two seconds of the app's clock, and some real time for anything
    // that might have been started.
    for _ in 0..4 {
        w.advance(500);
        w.pump_for(20);
    }
    assert!(w.idle());
    assert_eq!(listing(&w.scans()), before);
    assert!(!fallback_of(&w, &a).exists());
}

#[test]
fn discard_after_an_overlapping_save_restores_what_was_written() {
    let (mut w, a, _) = world_ab();
    w.open(&a);
    w.rotate();
    w.act(Action::AddVersion("B&W".into()));
    // The first save (S1) is stopped on its way to the disk.
    w.disk.block(DiskStep::Write);
    w.advance(600);
    w.settle("the save to reach the disk", |w| w.disk.blocked() == 1);
    // Meanwhile: a rename, new export details and another turn (S2, still
    // waiting for its quiet moment).
    w.act(Action::RenameVersion(1, "Mono".into()));
    w.act(Action::SetExportMeta(ExportMeta {
        camera: Some("Leica M6".into()),
        ..ExportMeta::default()
    }));
    w.rotate();

    w.disk.release();
    w.settle("the first save's answer", |w| w.state().saved_revision == 2);

    assert!(w.state().dirty(), "newer edits were marked as saved");
    assert_eq!(w.state().version_names(), ["Version 1", "Mono"]);
    assert_eq!(w.turns(), 2);

    w.act(Action::DiscardUnsaved);

    let on_disk = stored(&a);
    let state = w.state();
    assert!(!state.dirty());
    assert_eq!(state.last_saved, on_disk);
    assert_eq!(state.version_names(), ["Version 1", "B&W"]);
    assert_eq!(state.current_version(), 1);
    assert_eq!(*state.export_meta(), ExportMeta::default());
    assert_eq!(w.turns(), 1);
    let now = state.current_sidecar();
    assert_eq!(now.versions, on_disk.versions);
    assert_eq!(now.current, on_disk.current);
    assert_eq!(now.export_meta, on_disk.export_meta);
    assert_eq!(now.lineage, on_disk.lineage);
    assert_eq!(now.scan_full_hash, on_disk.scan_full_hash);
    assert_eq!(on_disk.scan_full_hash, Some(full_hash(&a)));
    assert_eq!(on_disk.save_count, 2);

    // And what was discarded is never written afterwards.
    w.advance(600);
    w.pump_for(50);
    assert!(w.idle());
    assert_eq!(stored(&a), on_disk);
}

// ------------------------------------------- saving: ownership, order, identity

#[test]
fn first_edit_after_reopening_is_saved() {
    let (mut w, a, b) = world_ab();
    w.open(&a);
    for _ in 0..10 {
        w.rotate();
    }
    w.save();
    assert_eq!(stored_turns(&a), 2);
    let first_opening = w.session.open_photo_id();

    w.open(&b);
    w.open(&a);
    assert_ne!(w.session.open_photo_id(), first_opening);
    assert_eq!(*outcome(&w), OpenOutcome::Loaded);
    w.rotate();
    w.save();

    assert_eq!(stored_turns(&a), 3);
    assert!(!w.state().dirty());
}

#[test]
fn ack_from_a_previous_opening_is_ignored() {
    let (mut w, a, b) = world_ab();
    w.open(&a);
    w.rotate();
    w.disk.block(DiskStep::Write);
    w.advance(600);
    w.settle("the save to reach the disk", |w| w.disk.blocked() == 1);

    w.open(&b);
    w.open(&a);
    assert_eq!(*outcome(&w), OpenOutcome::FromQueue);
    w.rotate();

    // The first opening's save finishes. Its answer is not for this
    // opening, whose own edit has still to be written.
    w.disk.release();
    w.settle("the first opening's save", |w| w.idle());
    assert_eq!(stored_turns(&a), 1);
    assert!(
        w.state().dirty(),
        "an old answer marked a new edit as saved"
    );

    w.save();
    assert_eq!(stored_turns(&a), 2);
}

#[test]
fn reopen_uses_the_unsaved_snapshot_not_the_disk() {
    let (mut w, a, b) = world_ab();
    store_beside(&a, &edits_for(&a, 1));
    w.open(&a);
    assert_eq!(w.turns(), 1);
    w.rotate();
    w.rotate();
    w.disk.block(DiskStep::Write);
    w.advance(600);
    w.settle("the save to reach the disk", |w| w.disk.blocked() == 1);

    w.open(&b);
    let reads = w.store.loads_of(&sidecar_path(&a));
    w.open(&a);

    assert_eq!(*outcome(&w), OpenOutcome::FromQueue);
    assert_eq!(w.turns(), 3);
    assert!(!w.state().dirty());
    assert_eq!(w.scan_match(), Trusted);
    assert_eq!(w.store.loads_of(&sidecar_path(&a)), reads);
    assert_eq!(stored_turns(&a), 1, "the disk is still stale");

    w.disk.release();
    w.settle("the save", |w| w.idle());
    assert_eq!(stored_turns(&a), 3);
}

#[test]
fn switching_photo_keeps_the_pending_save() {
    let (mut w, a, b) = world_ab();
    w.open(&a);
    w.rotate();
    w.rotate();
    w.disk.block(DiskStep::Write);

    // At once: the autosave has not fired.
    w.open(&b);
    assert!(w.busy());
    assert!(!has_sidecar(&a));

    w.disk.release();
    w.settle("the save", |w| w.idle());
    assert_eq!(stored_turns(&a), 2);
    assert_eq!(stored(&a).scan_full_hash, Some(full_hash(&a)));
    assert!(!w.state().dirty());
    assert_eq!(w.turns(), 0);
    assert!(!has_sidecar(&b));
}

#[test]
fn failed_save_of_the_open_photo_is_kept_and_retried() {
    let (mut w, a, _) = world_ab();
    w.open(&a);
    w.disk.fail(DiskStep::Write, "The disk is full.");
    w.rotate();
    w.advance(600);
    w.settle("the save to give up", |w| !failed(w).is_empty());

    assert_eq!(failed(&w), std::slice::from_ref(&a));
    assert!(w.session.view().queue.failed[0].1.contains("disk is full"));
    assert!(has_banner(&w, |b| *b == Banner::SaveFailed));
    assert!(w.state().dirty());
    assert!(!has_sidecar(&a));
    assert_eq!(ask_to_close(&mut w), Some(CloseStep::AskUnsaved));
    assert!(!w.closed);

    w.disk.heal();
    w.act(Action::RetryFailedSaves);
    w.settle("the window to close", |w| w.closed);
    assert_eq!(stored_turns(&a), 1);
}

// ------------------------------------------------------ leaving and closing

#[test]
fn close_anyway_still_writes_healthy_saves() {
    let (mut w, a, b) = world_ab();
    let mut no_baseline = edits_for(&b, 1);
    no_baseline.scan_full_hash = None;
    store_beside(&b, &no_baseline);
    let b_before = bytes(&sidecar_path(&b));

    w.open(&a);
    w.rotate();
    w.disk.block(DiskStep::Write);
    w.open(&b);
    assert_eq!(w.scan_match(), Unconfirmed(NoBaseline));
    w.rotate();

    assert_eq!(ask_to_close(&mut w), Some(CloseStep::AskUnsaved));
    w.act(Action::CloseAnyway);
    w.pump_for(100);
    assert!(!w.closed, "closed with a save still on its way");
    assert_eq!(w.close_step(), Some(CloseStep::Wait));
    assert!(!has_sidecar(&a));

    w.disk.release();
    w.settle("the window to close", |w| w.closed);
    assert_eq!(stored_turns(&a), 1);
    assert_eq!(bytes(&sidecar_path(&b)), b_before);
}

#[test]
fn close_waits_for_everything_the_save_needs() {
    for step in [DiskStep::Preview, DiskStep::Baseline] {
        let (mut w, a, _) = world_ab();
        w.open(&a);
        w.rotate();
        w.disk.block(step);

        w.act(Action::RequestClose);
        w.pump_for(300);

        assert!(!w.closed, "closed while the save was at {step:?}");
        assert_eq!(w.disk.blocked(), 1);
        assert_eq!(w.close_step(), Some(CloseStep::Wait));
        assert!(!has_sidecar(&a));

        w.disk.release();
        w.settle("the window to close", |w| w.closed);
        assert_eq!(stored_turns(&a), 1);
    }
}

#[test]
fn preview_failure_does_not_stop_the_save() {
    let cases = [
        // As the app does it.
        (None, true),
        // A profile that cannot be used for these pixels.
        (Some(Some(IccProfile::gray_gamma22())), false),
        // No preview source at all.
        (Some(None), false),
    ];
    for (preview, expected) in cases {
        let (mut w, a, _) = world_ab();
        w.session.override_preview(preview);
        w.open(&a);
        w.rotate();
        w.save();

        assert_eq!(stored_turns(&a), 1);
        assert_eq!(load_preview(&sidecar_path(&a)).is_some(), expected);
    }
}

#[test]
fn edit_during_a_pending_switch_is_not_lost() {
    // The next photo lands.
    let (mut w, a, b) = world_ab();
    w.open(&a);
    w.rotate();
    w.jobs.hold(JobKind::Load);
    w.act(Action::Open(b.clone()));

    w.rotate();
    assert_eq!(w.refusal(), Some(Refusal::Frozen));
    assert!(frozen(&w));
    assert_eq!(w.turns(), 1);
    w.act(Action::Undo);
    assert_eq!(w.refusal(), Some(Refusal::Frozen));
    assert_eq!(w.turns(), 1);

    w.jobs.release(JobKind::Load);
    w.settle("the next photo", |w| w.is_open(&b));
    w.settle("the save", |w| w.idle());
    assert_eq!(stored_turns(&a), 1);

    // The load is cancelled instead.
    let (mut w, a, b) = world_ab();
    w.open(&a);
    w.rotate();
    w.jobs.hold(JobKind::Load);
    w.act(Action::Open(b));
    w.rotate();
    assert_eq!(w.refusal(), Some(Refusal::Frozen));

    w.act(Action::CancelLoad);
    assert!(!frozen(&w));
    w.rotate();
    assert_eq!(w.refusal(), None);
    assert_eq!(w.turns(), 2);
    w.jobs.release(JobKind::Load);
    w.save();
    assert!(w.is_open(&a));
    assert_eq!(stored_turns(&a), 2);
}

#[test]
fn photo_released_for_memory_was_already_saved() {
    // Room for one scan at a time, and for the small level a save that is
    // still on its way keeps for its preview.
    let budget = rgb_bytes(720, 500) + 3 * 350 * 250 + 64 * 1024;
    assert!(rgb_bytes(700, 500) + rgb_bytes(720, 500) > budget);
    let mut w = World::with_budget(budget);
    let a = w.scan("a.tif", 700, 500);
    let b = w.scan("b.tif", 720, 500);
    w.open(&a);
    w.rotate();
    w.disk.block(DiskStep::Write);

    w.act(Action::Open(b.clone()));
    // Before anything the worker says has been acted on, the edits are the
    // save queue's.
    assert!(w.busy());

    w.settle("the next photo", |w| w.is_open(&b));
    assert!(w.mem.used() <= budget);
    w.disk.release();
    w.settle("the save", |w| w.idle());
    assert_eq!(stored_turns(&a), 1);
}

// ------------------------------------------------------------------- reload

/// Opens `a` with one stored turn, makes two more while the check of the
/// scan is held back, and changes the file: the *Reload* banner.
fn changed_since_open(w: &mut World, a: &Path) {
    store_beside(a, &needing_check(a, 1));
    w.jobs.hold(JobKind::VerifyScan);
    w.open(a);
    assert_eq!(w.scan_match(), Checking);
    w.rotate();
    w.rotate();
    append(a);
    w.jobs.release(JobKind::VerifyScan);
    w.settle("the check", |w| w.scan_match() != Checking);
    assert_eq!(w.scan_match(), Unconfirmed(SourceChangedSinceOpen));
    assert!(w.state().dirty());
}

#[test]
fn reload_carries_changes_and_asks() {
    for keep in [false, true] {
        let (mut w, a, _) = world_ab();
        changed_since_open(&mut w, &a);
        let before = bytes(&sidecar_path(&a));

        w.act(Action::Reload);
        w.settle("the reload", |w| w.is_open(&a));

        assert_eq!(*outcome(&w), OpenOutcome::Carried);
        assert_eq!(w.turns(), 3);
        assert!(w.state().dirty());
        assert_eq!(w.scan_match(), Unconfirmed(CarriedOver));
        assert!(!w.session.carried_held());
        w.advance(600);
        w.pump_for(50);
        assert_eq!(bytes(&sidecar_path(&a)), before, "written unasked");

        if keep {
            // Keep my changes.
            w.act(Action::Resolve(Resolution::KeepEdits));
            w.save();
            let saved = stored(&a);
            assert_eq!(saved.current_doc().geometry.quarter_turns, 3);
            // A baseline for the file as it is now.
            assert_eq!(saved.scan_full_hash, Some(full_hash(&a)));
            assert_eq!(saved.fingerprint, facts(&a).0);
        } else {
            // Discard them: what is on disk, and the doubt about that.
            w.act(Action::DiscardUnsaved);
            assert_eq!(w.turns(), 1);
            assert!(!w.state().dirty());
            assert_eq!(w.scan_match(), Unconfirmed(FingerprintDiffers));
            assert_eq!(bytes(&sidecar_path(&a)), before);
        }
    }
}

#[test]
fn reload_is_not_blocked_by_the_gate() {
    let (mut w, a, b) = world_ab();
    changed_since_open(&mut w, &a);

    w.act(Action::Open(b));
    assert_eq!(w.refusal(), Some(Refusal::NeedsDecision));
    assert!(w.is_open(&a));
    assert_eq!(w.turns(), 3);

    w.act(Action::Reload);
    assert_eq!(w.refusal(), None);
    w.settle("the reload", |w| w.is_open(&a));
    assert_eq!(*outcome(&w), OpenOutcome::Carried);
    assert_eq!(w.turns(), 3);
}

#[test]
fn carried_changes_are_never_trusted_unasked() {
    let (mut w, a, _) = world_ab();
    w.open(&a);
    w.rotate();

    // The file has not changed at all: same fingerprint, same time.
    w.act(Action::Reload);
    w.settle("the reload", |w| w.is_open(&a));

    assert_eq!(*outcome(&w), OpenOutcome::Carried);
    assert_eq!(w.turns(), 1);
    assert_eq!(w.scan_match(), Unconfirmed(CarriedOver));
    w.advance(600);
    w.pump_for(50);
    assert!(!has_sidecar(&a));
}

#[test]
fn carried_changes_survive_a_failed_reload() {
    // Room for one scan, so the reload lets the old photo go.
    let budget = rgb_bytes(720, 500) + 64 * 1024;
    let mut w = World::with_budget(budget);
    let a = w.scan("a.tif", 700, 500);
    let b = w.scan("b.tif", 720, 500);
    w.open(&a);
    w.rotate();

    // The file changes while it is being read again: the reload fails,
    // after the old photo has gone.
    let changing = a.clone();
    w.jobs.at_first_band(move || append(&changing));
    w.act(Action::Reload);
    w.settle("the reload to fail", |w| !w.has_photo() && !loading(w));

    assert!(w.session.carried_held());
    assert!(has_banner(
        &w,
        |b| matches!(b, Banner::CarriedHeld(why) if why.contains("Couldn't reopen"))
    ));
    assert_eq!(ask_to_close(&mut w), Some(CloseStep::AskUnsaved));
    assert!(!w.closed);
    w.act(Action::CancelClose);
    w.act(Action::Open(b));
    assert_eq!(w.refusal(), Some(Refusal::CarriedHeld));
    assert!(!loading(&w));

    // Try again.
    w.act(Action::Reload);
    w.settle("the reload", |w| w.is_open(&a));
    assert_eq!(*outcome(&w), OpenOutcome::Carried);
    assert_eq!(w.turns(), 1);
    assert_eq!(w.scan_match(), Unconfirmed(CarriedOver));
    assert!(!w.session.carried_held());
}

#[test]
fn carried_changes_meet_a_locked_edits_file() {
    let (mut w, a, b) = world_ab();
    changed_since_open(&mut w, &a);
    let before = bytes(&sidecar_path(&a));
    let lock = lock_file(&sidecar_path(&a));

    w.act(Action::Reload);
    w.settle("the reload", |w| w.is_open(&a));

    assert!(matches!(outcome(&w), OpenOutcome::Unreadable(_)));
    assert!(w.state().read_only);
    assert_eq!(w.turns(), 0, "held changes shown as part of the photo");
    assert!(w.session.carried_held());
    assert!(has_banner(
        &w,
        |b| matches!(b, Banner::CarriedHeld(why) if why.contains("being held"))
    ));
    w.act(Action::Open(b));
    assert_eq!(w.refusal(), Some(Refusal::CarriedHeld));
    assert_eq!(ask_to_close(&mut w), Some(CloseStep::AskUnsaved));
    w.act(Action::CancelClose);

    drop(lock);
    w.act(Action::Reload);
    w.settle("the reload", |w| w.is_open(&a) && !w.state().read_only);
    assert_eq!(*outcome(&w), OpenOutcome::Carried);
    assert_eq!(w.turns(), 3);
    assert_eq!(w.scan_match(), Unconfirmed(CarriedOver));
    assert!(!w.session.carried_held());
    assert_eq!(bytes(&sidecar_path(&a)), before);
}

/// IH-7: discarding changes held apart while a *Try again* that carries a
/// copy of them is loading would have no effect: the load lands with its
/// copy and they come back. It is refused instead, as any action on a
/// photo being reloaded is.
#[test]
fn discard_while_a_try_again_carries_the_held_changes_is_refused() {
    let (mut w, a, _) = world_ab();
    changed_since_open(&mut w, &a);
    let lock = lock_file(&sidecar_path(&a));
    w.act(Action::Reload);
    w.settle("the reload", |w| w.is_open(&a));
    assert!(w.state().read_only);
    assert!(w.session.carried_held());

    drop(lock);
    w.jobs.hold(JobKind::Load);
    w.act(Action::Reload);
    assert!(loading(&w));
    w.act(Action::DiscardUnsaved);
    assert_eq!(w.refusal(), Some(Refusal::Frozen));
    assert!(w.session.carried_held(), "the held changes were let go");

    w.jobs.release(JobKind::Load);
    w.settle("the reload", |w| w.is_open(&a) && !w.state().read_only);
    assert_eq!(*outcome(&w), OpenOutcome::Carried);
    assert_eq!(w.turns(), 3);
}

/// IH-1: a *Try again* over a read-only photo that does not land (cancelled,
/// or failed) must not drop the changes held beside it: they are the only
/// copy.
#[test]
fn held_changes_survive_a_try_again_that_does_not_land() {
    for cancel in [true, false] {
        let (mut w, a, _) = world_ab();
        changed_since_open(&mut w, &a);
        let lock = lock_file(&sidecar_path(&a));
        w.act(Action::Reload);
        w.settle("the reload", |w| w.is_open(&a));
        assert!(w.state().read_only);
        assert!(w.session.carried_held());

        // Try again, which does not land.
        if cancel {
            w.jobs.hold(JobKind::Load);
            w.act(Action::Reload);
            assert!(loading(&w));
            w.act(Action::CancelLoad);
            w.jobs.release(JobKind::Load);
        } else {
            w.jobs.fail(JobKind::Load, "the disk went away");
            w.act(Action::Reload);
            w.settle("the reload to fail", |w| !loading(w));
            w.jobs.heal(JobKind::Load);
        }
        w.pump_for(50);

        assert!(
            w.session.carried_held(),
            "cancel {cancel}: held changes dropped"
        );
        assert!(has_banner(&w, |b| matches!(b, Banner::CarriedHeld(_))));
        assert_eq!(ask_to_close(&mut w), Some(CloseStep::AskUnsaved));
        w.act(Action::CancelClose);

        // And a later Try again still brings them back.
        drop(lock);
        w.act(Action::Reload);
        w.settle("the reload", |w| w.is_open(&a) && !w.state().read_only);
        assert_eq!(*outcome(&w), OpenOutcome::Carried);
        assert_eq!(w.turns(), 3);
        assert!(!w.session.carried_held());
    }
}

#[test]
fn a_file_that_is_not_a_scan_says_so_in_one_sentence() {
    let (mut w, _, _) = world_ab();
    let text = w.scans().join("notes.tif");
    fs::write(&text, "this is not a scan").unwrap();
    w.act(Action::Open(text));
    w.settle("the load to fail", |w| !loading(w));
    let message = w
        .banners()
        .into_iter()
        .find_map(|b| match b {
            Banner::LoadFailed(why) => Some(why),
            _ => None,
        })
        .expect("a load-failed banner");
    assert!(
        message.starts_with("Couldn't open notes.tif ("),
        "{message}"
    );
    assert!(message.ends_with(")."), "{message}");
    assert!(
        !message.contains(".)"),
        "a full stop inside the brackets: {message}"
    );
}

#[test]
fn reload_of_a_read_only_photo_reads_the_disk() {
    let (mut w, a, _) = world_ab();
    store_beside(&a, &edits_for(&a, 2));
    let before = bytes(&sidecar_path(&a));
    let lock = lock_file(&sidecar_path(&a));
    w.open(&a);
    assert!(matches!(outcome(&w), OpenOutcome::Unreadable(_)));
    assert!(has_banner(&w, |b| matches!(b, Banner::ReadOnly(_))));
    w.rotate();
    assert_eq!(w.turns(), 1);

    drop(lock);
    // Try again.
    w.act(Action::Reload);
    w.settle("the reload", |w| w.is_open(&a) && !w.state().read_only);

    assert_eq!(*outcome(&w), OpenOutcome::Loaded);
    assert_eq!(
        w.turns(),
        2,
        "the real edits, not the change made meanwhile"
    );
    assert!(!w.state().dirty());
    assert!(!w.session.carried_held());
    w.advance(600);
    w.pump_for(50);
    assert_eq!(bytes(&sidecar_path(&a)), before);
}

// ---------------------------------------------------------- fallback folder

/// Makes the scans folder unwritable, turns `a` once and saves: the edits
/// go to the app's own folder. Returns where.
fn saved_in_fallback(w: &mut World, a: &Path) -> PathBuf {
    w.disk.deny(&w.scans());
    w.open(a);
    w.rotate();
    w.save();
    let fallback = fallback_of(w, a);
    assert!(fallback.exists());
    assert!(!has_sidecar(a));
    fallback
}

#[test]
fn fallback_is_one_logical_save() {
    let (mut w, a, _) = world_ab();
    let scans_before = listing(&w.scans());

    let fallback = saved_in_fallback(&mut w, &a);

    // One save, one answer, nothing left over.
    assert!(w.idle());
    assert!(!w.state().dirty());
    assert_eq!(w.state().saved_to.as_deref(), Some(fallback.as_path()));
    assert!(has_banner(&w, |b| *b == Banner::SavedInFallback));
    assert_eq!(listing(&w.dirs().data).len(), 1);
    assert_eq!(listing(&w.scans()), scans_before);
    assert_eq!(ask_to_close(&mut w), Some(CloseStep::CloseNow));
    assert!(w.closed);

    // The app is started again.
    w.restart();
    w.open(&a);
    assert_eq!(*outcome(&w), OpenOutcome::Loaded);
    assert_eq!(w.turns(), 1);
    assert_eq!(w.scan_match(), Trusted);
    assert!(!w.state().dirty());
}

#[test]
fn return_to_the_scan_folder_retires_the_fallback() {
    let (mut w, a, _) = world_ab();
    let fallback = saved_in_fallback(&mut w, &a);

    w.disk.allow(&w.scans());
    w.rotate();
    w.save();

    assert_eq!(stored_turns(&a), 2);
    assert_eq!(w.state().saved_to, Some(sidecar_path(&a)));
    assert!(!has_banner(&w, |b| *b == Banner::SavedInFallback));
    // Renamed, not deleted.
    assert!(!fallback.exists());
    let retired = stored_at(&suffixed(&fallback, ".replaced"));
    assert_eq!(retired.current_doc().geometry.quarter_turns, 1);
}

#[test]
fn fallback_belongs_to_one_path() {
    let (mut w, a, _) = world_ab();
    let fallback = saved_in_fallback(&mut w, &a);
    let kept = bytes(&fallback);

    // A copy of the scan in a folder that can be written to.
    let elsewhere = w.root.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    let copy = elsewhere.join("a.tif");
    fs::copy(&a, &copy).unwrap();
    w.open(&copy);
    assert_eq!(*outcome(&w), OpenOutcome::Fresh);
    w.rotate();
    w.rotate();
    w.save();
    assert_eq!(stored_turns(&copy), 2);
    assert_eq!(bytes(&fallback), kept);

    // The same scan again in another folder that cannot be written to.
    let third = w.root.path().join("third");
    fs::create_dir(&third).unwrap();
    let third_copy = third.join("a.tif");
    fs::copy(&a, &third_copy).unwrap();
    w.disk.deny(&third);
    w.open(&third_copy);
    assert_eq!(*outcome(&w), OpenOutcome::Fresh);
    for _ in 0..3 {
        w.rotate();
    }
    w.save();
    let third_fallback = fallback_of(&w, &third_copy);
    assert_ne!(third_fallback, fallback);
    assert_eq!(
        stored_at(&third_fallback)
            .current_doc()
            .geometry
            .quarter_turns,
        3
    );
    assert_eq!(bytes(&fallback), kept);
}

#[test]
fn start_again_in_an_unwritable_folder() {
    let (mut w, a, _) = world_ab();
    let mut for_another_scan = edits_for(&a, 1);
    for_another_scan.fingerprint.sample_hash = "0".repeat(64);
    store_beside(&a, &for_another_scan);
    let beside = bytes(&sidecar_path(&a));
    w.disk.deny(&w.scans());

    w.open(&a);
    assert_eq!(w.scan_match(), Unconfirmed(FingerprintDiffers));
    assert_eq!(w.turns(), 1);
    w.act(Action::Resolve(Resolution::StartAgain));
    assert_eq!(w.turns(), 0);
    w.rotate();
    w.rotate();
    w.save();

    assert!(w.idle());
    assert!(!w.state().dirty());
    assert!(fallback_of(&w, &a).exists());
    assert_eq!(bytes(&sidecar_path(&a)), beside);

    // Started again, the new edits win: they say they replaced the old.
    w.restart();
    w.open(&a);
    assert_eq!(w.turns(), 2);
    assert_eq!(w.scan_match(), Trusted);
    assert_eq!(bytes(&sidecar_path(&a)), beside);
}

// ------------------------------------ stored edits that must not be overwritten

#[test]
fn locked_sidecar_is_not_treated_as_missing() {
    let (mut w, a, _) = world_ab();
    store_beside(&a, &edits_for(&a, 1));
    let before = bytes(&sidecar_path(&a));
    let names = listing(&w.scans());
    let lock = lock_file(&sidecar_path(&a));

    w.open(&a);
    assert!(matches!(outcome(&w), OpenOutcome::Unreadable(_)));
    assert!(w.state().read_only);
    assert!(has_banner(&w, |b| matches!(b, Banner::ReadOnly(_))));
    assert!(w.session.may_export().is_err());

    w.rotate();
    w.advance(600);
    w.pump_for(100);
    assert!(w.idle());
    assert_eq!(ask_to_close(&mut w), Some(CloseStep::CloseNow));
    assert!(w.closed);

    drop(lock);
    assert_eq!(bytes(&sidecar_path(&a)), before);
    assert_eq!(listing(&w.scans()), names);
    assert!(!fallback_of(&w, &a).exists());
}

#[test]
fn newer_main_with_older_backup_is_never_overwritten() {
    let (mut w, a, _) = world_ab();
    let main = sidecar_path(&a);
    let first = edits_for(&a, 1);
    store_beside(&a, &first);
    let second = Sidecar {
        save_count: 2,
        ..first.clone()
    };
    store_beside(&a, &second);
    // A newer version of the app has since written the main file.
    fs::write(
        &main,
        zip_with(&[("edit.json", br#"{"format_version":999}"#)]),
    )
    .unwrap();
    let newer = bytes(&main);
    let backup = bytes(&suffixed(&main, ".bak"));

    w.open(&a);
    assert_eq!(*outcome(&w), OpenOutcome::NewerApp);
    assert!(w.state().read_only);
    assert_eq!(w.turns(), 0);
    w.rotate();
    w.advance(600);
    w.pump_for(50);
    assert_eq!(ask_to_close(&mut w), Some(CloseStep::CloseNow));
    assert!(w.closed);
    assert_eq!(bytes(&main), newer);
    assert_eq!(bytes(&suffixed(&main, ".bak")), backup);

    // The writer itself refuses, whoever asks.
    let request = SaveRequest {
        scan: a.clone(),
        photo: 99,
        revision: 1,
        sidecar: Sidecar {
            save_count: 3,
            ..second
        },
        baseline: Baseline::Known,
        preview: None,
        fallback_dir: w.dirs().data,
    };
    assert!(DiskWriter::new().write(&request).is_err());
    assert_eq!(bytes(&main), newer);
    assert_eq!(bytes(&suffixed(&main, ".bak")), backup);
    assert!(!fallback_of(&w, &a).exists());
}

#[test]
fn damaged_with_no_backup_needs_a_decision() {
    let (mut w, a, _) = world_ab();
    let main = sidecar_path(&a);
    let garbage = b"this was a sidecar once, before the disk had its way".to_vec();
    fs::write(&main, &garbage).unwrap();
    let names = listing(&w.scans());

    w.open(&a);
    assert_eq!(*outcome(&w), OpenOutcome::DamagedNoBackup);
    assert_eq!(w.scan_match(), Unconfirmed(EditsDamaged));
    w.rotate();
    w.advance(600);
    w.pump_for(50);
    assert_eq!(bytes(&main), garbage);
    assert_eq!(listing(&w.scans()), names);

    w.act(Action::Resolve(Resolution::StartAgain));
    w.rotate();
    w.save();

    assert_eq!(bytes(&suffixed(&main, ".replaced")), garbage);
    assert_eq!(stored_turns(&a), 1);
}

#[test]
fn lost_main_with_a_backup_is_recovered() {
    let (mut w, a, _) = world_ab();
    let first = edits_for(&a, 1);
    store_beside(&a, &first);
    let mut second = Sidecar {
        save_count: 2,
        ..first
    };
    second.versions[0].doc.geometry.quarter_turns = 2;
    store_beside(&a, &second);
    fs::remove_file(sidecar_path(&a)).unwrap();

    w.open(&a);

    assert_eq!(*outcome(&w), OpenOutcome::RecoveredFromBackup);
    assert!(has_banner(&w, |b| *b == Banner::RecoveredFromBackup));
    // The backup holds the save before the last.
    assert_eq!(w.turns(), 1);
    assert_eq!(w.scan_match(), Trusted);
}

// ------------------------------------------------- is this still the same scan?

#[test]
fn nothing_is_written_while_checking() {
    let (mut w, a, _) = world_ab();
    let main = sidecar_path(&a);
    let first = needing_check(&a, 1);
    store_beside(&a, &first);
    let second = Sidecar {
        save_count: 2,
        scan_full_hash: wrong_hash(),
        ..first
    };
    store_beside(&a, &second);
    let (before, backup) = (bytes(&main), bytes(&suffixed(&main, ".bak")));
    let names = listing(&w.scans());
    w.jobs.hold(JobKind::VerifyScan);

    w.open(&a);
    assert_eq!(w.scan_match(), Checking);
    for _ in 0..10 {
        w.rotate();
        w.advance(600);
        w.rotate();
    }
    w.pump_for(50);
    assert_eq!(w.turns(), 1);
    assert!(w.idle());
    assert_eq!(bytes(&main), before);
    assert_eq!(bytes(&suffixed(&main, ".bak")), backup);

    // The check says: not the same file.
    w.jobs.release(JobKind::VerifyScan);
    w.settle("the check", |w| w.scan_match() != Checking);
    assert_eq!(w.scan_match(), Unconfirmed(HashDiffers));
    w.advance(600);
    w.pump_for(50);
    assert_eq!(bytes(&main), before);
    assert_eq!(listing(&w.scans()), names);

    // Keep edits: one save, with the hash of the file as it is.
    w.act(Action::Resolve(Resolution::KeepEdits));
    w.save();
    let saved = stored(&a);
    assert_eq!(saved.scan_full_hash, Some(full_hash(&a)));
    assert_eq!(saved.current_doc().geometry.quarter_turns, 1);
    assert_eq!(saved.lineage, second.lineage);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Twist {
    SameFile,
    AnotherFile,
    ChangedMeanwhile,
    GoneMeanwhile,
}

#[test]
fn every_check_result_leaves_checking() {
    use Twist::*;
    for twist in [SameFile, AnotherFile, ChangedMeanwhile, GoneMeanwhile] {
        let (mut w, a, b) = world_ab();
        let mut edits = needing_check(&a, 1);
        if twist == AnotherFile {
            edits.scan_full_hash = wrong_hash();
        }
        store_beside(&a, &edits);
        w.jobs.hold(JobKind::VerifyScan);
        w.open(&a);
        assert_eq!(w.scan_match(), Checking);
        w.rotate();
        match twist {
            ChangedMeanwhile => append(&a),
            GoneMeanwhile => fs::remove_file(&a).unwrap(),
            SameFile | AnotherFile => {}
        }

        w.jobs.release(JobKind::VerifyScan);
        w.settle("the check", |w| w.scan_match() != Checking);

        let expected = match twist {
            SameFile => Trusted,
            AnotherFile => Unconfirmed(HashDiffers),
            ChangedMeanwhile => Unconfirmed(SourceChangedSinceOpen),
            GoneMeanwhile => Unconfirmed(CouldNotCheck),
        };
        assert_eq!(w.scan_match(), expected, "{twist:?}");

        if twist == SameFile {
            // The edit is saved, and the stored time brought up to date.
            w.save();
            let saved = stored(&a);
            assert_eq!(saved.current_doc().geometry.quarter_turns, 2);
            assert_eq!(saved.scan_modified_ms, facts(&a).1.modified_ms);
            continue;
        }
        // Unsaved edits and a doubt: no leaving without an answer, and
        // always a way out that needs nothing from the disk.
        w.act(Action::Open(b.clone()));
        assert_eq!(w.refusal(), Some(Refusal::NeedsDecision), "{twist:?}");
        assert!(w.is_open(&a));
        assert!(has_banner(&w, |b| matches!(b, Banner::Doubt(_))));
        w.act(Action::DiscardUnsaved);
        assert_eq!(w.turns(), 1);
        w.open(&b);
        assert!(w.idle());
    }
}

#[test]
fn leaving_waits_for_the_check() {
    let (mut w, a, b) = world_ab();
    store_beside(&a, &needing_check(&a, 1));
    w.jobs.hold(JobKind::VerifyScan);
    w.open(&a);
    w.rotate();

    w.act(Action::Open(b.clone()));
    w.pump_for(50);
    assert!(w.session.view().waiting_for_check);
    assert!(w.is_open(&a));
    assert!(!loading(&w));
    assert_eq!(stored_turns(&a), 1);

    // Close is asked for as well: it waits too.
    w.jobs.release(JobKind::VerifyScan);
    w.settle("the next photo", |w| w.is_open(&b));
    w.settle("the save", |w| w.idle());
    assert_eq!(stored_turns(&a), 2);
}

#[test]
fn start_again_survives_everything() {
    let mut w = World::new();
    let a = w.scan("a.tif", 700, 500);
    let b = w.scan("b.tif", 720, 500);
    let c = w.scan("c.tif", 740, 500);
    let old = Sidecar {
        scan_full_hash: wrong_hash(),
        ..needing_check(&a, 2)
    };
    store_beside(&a, &old);
    let original = bytes(&sidecar_path(&a));

    // Another scan's save is stuck at the disk: everything of `a` waits
    // behind it.
    w.open(&c);
    w.rotate();
    w.disk.block_scan(DiskStep::Write, &c);
    w.open(&a);
    w.settle("the check", |w| w.scan_match() != Checking);
    assert_eq!(w.scan_match(), Unconfirmed(HashDiffers));

    w.act(Action::Resolve(Resolution::StartAgain));
    assert_eq!(w.turns(), 0);
    w.rotate();
    w.advance(600);
    w.rotate();
    w.advance(600);
    w.open(&b);
    w.open(&a);
    assert_eq!(*outcome(&w), OpenOutcome::FromQueue);
    assert_eq!(w.scan_match(), Trusted);
    assert_eq!(w.turns(), 2);
    w.rotate();
    w.advance(600);
    assert_eq!(bytes(&sidecar_path(&a)), original);

    w.disk.release();
    w.settle("the saves", |w| w.idle() && !w.state().dirty());

    let kept: Vec<String> = listing(&w.scans())
        .into_iter()
        .filter(|name| name.contains(".replaced"))
        .collect();
    assert_eq!(kept, ["a.tif.pedit.replaced"]);
    assert_eq!(bytes(&suffixed(&sidecar_path(&a), ".replaced")), original);
    let now = stored(&a);
    assert_ne!(now.lineage, old.lineage);
    assert!(now.supersedes.contains(&old.lineage));
    assert_eq!(now.current_doc().geometry.quarter_turns, 3);
    assert_eq!(now.scan_full_hash, Some(full_hash(&a)));
    assert_eq!(stored_turns(&c), 1);
}

#[test]
fn missing_baseline_is_never_a_match() {
    let (mut w, a, _) = world_ab();
    // Same fingerprint, same modified time: only the hash is missing.
    let no_baseline = Sidecar {
        scan_full_hash: None,
        ..edits_for(&a, 1)
    };
    store_beside(&a, &no_baseline);
    let before = bytes(&sidecar_path(&a));

    w.open(&a);
    assert_eq!(w.scan_match(), Unconfirmed(NoBaseline));
    assert_eq!(w.turns(), 1);
    w.rotate();
    w.advance(600);
    w.pump_for(50);
    assert!(w.idle());
    assert_eq!(bytes(&sidecar_path(&a)), before);

    w.act(Action::Resolve(Resolution::KeepEdits));
    w.save();
    let saved = stored(&a);
    assert_eq!(saved.scan_full_hash, Some(full_hash(&a)));
    assert_eq!(saved.current_doc().geometry.quarter_turns, 2);
}

#[test]
fn export_is_blocked_unless_trusted() {
    let (mut w, a, b) = world_ab();
    let no_baseline = Sidecar {
        scan_full_hash: None,
        ..edits_for(&b, 1)
    };
    store_beside(&b, &no_baseline);
    assert!(w.session.may_export().is_err());

    w.open(&a);
    assert_eq!(w.session.may_export(), Ok(()));

    w.open(&b);
    assert_eq!(
        w.session.may_export(),
        Err(Banner::Doubt(NoBaseline).text())
    );
    w.act(Action::Resolve(Resolution::KeepEdits));
    assert_eq!(w.session.may_export(), Ok(()));
}

#[test]
fn baseline_is_written_with_the_first_save() {
    let (mut w, a, b) = world_ab();
    w.open(&a);
    w.rotate();
    // At once: the photo is left before its first save has even started.
    w.open(&b);
    w.settle("the save", |w| w.idle());

    let saved = stored(&a);
    assert_eq!(saved.scan_full_hash, Some(full_hash(&a)));
    assert_eq!(saved.scan_modified_ms, facts(&a).1.modified_ms);
    assert_eq!(saved.fingerprint, facts(&a).0);
}

#[test]
fn changed_unsampled_region_is_caught_on_reopen() {
    const EDGE: usize = 1 << 20;
    const BLOCK: usize = 64 * 1024;
    let mut w = World::new();
    // Over 4 MiB, so the fingerprint only samples it.
    let a = w.scan("a.tif", 1600, 1200);
    let b = w.scan("b.tif", 720, 500);
    w.open(&a);
    w.rotate();
    w.open(&b);
    w.settle("the save", |w| w.idle());
    let fingerprint = facts(&a).0;

    // One byte between the first two sampled blocks, and a new time.
    let mut content = bytes(&a);
    let stride = (content.len() - 2 * EDGE - BLOCK) / 31;
    assert!(content.len() >= 4 * EDGE && stride > BLOCK + 16);
    content[EDGE + BLOCK + 8] ^= 0xff;
    fs::write(&a, &content).unwrap();
    modified_later(&a);
    assert_eq!(facts(&a).0, fingerprint, "the fingerprint saw the change");

    w.jobs.hold(JobKind::VerifyScan);
    w.open(&a);
    assert_eq!(w.scan_match(), Checking);
    assert_eq!(w.turns(), 1);
    w.jobs.release(JobKind::VerifyScan);
    w.settle("the check", |w| w.scan_match() != Checking);
    assert_eq!(w.scan_match(), Unconfirmed(HashDiffers));
}

#[test]
fn quick_return_to_a_fresh_photo_is_trusted() {
    let (mut w, a, b) = world_ab();
    w.open(&a);
    w.rotate();
    w.disk.block(DiskStep::Write);
    w.open(&b);

    w.open(&a);

    assert_eq!(*outcome(&w), OpenOutcome::FromQueue);
    assert_eq!(w.scan_match(), Trusted);
    assert_eq!(w.turns(), 1);
    assert!(!w.state().dirty());
    assert!(!has_banner(&w, |b| matches!(b, Banner::Doubt(_))));
    w.disk.release();
    w.settle("the save", |w| w.idle());
    assert_eq!(stored_turns(&a), 1);
}

#[test]
fn source_changed_before_first_save() {
    let (mut w, a, _) = world_ab();
    w.open(&a);
    append(&a);
    w.rotate();
    w.advance(600);
    w.settle("the save to be refused", |w| {
        w.scan_match() != Trusted && w.idle()
    });

    assert_eq!(w.scan_match(), Unconfirmed(SourceChangedSinceOpen));
    assert!(w.state().dirty());
    assert!(!has_sidecar(&a));
    assert!(!fallback_of(&w, &a).exists());
    // And it is not tried again.
    w.advance(600);
    w.pump_for(50);
    assert!(w.idle());
    assert!(!has_sidecar(&a));
}

#[test]
fn source_changed_for_a_snapshot_from_an_earlier_opening() {
    // The scan is open again when the failure arrives.
    let (mut w, a, b) = world_ab();
    w.open(&a);
    w.rotate();
    w.disk.block(DiskStep::Baseline);
    w.open(&b);
    w.settle("the save to start", |w| w.disk.blocked() == 1);
    append(&a);
    w.open(&a);
    assert_eq!(*outcome(&w), OpenOutcome::FromQueue);
    assert!(!w.state().dirty());
    assert_eq!(w.turns(), 1);

    w.disk.release();
    w.settle("the save to be refused", |w| w.state().dirty());

    assert!(w.idle());
    assert_eq!(w.scan_match(), Unconfirmed(SourceChangedSinceOpen));
    assert_eq!(w.turns(), 1);
    assert!(!has_sidecar(&a));
    w.act(Action::Open(b));
    assert_eq!(w.refusal(), Some(Refusal::NeedsDecision));

    // The scan is not open when the failure arrives.
    let (mut w, a, b) = world_ab();
    w.open(&a);
    w.rotate();
    w.disk.block(DiskStep::Baseline);
    w.open(&b);
    w.settle("the save to start", |w| w.disk.blocked() == 1);
    append(&a);
    w.disk.release();
    w.settle("the save to be refused", |w| !failed(w).is_empty());
    assert_eq!(failed(&w), std::slice::from_ref(&a));
    assert!(!w.busy());

    w.open(&a);
    assert_eq!(w.turns(), 1);
    assert!(w.state().dirty());
    assert!(w.idle(), "held beside an open photo of the same scan");
}

#[test]
fn source_changed_while_frozen_stays_held() {
    for lands in [true, false] {
        let (mut w, a, b) = world_ab();
        w.open(&a);
        append(&a);
        w.rotate();
        w.jobs.hold(JobKind::Load);
        // At once: the edits are handed over, and their save is refused.
        w.act(Action::Open(b.clone()));
        w.settle("the save to be refused", |w| !failed(w).is_empty());
        w.pump_for(50);

        // The photo is on its way out: the snapshot is not taken back.
        assert!(frozen(&w));
        assert_eq!(failed(&w), std::slice::from_ref(&a));
        assert_eq!(w.scan_match(), Trusted);

        if lands {
            w.jobs.release(JobKind::Load);
            w.settle("the next photo", |w| w.is_open(&b));
            assert_eq!(failed(&w), std::slice::from_ref(&a));

            w.open(&a);
            assert_eq!(w.turns(), 1);
            assert!(w.state().dirty());
            assert!(w.idle());
        } else {
            w.act(Action::CancelLoad);
            assert!(!frozen(&w));
            assert!(w.idle());
            assert!(w.state().dirty());
            assert_eq!(w.scan_match(), Unconfirmed(SourceChangedSinceOpen));
            assert!(has_banner(&w, |b| {
                *b == Banner::Doubt(SourceChangedSinceOpen)
            }));
            w.jobs.release(JobKind::Load);
        }
        assert!(!has_sidecar(&a));
    }
}

#[test]
fn held_snapshot_is_taken_over_on_reopen() {
    let (mut w, a, b) = world_ab();
    w.open(&a);
    w.rotate();
    w.disk.fail(DiskStep::Write, "The disk is full.");
    w.open(&b);
    w.settle("the save to give up", |w| !failed(w).is_empty());
    assert!(has_banner(&w, |b| *b == Banner::SaveFailed));
    w.disk.heal();

    w.open(&a);

    assert_eq!(*outcome(&w), OpenOutcome::FromQueue);
    assert_eq!(w.scan_match(), Trusted);
    assert_eq!(w.turns(), 1);
    assert!(w.state().dirty());
    assert!(failed(&w).is_empty());

    w.save();
    assert_eq!(stored_turns(&a), 1);
    assert_eq!(ask_to_close(&mut w), Some(CloseStep::CloseNow));
    assert!(w.closed);
}

/// IH-2: a photo opened from a held snapshot, which it then takes back, has
/// nothing of those edits on disk. Discard must not make them look saved.
#[test]
fn discard_after_taking_back_a_held_snapshot_keeps_it_unsaved() {
    let (mut w, a, b) = world_ab();
    w.open(&a);
    w.rotate();
    w.disk.fail(DiskStep::Write, "The disk is full.");
    w.open(&b);
    w.settle("the save to give up", |w| !failed(w).is_empty());
    w.disk.heal();

    w.open(&a);
    assert_eq!(*outcome(&w), OpenOutcome::FromQueue);
    // A change made after opening, then Discard before the autosave.
    w.rotate();
    assert_eq!(w.turns(), 2);
    w.act(Action::DiscardUnsaved);

    // Back to what was opened, which has still not been written.
    assert_eq!(w.turns(), 1);
    assert!(w.state().dirty(), "unwritten edits shown as saved");
    w.save();
    assert!(has_sidecar(&a));
    assert_eq!(stored_turns(&a), 1);
    assert!(!w.state().dirty());

    // Once written, Discard returns to it as saved.
    w.rotate();
    w.act(Action::DiscardUnsaved);
    assert_eq!(w.turns(), 1);
    assert!(!w.state().dirty());
}

// ------------------- Discard and a save on its way (IH-3 to IH-6, decision 24)
//
// Discard returns to what the save queue already holds for the photo, if
// anything, else to what is on disk: what is on screen afterwards is what
// will be on disk, and a second Discard changes nothing.

/// IH-3: Discard while a *Start again* save is on its way.
#[test]
fn discard_while_an_answer_is_being_saved_matches_the_disk() {
    let (mut w, a, _) = world_ab();
    let mut doubtful = needing_check(&a, 2);
    doubtful.scan_full_hash = wrong_hash();
    store_beside(&a, &doubtful);
    w.open(&a);
    w.settle("the check", |w| w.scan_match() != Checking);
    assert_eq!(w.scan_match(), Unconfirmed(HashDiffers));

    w.act(Action::Resolve(Resolution::StartAgain));
    w.disk.block(DiskStep::Write);
    w.advance(600);
    w.settle("the save to reach the disk", |w| w.disk.blocked() == 1);
    w.act(Action::DiscardUnsaved);
    w.disk.release();
    w.settle("the save", |w| !w.session.view().queue.busy);
    w.advance(600);
    w.pump_for(50);

    let on_disk = stored(&a);
    assert!(!w.state().dirty());
    assert_eq!(w.scan_match(), Trusted);
    assert!(!has_banner(&w, |b| matches!(b, Banner::Doubt(_))));
    assert_eq!(w.state().current_sidecar().versions, on_disk.versions);
    assert_eq!(w.turns(), 0);
}

/// IH-4: a late answer for a save must not let a second Discard bring back
/// what the first one seemed to throw away.
#[test]
fn a_second_discard_after_a_late_save_changes_nothing() {
    let (mut w, a, _) = world_ab();
    w.open(&a);
    w.rotate();
    w.disk.block(DiskStep::Write);
    w.advance(600);
    w.settle("the save to reach the disk", |w| w.disk.blocked() == 1);
    w.rotate();
    w.act(Action::DiscardUnsaved);
    let after_first = w.turns();
    w.disk.release();
    // Wait for the session to take the save's acknowledgement too, not just
    // for the queue to go idle (outside review, IH-4 follow-up).
    w.settle("the save", |w| w.idle() && !w.state().dirty());
    w.act(Action::DiscardUnsaved);

    assert_eq!(w.turns(), after_first);
    assert!(!w.state().dirty());
    w.advance(600);
    w.pump_for(50);
    assert_eq!(stored_turns(&a), w.turns());
}

/// IH-5: Reload while the photo's first save is still on its way, then
/// "Discard them".
#[test]
fn discard_after_reloading_over_a_pending_save_matches_the_disk() {
    let (mut w, a, _) = world_ab();
    w.open(&a);
    w.rotate();
    w.disk.block(DiskStep::Baseline);
    w.advance(600);
    w.settle("the save to start", |w| w.disk.blocked() == 1);
    w.act(Action::Reload);
    w.settle("the reload", |w| {
        w.is_open(&a) && *outcome(w) == OpenOutcome::Carried
    });
    w.disk.release();
    w.settle("the save", |w| !w.session.view().queue.busy);

    w.act(Action::DiscardUnsaved);
    assert!(!w.state().dirty());
    assert_eq!(w.turns(), stored_turns(&a));
    assert_eq!(w.state().current_sidecar().lineage, stored(&a).lineage);

    // Saving again continues the same edits: nothing is set aside.
    w.rotate();
    w.save();
    assert_eq!(stored_turns(&a), 2);
    assert!(
        !listing(&w.scans())
            .iter()
            .any(|name| name.contains(".replaced")),
        "{:?}",
        listing(&w.scans())
    );
}

/// IH-5 with IH-2: the save had already failed and been held when the
/// photo was reloaded. "Discard them" must not lose those edits either.
#[test]
fn discard_after_reloading_over_a_held_save_keeps_it_unsaved() {
    let (mut w, a, _) = world_ab();
    w.open(&a);
    w.disk.fail(DiskStep::Write, "The disk is full.");
    w.rotate();
    w.advance(600);
    w.settle("the save to be held", |w| !failed(w).is_empty());
    w.act(Action::Reload);
    w.settle("the reload", |w| {
        w.is_open(&a) && *outcome(w) == OpenOutcome::Carried
    });
    w.act(Action::DiscardUnsaved);

    assert_eq!(w.turns(), 1);
    assert!(
        w.state().dirty(),
        "edits that never reached the disk shown as saved"
    );
    w.disk.heal();
    w.save();
    assert_eq!(stored_turns(&a), 1);
}

/// IH-9: closing while a save is being written waits for it; thinking
/// better of it loses nothing, and the save still lands.
#[test]
fn cancelling_a_close_while_a_save_is_written_loses_nothing() {
    let (mut w, a, _) = world_ab();
    w.open(&a);
    w.rotate();
    w.disk.block(DiskStep::Write);
    w.advance(600);
    w.settle("the save to reach the disk", |w| w.disk.blocked() == 1);

    assert_eq!(ask_to_close(&mut w), Some(CloseStep::Wait));
    w.act(Action::CancelClose);
    w.pump();
    assert_eq!(w.close_step(), None);

    w.disk.release();
    w.settle("the save", |w| w.idle());
    assert!(!w.closed);
    assert_eq!(stored_turns(&a), 1);
    assert!(!w.state().dirty());
}

/// IH-6: thinking better of *Close without saving* gives nothing up.
#[test]
fn cancelling_close_without_saving_keeps_held_saves() {
    let (mut w, a, b) = world_ab();
    w.open(&a);
    w.disk.fail(DiskStep::Write, "The disk is full.");
    w.rotate();
    w.advance(600);
    w.settle("the save to be held", |w| !failed(w).is_empty());
    w.disk.heal();
    w.open(&b);
    assert_eq!(ask_to_close(&mut w), Some(CloseStep::AskUnsaved));

    // Another save is on its way, so closing has to wait.
    w.disk.block_scan(DiskStep::Write, &b);
    w.rotate();
    w.advance(600);
    w.settle("b's save to reach the disk", |w| w.disk.blocked() == 1);
    w.act(Action::CloseAnyway);
    w.pump();
    assert_eq!(w.close_step(), Some(CloseStep::Wait));
    w.act(Action::CancelClose);
    w.pump();

    assert_eq!(failed(&w), std::slice::from_ref(&a));
    assert!(has_banner(&w, |b| *b == Banner::SaveFailed));
    w.disk.release();
    w.settle("b's save", |w| w.idle() || !w.session.view().queue.busy);
    assert!(!w.closed);
    assert_eq!(failed(&w), [a]);
}

#[test]
fn orphan_is_adopted_without_touching_it() {
    for adopt in [true, false] {
        let mut w = World::new();
        let old = w.scan("old.tif", 700, 500);
        let b = w.scan("b.tif", 720, 500);
        store_beside(&old, &edits_for(&old, 2));
        let orphan = sidecar_path(&old);
        let orphan_bytes = bytes(&orphan);
        // The scan is renamed, without its edits.
        let new = w.scans().join("new.tif");
        fs::rename(&old, &new).unwrap();

        w.open(&new);
        assert!(matches!(outcome(&w), OpenOutcome::OrphanFound { path, .. } if *path == orphan));
        assert_eq!(w.scan_match(), Unconfirmed(OrphanOffered));
        assert_eq!(w.turns(), 0);

        if adopt {
            w.rotate();
            w.advance(600);
            w.pump_for(50);
            assert!(!has_sidecar(&new));

            // Use them.
            w.act(Action::Resolve(Resolution::UseOrphan));
            assert_eq!(w.turns(), 2);
            assert_eq!(w.scan_match(), Trusted);
            w.save();
            assert_eq!(stored_turns(&new), 2);

            w.open(&b);
            w.open(&new);
            assert_eq!(*outcome(&w), OpenOutcome::Loaded);
            assert!(!has_banner(&w, |b| matches!(b, Banner::Doubt(_))));
        } else {
            // Ignore.
            w.act(Action::Resolve(Resolution::IgnoreOrphan));
            assert_eq!(w.scan_match(), Trusted);
            assert_eq!(w.turns(), 0);
            assert!(!w.state().dirty());
            w.rotate();
            w.save();
            assert_eq!(stored_turns(&new), 1);
        }
        assert_eq!(bytes(&orphan), orphan_bytes);
    }
}

// ------------------------------------------------------------------ rebuild

#[test]
fn profile_change_before_first_autosave_is_kept() {
    let (mut w, a, _) = world_ab();
    w.open(&a);
    let opening = doc(&w);
    let reads = w.store.loads_of(&sidecar_path(&a));
    let first = generation(&w);

    w.rotate();
    choose(&mut w, InputProfileChoice::AdobeRgb);
    w.settle("the new levels", |w| {
        !rebuilding(w) && generation(w) != first
    });

    // No save has run, and nothing was read again.
    assert!(!has_sidecar(&a));
    assert_eq!(w.store.loads_of(&sidecar_path(&a)), reads);
    assert_eq!(built_for(&w), IccProfile::adobe_rgb().hash());
    assert_eq!(doc(&w).input_profile, InputProfileChoice::AdobeRgb);
    assert_eq!(w.turns(), 1);

    w.act(Action::Undo);
    w.act(Action::Undo);
    assert_eq!(doc(&w), opening);
    assert!(!w.state().can_undo());
}

// A background job that finishes is not an edit: it must not restart the
// autosave's wait. Found by Windows CI, where a slow rebuild finished in
// the same moment the autosave fell due and pushed it back each time.
#[test]
fn a_finished_rebuild_does_not_postpone_the_autosave() {
    let (mut w, a, _) = world_ab();
    w.open(&a);
    w.jobs.hold(JobKind::Rebuild);
    choose(&mut w, InputProfileChoice::AdobeRgb);
    w.settle("the rebuild to start", |w| {
        w.jobs.waiting(JobKind::Rebuild) == 1
    });
    // The rebuild finishes (here, by failing at once) without being
    // taken in, so its result arrives in the same pump as the autosave.
    w.jobs.fail(JobKind::Rebuild, "there is no room");
    w.jobs.release(JobKind::Rebuild);
    // Wait, without pumping, until the failure is reported and waiting to
    // be taken in (IH-8: this was a 300 ms sleep).
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while w.session.worker().results_waiting() == 0 {
        assert!(
            std::time::Instant::now() < deadline,
            "the rebuild never finished"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    w.advance(600);
    assert!(has_banner(&w, |b| matches!(b, Banner::RebuildFailed(_))));
    // The clock does not move again: the save must already be on its way.
    w.settle("the save", |w| w.idle() && !w.state().dirty());
    assert!(has_sidecar(&a));
}

#[test]
fn rotation_during_a_rebuild_does_not_restart_it() {
    let (mut w, a, _) = world_ab();
    w.open(&a);
    w.jobs.hold(JobKind::Rebuild);
    choose(&mut w, InputProfileChoice::AdobeRgb);
    w.settle("the rebuild to start", |w| {
        w.jobs.waiting(JobKind::Rebuild) == 1
    });

    for _ in 0..3 {
        w.rotate();
    }
    w.pump_for(50);
    assert_eq!(w.jobs.count(JobKind::Rebuild), 1);

    w.jobs.release(JobKind::Rebuild);
    w.settle("the new levels", |w| !rebuilding(w));
    assert_eq!(built_for(&w), IccProfile::adobe_rgb().hash());
    assert_eq!(w.jobs.count(JobKind::Rebuild), 1);
    assert_eq!(w.turns(), 3);
}

#[test]
fn failed_rebuild_changes_nothing_else() {
    let (mut w, a, _) = world_ab();
    w.open(&a);
    let levels = built_for(&w);
    w.jobs.hold(JobKind::Rebuild);
    choose(&mut w, InputProfileChoice::AdobeRgb);
    w.settle("the rebuild to start", |w| {
        w.jobs.waiting(JobKind::Rebuild) == 1
    });
    w.rotate();
    let revision = w.state().revision;
    let before = doc(&w);

    w.jobs.fail(JobKind::Rebuild, "there is no room");
    w.jobs.release(JobKind::Rebuild);
    w.settle("the rebuild to fail", |w| {
        has_banner(w, |b| matches!(b, Banner::RebuildFailed(_)))
    });

    assert!(has_banner(
        &w,
        |b| matches!(b, Banner::RebuildFailed(why) if why == "there is no room")
    ));
    assert_eq!(doc(&w), before);
    assert_eq!(before.input_profile, InputProfileChoice::AdobeRgb);
    assert_eq!(w.turns(), 1);
    assert_eq!(w.state().revision, revision);
    assert_eq!(built_for(&w), levels);
    // Both changes can still be undone, one at a time.
    assert!(w.state().can_undo());
    // No retry of its own, even after another edit.
    w.rotate();
    w.pump_for(100);
    assert_eq!(w.jobs.count(JobKind::Rebuild), 1);
    assert!(!rebuilding(&w));

    // Try again.
    w.jobs.heal(JobKind::Rebuild);
    w.act(Action::RetryRebuild);
    w.settle("the new levels", |w| {
        !rebuilding(w) && built_for(w) != levels
    });
    assert_eq!(built_for(&w), IccProfile::adobe_rgb().hash());
    assert!(!has_banner(&w, |b| matches!(b, Banner::RebuildFailed(_))));
    assert_eq!(w.jobs.count(JobKind::Rebuild), 2);
    assert_eq!(w.turns(), 2);
}

#[test]
fn obsolete_rebuild_results_are_ignored() {
    for first_fails in [true, false] {
        let (mut w, a, _) = world_ab();
        w.open(&a);
        let first = generation(&w);
        w.jobs.hold(JobKind::Rebuild);
        if first_fails {
            w.jobs.fail_nth(JobKind::Rebuild, 0, "there is no room");
        }
        // Adobe RGB is asked for, then something else before it returns.
        choose(&mut w, InputProfileChoice::AdobeRgb);
        w.settle("the rebuild to start", |w| {
            w.jobs.waiting(JobKind::Rebuild) == 1
        });
        choose(&mut w, InputProfileChoice::LinearAdobeRgb);

        w.jobs.release(JobKind::Rebuild);
        w.settle("the new levels", |w| {
            !rebuilding(w) && generation(w) != first
        });
        w.pump_for(150);

        // Only the second was ever swapped in, and the first left no mark.
        assert_eq!(generation(&w), first + 1);
        assert_eq!(built_for(&w), IccProfile::linear_adobe_rgb().hash());
        assert!(!has_banner(&w, |b| matches!(b, Banner::RebuildFailed(_))));
        assert_eq!(doc(&w).input_profile, InputProfileChoice::LinearAdobeRgb);
        assert_eq!(w.jobs.count(JobKind::Rebuild), 2);
    }
}

#[test]
fn rebuild_result_after_a_version_switch() {
    for fails in [false, true] {
        let (mut w, a, _) = world_ab();
        w.open(&a);
        let for_srgb = built_for(&w);
        // Version 0 keeps the scan's own profile; version 1 uses Adobe RGB.
        w.act(Action::AddVersion("Two".into()));
        choose(&mut w, InputProfileChoice::AdobeRgb);
        w.settle("the new levels", |w| {
            !rebuilding(w) && built_for(w) != for_srgb
        });
        let version_0 = w.state().current_sidecar().versions[0].doc.clone();

        // On version 1 another profile is chosen, and version 0 is gone
        // back to before its rebuild returns.
        w.jobs.hold(JobKind::Rebuild);
        if fails {
            w.jobs.fail_nth(JobKind::Rebuild, 1, "there is no room");
        }
        choose(&mut w, InputProfileChoice::LinearAdobeRgb);
        w.settle("the rebuild to start", |w| {
            w.jobs.waiting(JobKind::Rebuild) == 1
        });
        w.act(Action::SwitchVersion(0));
        w.jobs.release(JobKind::Rebuild);
        w.settle("the levels for version 0", |w| {
            !rebuilding(w) && built_for(w) == for_srgb
        });
        w.pump_for(150);

        assert_eq!(w.state().current_version(), 0);
        assert_eq!(doc(&w), version_0);
        assert_eq!(doc(&w).input_profile, InputProfileChoice::Auto);
        assert_eq!(
            w.state().current_sidecar().versions[1].doc.input_profile,
            InputProfileChoice::LinearAdobeRgb
        );
        assert_eq!(built_for(&w), for_srgb);
        assert!(!has_banner(&w, |b| matches!(b, Banner::RebuildFailed(_))));
    }
}

#[test]
fn unusable_profile_is_refused_before_the_edit() {
    let mut w = World::new();
    let grey = w.scan_in(&w.scans(), "grey.tif", 700, 500, Chan::Gray);
    let for_colour = w.root.path().join("colour.icc");
    fs::write(&for_colour, IccProfile::srgb().bytes()).unwrap();
    let for_grey = w.root.path().join("grey.icc");
    fs::write(&for_grey, IccProfile::gray_gamma22().bytes()).unwrap();
    w.open(&grey);
    let opening = doc(&w);

    w.act(Action::ChooseProfileFile(for_colour));
    w.settle("the refusal", |w| {
        has_banner(w, |b| matches!(b, Banner::ProfileRefused(_)))
    });
    assert_eq!(w.state().revision, 0);
    assert!(!w.state().can_undo());
    assert_eq!(doc(&w), opening);

    // One of the right kind becomes an ordinary edit.
    w.act(Action::ChooseProfileFile(for_grey));
    w.settle("the profile", |w| w.state().revision == 1);
    assert!(matches!(
        doc(&w).input_profile,
        InputProfileChoice::Custom { .. }
    ));
    assert!(!has_banner(&w, |b| matches!(b, Banner::ProfileRefused(_))));
    w.act(Action::Undo);
    assert_eq!(doc(&w), opening);
}

// ------------------------------------------------------------- real samples

/// The milestone's timings on the owner's own scans: opening, the first
/// save (which also hashes the whole scan and makes the preview), and
/// opening again. Works on copies in a temporary folder; the samples are
/// never touched. Run with `--ignored --nocapture`; without `samples/` it
/// prints a note and passes.
#[test]
#[ignore = "timings on real samples; run by hand"]
fn sample_first_save_and_reopen_timings() {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
    let wanted = [
        "35mm-colour/Edited.tif",
        "120-colour/EDITED.tif",
        "35mm-colour/64_Bit_HDRi_RAW.tif",
    ];
    for name in wanted {
        let sample = samples.join(name);
        if !sample.is_file() {
            println!("{name}: not here, skipped");
            continue;
        }
        let mut w = World::with_budget(3 * 1024 * MIB);
        let other = w.scan("other.tif", 700, 500);
        let scan = w.scans().join("sample.tif");
        fs::copy(&sample, &scan).unwrap();
        let megabytes = fs::metadata(&scan).unwrap().len() / MIB;

        let start = std::time::Instant::now();
        w.open(&scan);
        let opened = start.elapsed();

        w.rotate();
        let start = std::time::Instant::now();
        w.save();
        let saved = start.elapsed();
        assert_eq!(stored_turns(&scan), 1);

        w.open(&other);
        let start = std::time::Instant::now();
        w.open(&scan);
        let reopened = start.elapsed();
        assert_eq!(w.turns(), 1);
        assert_eq!(w.scan_match(), Trusted);

        println!(
            "{name} ({megabytes} MB): open {opened:.2?}, first save {saved:.2?}, reopen {reopened:.2?}"
        );
    }
}

/// IH-10: unrelated edits in the app's own folder are not used. The notice
/// says so and says they will be set aside at the next save; the save beside
/// the scan then does that, keeping them under a new name.
#[test]
fn other_edits_in_the_app_folder_are_set_aside_as_the_notice_says() {
    let (mut w, a, _) = world_ab();
    store_beside(&a, &edits_for(&a, 1));
    let other = fallback_of(&w, &a);
    fs::create_dir_all(other.parent().unwrap()).unwrap();
    pe_sidecar::save(&other, &edits_for(&a, 2), None).unwrap();

    w.open(&a);
    assert_eq!(w.turns(), 1, "the edits beside the scan are used");
    let notice = w
        .banners()
        .into_iter()
        .find(|b| matches!(b, Banner::OtherEditsIgnored))
        .expect("the notice");
    assert!(notice.text().contains("set aside"), "{}", notice.text());

    w.rotate();
    w.save();
    assert_eq!(stored_turns(&a), 2);
    assert!(!other.exists(), "not set aside");
    let mut kept = other.clone().into_os_string();
    kept.push(".replaced");
    assert_eq!(
        stored_at(Path::new(&kept))
            .current_doc()
            .geometry
            .quarter_turns,
        2,
        "not kept"
    );
}

// ------------------------------------------------- drags (Task 11, B4, R-C11)

const DRAG: &str = "levels";

/// A fresh token for the open photo and version.
fn token(w: &mut World) -> DragToken {
    w.session.drag_token().expect("a photo is open")
}

/// One step of a drag: the master Levels gamma.
fn drag_step(w: &mut World, token: DragToken, gamma: f32) {
    w.act(Action::EditDrag {
        token,
        tag: DRAG,
        edit: Box::new(move |doc: &mut EditDoc| doc.tone.levels.master.gamma = gamma),
    });
}

fn gamma(w: &World) -> f32 {
    w.state().doc().tone.levels.master.gamma
}

/// The drag the session has open, as the window sees it.
fn open_drag(w: &World) -> Option<DragToken> {
    w.session.view().photo.and_then(|photo| photo.drag)
}

/// A photo open and one plain edit made (gamma 1.2), so that "back to
/// before" is a state with something behind it.
fn edited_photo() -> (World, PathBuf) {
    let mut w = World::new();
    let a = w.scan("a.tif", 700, 500);
    w.open(&a);
    w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
        doc.tone.levels.master.gamma = 1.2
    })));
    (w, a)
}

#[test]
fn a_drag_is_one_undo_step() {
    let (mut w, _a) = edited_photo();
    let t = token(&mut w);
    w.act(Action::StartDrag(t));
    for i in 1..=30 {
        drag_step(&mut w, t, 1.2 + i as f32 * 0.01);
    }
    w.act(Action::EndDrag(t));
    assert_eq!(gamma(&w), 1.2 + 0.30);

    w.act(Action::Undo);
    assert_eq!(gamma(&w), 1.2, "one Undo is back to before the drag");
    w.act(Action::Undo);
    assert_eq!(
        gamma(&w),
        1.0,
        "and the plain edit before it is its own step"
    );
    assert!(!w.state().can_undo());
    w.act(Action::Redo);
    w.act(Action::Redo);
    assert_eq!(gamma(&w), 1.2 + 0.30, "the drag is one step to redo too");
}

#[test]
fn a_drag_that_ends_where_it_began_leaves_no_step() {
    let (mut w, _a) = edited_photo();
    let t = token(&mut w);
    w.act(Action::StartDrag(t));
    drag_step(&mut w, t, 1.5);
    drag_step(&mut w, t, 1.2);
    w.act(Action::EndDrag(t));
    w.act(Action::Undo);
    assert_eq!(gamma(&w), 1.0, "the first Undo undid the plain edit");
}

#[test]
fn a_drag_step_after_undo_adds_no_step() {
    let (mut w, _a) = edited_photo();
    let t = token(&mut w);
    w.act(Action::StartDrag(t));
    drag_step(&mut w, t, 1.4);
    // The button is still held when Undo is pressed.
    w.act(Action::Undo);
    assert_eq!(gamma(&w), 1.2);
    assert_eq!(open_drag(&w), None, "Undo ended the drag");
    // The held slider reports once more: refused.
    drag_step(&mut w, t, 1.6);
    assert_eq!(gamma(&w), 1.2, "the late step changed nothing");
    assert!(w.refusal().is_none(), "and it is not worth a message");
    // One more Undo still goes back, to before the plain edit.
    w.act(Action::Undo);
    assert_eq!(gamma(&w), 1.0);
}

#[test]
fn a_drag_step_after_a_redo_is_refused_too() {
    let (mut w, _a) = edited_photo();
    w.act(Action::Undo);
    let t = token(&mut w);
    w.act(Action::StartDrag(t));
    drag_step(&mut w, t, 1.4);
    w.act(Action::Undo);
    w.act(Action::Redo);
    assert_eq!(gamma(&w), 1.4);
    drag_step(&mut w, t, 1.8);
    assert_eq!(gamma(&w), 1.4, "a redo ended the drag as an undo does");
}

#[test]
fn a_drag_step_after_a_switch_is_refused() {
    // Another photo.
    let mut w = World::new();
    let a = w.scan("a.tif", 700, 500);
    let b = w.scan("b.tif", 720, 500);
    w.open(&a);
    let t = token(&mut w);
    w.act(Action::StartDrag(t));
    drag_step(&mut w, t, 1.4);
    w.open(&b);
    drag_step(&mut w, t, 1.7);
    w.act(Action::EndDrag(t));
    assert_eq!(gamma(&w), 1.0, "the new photo is untouched");
    assert!(!w.state().can_undo(), "and has no step");
    assert_eq!(open_drag(&w), None);

    // Another version of the same photo.
    w.act(Action::AddVersion("Two".into()));
    assert_eq!(w.state().current_version(), 1);
    let t = token(&mut w);
    w.act(Action::StartDrag(t));
    drag_step(&mut w, t, 1.4);
    w.act(Action::SwitchVersion(0));
    assert_eq!(open_drag(&w), None, "switching version ended the drag");
    drag_step(&mut w, t, 1.7);
    assert_eq!(gamma(&w), 1.0, "version 0 is untouched");
    assert!(!w.state().can_undo());
    w.act(Action::SwitchVersion(1));
    assert_eq!(
        gamma(&w),
        1.4,
        "version 1 keeps what the drag made before the switch"
    );
    drag_step(&mut w, t, 1.9);
    assert_eq!(gamma(&w), 1.4, "and the old token can't drag it again");
}

#[test]
fn a_lost_end_drag_does_not_merge_two_drags() {
    let (mut w, _a) = edited_photo();
    let first = token(&mut w);
    w.act(Action::StartDrag(first));
    drag_step(&mut w, first, 1.3);
    // The first drag's EndDrag never comes. A second drag starts.
    let second = token(&mut w);
    assert_ne!(first, second);
    w.act(Action::StartDrag(second));
    drag_step(&mut w, first, 1.35);
    assert_eq!(
        gamma(&w),
        1.3,
        "the first drag's token is no longer the open one"
    );
    drag_step(&mut w, second, 1.6);
    w.act(Action::EndDrag(second));
    assert_eq!(gamma(&w), 1.6);
    w.act(Action::Undo);
    assert_eq!(gamma(&w), 1.3, "the second drag is a step of its own");
    w.act(Action::Undo);
    assert_eq!(gamma(&w), 1.2, "and the first another");
}

#[test]
fn an_end_drag_of_an_old_token_does_not_end_the_open_drag() {
    let (mut w, _a) = edited_photo();
    let first = token(&mut w);
    w.act(Action::StartDrag(first));
    let second = token(&mut w);
    w.act(Action::StartDrag(second));
    w.act(Action::EndDrag(first));
    assert_eq!(open_drag(&w), Some(second));
    drag_step(&mut w, second, 1.5);
    assert_eq!(gamma(&w), 1.5);
}

#[test]
fn a_token_that_is_not_current_cannot_start_a_drag() {
    let mut w = World::new();
    let a = w.scan("a.tif", 700, 500);
    w.open(&a);
    let stale = DragToken {
        photo: w.state().photo + 1,
        version: 0,
        id: 99,
    };
    w.act(Action::StartDrag(stale));
    assert_eq!(open_drag(&w), None);
    let other_version = DragToken {
        version: 3,
        ..token(&mut w)
    };
    w.act(Action::StartDrag(other_version));
    assert_eq!(open_drag(&w), None);
    drag_step(&mut w, stale, 1.5);
    drag_step(&mut w, other_version, 1.5);
    assert_eq!(gamma(&w), 1.0);
}

/// Every action that must end an open drag does, and cancels its token.
/// Each is on a photo of its own, and fails if its action is taken out of
/// the list in `act_inner`.
#[test]
fn what_ends_a_drag_ends_it() {
    type Make = fn() -> Action;
    let table: [(&str, Make); 12] = [
        ("Undo", || Action::Undo),
        ("Redo", || Action::Redo),
        ("RequestClose", || Action::RequestClose),
        ("CloseAnyway", || Action::CloseAnyway),
        ("Edit", || {
            Action::Edit(Box::new(|doc: &mut EditDoc| {
                doc.tone.levels.red.gamma = 1.1
            }))
        }),
        ("AddVersion", || Action::AddVersion("Two".into())),
        ("DeleteVersion", || Action::DeleteVersion(0)),
        ("SwitchVersion", || Action::SwitchVersion(0)),
        ("Resolve", || Action::Resolve(Resolution::KeepEdits)),
        ("DiscardUnsaved", || Action::DiscardUnsaved),
        ("Reload", || Action::Reload),
        ("Open", || Action::Open(PathBuf::from("other.tif"))),
    ];
    for (name, make) in table {
        let (mut w, _a) = edited_photo();
        let t = token(&mut w);
        w.act(Action::StartDrag(t));
        assert_eq!(open_drag(&w), Some(t), "{name}: started");
        w.act(make());
        assert_eq!(open_drag(&w), None, "{name} ends the drag");
        // And its token is cancelled, whatever the photo is now.
        let before = w.session.view().photo.map(|p| p.state.doc().clone());
        drag_step(&mut w, t, 1.9);
        let after = w.session.view().photo.map(|p| p.state.doc().clone());
        assert_eq!(before, after, "{name}: a late step changed something");
    }
}

#[test]
fn a_profile_file_arriving_ends_the_drag() {
    let (mut w, _a) = edited_photo();
    let profile = w.root.path().join("colour.icc");
    fs::write(&profile, IccProfile::srgb().bytes()).unwrap();
    let t = token(&mut w);
    w.act(Action::StartDrag(t));
    drag_step(&mut w, t, 1.4);
    w.act(Action::ChooseProfileFile(profile));
    assert_eq!(open_drag(&w), Some(t), "choosing it is not yet an edit");
    w.settle("the profile", |w| {
        matches!(doc(w).input_profile, InputProfileChoice::Custom { .. })
    });
    assert_eq!(open_drag(&w), None, "its arrival ended the drag");
    let before = doc(&w);
    drag_step(&mut w, t, 1.9);
    assert_eq!(doc(&w), before);
}

#[test]
fn an_end_drag_closes_the_drag() {
    let (mut w, _a) = edited_photo();
    let t = token(&mut w);
    w.act(Action::StartDrag(t));
    drag_step(&mut w, t, 1.4);
    w.act(Action::EndDrag(t));
    assert_eq!(open_drag(&w), None);
    drag_step(&mut w, t, 1.8);
    assert_eq!(gamma(&w), 1.4, "its token is spent");
    // The next drag is a step of its own.
    let next = token(&mut w);
    w.act(Action::StartDrag(next));
    drag_step(&mut w, next, 1.6);
    w.act(Action::EndDrag(next));
    w.act(Action::Undo);
    assert_eq!(gamma(&w), 1.4);
}

#[test]
fn a_drag_step_is_made_valid_like_any_edit() {
    let (mut w, _a) = edited_photo();
    let t = token(&mut w);
    w.act(Action::StartDrag(t));
    w.act(Action::EditDrag {
        token: t,
        tag: DRAG,
        edit: Box::new(|doc: &mut EditDoc| {
            doc.tone.levels.master.in_black = 0.9;
            doc.tone.levels.master.in_white = 0.9;
            doc.tone.levels.red.gamma = f32::NAN;
        }),
    });
    w.act(Action::EndDrag(t));
    assert_eq!(w.state().doc().tone.validate(), Ok(()));
    assert_eq!(w.state().doc().tone.levels.red.gamma, 1.0);
}

#[test]
fn a_drag_saves_after_it_ends_and_not_while_the_edits_keep_coming() {
    let (mut w, a) = edited_photo();
    w.save();
    let t = token(&mut w);
    w.act(Action::StartDrag(t));
    for i in 1..=10 {
        drag_step(&mut w, t, 1.2 + i as f32 * 0.05);
        w.advance(100);
    }
    assert!(w.idle());
    assert_eq!(
        stored(&a).current_doc().tone.levels.master.gamma,
        1.2,
        "nothing was written while edits came faster than the 500 ms wait"
    );
    w.act(Action::EndDrag(t));
    w.save();
    assert_eq!(stored(&a).current_doc().tone.levels.master.gamma, 1.7);
}

#[test]
fn no_drag_token_while_another_photo_is_being_opened() {
    let (mut w, a, b) = world_ab();
    w.open(&a);
    assert!(w.session.drag_token().is_some());
    w.jobs.hold(JobKind::Load);
    w.act(Action::Open(b.clone()));
    assert!(
        frozen(&w),
        "the open photo is view-only while the next loads"
    );
    assert_eq!(w.session.drag_token(), None);
    w.jobs.release(JobKind::Load);
    w.settle("the second photo", |w| w.is_open(&b));
    assert!(w.session.drag_token().is_some());
}
