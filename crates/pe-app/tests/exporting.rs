//! Exporting through the session (plan, Task 16).
#![allow(clippy::unwrap_used)]
mod common;
use common::*;
use pe_app::export::folder_memory::load_folder_memory;
use pe_app::export::window::{
    ExportPhoto, ExportWindow, ExportWindowResult, profile_choices, profile_label,
};
use pe_app::session::{Action, CloseStep, Effect, ExportRequest, ask_again_text};
use pe_app::worker::JobKind;
use pe_engine::{
    Destination, DestinationNow, ExportFormat, ExportSize, ExportSpec, InputProfileChoice,
    OutputProfile, destination_now,
};
use pe_io::ExportMeta;
use pe_testkit::Chan;
use std::fs;
use std::path::{Path, PathBuf};

fn tiff() -> ExportSpec {
    ExportSpec {
        format: ExportFormat::Tiff {
            sixteen_bit: true,
            lzw: true,
        },
        size: ExportSize::Original,
        profile: OutputProfile::Source,
    }
}

fn request(dest: &Path) -> ExportRequest {
    ExportRequest {
        spec: tiff(),
        details: ExportMeta {
            film_stock: Some("Kodak Gold 200".into()),
            ..ExportMeta::default()
        },
        include_details: true,
        dest: dest.to_path_buf(),
        expected: Destination::Absent,
    }
}

fn exports_dir(w: &World) -> PathBuf {
    let dir = w.root.path().join("exports");
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn last(w: &World) -> Option<Result<PathBuf, String>> {
    w.session.view().exports.last.clone()
}

fn queued(w: &World) -> usize {
    w.session.view().exports.queued
}

fn running(w: &World) -> bool {
    w.session.view().exports.running.is_some()
}

fn parts(dir: &Path) -> usize {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
        .count()
}

#[test]
fn an_export_writes_the_file_and_keeps_the_details() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let dest = exports_dir(&w).join("frame.tif");
    w.act(Action::Export(request(&dest)));
    w.settle("the export", |w| last(w).is_some());
    assert_eq!(last(&w), Some(Ok(dest.clone())));
    assert!(dest.exists());
    // The details are kept with the photo and its folder, with the folder
    // exported to.
    assert_eq!(
        w.state().export_meta().film_stock.as_deref(),
        Some("Kodak Gold 200")
    );
    w.settle("the folder to remember", |w| {
        let memory = load_folder_memory(&w.dirs().config, &w.scans());
        memory.last_export_folder.as_deref() == dest.parent()
            && memory.meta.film_stock.as_deref() == Some("Kodak Gold 200")
    });
    w.act(Action::DismissExportResult);
    assert_eq!(last(&w), None);
}

#[test]
fn export_queue_rules_in_the_session() {
    let mut w = World::new();
    let a = w.scan("a.tif", 300, 200);
    let b = w.scan("b.tif", 300, 200);
    let out = exports_dir(&w);
    w.open(&a);
    w.jobs.hold(JobKind::Export);
    w.act(Action::Export(request(&out.join("a1.tif"))));
    w.settle("the export to start", |w| {
        w.jobs.waiting(JobKind::Export) == 1
    });
    assert!(running(&w));
    // The same opening: it waits.
    w.act(Action::Export(request(&out.join("a2.tif"))));
    assert_eq!(queued(&w), 1);
    assert_eq!(last(&w), None);
    // Another photo: refused.
    w.open(&b);
    w.act(Action::Export(request(&out.join("b.tif"))));
    assert_eq!(
        last(&w),
        Some(Err("Wait for the current export to finish.".into()))
    );
    // The same file opened again is a new opening: refused too.
    w.act(Action::DismissExportResult);
    w.open(&a);
    w.act(Action::Export(request(&out.join("a3.tif"))));
    assert_eq!(
        last(&w),
        Some(Err("Wait for the current export to finish.".into()))
    );
    w.act(Action::DismissExportResult);
    // Released: the two from the first opening are written, one after the
    // other, and nothing else.
    w.jobs.release(JobKind::Export);
    w.settle("both exports", |w| !running(w) && queued(w) == 0);
    assert!(out.join("a1.tif").exists());
    assert!(out.join("a2.tif").exists());
    assert!(!out.join("b.tif").exists());
    assert!(!out.join("a3.tif").exists());
    assert_eq!(w.jobs.count(JobKind::Export), 2);
}

#[test]
fn reopening_does_not_multiply_level0() {
    let mut w = World::new();
    let a = w.scan("a.tif", 400, 300);
    let b = w.scan("b.tif", 400, 300);
    let out = exports_dir(&w);
    w.open(&b);
    let one_photo = w.mem.used();
    w.open(&a);
    w.jobs.hold(JobKind::Export);
    w.act(Action::Export(request(&out.join("a.tif"))));
    w.settle("the export to start", |w| {
        w.jobs.waiting(JobKind::Export) == 1
    });
    w.open(&b);
    w.open(&a);
    w.act(Action::Export(request(&out.join("a again.tif"))));
    assert!(matches!(last(&w), Some(Err(_))));
    // The open photo, and the one level 0 the export holds.
    let level0 = 400 * 300 * 3;
    assert!(
        w.mem.used() <= one_photo + level0,
        "{} > {}",
        w.mem.used(),
        one_photo + level0
    );
    w.jobs.release(JobKind::Export);
    w.settle("the export", |w| !running(w));
}

