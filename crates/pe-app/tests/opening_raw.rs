//! Opening a raw negative (stage 3, Task 8): Auto works out the conversion
//! when it opens, edits wait while it works, the roll setting starts
//! special film, and the badges say how the base was found.
//!
//! On the test `World` of `persistence.rs`, with Task 7's generated
//! negatives. A held job is how a test holds an Auto answer: the worker's
//! `before_job` hook sees Auto's request, so `JobControl::hold_nth` holds
//! one request and `fail_nth` makes one answer `Err`.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use pe_app::debug::parse_args;
use pe_app::export::folder_memory::{
    FolderMemory, RollSetting, load_folder_memory, save_folder_memory,
};
use pe_app::notices::{AUTO_FAILED_TEXT, BASE_ESTIMATED_TEXT, RAW_NOT_MARKED_TEXT};
use pe_app::panels::levels::{Eyedropper, ToolKind};
use pe_app::session::{Action, Refusal};
use pe_app::settings_presets::{Group, GroupValues};
use pe_app::tools::SamplePurpose;
use pe_app::worker::JobKind;
use pe_engine::{
    AutoMode, BaseFrom, Conversion, EditDoc, FilmKind, FilmSetup, Notice, ScanType, Trim,
};
use pe_sidecar::{Loaded, Sidecar, is_hidden, sidecar_path};
use pe_testkit::{NegSpec, negative_to_file};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

// ----------------------------------------------------------------- helpers

const BASE: [f32; 3] = [0.3, 0.15, 0.056];

/// A generated raw negative; with a film border Auto reads `Border`,
/// without one it can only estimate. Each scan of a test has its own size.
fn negative(w: &World, name: &str, width: u32, height: u32, border: bool) -> PathBuf {
    negative_with(w, name, width, height, border, 3)
}

fn negative_with(
    w: &World,
    name: &str,
    width: u32,
    height: u32,
    border: bool,
    channels: u8,
) -> PathBuf {
    let spec = NegSpec {
        border: if border { [28; 4] } else { [0; 4] },
        channels,
        ..NegSpec::new(width, height, BASE)
    };
    let path = w.scans().join(name);
    negative_to_file(&spec, &path).unwrap();
    path
}

fn doc(w: &World) -> Arc<EditDoc> {
    Arc::clone(w.state().doc())
}

fn conversion(w: &World) -> Option<Conversion> {
    w.state().doc().conversion.clone()
}

fn working(w: &World) -> Option<AutoMode> {
    w.session.view().photo.and_then(|photo| photo.working)
}

fn badges(w: &World) -> Vec<String> {
    w.session.view().photo.map(|p| p.badges).unwrap_or_default()
}

fn asked(w: &World) -> usize {
    w.jobs.count(JobKind::Auto)
}

/// Waits until Auto has answered and the photo is no longer waiting.
fn converted(w: &mut World) {
    w.settle("Auto's answer", |w| {
        conversion(w).is_some() && working(w).is_none()
    });
}

fn open_converted(w: &mut World, path: &Path) {
    w.open(path);
    converted(w);
}

/// An action that must be turned away: the document and its history are
/// as they were.
fn refused(w: &mut World, what: &str, action: Action) {
    let (before, revision) = (doc(w), w.state().revision);
    let (undo, redo) = (w.state().can_undo(), w.state().can_redo());
    let versions = w.state().version_names().len();
    w.act(action);
    assert!(
        Arc::ptr_eq(&before, w.state().doc()),
        "{what}: the document changed"
    );
    assert_eq!(w.state().revision, revision, "{what}: a change was made");
    assert_eq!((w.state().can_undo(), w.state().can_redo()), (undo, redo));
    assert_eq!(w.state().version_names().len(), versions, "{what}");
    assert_eq!(w.refusal(), Some(Refusal::Working), "{what}");
}

/// The stage 2 fixture (two versions, tone set, a raw negative) made the
/// edits of `scan`: its own fingerprint, stamp and hash; versions and tone
/// kept. `second` gives the second version a conversion, so that only the
/// first is waiting for Auto.
fn store_fixture(scan: &Path, second_converted: bool) -> Sidecar {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("fixture.pedit");
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../pe-sidecar/tests/data/format3_stage2.pedit");
    fs::copy(fixture, &copy).unwrap();
    let Loaded::Ok(mut sidecar) = pe_sidecar::load(&copy).unwrap() else {
        panic!("the fixture did not open");
    };
    let (fingerprint, stamp) = facts(scan);
    sidecar.fingerprint = fingerprint;
    sidecar.scan_modified_ms = stamp.modified_ms;
    sidecar.scan_full_hash = Some(full_hash(scan));
    if second_converted {
        sidecar.versions[1].doc.conversion = Some(Conversion::default());
    }
    store_beside(scan, &sidecar);
    sidecar
}

fn other_scan(w: &World) -> PathBuf {
    w.scan("other.tif", 321, 200)
}

// ----------------------------------------------------------- the first open

#[test]
fn a_raw_negative_opens_converted() {
    let mut w = World::new();
    let scan = negative(&w, "a.tif", 256, 192, true);
    open_converted(&mut w, &scan);
    let state = w.state();
    assert!(state.doc().conversion.is_some());
    assert_eq!(state.doc().geometry.trim, None, "Auto never trims");
    assert!(!state.can_undo(), "Auto's answer is the starting point");
    assert_eq!(conversion(&w).unwrap().base_from, BaseFrom::Border);
    conversion(&w).unwrap().validate().unwrap();

    w.save();
    assert_eq!(
        stored(&scan).current_doc().conversion,
        conversion(&w),
        "the conversion is saved"
    );
    assert!(
        is_hidden(&sidecar_path(&scan)).unwrap(),
        "hidden, as all are"
    );
}

#[test]
fn a_read_only_raw_negative_is_converted_but_not_saved() {
    let mut w = World::new();
    let scan = negative(&w, "ro.tif", 256, 190, true);
    // Damaged edits with no backup: nothing may be saved over them.
    let garbage = b"not an edits file".to_vec();
    fs::write(sidecar_path(&scan), &garbage).unwrap();
    open_converted(&mut w, &scan);
    assert!(!w.state().may_persist());
    w.advance(600);
    w.pump_for(300);
    assert_eq!(fs::read(sidecar_path(&scan)).unwrap(), garbage);
    assert!(conversion(&w).is_some(), "applied for viewing");
}

