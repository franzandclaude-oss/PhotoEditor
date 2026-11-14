// Regressions from the independent implementation review, round 4
// (13 November 2026), and Billy's further cases for each finding.
// The review supplied five tests; all five failed on commit 33dd111.
// Three now expect a refusal or a dropped result where the fix replaces
// an acceptance; each says so above it.
// Run: cargo test -p pe-app --test review_regressions -- --test-threads=1
// The profile-ordering tests need at least three available logical CPUs;
// they return early on smaller hosts.

#![allow(clippy::unwrap_used)]
mod common;
use common::*;
use pe_app::session::Action;
use pe_color::IccProfile;
use pe_engine::InputProfileChoice;
use std::{
    fs,
    panic::{AssertUnwindSafe, catch_unwind},
};

// R4-M1. A profile that would make the edits too large to save is refused
// when chosen, with a message; the photo stays as it was and saveable.
#[test]
fn accepted_custom_profile_should_remain_saveable() {
    use pe_app::session::Banner;
    let mut w = World::new();
    let scan = w.scan("frame.tif", 700, 500);
    w.open(&scan);
    // A readable profile below the documented 16 MiB input limit.
    let path = w.root.path().join("large.icc");
    let mut bytes = IccProfile::srgb().bytes().to_vec();
    bytes.resize(13 * MIB as usize, 0);
    assert!(IccProfile::from_bytes(&bytes).is_ok());
    fs::write(&path, bytes).unwrap();
    w.act(Action::ChooseProfileFile(path));
    w.settle("the profile to be refused", |w| {
        w.banners()
            .iter()
            .any(|banner| matches!(banner, Banner::ProfileRefused(_)))
    });
    assert!(!matches!(
        w.state().doc().input_profile,
        InputProfileChoice::Custom { .. }
    ));
    w.rotate();
    w.advance(600);
    w.settle("save to finish or fail", |w| !w.busy());
    assert!(
        w.session.view().queue.failed.is_empty(),
        "An accepted profile made all saves fail: {:?}",
        w.session.view().queue.failed
    );
    assert_eq!(stored_turns(&scan), 1);
}

/// Writes `sidecar` beside `scan` as it is, without the checks a save
/// makes: a damaged or made-up file.
fn plant_beside(scan: &std::path::Path, sidecar: &pe_sidecar::Sidecar) {
    use std::io::Write as _;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("edit.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&serde_json::to_vec(sidecar).unwrap())
        .unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    fs::write(pe_sidecar::sidecar_path(scan), bytes).unwrap();
}

// R4-B2. A counter no real file could reach is refused when the file is
// read, so the photo opens as "damaged" (the existing path for a bad file)
// rather than panicking on the first autosave.
#[test]
fn an_impossible_stored_save_counter_is_damaged_not_a_panic() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 700, 500);
    let mut sidecar = edits_for(&scan, 0);
    sidecar.save_count = u64::MAX;
    assert!(sidecar.validate().is_err());
    plant_beside(&scan, &sidecar);
    w.open(&scan);
    assert_eq!(
        w.scan_match(),
        pe_app::photo_state::ScanMatch::Unconfirmed(pe_app::photo_state::Doubt::EditsDamaged)
    );
    w.rotate();
    let outcome = catch_unwind(AssertUnwindSafe(|| w.advance(600)));
    assert!(outcome.is_ok(), "A damaged file panicked on autosave");
}