#[test]
fn queued_exports_across_rebuilds_hold_one_level0() {
    let mut w = World::new();
    let a = w.scan("a.tif", 400, 300);
    let b = w.scan("b.tif", 400, 300);
    let out = exports_dir(&w);
    w.open(&b);
    let b_alone = w.mem.used();
    w.open(&a);
    let a_open = w.mem.used();
    w.jobs.hold(JobKind::Export);
    w.act(Action::Export(request(&out.join("0.tif"))));
    w.settle("the export to start", |w| {
        w.jobs.waiting(JobKind::Export) == 1
    });
    for (i, profile) in [
        InputProfileChoice::AdobeRgb,
        InputProfileChoice::Srgb,
        InputProfileChoice::AdobeRgb,
        InputProfileChoice::Srgb,
    ]
    .into_iter()
    .enumerate()
    {
        w.act(Action::Edit(Box::new(move |doc| {
            doc.input_profile = profile
        })));
        w.settle("the rebuild", |w| w.idle());
        w.act(Action::Export(request(&out.join(format!("{}.tif", i + 1)))));
    }
    assert_eq!(queued(&w), 4);
    // Every export shares the photo's one level 0, and the superseded
    // reduced levels have gone.
    assert_eq!(w.mem.used(), a_open);
    // Left while they wait: only its level 0 stays, with B's photo.
    w.open(&b);
    assert_eq!(w.mem.used(), b_alone + 400 * 300 * 3);
    w.jobs.release(JobKind::Export);
    w.settle("the exports", |w| !running(w) && queued(w) == 0);
    for i in 0..5 {
        assert!(out.join(format!("{i}.tif")).exists(), "{i}");
    }
    w.settle("level 0 to go", |w| w.mem.used() == b_alone);
}

#[test]
fn closing_while_exporting_asks_and_cancelling_leaves_no_part_file() {
    let mut w = World::new();
    let a = w.scan("a.tif", 300, 200);
    let out = exports_dir(&w);
    w.open(&a);
    w.jobs.hold(JobKind::Export);
    w.act(Action::Export(request(&out.join("a.tif"))));
    w.settle("the export to start", |w| {
        w.jobs.waiting(JobKind::Export) == 1
    });
    w.act(Action::RequestClose);
    w.pump();
    assert_eq!(w.session.view().close, Some(CloseStep::AskExports));
    w.act(Action::CancelExports);
    w.jobs.release(JobKind::Export);
    w.settle("the window to close", |w| w.closed);
    assert!(!out.join("a.tif").exists());
    assert_eq!(parts(&out), 0);
}

// S2-F1: the window does no file work; the session asks again when the
// destination changed while the export waited.

type Checked = (PathBuf, Result<DestinationNow, String>, bool);

/// Takes the first destination answer the session has passed on, if any.
fn take_checked(w: &mut World) -> Option<Checked> {
    let at = w
        .effects
        .iter()
        .position(|e| matches!(e, Effect::DestinationChecked { .. }))?;
    match w.effects.remove(at) {
        Effect::DestinationChecked {
            dest,
            result,
            room_to_keep,
        } => Some((dest, result, room_to_keep)),
        _ => None,
    }
}

fn has_checked(w: &World) -> bool {
    w.effects
        .iter()
        .any(|e| matches!(e, Effect::DestinationChecked { .. }))
}

/// The export window for the open photo.
fn window(w: &World) -> ExportWindow {
    let view = w.session.view();
    let photo = view.photo.as_ref().unwrap();
    ExportWindow::new(photo, w.root.path().join("Export Presets"))
}

/// Presses *Export* in `window`, which must ask for a check, runs the
/// check on the worker, and hands the answer back to the window.
fn press_export(w: &mut World, window: &mut ExportWindow) -> Option<ExportWindowResult> {
    let Some(ExportWindowResult::CheckDestination { folder, dest }) = window.press_export() else {
        panic!("the window didn't ask the worker");
    };
    w.act(Action::CheckDestination { folder, dest });
    w.settle("the destination check", has_checked);
    let (dest, result, room_to_keep) = take_checked(w).unwrap();
    window.destination_checked(&dest, result, room_to_keep)
}

fn stamp_now(w: &World, dest: &Path) -> pe_engine::SourceStamp {
    let view = w.session.view();
    match destination_now(dest, view.photo.unwrap().scan) {
        DestinationNow::Present(stamp) => stamp,
        other => panic!("{other:?}"),
    }
}

fn confirm_again(w: &World) -> Option<PathBuf> {
    w.session.view().exports.confirm_again.map(|a| a.dest)
}

fn not_exported(w: &World) -> Option<String> {
    w.session.view().exports.not_exported.clone()
}

fn question(w: &World) -> Option<String> {
    w.session.view().exports.confirm_again.map(|a| a.text)
}

