//! What the window is told about the screen and the scan (Task 13c).
#![allow(clippy::unwrap_used)]
mod common;
use common::*;
use pe_app::display_profile::{MonitorId, ProfileSource};
use pe_app::session::Action;
use pe_app::session::Effect;
use pe_app::worker::Job;
use pe_color::IccProfile;
use pe_engine::{InputProfileChoice, Notice, ScanType};
use std::time::{Duration, Instant};

#[test]
fn a_display_profile_read_reaches_the_window() {
    let mut w = World::new();
    let p3 = IccProfile::display_p3();
    w.session.worker().submit(Job::DisplayProfile {
        monitor: MonitorId(3),
        source: ProfileSource::Bytes(p3.bytes().to_vec()),
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let effects = w.session.pump(w.now);
        let read = effects.into_iter().find_map(|e| match e {
            Effect::DisplayProfileRead { monitor, read } => Some((monitor, read.profile)),
            _ => None,
        });
        if let Some((monitor, profile)) = read {
            assert_eq!(monitor, MonitorId(3));
            assert_eq!(profile, p3);
            return;
        }
        assert!(Instant::now() < deadline, "no display profile came back");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn an_assumed_profile_is_a_notice_not_a_banner() {
    let mut w = World::new();
    // Written with no colour profile, so sRGB is assumed.
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    let view = w.session.view();
    assert_eq!(
        view.photo.as_ref().unwrap().notice,
        Some(Notice::AssumedSrgb)
    );
    assert!(view.banners.is_empty(), "{:?}", view.banners);
}

fn notice(w: &World) -> Option<Notice> {
    w.session.view().photo.as_ref().unwrap().notice
}

#[test]
fn the_notice_follows_the_choices_made() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    assert_eq!(notice(&w), Some(Notice::AssumedSrgb));

    // A profile chosen by the user is not "assumed".
    w.act(Action::Edit(Box::new(|doc| {
        doc.input_profile = InputProfileChoice::AdobeRgb;
    })));
    assert_eq!(notice(&w), None);

    // Back to Auto, and told it is a raw negative.
    w.act(Action::Edit(Box::new(|doc| {
        doc.input_profile = InputProfileChoice::Auto;
        doc.film.scan_type = ScanType::RawNegative;
    })));
    // The test scan carries no SilverFast markers: marked raw by hand.
    assert_eq!(notice(&w), Some(Notice::RawNegativeNotMarked));

    // Edits wait while Auto works out the conversion (Task 8): the Undo
    // after it goes back over the whole change of scan type.
    w.settle("Auto's answer", |w| {
        let photo = w.session.view().photo.unwrap();
        photo.state.doc().conversion.is_some() && photo.working.is_none()
    });
    w.act(Action::Undo);
    assert_eq!(notice(&w), None);
    w.act(Action::Undo);
    assert_eq!(notice(&w), Some(Notice::AssumedSrgb));
}

/// Decision 201: a scan the user marks "Raw negative" that lacks SilverFast's
/// raw markers says so; SilverFast's own raw scan (which carries them)
/// doesn't.
#[test]
fn a_scan_marked_raw_by_hand_says_so() {
    let mut w = World::new();
    // A developed scan, marked raw negative by hand.
    let developed = w.scan("developed.tif", 300, 200);
    w.open(&developed);
    w.act(Action::Edit(Box::new(|doc| {
        doc.film.scan_type = ScanType::RawNegative;
    })));
    assert_eq!(notice(&w), Some(Notice::RawNegativeNotMarked));
    // Whatever profile is chosen: a raw negative's is not read.
    w.act(Action::Edit(Box::new(|doc| {
        doc.input_profile = InputProfileChoice::Srgb;
    })));
    assert_eq!(notice(&w), Some(Notice::RawNegativeNotMarked));

    // SilverFast's raw negative: opened as a raw negative by its markers,
    // and it needs no notice: it is converted when it opens (Task 8).
    let raw = w.scans().join("raw.tif");
    std::fs::write(&raw, pe_testkit::hdri_raw(300, 210)).unwrap();
    w.open(&raw);
    assert_eq!(
        w.state().doc().film.scan_type,
        ScanType::RawNegative,
        "the SilverFast sample is a raw negative"
    );
    assert_eq!(notice(&w), None);
}

fn armed(w: &World) -> bool {
    w.session.view().photo.as_ref().unwrap().autosave_armed
}

#[test]
fn the_window_need_only_look_again_while_an_autosave_waits() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    w.open(&scan);
    assert!(!armed(&w));
    w.rotate();
    assert!(armed(&w));
    w.save();
    assert!(!armed(&w));
}

#[test]
fn a_photo_that_cannot_save_does_not_keep_the_window_busy() {
    let mut w = World::new();
    let scan = w.scan("frame.tif", 300, 200);
    let mut no_baseline = edits_for(&scan, 1);
    no_baseline.scan_full_hash = None;
    store_beside(&scan, &no_baseline);
    w.open(&scan);
    w.rotate();
    // The wait runs out; nothing can be saved while the doubt stands.
    w.advance(600);
    assert!(w.state().dirty());
    assert!(!armed(&w));
}