// R4-B2, at the boundary. The highest valid count loads; counting past it
// is refused by the save as an ordinary failure: no panic, no wrapped
// counter, and what is on disk stays as it was.
#[test]
fn counting_past_the_highest_save_counter_fails_the_save_safely() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 700, 500);
    let mut sidecar = edits_for(&scan, 0);
    sidecar.save_count = pe_sidecar::MAX_SAVE_COUNT - 1;
    assert!(sidecar.validate().is_ok());
    store_beside(&scan, &sidecar);
    w.open(&scan);
    w.rotate();
    w.save();
    assert_eq!(stored(&scan).save_count, pe_sidecar::MAX_SAVE_COUNT);
    w.rotate();
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        w.advance(600);
        w.settle("the save to fail", |w| {
            !w.busy() && !w.session.view().queue.failed.is_empty()
        });
    }));
    assert!(outcome.is_ok(), "Counting past the limit panicked");
    let on_disk = stored(&scan);
    assert_eq!(on_disk.save_count, pe_sidecar::MAX_SAVE_COUNT);
    assert_eq!(on_disk.current_doc().geometry.quarter_turns, 1);
}

/// A world whose first profile read waits at the gate until it is opened,
/// or `None` on a host with too few threads for the reads to overlap.
fn world_holding_the_first_profile_read()
-> Option<(World, std::sync::Arc<pe_app::test_support::Gate>)> {
    use pe_app::{
        disk_writer::DiskWriter,
        photo_state::EditsStore,
        save_queue::SaveQueue,
        session::Session,
        test_support::Gate,
        worker::{JobKind, Worker, WorkerHooks},
    };
    use pe_engine::TileCache;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    if std::thread::available_parallelism().unwrap().get() < 3 {
        return None;
    }
    let mut w = World::new();
    let gate = Arc::new(Gate::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let cache = Arc::new(TileCache::new(32 * MIB));
    let hooks = WorkerHooks {
        before_job: Some({
            let gate = gate.clone();
            let calls = calls.clone();
            Arc::new(move |kind, _| {
                if kind == JobKind::ReadProfile && calls.fetch_add(1, Ordering::SeqCst) == 0 {
                    gate.pass();
                }
                Ok(())
            })
        }),
        ..WorkerHooks::default()
    };
    let worker = Worker::with_hooks(
        cache.clone(),
        w.mem.clone(),
        w.store.clone() as Arc<dyn EditsStore>,
        w.dirs(),
        || {},
        hooks,
    );
    w.session = Session::new(
        worker,
        SaveQueue::new(DiskWriter::new(), || {}),
        cache,
        w.mem.clone(),
        w.dirs(),
    );
    Some((w, gate))
}

/// Chooses sRGB from a file, and waits until that read is held.
fn choose_srgb_file_and_hold(w: &mut World, gate: &pe_app::test_support::Gate) {
    let path = w.root.path().join("first.icc");
    fs::write(&path, IccProfile::srgb().bytes()).unwrap();
    w.act(Action::ChooseProfileFile(path));
    w.settle("the read to be held", |_| gate.arrived() == 1);
}

/// Lets the held read finish, and waits until the session has had its
/// result (used or not).
fn let_the_held_read_finish(w: &mut World, gate: &pe_app::test_support::Gate) {
    let before = w.session.profile_results();
    gate.open();
    w.settle("the held read's result", |w| {
        w.session.profile_results() > before
    });
}

fn is_custom(choice: &InputProfileChoice) -> bool {
    matches!(choice, InputProfileChoice::Custom { .. })
}

// R4-M2.
#[test]
fn last_profile_choice_should_win_when_reads_finish_out_of_order() {
    let Some((mut w, gate)) = world_holding_the_first_profile_read() else {
        return;
    };
    let scan = w.scan("frame.tif", 700, 500);
    w.open(&scan);
    choose_srgb_file_and_hold(&mut w, &gate);
    let last = w.root.path().join("last.icc");
    fs::write(&last, IccProfile::adobe_rgb().bytes()).unwrap();
    w.act(Action::ChooseProfileFile(last));
    w.settle("last choice to apply", |w| matches!(&w.state().doc().input_profile, InputProfileChoice::Custom { name, .. } if name.contains("Adobe")));
    let wanted = w.state().doc().input_profile.clone();
    let_the_held_read_finish(&mut w, &gate);
    assert!(
        w.state().doc().input_profile == wanted,
        "An older request overwrote the user's latest choice"
    );
}

#[test]
fn a_built_in_profile_chosen_while_a_file_is_read_wins() {
    let Some((mut w, gate)) = world_holding_the_first_profile_read() else {
        return;
    };
    let scan = w.scan("frame.tif", 700, 500);
    w.open(&scan);
    choose_srgb_file_and_hold(&mut w, &gate);
    w.act(Action::Edit(Box::new(|doc: &mut pe_engine::EditDoc| {
        doc.input_profile = InputProfileChoice::AdobeRgb;
    })));
    let_the_held_read_finish(&mut w, &gate);
    assert_eq!(w.state().doc().input_profile, InputProfileChoice::AdobeRgb);
}

#[test]
fn a_profile_read_is_dropped_after_a_version_switch() {
    let Some((mut w, gate)) = world_holding_the_first_profile_read() else {
        return;
    };
    let scan = w.scan("frame.tif", 700, 500);
    w.open(&scan);
    w.act(Action::AddVersion("Second".into()));
    w.act(Action::SwitchVersion(0));
    choose_srgb_file_and_hold(&mut w, &gate);
    w.act(Action::SwitchVersion(1));
    let_the_held_read_finish(&mut w, &gate);
    assert!(!is_custom(&w.state().doc().input_profile));
    w.act(Action::SwitchVersion(0));
    assert!(!is_custom(&w.state().doc().input_profile));
}

#[test]
fn a_profile_read_is_dropped_after_undo() {
    let Some((mut w, gate)) = world_holding_the_first_profile_read() else {
        return;
    };
    let scan = w.scan("frame.tif", 700, 500);
    w.open(&scan);
    w.rotate();
    choose_srgb_file_and_hold(&mut w, &gate);
    w.act(Action::Undo);
    let_the_held_read_finish(&mut w, &gate);
    assert!(!is_custom(&w.state().doc().input_profile));
    assert_eq!(w.turns(), 0);
}

#[test]
fn an_unrelated_edit_neither_drops_a_profile_read_nor_is_lost_to_it() {
    let Some((mut w, gate)) = world_holding_the_first_profile_read() else {
        return;
    };
    let scan = w.scan("frame.tif", 700, 500);
    w.open(&scan);
    choose_srgb_file_and_hold(&mut w, &gate);
    w.rotate();
    gate.open();
    w.settle("the profile to apply", |w| {
        is_custom(&w.state().doc().input_profile)
    });
    assert_eq!(w.turns(), 1);
}

#[test]
fn reloaded_carried_edits_should_win_over_an_older_save_beside_the_scan() {
    use pe_app::{
        disk_writer::DiskStep,
        photo_state::{OpenOutcome, Resolution},
    };
    let mut w = World::new();
    let scan = w.scan("frame.tif", 700, 500);
    w.open(&scan);
    for _ in 0..9 {
        w.rotate();
    }
    w.disk.block_scan(DiskStep::Write, &scan);
    w.advance(600);
    w.settle("old save to block", |w| w.disk.blocked() == 1);
    w.act(Action::Reload);
    w.settle("carried reload", |w| {
        w.is_open(&scan) && *w.session.view().photo.unwrap().outcome == OpenOutcome::Carried
    });
    w.disk.release();
    w.settle("old save to finish", |w| w.idle());
    let older_count = stored(&scan).save_count;
    w.act(Action::Resolve(Resolution::KeepEdits));
    w.rotate();
    let intended_turns = w.turns();
    w.disk.deny(&w.scans());
    w.save();
    let fallback = pe_sidecar::fallback_path(&w.dirs().data, &scan, w.state().fingerprint());
    let newest = stored_at(&fallback);
    eprintln!(
        "beside count={older_count}; newer fallback count={}; intended rotation={intended_turns}",
        newest.save_count
    );
    assert_eq!(newest.current_doc().geometry.quarter_turns, intended_turns);
    w.restart();
    w.open(&scan);
    assert_eq!(
        w.turns(),
        intended_turns,
        "Reopen selected the older beside-scan save over a successfully saved newer fallback"
    );
}

// R4-M1. Copies of a version holding a large profile used to be refused
// once one more would make the edits too large to save. Since format 2
// stores each profile once per file, they all fit, and saving goes on
// working. (Rewritten by Billy for format 2: this test asked for a refusal
// that can no longer happen. A refusal with distinct profiles is tested by
// the two "probe" tests below.)
#[test]
fn adding_allowed_versions_should_not_make_the_profile_unsaveable() {
    use pe_app::session::Refusal;
    let mut w = World::new();
    let scan = w.scan("frame.tif", 700, 500);
    w.open(&scan);
    let path = medium_profile(&w, 0);
    w.act(Action::ChooseProfileFile(path));
    w.settle("profile choice", |w| {
        is_custom(&w.state().doc().input_profile)
    });
    w.save();
    for i in 2..=13 {
        w.act(Action::AddVersion(format!("Version {i}")));
        assert_ne!(w.refusal(), Some(Refusal::TooLarge), "version {i}");
    }
    assert_eq!(w.state().version_names().len(), 13);
    w.save();
    assert!(
        w.session.view().queue.failed.is_empty(),
        "Adding allowed versions made all saves fail: {:?}",
        w.session.view().queue.failed
    );
    let stored = stored(&scan);
    assert_eq!(stored.versions.len(), 13);
    assert!(
        stored
            .versions
            .iter()
            .all(|v| is_custom(&v.doc.input_profile))
    );
    // One copy of the 1 MiB profile, not thirteen.
    let size = fs::metadata(pe_sidecar::sidecar_path(&scan)).unwrap().len();
    assert!(size < 2 * MIB, "{size} bytes");
}

/// A readable profile of 1 MiB, different for each `n`: the sRGB profile
/// with its padding ending in `n` (below 256).
fn medium_profile(w: &World, n: usize) -> std::path::PathBuf {
    let path = w.root.path().join(format!("medium-{n}.icc"));
    let mut bytes = IccProfile::srgb().bytes().to_vec();
    bytes.resize(MIB as usize, 0);
    let last = bytes.len() - 1;
    bytes[last] = n as u8;
    assert!(IccProfile::from_bytes(&bytes).is_ok());
    fs::write(&path, bytes).unwrap();
    path
}

// R4-B1, more cases: edits that already had a sidecar, two reloads in a
// row, and a version added after the reload. Restart must bring back the
// newest document *and* its version names.
#[test]
fn twice_reloaded_edits_with_an_existing_sidecar_win_after_restart() {
    use pe_app::{
        disk_writer::DiskStep,
        photo_state::{OpenOutcome, Resolution},
    };
    let mut w = World::new();
    let scan = w.scan("frame.tif", 700, 500);
    store_beside(&scan, &edits_for(&scan, 0));
    w.open(&scan);
    for _ in 0..6 {
        w.rotate();
    }
    w.save();
    for _ in 0..5 {
        w.rotate();
    }
    w.disk.block_scan(DiskStep::Write, &scan);
    w.advance(600);
    w.settle("old save to block", |w| w.disk.blocked() == 1);
    for _ in 0..2 {
        w.act(Action::Reload);
        w.settle("carried reload", |w| {
            w.is_open(&scan) && *w.session.view().photo.unwrap().outcome == OpenOutcome::Carried
        });
    }
    w.disk.release();
    w.settle("old save to finish", |w| w.idle());
    w.act(Action::Resolve(Resolution::KeepEdits));
    w.rotate();
    w.act(Action::AddVersion("Kept".into()));
    let intended_turns = w.turns();
    w.disk.deny(&w.scans());
    w.save();
    w.restart();
    w.open(&scan);
    assert_eq!(w.turns(), intended_turns);
    assert_eq!(w.state().version_names(), vec!["Version 1", "Kept"]);
}

// R4-B1, the other direction: the older save lands in the app's own
// folder and the newer one beside the scan. A guard: this direction was
// already safe, because a save beside the scan clears the app's own copy.
#[test]
fn reloaded_edits_saved_beside_the_scan_win_over_an_older_fallback_save() {
    use pe_app::{
        disk_writer::DiskStep,
        photo_state::{OpenOutcome, Resolution},
    };
    let mut w = World::new();
    let scan = w.scan("frame.tif", 700, 500);
    w.disk.deny(&w.scans());
    w.open(&scan);
    for _ in 0..9 {
        w.rotate();
    }
    w.disk.block(DiskStep::Write);
    w.advance(600);
    w.settle("old save to block", |w| w.disk.blocked() == 1);
    w.act(Action::Reload);
    w.settle("carried reload", |w| {
        w.is_open(&scan) && *w.session.view().photo.unwrap().outcome == OpenOutcome::Carried
    });
    w.disk.release();
    w.settle("old save to finish", |w| w.idle());
    w.disk.heal();
    w.act(Action::Resolve(Resolution::KeepEdits));
    w.rotate();
    let intended_turns = w.turns();
    w.disk.allow(&w.scans());
    w.save();
    w.restart();
    w.open(&scan);
    assert_eq!(w.turns(), intended_turns);
}

// Follow-up probes from the verification of the round 4 response.
#[test]
fn response_probe_deleted_version_does_not_receive_an_old_profile() {
    let Some((mut w, gate)) = world_holding_the_first_profile_read() else {
        return;
    };
    let scan = w.scan("frame.tif", 700, 500);
    w.open(&scan);
    w.act(Action::AddVersion("Replacement".into()));
    w.act(Action::SwitchVersion(0));
    choose_srgb_file_and_hold(&mut w, &gate);
    w.act(Action::DeleteVersion(0));
    assert_eq!(w.state().version_names(), ["Replacement"]);
    assert_eq!(w.state().current_version(), 0);
    let_the_held_read_finish(&mut w, &gate);
    assert!(
        !is_custom(&w.state().doc().input_profile),
        "The old request's version was deleted, but its result changed Replacement"
    );
}

#[test]
fn response_probe_undo_does_not_create_an_unsaveable_state() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 700, 500);
    w.open(&scan);
    let path = w.root.path().join("medium.icc");
    let mut bytes = IccProfile::srgb().bytes().to_vec();
    bytes.resize(MIB as usize, 0);
    fs::write(&path, bytes).unwrap();
    w.act(Action::ChooseProfileFile(path.clone()));
    w.settle("initial custom profile", |w| {
        is_custom(&w.state().doc().input_profile)
    });
    w.act(Action::Edit(Box::new(|doc| {
        doc.input_profile = InputProfileChoice::Auto
    })));
    // Version 0 remembers its large profile in undo; other versions start small.
    for i in 1..=11 {
        w.act(Action::AddVersion(format!("Version {i}")));
    }
    assert_eq!(w.state().version_names().len(), 12);
    for i in 1..=11 {
        w.act(Action::SwitchVersion(i));
        w.act(Action::ChooseProfileFile(medium_profile(&w, i)));
        w.settle("custom profile in other version", |w| {
            is_custom(&w.state().doc().input_profile)
        });
        w.save();
    }
    w.act(Action::SwitchVersion(0));
    w.act(Action::Undo);
    // Adapted (Billy): the undo is refused and nothing changes.
    assert_eq!(w.refusal(), Some(pe_app::session::Refusal::TooLarge));
    assert!(!is_custom(&w.state().doc().input_profile));
    w.rotate();
    w.advance(600);
    w.settle("save to finish or fail", |w| !w.busy());
    assert!(
        w.session.view().queue.failed.is_empty(),
        "Undo restored the 12th profile and made all saves fail: {:?}",
        w.session.view().queue.failed
    );
}