/// Opens `scan`, asks for an export to `dest` that waits, puts a file at
/// `dest` while it waits, and lets it run into the top-bar question.
fn ask_again_about(w: &mut World, dest: &Path) {
    w.jobs.hold(JobKind::Export);
    w.act(Action::Export(request(dest)));
    w.settle("the export to start", |w| {
        w.jobs.waiting(JobKind::Export) == 1
    });
    fs::write(dest, b"theirs").unwrap();
    w.jobs.release(JobKind::Export);
    w.settle("the question", |w| confirm_again(w).is_some());
}

#[test]
fn export_window_does_no_file_work_on_the_ui_thread() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let mut window = window(&w);

    // A folder that isn't there yet: the window only asks.
    let folder = w.root.path().join("not yet").join("made");
    window.set_destination(&folder, "frame export.tif");
    let dest = folder.join("frame export.tif");
    let asked = window.press_export();
    assert!(
        matches!(
            &asked,
            Some(ExportWindowResult::CheckDestination { folder: f, dest: d })
                if *f == folder && *d == dest
        ),
        "{asked:?}"
    );
    assert!(!folder.exists(), "the window made the folder itself");
    // The worker makes it and says the name is free: export at once.
    w.act(Action::CheckDestination {
        folder: folder.clone(),
        dest: dest.clone(),
    });
    w.settle("the destination check", has_checked);
    assert_eq!(w.jobs.count(JobKind::CheckDestination), 1);
    assert!(folder.is_dir());
    let (at, result, room) = take_checked(&mut w).unwrap();
    assert_eq!((&at, &result), (&dest, &Ok(DestinationNow::Absent)));
    let go = window.destination_checked(&at, result, room);
    let Some(ExportWindowResult::Export(request)) = go else {
        panic!("{go:?}");
    };
    assert_eq!(
        (request.dest.as_path(), request.expected),
        (dest.as_path(), Destination::Absent)
    );

    // A file there: the window asks, and Replace agrees to that file.
    fs::write(&dest, b"an old export").unwrap();
    window.set_destination(&folder, "frame export.tif");
    assert!(press_export(&mut w, &mut window).is_none());
    let stamp = stamp_now(&w, &dest);
    let go = window.press_replace();
    let Some(ExportWindowResult::Export(request)) = go else {
        panic!("{go:?}");
    };
    assert_eq!(request.expected, Destination::Confirmed(stamp));

    // The scan itself, by the worker's identity check: refused, with why.
    window.set_destination(scan.parent().unwrap(), "frame.tif");
    assert!(press_export(&mut w, &mut window).is_none());
    assert!(
        window
            .message()
            .is_some_and(|m| m.contains("original scan")),
        "{:?}",
        window.message()
    );
    assert!(window.press_replace().is_none());
}

#[test]
fn a_full_set_of_kept_copies_is_said_before_exporting() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let mut window = window(&w);
    let out = exports_dir(&w);
    let dest = out.join("full.tif");
    fs::write(&dest, b"an old export").unwrap();
    fs::write(out.join("full.tif.replaced"), b"kept").unwrap();
    for n in 2..=1000 {
        fs::write(out.join(format!("full.tif.replaced.{n}")), b"kept").unwrap();
    }
    window.set_destination(&out, "full.tif");
    assert!(press_export(&mut w, &mut window).is_none());
    assert!(
        window
            .message()
            .is_some_and(|m| m.starts_with("There are already 1,000 kept copies of full.tif")),
        "{:?}",
        window.message()
    );
    assert!(window.press_replace().is_none());
}

#[test]
fn confirm_again_asks_in_the_top_bar_and_rechecks() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let out = exports_dir(&w);
    let dest = out.join("old.tif");
    fs::write(&dest, b"the one shown").unwrap();
    let confirmed = ExportRequest {
        expected: Destination::Confirmed(stamp_now(&w, &dest)),
        ..request(&dest)
    };
    w.jobs.hold(JobKind::Export);
    w.act(Action::Export(confirmed));
    w.settle("the export to start", |w| {
        w.jobs.waiting(JobKind::Export) == 1
    });
    // The photo is turned after the export was asked for: the export, and
    // the one asked again, are of the photo as it was.
    w.rotate();
    // While it waits, another file takes the name.
    let moved = out.join("moved away.tif");
    fs::rename(&dest, &moved).unwrap();
    fs::write(&dest, b"a different file").unwrap();
    w.jobs.release(JobKind::Export);
    w.settle("the question", |w| confirm_again(w).is_some());
    assert_eq!(confirm_again(&w), Some(dest.clone()));
    assert_eq!(question(&w), Some(ask_again_text(&dest, true)));
    assert!(!running(&w));
    assert_eq!(last(&w), None);
    assert_eq!(fs::read(&dest).unwrap(), b"a different file");
    assert_eq!(fs::read(&moved).unwrap(), b"the one shown");

    // Replace: checked again on the worker, then exported over the file
    // there now, which is kept.
    w.act(Action::ReplaceAgain);
    w.settle("the export", |w| last(w).is_some());
    assert_eq!(last(&w), Some(Ok(dest.clone())));
    assert_eq!(confirm_again(&w), None);
    assert_eq!(w.jobs.count(JobKind::CheckDestination), 1);
    assert_eq!(w.jobs.count(JobKind::Export), 2);
    assert_eq!(
        fs::read(out.join("old.tif.replaced")).unwrap(),
        b"a different file"
    );
    assert_eq!(fs::read(&moved).unwrap(), b"the one shown");
    let exported = pe_io::TiffSource::open(std::io::BufReader::new(fs::File::open(&dest).unwrap()))
        .unwrap()
        .image_page()
        .clone();
    assert_eq!((exported.width, exported.height), (300, 200));
    // Nothing went to the window: this was the session's own check.
    assert!(!has_checked(&w));
}