#[test]
fn a_raw_negative_with_no_conversion_set_gets_auto_once() {
    let mut w = World::new();
    let scan = negative(&w, "old.tif", 256, 200, true);
    let stored_tone = store_fixture(&scan, true).versions[0].doc.tone.clone();
    open_converted(&mut w, &scan);
    assert_eq!(asked(&w), 1);
    assert_eq!(w.state().doc().tone, stored_tone, "the curve is kept (C16)");
    assert!(!w.state().can_undo());
    w.save();
    assert_eq!(stored(&scan).current_doc().tone, stored_tone);

    // Reopened: not again.
    let other = other_scan(&w);
    w.open(&other);
    w.open(&scan);
    w.pump_for(200);
    assert_eq!(asked(&w), 1);
    assert!(conversion(&w).is_some());
}

#[test]
fn each_version_gets_auto_when_first_shown() {
    let mut w = World::new();
    let scan = negative(&w, "two.tif", 256, 204, true);
    store_fixture(&scan, false);
    open_converted(&mut w, &scan);
    assert_eq!(asked(&w), 1);
    w.act(Action::SwitchVersion(1));
    converted(&mut w);
    assert_eq!(asked(&w), 2, "the second version asks when first shown");
    assert_eq!(w.state().current_version(), 1);
    for version in [0, 1, 0, 1] {
        w.act(Action::SwitchVersion(version));
        w.pump_for(100);
    }
    assert_eq!(asked(&w), 2, "and not again");
}

#[test]
fn auto_runs_once_only() {
    let mut w = World::new();
    let scan = negative(&w, "once.tif", 256, 208, true);
    open_converted(&mut w, &scan);
    assert_eq!(asked(&w), 1);
    let first = conversion(&w);
    assert!(first.is_some());
    let other = other_scan(&w);
    w.open(&other);
    w.open(&scan);
    w.pump_for(150);
    w.act(Action::AddVersion("copy".into()));
    w.pump_for(150);
    w.act(Action::Undo);
    w.act(Action::Redo);
    w.pump_for(150);
    assert_eq!(asked(&w), 1, "no second Auto");
    // The conversion Auto set is still the one, in the copy as well.
    assert_eq!(conversion(&w), first, "the copy keeps Auto's numbers");
    w.act(Action::SwitchVersion(0));
    assert_eq!(conversion(&w), first, "and so does the first version");
    assert_eq!(asked(&w), 1);
}

// -------------------------------------------------------------- edits wait

#[test]
fn edits_wait_while_auto_works() {
    let mut w = World::new();
    let scan = negative(&w, "wait.tif", 256, 212, true);
    // Something a copy could come from: an edited photo opened before.
    let before = other_scan(&w);
    w.open(&before);
    w.act(tone_edit());
    w.jobs.hold(JobKind::Auto);
    w.open(&scan);
    w.settle("Auto to be asked", |w| w.jobs.waiting(JobKind::Auto) >= 1);
    assert_eq!(working(&w), Some(AutoMode::Start));
    assert_eq!(conversion(&w), None);

    refused(
        &mut w,
        "a panel edit",
        Action::Edit(Box::new(|doc: &mut EditDoc| {
            doc.tone.levels.master.gamma = 1.4;
        })),
    );
    refused(
        &mut w,
        "a shortcut (rotate)",
        Action::Edit(Box::new(|doc: &mut EditDoc| {
            doc.geometry = doc.geometry.rotate_cw();
        })),
    );
    refused(
        &mut w,
        "the trim tool",
        Action::Edit(Box::new(|doc: &mut EditDoc| {
            doc.geometry.trim = Some(Trim {
                x0: 10,
                y0: 10,
                x1: 100,
                y1: 100,
            });
        })),
    );
    let tone = doc(&w).tone.clone();
    refused(
        &mut w,
        "a preset",
        Action::ApplySettings(GroupValues::from_tone(&tone, &[Group::Levels], false)),
    );
    // The previous photo's curves are there to copy: only the gate stops it.
    refused(
        &mut w,
        "Copy from previous",
        Action::CopyFromPrevious(vec![Group::Levels]),
    );
    refused(&mut w, "Undo", Action::Undo);
    refused(&mut w, "Redo", Action::Redo);
    refused(&mut w, "a new version", Action::AddVersion("x".into()));
    refused(&mut w, "Auto again", Action::AutoAgain);
    refused(&mut w, "Detect", Action::DetectBase);
    // An eyedropper does not begin.
    w.act(Action::BeginToolUse(SamplePurpose::Eyedropper(
        ToolKind::Levels,
        Eyedropper::Black,
    )));
    assert!(w.session.view().photo.unwrap().tool_uses.is_empty());
    assert_eq!(w.refusal(), Some(Refusal::Working));
    assert_eq!(working(&w), Some(AutoMode::Start), "still waiting");

    // Switching photo and closing still work.
    let other = other_scan(&w);
    w.open(&other);
    assert!(w.is_open(&other));
    w.act(Action::RequestClose);
    w.settle("the window to close", |w| w.closed);
    w.jobs.release(JobKind::Auto);
}