// Checks from the verification of commit 1f94e57.
#[test]
fn final_probe_built_in_choices_invalidate_an_earlier_file_read() {
    let Some((mut w, gate)) = world_holding_the_first_profile_read() else {
        return;
    };
    let scan = w.scan("frame.tif", 700, 500);
    w.open(&scan);
    choose_srgb_file_and_hold(&mut w, &gate);
    w.act(Action::Edit(Box::new(|doc| {
        doc.input_profile = InputProfileChoice::AdobeRgb
    })));
    w.act(Action::Edit(Box::new(|doc| {
        doc.input_profile = InputProfileChoice::Auto
    })));
    assert_eq!(w.state().doc().input_profile, InputProfileChoice::Auto);
    let_the_held_read_finish(&mut w, &gate);
    assert!(
        w.state().doc().input_profile == InputProfileChoice::Auto,
        "The old file read overwrote the user's newer choice of Auto after Adobe RGB"
    );
}

#[test]
fn final_probe_redo_refuses_an_oversized_state_and_saving_continues() {
    use pe_app::session::Refusal;
    let mut w = World::new();
    let scan = w.scan("frame.tif", 700, 500);
    w.open(&scan);
    let path = w.root.path().join("medium.icc");
    let mut bytes = IccProfile::srgb().bytes().to_vec();
    bytes.resize(MIB as usize, 0);
    fs::write(&path, bytes).unwrap();
    w.act(Action::ChooseProfileFile(path.clone()));
    w.settle("initial profile", |w| {
        is_custom(&w.state().doc().input_profile)
    });
    w.act(Action::Undo);
    assert_eq!(w.state().doc().input_profile, InputProfileChoice::Auto);
    for i in 1..=11 {
        w.act(Action::AddVersion(format!("Version {i}")));
    }
    for i in 1..=11 {
        w.act(Action::SwitchVersion(i));
        w.act(Action::ChooseProfileFile(medium_profile(&w, i)));
        w.settle("other version profile", |w| {
            is_custom(&w.state().doc().input_profile)
        });
        w.save();
    }
    w.act(Action::SwitchVersion(0));
    let revision = w.state().revision;
    assert!(w.state().can_redo());
    w.act(Action::Redo);
    assert_eq!(w.refusal(), Some(Refusal::TooLarge));
    assert_eq!(w.state().doc().input_profile, InputProfileChoice::Auto);
    assert_eq!(w.state().revision, revision);
    assert!(w.state().can_redo());
    w.rotate();
    w.save();
    assert!(w.session.view().queue.failed.is_empty());
    assert_eq!(stored_turns(&scan), 1);
}