#[test]
fn confirm_again_on_a_freed_name_exports_without_asking() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let out = exports_dir(&w);
    let dest = out.join("new.tif");
    w.jobs.hold(JobKind::Export);
    w.act(Action::Export(request(&dest)));
    w.settle("the export to start", |w| {
        w.jobs.waiting(JobKind::Export) == 1
    });
    fs::write(&dest, b"arrived while waiting").unwrap();
    w.jobs.release(JobKind::Export);
    w.settle("the question", |w| confirm_again(w).is_some());
    assert_eq!(question(&w), Some(ask_again_text(&dest, false)));
    // Cancel drops it; asked again, it can be answered.
    w.act(Action::CancelReplaceAgain);
    assert_eq!(confirm_again(&w), None);
    assert_eq!(fs::read(&dest).unwrap(), b"arrived while waiting");

    w.jobs.hold(JobKind::Export);
    w.act(Action::Export(request(&dest)));
    w.settle("the export to start", |w| {
        w.jobs.waiting(JobKind::Export) == 2
    });
    w.jobs.release(JobKind::Export);
    w.settle("the question", |w| confirm_again(w).is_some());
    // The file goes before Replace is pressed: the name is free, so it is
    // exported without asking, and nothing is kept.
    fs::remove_file(&dest).unwrap();
    w.act(Action::ReplaceAgain);
    w.settle("the export", |w| last(w).is_some());
    assert_eq!(last(&w), Some(Ok(dest.clone())));
    assert!(!out.join("new.tif.replaced").exists());
    assert_eq!(parts(&out), 0);
}

#[test]
fn a_destination_reply_for_another_photo_is_ignored() {
    let mut w = World::new();
    let a = w.scan("a.tif", 300, 200);
    let b = w.scan("b.tif", 310, 200);
    w.open(&a);
    let out = w.root.path().join("made by the check");
    let dest = out.join("a.tif");
    w.jobs.hold(JobKind::CheckDestination);
    w.act(Action::CheckDestination {
        folder: out.clone(),
        dest: dest.clone(),
    });
    w.settle("the check to start", |w| {
        w.jobs.waiting(JobKind::CheckDestination) == 1
    });
    w.open(&b);
    w.jobs.release(JobKind::CheckDestination);
    w.settle("the check to run", |_| out.is_dir());
    w.pump_for(200);
    assert!(!has_checked(&w), "{:?}", w.effects);
}

#[test]
fn the_question_says_whether_a_file_was_agreed_to() {
    let dest = Path::new("/exports/frame.tif");
    assert_eq!(
        ask_again_text(dest, true),
        "frame.tif changed since you chose to replace it. Replace it now?"
    );
    assert_eq!(
        ask_again_text(dest, false),
        "A file called frame.tif appeared before the export started. Replace it?"
    );
}

#[test]
fn a_question_is_dropped_with_its_level0_when_the_photo_changes() {
    let mut w = World::new();
    let a = w.scan("a.tif", 300, 200);
    let b = w.scan("b.tif", 320, 200);
    let out = exports_dir(&w);
    w.open(&b);
    let b_alone = w.mem.used();
    w.open(&a);
    let dest = out.join("a.tif");
    ask_again_about(&mut w, &dest);
    // Another photo: the question goes, and holds nothing of A's.
    w.open(&b);
    w.settle("A's level 0 to go", |w| w.mem.used() == b_alone);
    assert_eq!(confirm_again(&w), None);
    assert_eq!(
        not_exported(&w).as_deref(),
        Some("a.tif wasn't exported: the photo was closed before you answered.")
    );
    assert_eq!(fs::read(&dest).unwrap(), b"theirs");
}

#[test]
fn replace_after_the_photo_changed_exports_nothing_and_says_so() {
    let mut w = World::new();
    let a = w.scan("a.tif", 300, 200);
    let b = w.scan("b.tif", 320, 200);
    let out = exports_dir(&w);
    w.open(&a);
    let dest = out.join("a.tif");
    ask_again_about(&mut w, &dest);
    // Replace, and the photo changes while its check is under way.
    w.jobs.hold(JobKind::CheckDestination);
    w.act(Action::ReplaceAgain);
    w.settle("the check to start", |w| {
        w.jobs.waiting(JobKind::CheckDestination) == 1
    });
    w.open(&b);
    w.jobs.release(JobKind::CheckDestination);
    w.settle("the check", |w| {
        w.jobs.count(JobKind::CheckDestination) == 1
    });
    w.pump_for(200);
    assert_eq!(w.jobs.count(JobKind::Export), 1);
    // Replace had been pressed: the user did answer.
    assert_eq!(
        not_exported(&w).as_deref(),
        Some("a.tif wasn't exported: the photo was closed before it could be exported.")
    );
    assert_eq!(last(&w), None);
    assert_eq!(fs::read(&dest).unwrap(), b"theirs");
    assert!(!out.join("a.tif.replaced").exists());
}