#[test]
fn a_late_auto_after_switching_away_and_back_is_dropped() {
    // The same photo, opening, version and document: only the request
    // tells A from B. Request A is the first Auto asked, B the second.
    for order in ["A then B", "A errs then B", "B then A"] {
        let mut w = World::new();
        let scan = negative(&w, "late.tif", 256, 216, true);
        store_fixture(&scan, true);
        w.jobs.hold_nth(JobKind::Auto, 0);
        w.jobs.hold_nth(JobKind::Auto, 1);
        if order == "A errs then B" {
            w.jobs
                .fail_nth(JobKind::Auto, 0, "A could not be worked out");
        }
        w.open(&scan);
        w.settle("request A", |w| w.jobs.reached_nth(JobKind::Auto, 0));
        assert_eq!(working(&w), Some(AutoMode::Start), "{order}");
        w.act(Action::SwitchVersion(1));
        assert_eq!(working(&w), None, "{order}: away, the wait is over");
        w.act(Action::SwitchVersion(0));
        w.settle("request B", |w| w.jobs.reached_nth(JobKind::Auto, 1));
        assert_eq!(working(&w), Some(AutoMode::Start), "{order}");
        let waiting = doc(&w);

        let release_a = |w: &mut World| {
            w.jobs.release_nth(JobKind::Auto, 0);
            w.settle("A's answer", |w| w.session.auto_results() >= 1);
        };
        let release_b = |w: &mut World| {
            w.jobs.release_nth(JobKind::Auto, 1);
            w.settle("B's answer", |w| w.session.auto_results() >= 1);
        };
        if order == "B then A" {
            release_b(&mut w);
            converted(&mut w);
            let kept = doc(&w);
            assert_eq!(w.session.auto_results(), 1);
            w.jobs.release_nth(JobKind::Auto, 0);
            w.settle("A's late answer", |w| w.session.auto_results() == 2);
            w.pump_for(100);
            assert!(Arc::ptr_eq(&kept, w.state().doc()), "{order}: A changed it");
            assert_eq!(working(&w), None, "{order}");
        } else {
            release_a(&mut w);
            w.pump_for(100);
            assert_eq!(w.session.auto_results(), 1, "{order}");
            assert_eq!(working(&w), Some(AutoMode::Start), "{order}: B still waits");
            assert_eq!(conversion(&w), None, "{order}: A changed nothing");
            assert!(Arc::ptr_eq(&waiting, w.state().doc()), "{order}");
            refused(
                &mut w,
                "an edit while B waits",
                Action::Edit(Box::new(|doc: &mut EditDoc| {
                    doc.tone.levels.master.gamma = 1.3
                })),
            );
            assert!(w.session.view().photo.unwrap().badges.is_empty(), "{order}");
            w.jobs.release_nth(JobKind::Auto, 1);
            converted(&mut w);
            assert_eq!(w.session.auto_results(), 2, "{order}");
        }
        assert!(!w.state().can_undo(), "{order}: one starting conversion");
        assert!(w.state().doc().conversion.is_some(), "{order}");
        assert_eq!(
            asked(&w),
            2,
            "{order}: exactly two requests, A and B, no third"
        );
    }
}

#[test]
fn auto_failing_ends_the_wait() {
    let mut w = World::new();
    let scan = negative(&w, "fail.tif", 256, 220, true);
    w.jobs.fail_nth(JobKind::Auto, 0, "nothing to measure");
    open_converted(&mut w, &scan);
    assert_eq!(conversion(&w), Some(Conversion::default()));
    assert!(
        badges(&w).contains(&AUTO_FAILED_TEXT.to_string()),
        "{:?}",
        badges(&w)
    );
    assert!(!w.state().can_undo());
    w.save();

    let other = other_scan(&w);
    w.open(&other);
    w.open(&scan);
    w.pump_for(150);
    assert_eq!(asked(&w), 1, "reopened: no Auto");
    assert_eq!(conversion(&w), Some(Conversion::default()));
    assert!(badges(&w).contains(&AUTO_FAILED_TEXT.to_string()));
}

#[test]
fn discard_and_start_again_work_auto_out_again() {
    // Discard, before the first save.
    let mut w = World::new();
    let scan = negative(&w, "disc.tif", 256, 224, true);
    open_converted(&mut w, &scan);
    assert_eq!(asked(&w), 1);
    w.act(Action::DiscardUnsaved);
    converted(&mut w);
    assert_eq!(asked(&w), 2, "Discard: Auto again");
    assert!(!w.state().can_undo());
    assert!(conversion(&w).is_some());

    // Start again, answering a doubt about the edits.
    let mut w = World::new();
    let scan = negative(&w, "again.tif", 256, 228, true);
    let mut edits = edits_for(&scan, 0);
    edits.versions[0].doc.film.scan_type = ScanType::RawNegative;
    edits.fingerprint.sample_hash = "not this scan".into();
    store_beside(&scan, &edits);
    open_converted(&mut w, &scan);
    assert_eq!(asked(&w), 1);
    w.act(Action::Resolve(pe_app::photo_state::Resolution::StartAgain));
    converted(&mut w);
    assert_eq!(asked(&w), 2, "Start again: Auto again");
    assert!(!w.state().can_undo());
}

// ------------------------------------------------------------ special film

fn remember(w: &World, memory: &FolderMemory) {
    save_folder_memory(&w.dirs().config, &w.scans(), memory).unwrap();
}

fn film(film: FilmKind, souped: bool, redscale: bool, cross: bool) -> FilmSetup {
    FilmSetup {
        film,
        souped,
        redscale,
        cross_processed: cross,
        ..FilmSetup::default()
    }
}

#[test]
fn special_film_never_auto_converts_on_open() {
    let ticks = [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ];
    for (i, (souped, redscale, cross)) in ticks.into_iter().enumerate() {
        let set = film(FilmKind::ColourNegative, souped, redscale, cross);
        // The user's tick on one photo, remembered for the folder.
        let mut w = World::new();
        let first = w.scan("first.tif", 301 + i as u32, 200);
        w.open(&first);
        w.act(Action::Edit(Box::new(move |doc: &mut EditDoc| {
            doc.film.souped = souped;
            doc.film.redscale = redscale;
            doc.film.cross_processed = cross;
        })));
        w.settle("the folder to remember the tick", |w| {
            load_folder_memory(&w.dirs().config, &w.scans())
                .film
                .is_some_and(|f| f.colour_intended())
        });
        let scan = negative(&w, "special.tif", 256, 232, true);
        open_converted(&mut w, &scan);
        let got = conversion(&w).unwrap();
        assert!(w.state().doc().film.colour_intended(), "tick {i}");
        assert_eq!(
            got,
            Conversion::neutral(got.base, got.base_from),
            "tick {i}: align is off, the base only"
        );
        assert_eq!(got.base_from, BaseFrom::Border, "tick {i}");

        // From the folder's memory, with a roll setting that fits: that
        // conversion, whole, base included.
        let mut w = World::new();
        let mut roll_conversion = Conversion::neutral([0.4, 0.2, 0.08], BaseFrom::Picked);
        roll_conversion.exposure = 0.5;
        roll_conversion.contrast = 10.0;
        remember(
            &w,
            &FolderMemory {
                film: Some(set.clone()),
                roll: Some(RollSetting {
                    conversion: roll_conversion.clone(),
                    film: FilmKind::ColourNegative,
                    ticks: (souped, redscale, cross),
                    channels: 3,
                }),
                ..FolderMemory::default()
            },
        );
        let scan = negative(&w, "special.tif", 256, 232, true);
        open_converted(&mut w, &scan);
        assert_eq!(
            conversion(&w),
            Some(Conversion {
                base_from: BaseFrom::Roll,
                ..roll_conversion
            }),
            "tick {i}: the roll setting, whole"
        );

        // A roll setting for another film kind, or another channel count:
        // not used.
        for (other_film, channels) in [(FilmKind::Slide, 3), (FilmKind::ColourNegative, 1)] {
            let mut w = World::new();
            remember(
                &w,
                &FolderMemory {
                    film: Some(set.clone()),
                    roll: Some(RollSetting {
                        conversion: Conversion::neutral([0.4, 0.2, 0.08], BaseFrom::Picked),
                        film: other_film,
                        ticks: (souped, redscale, cross),
                        channels,
                    }),
                    ..FolderMemory::default()
                },
            );
            let scan = negative(&w, "special.tif", 256, 232, true);
            open_converted(&mut w, &scan);
            let got = conversion(&w).unwrap();
            assert_eq!(
                got,
                Conversion::neutral(got.base, got.base_from),
                "tick {i}"
            );
            assert_ne!(got.base_from, BaseFrom::Roll, "tick {i}: {other_film:?}");
        }
    }
}