// R4-M1, memory. Every undo step and version holding the same custom
// profile shares one copy of it. Before, each edit copied the whole
// profile into its undo step: 200 edits with a 1 MiB profile (1.4 MB as
// text) kept about 280 MB of copies.
#[test]
fn a_custom_profile_is_kept_once_however_many_edits_and_versions() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 700, 500);
    w.open(&scan);
    let path = w.root.path().join("medium.icc");
    let mut bytes = IccProfile::srgb().bytes().to_vec();
    bytes.resize(MIB as usize, 0);
    fs::write(&path, bytes).unwrap();
    w.act(Action::ChooseProfileFile(path));
    w.settle("the profile", |w| is_custom(&w.state().doc().input_profile));
    for _ in 0..200 {
        w.rotate();
    }
    for i in 2..=5 {
        w.act(Action::AddVersion(format!("Version {i}")));
        for _ in 0..20 {
            w.rotate();
        }
    }
    let mut copies: Vec<*const u8> = Vec::new();
    let mut steps = 0;
    for history in &w.state().histories {
        for doc in history.steps() {
            steps += 1;
            if let InputProfileChoice::Custom { icc_base64, .. } = &doc.input_profile
                && !copies.contains(&icc_base64.as_ptr())
            {
                copies.push(icc_base64.as_ptr());
            }
        }
    }
    eprintln!(
        "{steps} undo steps hold {} copy of the profile",
        copies.len()
    );
    assert!(steps > 280);
    assert_eq!(copies.len(), 1);
    w.save();
}