#[test]
fn cancelling_exports_drops_the_question_too() {
    let mut w = World::new();
    let a = w.scan("a.tif", 300, 200);
    let out = exports_dir(&w);
    w.open(&a);
    let dest = out.join("a.tif");
    ask_again_about(&mut w, &dest);
    w.act(Action::CancelExports);
    assert_eq!(confirm_again(&w), None);
    assert_eq!(
        not_exported(&w).as_deref(),
        Some("a.tif wasn't exported: exports were cancelled.")
    );
    w.act(Action::DismissExportResult);
    assert_eq!(not_exported(&w), None);
}

#[test]
fn the_export_window_belongs_to_one_opening_of_the_photo() {
    let mut w = World::new();
    let a = w.scan("a.tif", 300, 200);
    w.open(&a);
    let mut window = window(&w);
    assert!(window.is_for(w.session.view().photo.as_ref().unwrap()));
    // A check under way, then the same file opened again: its answer is
    // dropped, so the window must go rather than wait for ever.
    let Some(ExportWindowResult::CheckDestination { folder, dest }) = window.press_export() else {
        panic!("the window didn't ask the worker");
    };
    w.jobs.hold(JobKind::CheckDestination);
    w.act(Action::CheckDestination { folder, dest });
    w.settle("the check to start", |w| {
        w.jobs.waiting(JobKind::CheckDestination) == 1
    });
    let before = w.session.view().photo.as_ref().unwrap().state.photo;
    w.act(Action::Reload);
    w.settle("the photo to open again", |w| {
        w.session
            .view()
            .photo
            .as_ref()
            .is_some_and(|p| p.state.photo != before && !p.frozen)
    });
    w.jobs.release(JobKind::CheckDestination);
    w.settle("the check", |w| {
        w.jobs.count(JobKind::CheckDestination) == 1
    });
    w.pump_for(100);
    assert!(!has_checked(&w));
    assert!(!window.is_for(w.session.view().photo.as_ref().unwrap()));
}

#[test]
fn a_dropped_question_never_hides_an_export_that_was_saved() {
    let mut w = World::new();
    let a = w.scan("a.tif", 300, 200);
    let b = w.scan("b.tif", 320, 200);
    let out = exports_dir(&w);
    w.open(&a);
    let saved = out.join("saved.tif");
    w.act(Action::Export(request(&saved)));
    w.settle("the export", |w| last(w).is_some());
    assert_eq!(last(&w), Some(Ok(saved.clone())));
    ask_again_about(&mut w, &out.join("asked.tif"));
    w.open(&b);
    w.settle("the question to go", |w| confirm_again(w).is_none());
    assert_eq!(last(&w), Some(Ok(saved)));
    assert_eq!(
        not_exported(&w).as_deref(),
        Some("asked.tif wasn't exported: the photo was closed before you answered.")
    );
}

#[test]
fn several_questions_dropped_at_once_are_counted_and_named() {
    let mut w = World::new();
    let a = w.scan("a.tif", 300, 200);
    let b = w.scan("b.tif", 320, 200);
    let out = exports_dir(&w);
    w.open(&a);
    let (one, two) = (out.join("one.tif"), out.join("two.tif"));
    w.jobs.hold(JobKind::Export);
    w.act(Action::Export(request(&one)));
    w.act(Action::Export(request(&two)));
    w.settle("the export to start", |w| {
        w.jobs.waiting(JobKind::Export) == 1
    });
    fs::write(&one, b"theirs").unwrap();
    fs::write(&two, b"theirs").unwrap();
    w.jobs.release(JobKind::Export);
    w.settle("both questions", |w| !running(w) && queued(w) == 0);
    w.open(&b);
    w.settle("the questions to go", |w| confirm_again(w).is_none());
    assert_eq!(
        not_exported(&w).as_deref(),
        Some(
            "2 exports (one.tif, two.tif) weren't exported: the photo was closed before you answered."
        )
    );
}

#[test]
fn a_changed_name_found_after_the_photo_closed_is_not_asked_about() {
    let mut w = World::new();
    let a = w.scan("a.tif", 300, 200);
    let b = w.scan("b.tif", 320, 200);
    let out = exports_dir(&w);
    w.open(&a);
    let dest = out.join("a.tif");
    w.jobs.hold(JobKind::Export);
    w.act(Action::Export(request(&dest)));
    w.settle("the export to start", |w| {
        w.jobs.waiting(JobKind::Export) == 1
    });
    fs::write(&dest, b"theirs").unwrap();
    w.open(&b);
    w.jobs.release(JobKind::Export);
    w.settle("the export", |w| !running(w));
    assert_eq!(confirm_again(&w), None);
    assert_eq!(
        last(&w),
        Some(Err(
            "a.tif wasn't exported: a file with that name changed after you chose it, \
             and the photo is no longer open."
                .into()
        ))
    );
    assert_eq!(not_exported(&w), None);
}