#[test]
fn ticking_souped_later_keeps_the_conversion() {
    let mut w = World::new();
    let scan = negative(&w, "tick.tif", 256, 236, true);
    open_converted(&mut w, &scan);
    let before = conversion(&w);
    w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
        doc.film.souped = true;
    })));
    assert!(w.state().doc().film.souped);
    w.pump_for(150);
    assert_eq!(conversion(&w), before);
    assert_eq!(asked(&w), 1);
}

#[test]
fn the_roll_setting_is_checked_when_read() {
    // A scan with no border: the base comes from the roll, if it can.
    for (base, usable) in [
        ([0.4f32, 0.2, 0.08], true),
        ([0.0; 3], false),
        ([1.0e30; 3], false),
    ] {
        let mut w = World::new();
        let mut conversion_set = Conversion::neutral([0.4, 0.2, 0.08], BaseFrom::Picked);
        conversion_set.base = base;
        remember(
            &w,
            &FolderMemory {
                film: Some(film(FilmKind::ColourNegative, false, false, false)),
                roll: Some(RollSetting {
                    conversion: conversion_set,
                    film: FilmKind::ColourNegative,
                    ticks: (false, false, false),
                    channels: 3,
                }),
                ..FolderMemory::default()
            },
        );
        let scan = negative(&w, "bare.tif", 256, 240, false);
        open_converted(&mut w, &scan);
        let got = conversion(&w).unwrap();
        assert_eq!(got.base_from == BaseFrom::Roll, usable, "base {base:?}");
        got.validate().unwrap();
    }
}

#[test]
fn a_drag_writes_no_roll_setting() {
    let mut w = World::new();
    let scan = negative(&w, "drag.tif", 256, 244, true);
    open_converted(&mut w, &scan);
    let token = w.session.drag_token().unwrap();
    w.act(Action::StartDrag(token));
    for step in 0..100 {
        w.act(Action::EditDrag {
            token,
            tag: "conversion",
            edit: Box::new(move |doc: &mut EditDoc| {
                if let Some(c) = &mut doc.conversion {
                    c.exposure = (step as f32) * 0.02;
                }
            }),
        });
    }
    w.act(Action::EndDrag(token));
    w.pump_for(300);
    assert!(
        !pe_app::export::folder_memory::memory_path(&w.dirs().config, &w.scans()).exists(),
        "nothing was written to the folder memory"
    );
    assert_eq!(w.session.view().photo.unwrap().remembered.roll, None);
}

// ----------------------------------------------------------------- badges

#[test]
fn the_base_estimated_notice_survives_a_reopen_and_goes() {
    let mut w = World::new();
    let scan = negative(&w, "estimated.tif", 256, 248, false);
    open_converted(&mut w, &scan);
    assert_eq!(conversion(&w).unwrap().base_from, BaseFrom::Estimated);
    assert!(badges(&w).contains(&BASE_ESTIMATED_TEXT.to_string()));
    w.save();
    let other = other_scan(&w);
    w.open(&other);
    assert!(badges(&w).is_empty());
    w.open(&scan);
    assert!(
        badges(&w).contains(&BASE_ESTIMATED_TEXT.to_string()),
        "after a reopen"
    );
    // The base is set another way: the badge goes.
    w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
        if let Some(c) = &mut doc.conversion {
            c.base_from = BaseFrom::Picked;
        }
    })));
    assert!(!badges(&w).contains(&BASE_ESTIMATED_TEXT.to_string()));
}

/// Decision 201's notice and Task 8's badge are different things, and
/// both show for a scan marked raw by hand.
#[test]
fn an_unmarked_scan_marked_raw_by_hand_shows_both() {
    let mut w = World::new();
    let scan = w.scan("plain.tif", 300, 220);
    w.open(&scan);
    w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
        doc.film.scan_type = ScanType::RawNegative;
    })));
    converted(&mut w);
    let view = w.session.view();
    let photo = view.photo.unwrap();
    assert_eq!(photo.notice, Some(Notice::RawNegativeNotMarked));
    assert!(
        pe_app::notices::notice_text(Notice::RawNegativeNotMarked)
            .is_some_and(|t| t == RAW_NOT_MARKED_TEXT)
    );
    assert_eq!(photo.badges, vec![BASE_ESTIMATED_TEXT.to_string()]);
}

// ------------------------------------------------------ changing the type

fn set_type(w: &mut World, scan_type: ScanType) {
    w.act(Action::Edit(Box::new(move |doc: &mut EditDoc| {
        doc.film.scan_type = scan_type;
    })));
    w.settle("the levels to be rebuilt", |w| {
        !w.session.view().photo.unwrap().rebuilding
    });
}

