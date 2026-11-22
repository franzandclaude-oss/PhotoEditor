#![allow(clippy::unwrap_used)]
//! The top bar is one row at every window width, whatever it holds
//! (plan, Task 19). On the PC it grew to hundreds of points when a badge
//! or the versions group met a narrow window.
use super::curve_keys::Window;
use super::*;
use crate::display_profile::{DisplayProfileRead, FallbackReason, MonitorId};
use pe_testkit::Chan;
use std::time::Duration;

fn height(w: &Window) -> f32 {
    w.ctx
        .data(|d| d.get_temp::<f32>(top_bar::height_id()))
        .unwrap()
}

fn notices(w: &Window) -> usize {
    w.ctx
        .data(|d| d.get_temp::<usize>(top_bar::notices_id()))
        .unwrap()
}

fn edit(w: &mut Window, f: impl Fn(&mut EditDoc) + 'static) {
    w.app.session.act(Action::Edit(Box::new(f)), Instant::now());
    w.run(Vec::new());
}

fn make_versions(w: &mut Window, extra: usize) {
    for i in 0..extra {
        w.app.session.act(
            Action::AddVersion(format!("A fairly long version name number {i}")),
            Instant::now(),
        );
        w.run(Vec::new());
    }
    w.run(Vec::new());
    let view = w.app.session.view();
    assert_eq!(
        view.photo.as_ref().unwrap().state.version_names().len(),
        extra + 1
    );
}

/// The screen's own colour profile can't be used: another notice.
fn screen_fell_back(w: &mut Window) {
    let monitor = MonitorId(1);
    w.app.display.tick(Instant::now(), Some(monitor), true);
    w.app.display.on_result(
        monitor,
        DisplayProfileRead {
            profile: pe_color::IccProfile::srgb(),
            fell_back: Some(FallbackReason::CantDrawTiles),
        },
    );
}

fn long_name() -> String {
    format!("{}.tif", "a-very-long-film-scan-name-".repeat(8))
}

/// The bar's height at each width, for a window in some state.
fn heights(w: &mut Window) -> Vec<(f32, f32)> {
    (640..=2000)
        .step_by(40)
        .map(|width| {
            w.size = egui::vec2(width as f32, 860.0);
            w.run(Vec::new());
            w.run(Vec::new());
            (width as f32, height(w))
        })
        .collect()
}

fn assert_one_row(what: &str, w: &mut Window, row: f32) {
    let wrong: Vec<_> = heights(w)
        .into_iter()
        .filter(|(_, h)| (h - row).abs() > 0.5)
        .collect();
    assert!(
        wrong.is_empty(),
        "{what}: the bar is not {row} tall at (width, height) {wrong:?}"
    );
}

/// What one row is: the bar of a plain photo.
fn one_row() -> f32 {
    let mut w = Window::new();
    let all = heights(&mut w);
    let row = all[0].1;
    assert!(row < 40.0, "a plain bar is {row} tall");
    assert!(all.iter().all(|(_, h)| (h - row).abs() < 0.5), "{all:?}");
    row
}

#[test]
fn a_very_long_file_name_keeps_the_bar_one_row() {
    let row = one_row();
    let mut w = Window::with_scan(&long_name(), Chan::Rgb);
    assert_one_row("long name", &mut w, row);
}

#[test]
fn a_grey_scan_has_no_profile_badge_and_one_row() {
    let row = one_row();
    let mut w = Window::with_scan("grey.tif", Chan::Gray);
    assert_one_row("grey scan", &mut w, row);
    assert_eq!(notices(&w), 0, "a grey scan with no profile has a notice");
    let mut w = Window::with_scan(&long_name(), Chan::Gray);
    assert_one_row("long grey name", &mut w, row);
    assert_eq!(notices(&w), 0);
}

#[test]
fn several_notices_are_one_badge_on_one_row() {
    let row = one_row();
    let mut w = Window::with_scan(&long_name(), Chan::Rgb);
    edit(&mut w, |d| {
        d.film.souped = true;
        d.film.scan_type = pe_engine::ScanType::RawNegative;
    });
    screen_fell_back(&mut w);
    assert_one_row("three notices", &mut w, row);
    assert_eq!(notices(&w), 3);
}

#[test]
fn several_versions_stay_in_the_row() {
    let row = one_row();
    let mut w = Window::with_scan(&long_name(), Chan::Rgb);
    make_versions(&mut w, 3);
    assert_one_row("versions", &mut w, row);
    // The photo is not pushed out of the window by it either.
    w.size = egui::vec2(1300.0, 860.0);
    w.run(Vec::new());
    w.run(Vec::new());
    let mut plain = Window::new();
    plain.size = w.size;
    plain.run(Vec::new());
    plain.run(Vec::new());
    assert_eq!(w.app.viewer.zoom(), plain.app.viewer.zoom());
}

#[test]
fn everything_at_once_is_still_one_row() {
    let row = one_row();
    let mut w = Window::with_scan(&long_name(), Chan::Rgb);
    make_versions(&mut w, 2);
    edit(&mut w, |d| d.film.souped = true);
    screen_fell_back(&mut w);
    // A save under way: "Saving…" is up.
    w.disk.block(crate::disk_writer::DiskStep::Write);
    edit(&mut w, |d| d.tone.levels.on = !d.tone.levels.on);
    let start = Instant::now();
    while !w.app.session.view().queue.busy {
        assert!(start.elapsed() < Duration::from_secs(10), "no save began");
        w.run(Vec::new());
        std::thread::yield_now();
    }
    assert_one_row("everything, saving", &mut w, row);
    w.disk.release();
}

fn rect_of(w: &Window, which: &'static str) -> Option<egui::Rect> {
    w.ctx
        .data(|d| d.get_temp::<egui::Rect>(top_bar::rect_id(which)))
}

/// The right side (Export… and what goes with it) ends at the window's
/// right edge, and the notices badge is in the window, at any width the
/// buttons leave room for.
#[test]
fn the_right_side_keeps_to_the_right_edge() {
    for width in [900.0_f32, 1300.0, 1700.0, 2000.0] {
        let mut w = Window::with_scan(&long_name(), Chan::Rgb);
        edit(&mut w, |d| d.film.souped = true);
        make_versions(&mut w, 2);
        w.size = egui::vec2(width, 860.0);
        w.run(Vec::new());
        w.run(Vec::new());
        let right = rect_of(&w, "right").unwrap();
        assert!(
            (right.right() - (width - 8.0)).abs() < 12.0,
            "{width}: the right side ends at {}",
            right.right()
        );
        assert!(right.left() > 0.0, "{width}: {right:?}");
        let badge = rect_of(&w, "badge").unwrap();
        assert!(badge.right() <= width, "{width}: badge at {badge:?}");
    }
}

/// A click on the badge opens the list of notices.
#[test]
fn clicking_the_badge_lists_the_notices() {
    let mut w = Window::new();
    edit(&mut w, |d| d.film.souped = true);
    screen_fell_back(&mut w);
    w.run(Vec::new());
    let at = rect_of(&w, "badge").unwrap().center();
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    w.run(vec![egui::Event::PointerMoved(at)]);
    w.run(vec![button(true)]);
    w.run(vec![button(false)]);
    w.run(Vec::new());
    assert!(egui::Popup::is_any_open(&w.ctx), "the list did not open");
    // The bar is still one row with it open.
    assert_eq!(height(&w), one_row());
}