/// The export window's size line shows the part that is kept, turned as it
/// will be exported (Task 6).
#[test]
fn export_window_shows_the_trimmed_and_turned_size() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let size = |w: &World| {
        let view = w.session.view();
        ExportPhoto::of(view.photo.as_ref().unwrap()).image()
    };
    assert_eq!(size(&w), (300, 200, 3));
    w.act(Action::Edit(Box::new(|doc| {
        doc.geometry.trim = Some(pe_engine::Trim {
            x0: 20,
            y0: 30,
            x1: 270,
            y1: 150,
        });
    })));
    assert_eq!(size(&w), (250, 120, 3));
    w.act(Action::Edit(Box::new(|doc| {
        doc.geometry.quarter_turns = 1;
    })));
    assert_eq!(size(&w), (120, 250, 3));
}

/// A black-and-white colour photo is one channel from the export window to
/// the file: the window offers Gray Gamma 2.2, its size line and Export
/// button accept it, and the session's check before queueing lets it go
/// (A2).
#[test]
fn export_window_uses_the_channels_after_tone() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let grey = ExportSpec {
        profile: OutputProfile::GrayGamma22,
        ..tiff()
    };
    let channels = |w: &World| {
        let view = w.session.view();
        ExportPhoto::of(view.photo.as_ref().unwrap()).image()
    };
    assert_eq!(channels(&w), (300, 200, 3));
    assert!(!profile_choices(3).contains(&OutputProfile::GrayGamma22));

    w.act(Action::Edit(Box::new(|doc| doc.tone.bw.on = true)));
    assert_eq!(channels(&w), (300, 200, 1));
    assert!(profile_choices(1).contains(&OutputProfile::GrayGamma22));
    {
        let view = w.session.view();
        let photo = ExportPhoto::of(view.photo.as_ref().unwrap());
        assert_eq!(photo.check(&grey).unwrap().out_channels, 1);
        // "The scan's own" stays a colour file, every pixel neutral, and the
        // size line and Export button accept it (Ste's choice, decision 42).
        assert!(profile_choices(1).contains(&OutputProfile::Source));
        assert_eq!(photo.check(&tiff()).unwrap().out_channels, 3);
    }
    let dest = exports_dir(&w).join("frame bw.tif");
    w.act(Action::Export(ExportRequest {
        spec: grey,
        ..request(&dest)
    }));
    w.settle("the export", |w| last(w).is_some());
    assert_eq!(last(&w), Some(Ok(dest.clone())));
    let tiff =
        pe_io::TiffSource::open(std::io::BufReader::new(fs::File::open(&dest).unwrap())).unwrap();
    assert_eq!(tiff.image_page().channels, pe_io::Channels::Gray);
}

/// Gray Gamma 2.2 chosen while the photo is black-and-white goes back to
/// "The scan's own" when black-and-white is switched off with the window
/// open (the photo goes from one channel to three).
#[test]
fn a_profile_no_longer_offered_goes_back_to_the_scans_own() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    w.act(Action::Edit(Box::new(|doc| doc.tone.bw.on = true)));
    let mut window = window(&w);
    window.set_spec(ExportSpec {
        profile: OutputProfile::GrayGamma22,
        ..tiff()
    });
    let follow = |w: &World, window: &mut ExportWindow| {
        let view = w.session.view();
        window.follow_photo(ExportPhoto::of(view.photo.as_ref().unwrap()));
    };
    // Still offered: kept.
    follow(&w, &mut window);
    assert_eq!(window.spec().profile, OutputProfile::GrayGamma22);
    // No longer offered: back to the scan's own.
    w.act(Action::Edit(Box::new(|doc| doc.tone.bw.on = false)));
    follow(&w, &mut window);
    assert_eq!(window.spec().profile, OutputProfile::Source);
    // A profile still offered is never changed.
    window.set_spec(ExportSpec {
        profile: OutputProfile::ProPhoto,
        ..tiff()
    });
    follow(&w, &mut window);
    assert_eq!(window.spec().profile, OutputProfile::ProPhoto);
}

/// "The scan's own" says Adobe RGB where that is what a toned grey scan
/// will be written in (call C3), and only there.
#[test]
fn the_scans_own_says_adobe_rgb_for_a_toned_grey_scan() {
    let mut w = World::new();
    let grey = w.scan_in(&w.scans(), "grey.tif", 300, 200, Chan::Gray);
    let colour = w.scan("colour.tif", 300, 200);
    let label = |w: &World| {
        let view = w.session.view();
        profile_label(
            &OutputProfile::Source,
            ExportPhoto::of(view.photo.as_ref().unwrap()),
        )
    };
    w.open(&grey);
    assert_eq!(label(&w), "The scan's own");
    w.act(Action::Edit(Box::new(|doc| {
        doc.tone.toning.on = true;
        doc.tone.toning.highlights.strength = 40.0;
    })));
    assert_eq!(label(&w), "The scan's own (Adobe RGB, as it is toned)");
    // A colour photo made black-and-white stays in the scan's own.
    w.open(&colour);
    w.act(Action::Edit(Box::new(|doc| doc.tone.bw.on = true)));
    assert_eq!(label(&w), "The scan's own");
}