#[test]
fn changing_the_scan_type() {
    // Developed to raw negative: Auto runs, one Undo returns.
    let mut w = World::new();
    let scan = w.scan("dev.tif", 300, 224);
    w.open(&scan);
    set_type(&mut w, ScanType::RawNegative);
    converted(&mut w);
    assert_eq!(asked(&w), 1);
    assert!(w.state().can_undo());
    w.act(Action::Undo);
    assert_eq!(w.state().doc().film.scan_type, ScanType::DevelopedPositive);
    assert_eq!(conversion(&w), None);
    assert!(!w.state().can_undo(), "one Undo went all the way back");

    // The same when the first answer was dropped (away and back) and Auto
    // was asked again.
    let mut w = World::new();
    let scan = w.scan("dev2.tif", 300, 228);
    w.open(&scan);
    w.act(Action::AddVersion("b".into()));
    w.jobs.hold_nth(JobKind::Auto, 0);
    set_type(&mut w, ScanType::RawNegative);
    w.settle("request A", |w| w.jobs.reached_nth(JobKind::Auto, 0));
    w.act(Action::SwitchVersion(0));
    w.act(Action::SwitchVersion(1));
    w.jobs.release_nth(JobKind::Auto, 0);
    w.settle("the dropped answer", |w| w.session.auto_results() >= 1);
    converted(&mut w);
    assert_eq!(asked(&w), 2);
    assert!(w.state().can_undo());
    w.act(Action::Undo);
    assert_eq!(w.state().doc().film.scan_type, ScanType::DevelopedPositive);
    assert!(!w.state().can_undo());

    // Raw negative to developed and raw positive to developed: the trim
    // goes, the conversion stays unused; back again it is as it was.
    let mut w = World::new();
    let scan = negative(&w, "trim.tif", 256, 252, true);
    open_converted(&mut w, &scan);
    let kept = conversion(&w);
    let trim = Trim {
        x0: 20,
        y0: 20,
        x1: 200,
        y1: 150,
    };
    w.act(Action::Edit(Box::new(move |doc: &mut EditDoc| {
        doc.geometry.trim = Some(trim);
    })));
    assert_eq!(w.state().doc().geometry.trim, Some(trim));
    set_type(&mut w, ScanType::DevelopedPositive);
    assert_eq!(w.state().doc().geometry.trim, None);
    assert_eq!(conversion(&w), kept, "the conversion is kept, unused");
    set_type(&mut w, ScanType::RawNegative);
    assert_eq!(conversion(&w), kept, "back again: as it was");
    assert_eq!(asked(&w), 1, "no new Auto: it has a conversion");

    // Raw negative to raw positive: the trim stays; raw positive to
    // developed: it goes.
    w.act(Action::Edit(Box::new(move |doc: &mut EditDoc| {
        doc.geometry.trim = Some(trim);
    })));
    set_type(&mut w, ScanType::RawPositive);
    assert_eq!(w.state().doc().geometry.trim, Some(trim));
    set_type(&mut w, ScanType::DevelopedPositive);
    assert_eq!(w.state().doc().geometry.trim, None);
}

// ------------------------------------------------- Auto again and Detect

#[test]
fn auto_again_and_detect_are_undo_steps() {
    let mut w = World::new();
    let scan = negative(&w, "again.tif", 256, 256, true);
    open_converted(&mut w, &scan);
    let started = conversion(&w).unwrap();
    // The user's own points and exposure; Auto pressed again keeps the
    // exposure and works the points out again.
    w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
        let c = doc.conversion.as_mut().unwrap();
        c.shadows = [0.5; 3];
        c.exposure = 1.0;
    })));
    w.jobs.hold_nth(JobKind::Auto, 1);
    w.act(Action::AutoAgain);
    w.settle("Auto again to be asked", |w| {
        w.jobs.reached_nth(JobKind::Auto, 1)
    });
    assert_eq!(working(&w), Some(AutoMode::Again));
    refused(
        &mut w,
        "an edit while Auto works again",
        Action::Edit(Box::new(|doc: &mut EditDoc| {
            doc.tone.levels.master.gamma = 1.1
        })),
    );
    let picture = doc(&w);
    w.jobs.release_nth(JobKind::Auto, 1);
    converted(&mut w);
    let again = conversion(&w).unwrap();
    assert_eq!(again.exposure, 1.0, "exposure kept");
    assert_eq!(
        again.shadows, started.shadows,
        "the points worked out again"
    );
    assert!(!Arc::ptr_eq(&picture, w.state().doc()));
    // One undo step: back to the hand-made points.
    assert!(w.state().can_undo());
    w.act(Action::Undo);
    assert_eq!(conversion(&w).unwrap().shadows, [0.5; 3]);
    w.act(Action::Redo);
    assert_eq!(conversion(&w).unwrap().shadows, started.shadows);

    // Detect: only the base.
    w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
        let c = doc.conversion.as_mut().unwrap();
        c.base = [0.5; 3];
        c.base_from = BaseFrom::Picked;
    })));
    let before = conversion(&w).unwrap();
    w.act(Action::DetectBase);
    assert_eq!(working(&w), Some(AutoMode::DetectBase));
    converted(&mut w);
    let found = conversion(&w).unwrap();
    assert_eq!(found.base_from, BaseFrom::Border);
    assert_eq!(found.exposure, before.exposure);
    assert!(w.state().can_undo());
    w.act(Action::Undo);
    assert_eq!(conversion(&w).unwrap().base, [0.5; 3]);

    // A stale answer is ignored: Auto again (A), away and back, Auto
    // again (B); A's answer changes nothing, not even the wait.
    w.act(Action::AddVersion("b".into()));
    w.jobs.hold_nth(JobKind::Auto, 3);
    w.jobs.hold_nth(JobKind::Auto, 4);
    let n = asked(&w);
    assert_eq!(n, 3, "the next two requests are the 4th and 5th");
    w.act(Action::AutoAgain);
    w.settle("request A", |w| w.jobs.reached_nth(JobKind::Auto, 3));
    w.act(Action::SwitchVersion(0));
    assert_eq!(working(&w), None);
    w.act(Action::SwitchVersion(1));
    w.act(Action::AutoAgain);
    w.settle("request B", |w| w.jobs.reached_nth(JobKind::Auto, 4));
    let waiting = doc(&w);
    let results = w.session.auto_results();
    w.jobs.release_nth(JobKind::Auto, 3);
    w.settle("A's answer", |w| w.session.auto_results() > results);
    assert_eq!(working(&w), Some(AutoMode::Again), "B still waits");
    assert!(Arc::ptr_eq(&waiting, w.state().doc()));
    w.jobs.release_nth(JobKind::Auto, 4);
    converted(&mut w);
}

