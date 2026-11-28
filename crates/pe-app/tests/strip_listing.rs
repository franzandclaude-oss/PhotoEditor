//! The strip lists its folder on the worker, and notices scans that appear
//! while the window stays in front (no file work on the UI thread).
#![allow(clippy::unwrap_used)]
mod common;
use common::*;
use pe_app::strip::ui::{RELIST_EVERY, Strip};
use pe_app::worker::JobKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Calls `follow` the way a frame does, until the strip is no longer
/// waiting for the worker.
fn settle_strip(strip: &mut Strip, w: &World, folder: &Path, now: Instant) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        strip.follow(Some(folder), false, true, now, w.session.worker());
        if !strip.listing() {
            return;
        }
        assert!(Instant::now() < deadline, "the listing never came back");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn names(strip: &Strip) -> Vec<String> {
    strip
        .scans()
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn a_scan_copied_in_shows_after_the_periodic_relist_without_a_focus_change() {
    let w = World::new();
    w.scan("a.tif", 40, 30);
    let folder = w.scans();
    let mut strip = Strip::default();
    let t0 = Instant::now();

    strip.follow(Some(&folder), false, true, t0, w.session.worker());
    // Nothing was read on this thread.
    assert!(strip.scans().is_empty());
    settle_strip(&mut strip, &w, &folder, t0);
    assert_eq!(names(&strip), ["a.tif"]);
    assert_eq!(w.jobs.count(JobKind::ListFolder), 1);

    w.scan("b.tif", 41, 30);
    // Not yet due: no new listing, the list is as it was.
    let soon = t0 + RELIST_EVERY / 2;
    settle_strip(&mut strip, &w, &folder, soon);
    assert_eq!(names(&strip), ["a.tif"]);
    assert_eq!(w.jobs.count(JobKind::ListFolder), 1);

    let due = t0 + RELIST_EVERY + Duration::from_millis(10);
    strip.follow(Some(&folder), false, true, due, w.session.worker());
    settle_strip(&mut strip, &w, &folder, due);
    assert_eq!(names(&strip), ["a.tif", "b.tif"]);
    assert_eq!(w.jobs.count(JobKind::ListFolder), 2);
}

#[test]
fn a_window_that_is_not_in_front_does_not_relist_on_the_timer() {
    let w = World::new();
    w.scan("a.tif", 40, 30);
    let folder = w.scans();
    let mut strip = Strip::default();
    let t0 = Instant::now();
    settle_strip(&mut strip, &w, &folder, t0);
    let late = t0 + RELIST_EVERY * 3;
    strip.follow(Some(&folder), false, false, late, w.session.worker());
    assert!(!strip.listing());
    assert_eq!(w.jobs.count(JobKind::ListFolder), 1);
}

#[test]
fn a_relist_with_nothing_new_changes_nothing() {
    let w = World::new();
    w.scan("a.tif", 40, 30);
    let folder = w.scans();
    let mut strip = Strip::default();
    let t0 = Instant::now();
    settle_strip(&mut strip, &w, &folder, t0);
    let before = strip.changes();

    let due = t0 + RELIST_EVERY + Duration::from_millis(10);
    strip.follow(Some(&folder), false, true, due, w.session.worker());
    assert!(strip.listing(), "the relist was not asked for");
    settle_strip(&mut strip, &w, &folder, due);
    assert_eq!(w.jobs.count(JobKind::ListFolder), 2);
    assert_eq!(strip.changes(), before);
    assert_eq!(names(&strip), ["a.tif"]);
}

#[test]
fn a_scan_that_goes_leaves_the_strip() {
    let w = World::new();
    let a = w.scan("a.tif", 40, 30);
    w.scan("b.tif", 41, 30);
    let folder = w.scans();
    let mut strip = Strip::default();
    let t0 = Instant::now();
    settle_strip(&mut strip, &w, &folder, t0);
    std::fs::remove_file(a).unwrap();
    let due = t0 + RELIST_EVERY + Duration::from_millis(10);
    strip.follow(Some(&folder), false, true, due, w.session.worker());
    settle_strip(&mut strip, &w, &folder, due);
    assert_eq!(names(&strip), ["b.tif"]);
}

#[test]
fn an_answer_for_a_folder_since_left_is_ignored() {
    let w = World::new();
    let first = w.scan_in(
        &w.root.path().join("first"),
        "one.tif",
        40,
        30,
        pe_testkit::Chan::Rgb,
    );
    let second = w.scan_in(
        &w.root.path().join("second"),
        "two.tif",
        41,
        30,
        pe_testkit::Chan::Rgb,
    );
    let (first, second): (PathBuf, PathBuf) = (
        first.parent().unwrap().into(),
        second.parent().unwrap().into(),
    );
    let mut strip = Strip::default();
    let t0 = Instant::now();

    w.jobs.hold(JobKind::ListFolder);
    strip.follow(Some(&first), false, true, t0, w.session.worker());
    let deadline = Instant::now() + Duration::from_secs(30);
    while w.jobs.waiting(JobKind::ListFolder) < 1 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    // Moved on while the first listing is still out: at most one is out.
    strip.follow(Some(&second), false, true, t0, w.session.worker());
    assert_eq!(w.jobs.waiting(JobKind::ListFolder), 1);
    w.jobs.release(JobKind::ListFolder);

    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        strip.follow(Some(&second), false, true, t0, w.session.worker());
        // The first folder's scan is never shown for the second folder.
        assert!(!names(&strip).contains(&"one.tif".to_string()));
        if names(&strip) == ["two.tif"] {
            break;
        }
        assert!(Instant::now() < deadline, "the second folder never showed");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(w.jobs.count(JobKind::ListFolder), 2);
}

#[test]
fn a_listing_that_fails_leaves_the_list_as_it_was() {
    let w = World::new();
    w.scan("a.tif", 40, 30);
    let folder = w.scans();
    let mut strip = Strip::default();
    let t0 = Instant::now();
    settle_strip(&mut strip, &w, &folder, t0);

    w.jobs.fail(JobKind::ListFolder, "disk gone");
    let due = t0 + RELIST_EVERY + Duration::from_millis(10);
    strip.follow(Some(&folder), false, true, due, w.session.worker());
    settle_strip(&mut strip, &w, &folder, due);
    assert_eq!(names(&strip), ["a.tif"]);
    assert_eq!(w.jobs.count(JobKind::ListFolder), 2);
}

/// The window coming back to the front marks every thumbnail to be made
/// again (a scan's edits may have changed outside the app); the timer's
/// listing of an unchanged folder does not.
#[test]
fn focus_regain_asks_for_thumbnails_again_but_the_timer_does_not() {
    let w = World::new();
    let a = w.scan("a.tif", 40, 30);
    let folder = w.scans();
    let mut strip = Strip::default();
    let t0 = Instant::now();
    settle_strip(&mut strip, &w, &folder, t0);
    strip.pretend_thumb(&a);

    // The timer lists again; nothing changed, nothing is made again.
    let due = t0 + RELIST_EVERY + Duration::from_millis(10);
    settle_strip(&mut strip, &w, &folder, due);
    assert_eq!(w.jobs.count(JobKind::ListFolder), 2);
    assert!(
        strip.stale_thumbs().is_empty(),
        "the timer marked thumbnails"
    );

    // The window comes back to the front: the folder is listed and every
    // thumbnail is asked for again, though the list is the same.
    strip.follow(Some(&folder), true, true, due, w.session.worker());
    settle_strip(&mut strip, &w, &folder, due);
    assert_eq!(w.jobs.count(JobKind::ListFolder), 3);
    assert_eq!(strip.stale_thumbs(), std::slice::from_ref(&a));

    // Regained while a timer listing was already out: still marked when
    // that listing arrives.
    let mut strip = Strip::default();
    settle_strip(&mut strip, &w, &folder, t0);
    strip.pretend_thumb(&a);
    strip.follow(Some(&folder), false, true, due, w.session.worker());
    strip.follow(Some(&folder), true, true, due, w.session.worker());
    settle_strip(&mut strip, &w, &folder, due);
    assert_eq!(strip.stale_thumbs(), [a]);
}

/// A listing slower than the timer is counted from its answer: it must not
/// be asked for again the moment it comes back (a big network folder would
/// be listed all the time).
#[test]
fn a_listing_that_answers_late_is_not_asked_again_until_the_timer_after_its_answer() {
    let w = World::new();
    w.scan("a.tif", 40, 30);
    let folder = w.scans();
    let mut strip = Strip::default();
    let t0 = Instant::now();

    w.jobs.hold(JobKind::ListFolder);
    strip.follow(Some(&folder), false, true, t0, w.session.worker());
    let deadline = Instant::now() + Duration::from_secs(30);
    while w.jobs.waiting(JobKind::ListFolder) < 1 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    w.jobs.release(JobKind::ListFolder);

    // The answer arrives well after the timer would have run out.
    let answered = t0 + RELIST_EVERY * 4;
    while names(&strip).is_empty() {
        strip.follow(Some(&folder), false, true, answered, w.session.worker());
        assert!(Instant::now() < deadline, "the listing never came back");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!strip.listing(), "asked again the moment it answered");
    assert_eq!(w.jobs.count(JobKind::ListFolder), 1);

    let before_due = answered + RELIST_EVERY - Duration::from_millis(10);
    strip.follow(Some(&folder), false, true, before_due, w.session.worker());
    assert!(!strip.listing());
    assert_eq!(w.jobs.count(JobKind::ListFolder), 1);

    let due = answered + RELIST_EVERY;
    strip.follow(Some(&folder), false, true, due, w.session.worker());
    assert!(strip.listing(), "not asked again once the timer was up");
}

/// A listing that fails counts from its failure too.
#[test]
fn a_listing_that_fails_late_is_timed_from_the_failure() {
    let w = World::new();
    w.scan("a.tif", 40, 30);
    let folder = w.scans();
    let mut strip = Strip::default();
    let t0 = Instant::now();
    w.jobs.fail(JobKind::ListFolder, "disk gone");
    strip.follow(Some(&folder), false, true, t0, w.session.worker());
    let answered = t0 + RELIST_EVERY * 4;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        strip.follow(Some(&folder), false, true, answered, w.session.worker());
        if !strip.listing() {
            break;
        }
        assert!(Instant::now() < deadline, "the answer never came back");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(w.jobs.count(JobKind::ListFolder), 1);
    strip.follow(Some(&folder), false, true, answered, w.session.worker());
    assert!(!strip.listing());
}

/// Edits files copied in visible (by the Google Drive website's zip, or
/// saved before they were hidden) are hidden when the strip lists the
/// folder; the scans themselves are not (Ste, 28 November).
#[test]
fn listing_a_folder_hides_the_edits_files_in_it() {
    let w = World::new();
    w.scan("a.tif", 40, 30);
    let folder = w.scans();
    let edits = folder.join("a.tif.pedit");
    std::fs::write(&edits, b"copied in").unwrap();
    assert!(!pe_sidecar::is_hidden(&edits).unwrap());
    let mut strip = Strip::default();
    settle_strip(&mut strip, &w, &folder, Instant::now());
    assert_eq!(names(&strip), ["a.tif"]);
    let hides = cfg!(any(windows, target_os = "macos"));
    assert_eq!(pe_sidecar::is_hidden(&edits).unwrap(), hides);
    assert!(!pe_sidecar::is_hidden(&folder.join("a.tif")).unwrap());
    assert_eq!(std::fs::read(&edits).unwrap(), b"copied in");
}