/// A preset (or the window's first settings) with Gray Gamma 2.2 on a
/// colour photo is left as it is, so the window shows why it can't be
/// exported, as in stage 1; nothing is quietly changed to another profile.
#[test]
fn a_greyscale_preset_on_a_colour_photo_is_refused_not_changed() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let mut window = window(&w);
    let grey = ExportSpec {
        profile: OutputProfile::GrayGamma22,
        ..tiff()
    };
    window.set_spec(grey.clone());
    for _ in 0..2 {
        let view = w.session.view();
        let photo = ExportPhoto::of(view.photo.as_ref().unwrap());
        window.follow_photo(photo);
        assert_eq!(window.spec(), &grey);
        assert_eq!(
            photo.check(window.spec()).unwrap_err().to_string(),
            "That export size can't be used: a colour scan can't be written in a greyscale profile yet."
        );
    }
}

/// The window's line about a name is about that name, in that folder, with
/// those settings. Changing any of them takes the line away; pressing
/// Export again on the same bad name says it again.
#[test]
fn the_windows_message_goes_when_what_it_was_about_changes() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let mut window = window(&w);
    let folder = scan.parent().unwrap().to_path_buf();
    let name = scan.file_name().unwrap().to_string_lossy().into_owned();
    let out = exports_dir(&w);

    // The scan's own name: refused, and the window says why.
    window.set_destination(&folder, &name);
    assert!(press_export(&mut w, &mut window).is_none());
    let said = window.message().map(str::to_string);
    assert!(said.is_some(), "no message for the scan's own name");
    // Unchanged name, pressed again: said again.
    assert!(press_export(&mut w, &mut window).is_none());
    assert_eq!(window.message().map(str::to_string), said);

    // The name changes: the line goes.
    window.set_destination(&folder, "other.tif");
    assert_eq!(window.message(), None, "name changed");

    // The folder changes.
    window.set_destination(&folder, &name);
    assert!(press_export(&mut w, &mut window).is_none());
    assert!(window.message().is_some());
    window.set_destination(&out, &name);
    assert_eq!(window.message(), None, "folder changed");

    // The settings change (size, profile, format all live in the spec).
    window.set_destination(&folder, &name);
    assert!(press_export(&mut w, &mut window).is_none());
    assert!(window.message().is_some());
    let mut spec = window.spec().clone();
    spec.size = ExportSize::LongEdgePx(100);
    window.set_spec(spec);
    assert_eq!(window.message(), None, "size changed");
}

/// Spaces round the name don't change what the line is about: `dest()`
/// trims them, so the same file is meant. And a line that has gone because
/// the name changed stays gone when the name is changed back.
#[test]
fn the_windows_message_ignores_spaces_round_the_name_and_goes_for_good() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let mut window = window(&w);
    let folder = scan.parent().unwrap().to_path_buf();
    let name = scan.file_name().unwrap().to_string_lossy().into_owned();

    window.set_destination(&folder, &name);
    assert!(press_export(&mut w, &mut window).is_none());
    assert!(window.message().is_some());
    // A trailing space: the same name, the same line.
    window.set_destination(&folder, &format!("{name} "));
    window.forget_stale_message();
    assert!(window.message().is_some(), "a space hid the line");

    // A different name takes the line away for good.
    window.set_destination(&folder, "other.tif");
    window.forget_stale_message();
    window.set_destination(&folder, &name);
    assert_eq!(window.message(), None, "the line came back");
}

// ---- the preset list and Save as preset go through the worker ----

use pe_app::export::presets::{ExportPreset, builtin_presets, save_preset};
use pe_app::worker::ExportPresetAnswer;

fn presets_dir(w: &World) -> PathBuf {
    w.root.path().join("Export Presets")
}

fn user_preset(name: &str) -> ExportPreset {
    ExportPreset {
        name: name.into(),
        spec: tiff(),
        suffix: " mine".into(),
        builtin: false,
    }
}

/// Hands a request the window made to the worker, waits for the answer and
/// gives it back to the window.
fn ask_worker(w: &mut World, window: &mut ExportWindow, asked: ExportWindowResult) {
    let job = asked.into_job().expect("a request about presets");
    w.session.worker().submit(job);
    let mut answers = Vec::new();
    w.settle("the presets answer", |w| {
        answers.extend(w.session.worker().take_export_preset_answers());
        !answers.is_empty()
    });
    window.preset_answers(answers);
}

fn names(window: &ExportWindow) -> Vec<String> {
    window.preset_names()
}

#[test]
fn the_preset_list_arrives_from_the_worker() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    save_preset(&presets_dir(&w), &user_preset("Contact sheet")).unwrap();
    let mut window = window(&w);
    // Opening reads nothing: the built-ins are all there is, for now.
    let built_in: Vec<String> = builtin_presets().into_iter().map(|p| p.name).collect();
    assert_eq!(names(&window), built_in);

    let asked = window
        .take_preset_request()
        .expect("the window asked for the list");
    assert!(window.take_preset_request().is_none(), "asked only once");
    ask_worker(&mut w, &mut window, asked);
    assert_eq!(w.jobs.count(JobKind::ListExportPresets), 1);
    let mut expected = built_in;
    expected.push("Contact sheet".into());
    assert_eq!(names(&window), expected);
}