/// Auto pressed again, or Detect, when the answer is what the photo already
/// has (the same base, the same points): what happens to Undo is recorded
/// here, not left to a hand check (Task 10 step 6 gap).
#[test]
fn auto_again_and_detect_with_nothing_new_to_say() {
    let mut w = World::new();
    let scan = negative(&w, "same.tif", 256, 256, true);
    open_converted(&mut w, &scan);
    let started = conversion(&w).unwrap();
    assert!(!w.state().can_undo(), "Auto's opening answer is the start");
    w.act(Action::AutoAgain);
    converted(&mut w);
    let after_again = conversion(&w).unwrap();
    assert_eq!(after_again, started, "the same answer");
    let again_undo = w.state().can_undo();
    w.act(Action::DetectBase);
    converted(&mut w);
    assert_eq!(conversion(&w).unwrap(), started);
    let detect_undo = w.state().can_undo();
    eprintln!("can_undo after Auto again: {again_undo}, after Detect: {detect_undo}");
    assert_eq!(
        (again_undo, detect_undo),
        (false, false),
        "an answer that changes nothing adds no undo step"
    );
}

// ---------------------------------------------------------------- frozen

#[test]
fn a_frozen_photo_is_never_asked_for_auto() {
    let mut w = World::new();
    let scan = negative(&w, "frozen.tif", 256, 260, true);
    let other = other_scan(&w);
    w.jobs.hold_nth(JobKind::Auto, 0);
    w.open(&scan);
    w.settle("request A", |w| w.jobs.reached_nth(JobKind::Auto, 0));
    // Another photo is being opened: this one is view-only.
    w.jobs.hold(JobKind::Load);
    w.act(Action::Open(other));
    w.settle("the load to be held", |w| {
        w.jobs.waiting(JobKind::Load) >= 1
    });
    w.pump_for(200);
    assert_eq!(asked(&w), 1, "nothing is asked of a frozen photo");
    assert_eq!(working(&w), None);
    // The load is given up: the photo is editable again and asks afresh.
    w.act(Action::CancelLoad);
    w.jobs.release(JobKind::Load);
    w.settle("Auto asked again", |w| asked(w) == 2);
    converted(&mut w);
    w.jobs.release_nth(JobKind::Auto, 0);
}

// ------------------------------------------------------------- start-up

#[test]
fn a_relative_start_path_still_lists_the_folder() {
    let args = parse_args(["x.tif".into()]);
    let path = args.path.unwrap();
    assert!(path.is_absolute(), "{path:?}");
    let folder = path.parent().unwrap();
    assert!(!folder.as_os_str().is_empty());
    assert_eq!(folder, std::env::current_dir().unwrap());
}

// ------------------------------------------------ the Task 8 check's fixes

/// A developed scan opened, flipped to raw negative while the levels can't
/// be rebuilt: the negative has no conversion and Auto can't be asked yet.
fn flipped_with_a_failed_rebuild(w: &mut World, name: &str) {
    let scan = w.scan(name, 300, 232);
    w.open(&scan);
    w.pump_for(100);
    w.jobs.fail(JobKind::Rebuild, "there is no room");
    w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
        doc.film.scan_type = ScanType::RawNegative;
    })));
    w.pump_for(300);
}

fn tone_edit() -> Action {
    Action::Edit(Box::new(|doc: &mut EditDoc| {
        doc.tone.levels.master.gamma = 1.3;
    }))
}

#[test]
fn a_raw_negative_with_no_conversion_takes_no_edit_after_a_failed_rebuild() {
    let mut w = World::new();
    flipped_with_a_failed_rebuild(&mut w, "devr.tif");
    assert_eq!(conversion(&w), None);
    let gamma = doc(&w).tone.levels.master.gamma;
    refused(&mut w, "a tone edit", tone_edit());
    assert_eq!(doc(&w).tone.levels.master.gamma, gamma);
    refused(&mut w, "a new version", Action::AddVersion("x".into()));
    refused(
        &mut w,
        "Copy from previous",
        Action::CopyFromPrevious(vec![]),
    );
}

#[test]
fn undo_after_a_failed_rebuild_goes_back_to_the_developed_scan() {
    let mut w = World::new();
    flipped_with_a_failed_rebuild(&mut w, "devu.tif");
    assert!(w.state().can_undo());
    w.act(Action::Undo);
    assert_eq!(w.state().doc().film.scan_type, ScanType::DevelopedPositive);
    assert!(w.state().can_redo());
    w.act(Action::Redo);
    assert_eq!(w.state().doc().film.scan_type, ScanType::RawNegative);
    assert_eq!(asked(&w), 0, "Auto was never asked");
}

#[test]
fn changing_the_scan_type_back_works_after_a_failed_rebuild() {
    let mut w = World::new();
    flipped_with_a_failed_rebuild(&mut w, "devb.tif");
    w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
        doc.film.scan_type = ScanType::DevelopedPositive;
    })));
    assert_eq!(w.state().doc().film.scan_type, ScanType::DevelopedPositive);
    // Edits are open again.
    w.act(tone_edit());
    assert_eq!(doc(&w).tone.levels.master.gamma, 1.3);
}

#[test]
fn undo_after_a_failed_rebuild_then_a_retry_asks_auto_once() {
    let mut w = World::new();
    flipped_with_a_failed_rebuild(&mut w, "devr2.tif");
    // The edit is refused: nothing lands on the unconverted negative.
    w.act(tone_edit());
    w.jobs.heal(JobKind::Rebuild);
    w.act(Action::RetryRebuild);
    converted(&mut w);
    assert_eq!(asked(&w), 1);
    // Auto's answer went into the flip's own step: one Undo goes back.
    w.act(Action::Undo);
    w.pump_for(400);
    assert_eq!(asked(&w), 1, "Undo did not ask Auto again");
    assert_eq!(w.state().doc().film.scan_type, ScanType::DevelopedPositive);
    assert!(!w.state().can_undo(), "one Undo went all the way back");
    assert!(w.state().can_redo(), "Redo is kept");
    w.act(Action::Redo);
    w.pump_for(200);
    assert_eq!(w.state().doc().film.scan_type, ScanType::RawNegative);
    assert!(conversion(&w).is_some());
    assert_eq!(asked(&w), 1);
}

#[test]
fn an_unconfirmed_raw_negative_can_be_left() {
    let mut w = World::new();
    let scan = negative(&w, "unc.tif", 256, 228, true);
    let mut edits = edits_for(&scan, 0);
    edits.versions[0].doc.film.scan_type = ScanType::RawNegative;
    edits.fingerprint.sample_hash = "not this scan".into();
    store_beside(&scan, &edits);
    let before = fs::read(sidecar_path(&scan)).unwrap();
    open_converted(&mut w, &scan);
    assert!(!w.state().may_persist());
    assert!(!w.state().dirty(), "Auto's answer alone is not a change");
    let other = other_scan(&w);
    w.act(Action::Open(other.clone()));
    w.pump_for(300);
    assert!(w.is_open(&other), "left without a word: {:?}", w.refusal());
    assert_eq!(
        fs::read(sidecar_path(&scan)).unwrap(),
        before,
        "nothing written"
    );
}

#[test]
fn keeping_the_edits_saves_autos_conversion() {
    use pe_app::photo_state::Resolution;
    let mut w = World::new();
    let scan = negative(&w, "keep.tif", 256, 232, true);
    let mut edits = edits_for(&scan, 0);
    edits.versions[0].doc.film.scan_type = ScanType::RawNegative;
    edits.fingerprint.sample_hash = "not this scan".into();
    store_beside(&scan, &edits);
    open_converted(&mut w, &scan);
    w.act(Action::Resolve(Resolution::KeepEdits));
    w.save();
    assert_eq!(stored(&scan).current_doc().conversion, conversion(&w));
    assert!(conversion(&w).is_some());
    let other = other_scan(&w);
    w.act(Action::Open(other.clone()));
    w.pump_for(300);
    assert!(w.is_open(&other));
}

#[test]
fn starting_again_on_an_unconfirmed_raw_negative_asks_auto_again() {
    use pe_app::photo_state::Resolution;
    let mut w = World::new();
    let scan = negative(&w, "fresh.tif", 256, 236, true);
    let mut edits = edits_for(&scan, 0);
    edits.versions[0].doc.film.scan_type = ScanType::RawNegative;
    edits.fingerprint.sample_hash = "not this scan".into();
    store_beside(&scan, &edits);
    open_converted(&mut w, &scan);
    assert_eq!(asked(&w), 1);
    w.act(Action::Resolve(Resolution::StartAgain));
    w.pump_for(300);
    converted(&mut w);
    assert_eq!(asked(&w), 2, "the fresh start works Auto out again");
}

fn an_export_request(dest: PathBuf) -> pe_app::session::ExportRequest {
    use pe_engine::{Destination, ExportFormat, ExportSize, ExportSpec, OutputProfile};
    pe_app::session::ExportRequest {
        spec: ExportSpec {
            format: ExportFormat::Tiff {
                sixteen_bit: true,
                lzw: true,
            },
            size: ExportSize::Original,
            profile: OutputProfile::Source,
        },
        details: Default::default(),
        include_details: false,
        dest,
        expected: Destination::Absent,
    }
}

#[test]
fn export_waits_while_auto_works() {
    let mut w = World::new();
    let scan = negative(&w, "exp.tif", 256, 240, true);
    w.jobs.hold(JobKind::Auto);
    w.open(&scan);
    w.settle("Auto asked", |w| w.jobs.waiting(JobKind::Auto) >= 1);
    let dest = w.root.path().join("out.tif");
    let meta = w.state().export_meta().clone();
    let revision = w.state().revision;
    w.act(Action::Export(an_export_request(dest.clone())));
    w.act(Action::SetExportMeta(pe_io::ExportMeta {
        camera: Some("held".into()),
        ..Default::default()
    }));
    w.pump_for(300);
    assert_eq!(w.refusal(), Some(Refusal::Working));
    assert!(w.session.view().exports.last.is_none(), "nothing exported");
    assert!(!dest.exists(), "the unconverted negative was not exported");
    assert_eq!(w.state().export_meta(), &meta, "no export details kept");
    assert_eq!(w.state().revision, revision);
    assert_eq!(
        load_folder_memory(&w.dirs().config, &w.scans()).last_export_folder,
        None,
        "no folder memory written"
    );
    w.act(Action::SavePreset {
        name: "held".into(),
        groups: vec![Group::Levels],
    });
    assert_eq!(w.refusal(), Some(Refusal::Working));
    w.jobs.release(JobKind::Auto);
    converted(&mut w);

    // After Auto's answer export works.
    w.act(Action::Export(an_export_request(dest.clone())));
    w.settle("the export", |w| w.session.view().exports.last.is_some());
    assert!(dest.exists());
}

#[test]
fn auto_pressed_again_failing_says_so_once() {
    let mut w = World::new();
    let scan = negative(&w, "twice.tif", 256, 236, true);
    // The first Auto fails too: the base is the plain default, which
    // already carries the badge.
    w.jobs.fail_nth(JobKind::Auto, 0, "nothing");
    w.jobs.fail_nth(JobKind::Auto, 1, "nothing");
    open_converted(&mut w, &scan);
    assert_eq!(badges(&w), vec![AUTO_FAILED_TEXT.to_string()]);
    w.act(Action::AutoAgain);
    w.pump_for(400);
    let shown = badges(&w);
    assert_eq!(
        shown.iter().filter(|t| **t == AUTO_FAILED_TEXT).count(),
        1,
        "{shown:?}"
    );
}

#[test]
fn the_failed_auto_note_belongs_to_its_version() {
    let mut w = World::new();
    let scan = negative(&w, "note.tif", 256, 238, true);
    open_converted(&mut w, &scan);
    w.act(Action::AddVersion("b".into()));
    w.pump_for(100);
    w.jobs.fail_nth(JobKind::Auto, 1, "nothing");
    w.act(Action::AutoAgain);
    w.pump_for(400);
    assert!(badges(&w).contains(&AUTO_FAILED_TEXT.to_string()));
    w.act(Action::SwitchVersion(0));
    assert!(
        !badges(&w).contains(&AUTO_FAILED_TEXT.to_string()),
        "version a's badges: {:?}",
        badges(&w)
    );
    w.act(Action::SwitchVersion(1));
    assert!(badges(&w).contains(&AUTO_FAILED_TEXT.to_string()));
}

// ----------------------------------------- Task 10: S3-ENG-1, S3-ENG-2, M1