#[test]
fn saving_a_preset_reports_through_the_worker_answer() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let mut window = window(&w);
    let asked = window.press_save_preset("  Web  ").unwrap();
    // Nothing is written on this thread, and nothing is said yet.
    assert!(!presets_dir(&w).exists());
    assert_eq!(window.message(), None);
    ask_worker(&mut w, &mut window, asked);
    assert_eq!(w.jobs.count(JobKind::SaveExportPreset), 1);
    assert_eq!(
        window.message(),
        Some("Saved the preset \u{201c}Web\u{201d}.")
    );
    assert!(names(&window).contains(&"Web".to_string()));
    assert!(presets_dir(&w).join("Web.json").is_file());
}

#[test]
fn a_failed_save_says_why_and_leaves_the_list_alone() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    save_preset(&presets_dir(&w), &user_preset("Kept")).unwrap();
    let mut window = window(&w);
    let asked = window.take_preset_request().unwrap();
    ask_worker(&mut w, &mut window, asked);
    let before = names(&window);

    // The worker can't do it.
    w.jobs.fail(JobKind::SaveExportPreset, "the disk is full");
    let asked = window.press_save_preset("Web").unwrap();
    ask_worker(&mut w, &mut window, asked);
    assert_eq!(
        window.message(),
        Some("Couldn't save the preset: the disk is full.")
    );
    assert_eq!(names(&window), before);
    w.jobs.heal(JobKind::SaveExportPreset);

    // The save itself refuses: a built-in's name.
    let asked = window.press_save_preset(&before[0]).unwrap();
    ask_worker(&mut w, &mut window, asked);
    assert!(
        window
            .message()
            .is_some_and(|m| m.starts_with("Couldn't save the preset:")),
        "{:?}",
        window.message()
    );
    assert_eq!(names(&window), before);
}

/// "Couldn't save the preset" is about the name that was tried.
#[test]
fn a_failed_save_message_goes_when_the_preset_name_changes() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let mut window = window(&w);
    w.jobs.fail(JobKind::SaveExportPreset, "the disk is full");
    let asked = window.press_save_preset("Web").unwrap();
    ask_worker(&mut w, &mut window, asked);
    assert!(window.message().is_some());
    // The same name with spaces round it: still that name.
    window.set_preset_name(" Web ");
    assert!(window.message().is_some());
    window.set_preset_name("Web 2");
    assert_eq!(window.message(), None);
    // Back to the old name: gone for good.
    window.forget_stale_message();
    window.set_preset_name("Web");
    assert_eq!(window.message(), None);
}

#[test]
fn a_list_that_was_asked_before_a_save_does_not_undo_it() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let mut window = window(&w);
    let list = window.take_preset_request().unwrap();
    w.jobs.hold(JobKind::ListExportPresets);
    w.session
        .worker()
        .submit(list.into_job().expect("a request about presets"));
    w.settle("the list to start", |w| {
        w.jobs.waiting(JobKind::ListExportPresets) == 1
    });

    let save = window.press_save_preset("Web").unwrap();
    ask_worker(&mut w, &mut window, save);
    assert!(names(&window).contains(&"Web".to_string()));

    // The older listing, made without "Web", lands late.
    w.jobs.release(JobKind::ListExportPresets);
    let mut answers: Vec<ExportPresetAnswer> = Vec::new();
    w.settle("the late list", |w| {
        answers.extend(w.session.worker().take_export_preset_answers());
        !answers.is_empty()
    });
    window.preset_answers(answers);
    assert!(names(&window).contains(&"Web".to_string()));
}

/// A save made from a window that has since closed: the next window, whose
/// own list was made before the save landed, still ends up showing the
/// saved preset, but not the old window's message.
#[test]
fn an_older_list_does_not_hide_a_save_from_an_earlier_window() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let mut first = window(&w);
    let save = first.press_save_preset("Web").unwrap();
    let save = save.into_job().expect("a request about presets");
    drop(first);

    let mut second = window(&w);
    let list = second.take_preset_request().unwrap();
    // Its list is answered, without "Web"...
    ask_worker(&mut w, &mut second, list);
    assert!(!names(&second).contains(&"Web".to_string()));
    // ...and then the first window's save lands.
    w.session.worker().submit(save);
    let mut answers: Vec<ExportPresetAnswer> = Vec::new();
    w.settle("the save's answer", |w| {
        answers.extend(w.session.worker().take_export_preset_answers());
        !answers.is_empty()
    });
    second.preset_answers(answers);
    assert!(names(&second).contains(&"Web".to_string()));
    assert_eq!(second.message(), None);
}

#[test]
fn save_as_preset_is_off_while_a_save_is_out() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let mut window = window(&w);
    assert!(window.save_button_enabled());
    let save = window.press_save_preset("Web").unwrap();
    assert!(!window.save_button_enabled());
    // A press meanwhile asks for nothing.
    assert!(window.press_save_preset("Web 2").is_none());
    ask_worker(&mut w, &mut window, save);
    assert!(window.save_button_enabled());
}