/// Opens a raw negative of special film (the ticks remembered for the
/// folder), converted on open: the base only, the points neutral.
fn open_special(w: &mut World, name: &str, ticks: (bool, bool, bool)) -> PathBuf {
    let set = film(FilmKind::ColourNegative, ticks.0, ticks.1, ticks.2);
    remember(
        w,
        &FolderMemory {
            film: Some(set),
            ..FolderMemory::default()
        },
    );
    let scan = negative(w, name, 256, 232, true);
    open_converted(w, &scan);
    assert!(w.state().doc().film.colour_intended(), "{ticks:?}");
    scan
}

/// S3-ENG-1: *Auto* pressed (not opening) aligns special film, whichever
/// tick it is and all three together; exposure, contrast, the balances
/// and the on switch are kept; one undo step.
#[test]
fn auto_pressed_aligns_special_film() {
    let ticks = [
        (true, false, false),
        (false, true, false),
        (false, false, true),
        (true, true, true),
    ];
    for (i, t) in ticks.into_iter().enumerate() {
        let mut w = World::new();
        open_special(&mut w, &format!("special{i}.tif"), t);
        let opened = conversion(&w).unwrap();
        assert_eq!(opened, Conversion::neutral(opened.base, opened.base_from));
        w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
            let c = doc.conversion.as_mut().unwrap();
            c.exposure = 0.75;
            c.contrast = 12.0;
            c.shadow_balance = [5.0, -5.0, 10.0];
            c.highlight_balance = [-3.0, 4.0, 0.0];
            c.on = false;
        })));
        let before = conversion(&w).unwrap();
        w.act(Action::AutoAgain);
        converted(&mut w);
        let got = conversion(&w).unwrap();
        assert_ne!(
            got.shadows, before.shadows,
            "{t:?}: the black points aligned"
        );
        assert_ne!(
            got.highlights, before.highlights,
            "{t:?}: the white points aligned"
        );
        assert_eq!(got.exposure, 0.75, "{t:?}");
        assert_eq!(got.contrast, 12.0, "{t:?}");
        assert_eq!(got.shadow_balance, before.shadow_balance, "{t:?}");
        assert_eq!(got.highlight_balance, before.highlight_balance, "{t:?}");
        assert!(!got.on, "{t:?}: the on switch kept");
        w.act(Action::Undo);
        assert_eq!(conversion(&w), Some(before), "{t:?}: one step");
    }
}

/// Opening still skips alignment, and Detect stays base-only, on special
/// film.
#[test]
fn opening_special_film_skips_alignment_and_detect_is_base_only() {
    let mut w = World::new();
    open_special(&mut w, "special.tif", (true, false, false));
    let opened = conversion(&w).unwrap();
    assert_eq!(opened, Conversion::neutral(opened.base, opened.base_from));
    w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
        let c = doc.conversion.as_mut().unwrap();
        c.base = [0.5; 3];
        c.base_from = BaseFrom::Picked;
        c.shadows = [0.4; 3];
    })));
    w.act(Action::DetectBase);
    converted(&mut w);
    let got = conversion(&w).unwrap();
    assert_eq!(got.base_from, BaseFrom::Border);
    assert_eq!(got.shadows, [0.4; 3], "only the base changed");
}

fn roll_of(base: [f32; 3], from: BaseFrom, ticks: (bool, bool, bool)) -> RollSetting {
    RollSetting {
        conversion: Conversion::neutral(base, from),
        film: FilmKind::ColourNegative,
        ticks,
        channels: 3,
    }
}

/// S3-ENG-2: a reused roll base keeps its source. An estimated base stays
/// estimated (badge and all, through save and reopen); a measured or
/// picked one reads as the roll's.
#[test]
fn a_reused_roll_base_keeps_its_source() {
    let plain = film(FilmKind::ColourNegative, false, false, false);
    let souped = film(FilmKind::ColourNegative, true, false, false);
    for (from, want, text) in [
        (
            BaseFrom::Estimated,
            BaseFrom::Estimated,
            Some(BASE_ESTIMATED_TEXT),
        ),
        // Auto could not measure when it was stored: that goes with it.
        (BaseFrom::Default, BaseFrom::Default, Some(AUTO_FAILED_TEXT)),
        (BaseFrom::Border, BaseFrom::Roll, None),
        (BaseFrom::Picked, BaseFrom::Roll, None),
    ] {
        let badge = text.is_some();
        let has_badge = |w: &World| text.is_some_and(|t| badges(w).contains(&t.to_string()));
        // The no-border fallback (ordinary film).
        let mut w = World::new();
        remember(
            &w,
            &FolderMemory {
                film: Some(plain.clone()),
                roll: Some(roll_of([0.4, 0.2, 0.08], from, (false, false, false))),
                ..FolderMemory::default()
            },
        );
        let scan = negative(&w, "bare.tif", 256, 240, false);
        open_converted(&mut w, &scan);
        let got = conversion(&w).unwrap();
        assert_eq!(got.base, [0.4, 0.2, 0.08], "{from:?}");
        assert_eq!(got.base_from, want, "fallback, roll from {from:?}");
        assert_eq!(
            has_badge(&w),
            badge,
            "fallback, roll from {from:?}: the badge"
        );
        w.save();
        let other = other_scan(&w);
        w.open(&other);
        w.open(&scan);
        assert_eq!(conversion(&w).unwrap().base_from, want, "reopened");
        assert_eq!(
            has_badge(&w),
            badge,
            "reopened, roll from {from:?}: the badge"
        );

        // The whole-conversion path (special film).
        let mut w = World::new();
        remember(
            &w,
            &FolderMemory {
                film: Some(souped.clone()),
                roll: Some(roll_of([0.4, 0.2, 0.08], from, (true, false, false))),
                ..FolderMemory::default()
            },
        );
        let scan = negative(&w, "special.tif", 256, 232, true);
        open_converted(&mut w, &scan);
        let got = conversion(&w).unwrap();
        assert_eq!(got.base, [0.4, 0.2, 0.08], "{from:?}");
        assert_eq!(got.base_from, want, "special film, roll from {from:?}");
        assert_eq!(
            has_badge(&w),
            badge,
            "special film, roll from {from:?}: the badge"
        );
        w.save();
        let other = other_scan(&w);
        w.open(&other);
        w.open(&scan);
        assert_eq!(conversion(&w).unwrap().base_from, want, "reopened");
        assert_eq!(
            has_badge(&w),
            badge,
            "special film reopened, roll from {from:?}: the badge"
        );
    }
}
