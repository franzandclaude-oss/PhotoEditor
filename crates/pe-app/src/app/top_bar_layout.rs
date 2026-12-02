#![allow(clippy::unwrap_used)]
//! The top bar is one row at every window width, whatever it holds
//! (plan, Task 19). On the PC it grew to hundreds of points when a badge
//! or the versions group met a narrow window.
use super::curve_keys::Window;
use super::*;
use crate::display_profile::{DisplayProfileRead, FallbackReason, MonitorId};
use pe_testkit::Chan;
use std::time::Duration;

fn rect_of(w: &Window, which: &'static str) -> Option<egui::Rect> {
    w.ctx
        .data(|d| d.get_temp::<egui::Rect>(top_bar::rect_id(which)))
}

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

/// The words the top bar's notices say.
fn notice_texts(w: &Window) -> Vec<String> {
    w.ctx
        .data(|d| d.get_temp::<Vec<String>>(top_bar::notice_texts_id()))
        .unwrap()
}

/// Waits for Auto (Task 8) to have worked out the conversion of a scan
/// that was just marked raw by hand, and says how many conversion badges
/// it has put in the top bar (the base estimated, or Auto couldn't
/// measure).
fn after_auto(w: &mut Window) -> usize {
    let deadline = Instant::now() + std::time::Duration::from_secs(30);
    loop {
        w.run(Vec::new());
        let view = w.app.session.view();
        let photo = view.photo.as_ref().unwrap();
        if photo.working.is_none() && photo.state.doc().conversion.is_some() {
            return photo.badges.len();
        }
        assert!(Instant::now() < deadline, "Auto never answered");
        drop(view);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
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

/// The buttons from Open… to the zoom figure are all inside the room the
/// left side has, and neither side has grown past the bar. Returns the
/// widths for the message.
fn assert_in_place(what: &str, w: &Window) {
    let size = w.size;
    let room = rect_of(w, "left_room").unwrap();
    let left = rect_of(w, "left").unwrap();
    let right = rect_of(w, "right").unwrap();
    let ends: f32 = w
        .ctx
        .data(|d| d.get_temp(top_bar::rect_id("buttons_end")))
        .unwrap();
    assert!(
        ends <= room.right() + 0.5,
        "{what} at {}: the buttons run to {ends} but the room ends at {}",
        size.x,
        room.right()
    );
    let bar_height = height(w);
    for (name, rect) in [("left", left), ("right", right)] {
        assert!(
            rect.height() <= bar_height,
            "{what} at {}: the {name} side is {} tall",
            size.x,
            rect.height()
        );
    }
    assert!(
        right.left() >= -0.5,
        "{what} at {}: the right side starts at {}",
        size.x,
        right.left()
    );
}

fn at(w: &mut Window, width: f32) {
    w.size = egui::vec2(width, 860.0);
    w.run(Vec::new());
    w.run(Vec::new());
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
    for width in (640..=2000).step_by(80) {
        at(w, width as f32);
        let (left, right) = (rect_of(w, "left").unwrap(), rect_of(w, "right").unwrap());
        assert!(
            left.height() <= row && right.height() <= row && right.left() >= -0.5,
            "{what} at {width}: left {left:?}, right {right:?}"
        );
    }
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
    let conversion = after_auto(&mut w);
    assert_one_row("three notices", &mut w, row);
    assert_eq!(notices(&w), 3 + conversion);
}

#[test]
fn a_raw_negative_with_redscale_shows_two_notices_in_one_row() {
    let row = one_row();
    let mut w = Window::with_scan(&long_name(), Chan::Rgb);
    edit(&mut w, |d| {
        d.film.redscale = true;
        d.film.scan_type = pe_engine::ScanType::RawNegative;
    });
    let conversion = after_auto(&mut w);
    assert_one_row("profile notice and colour kept", &mut w, row);
    assert_eq!(notices(&w), 2 + conversion);
}

/// The badges Task 14 lists (base estimated, Auto failed, colour kept, the
/// roll setting stored) each fit the one row, and so do a profile notice
/// and the colour-kept badge together with them.
#[test]
fn the_new_badges_fit_one_row() {
    let row = one_row();
    let mut w = Window::with_scan(&long_name(), Chan::Rgb);
    edit(&mut w, |d| {
        d.film.redscale = true;
        d.film.scan_type = pe_engine::ScanType::RawNegative;
    });
    after_auto(&mut w);
    let colour_kept = |t: &String| t.ends_with("colour kept as shot, no automatic correction");
    let profile = |t: &String| t.starts_with("This scan isn't marked as a linear raw scan");
    let with = |w: &Window, text: &str| notice_texts(w).iter().any(|t| t == text);
    // Each conversion badge, as the stored base says.
    for (from, text) in [
        (
            pe_engine::BaseFrom::Estimated,
            crate::notices::BASE_ESTIMATED_TEXT,
        ),
        (
            pe_engine::BaseFrom::Default,
            crate::notices::AUTO_FAILED_TEXT,
        ),
    ] {
        edit(&mut w, move |d| {
            if let Some(c) = d.conversion.as_mut() {
                c.base_from = from;
            }
        });
        assert!(with(&w, text), "{from:?}: {:?}", notice_texts(&w));
        let texts = notice_texts(&w);
        assert!(texts.iter().any(colour_kept), "{texts:?}");
        assert!(texts.iter().any(profile), "{texts:?}");
        assert_one_row(
            &format!("{from:?} badge, profile and colour kept"),
            &mut w,
            row,
        );
    }
    // The roll setting stored: the worker writes it, then the badge shows.
    w.app.session.act(Action::UseForRoll, Instant::now());
    let deadline = Instant::now() + Duration::from_secs(30);
    while !with(&w, crate::notices::ROLL_SAVED_TEXT) {
        assert!(Instant::now() < deadline, "the roll badge never showed");
        w.run(Vec::new());
        std::thread::sleep(Duration::from_millis(5));
    }
    // All four conversion and photo badges and the profile notice are
    // notices; the bar folds them into one "N notices" badge (so the
    // one-row check is of that badge), and the count says none was lost.
    assert_eq!(notices(&w), notice_texts(&w).len());
    assert!(notices(&w) >= 4, "{:?}", notice_texts(&w));
    assert_one_row("all four badges at once", &mut w, row);
}

/// Decision 201: a scan the user marks "Raw negative" that lacks
/// SilverFast's raw markers says so in the top bar, in these words.
#[test]
fn a_scan_marked_raw_by_hand_says_so_in_the_top_bar() {
    let mut w = Window::new();
    assert!(notice_texts(&w).is_empty(), "{:?}", notice_texts(&w));
    edit(&mut w, |d| {
        d.film.scan_type = pe_engine::ScanType::RawNegative
    });
    let texts = notice_texts(&w);
    assert!(
        texts.contains(
            &"This scan isn't marked as a linear raw scan: the conversion treats it as one, \
              so colours may be off"
                .to_string()
        ),
        "{texts:?}"
    );
    // Not the "arrives in a later version" line: the one notice is shown.
    assert!(
        !texts
            .iter()
            .any(|t| t.starts_with("This is a raw negative"))
    );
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

/// The right side (Export… and what goes with it) ends at the window's
/// right edge at once (not a frame later), starts inside the window at any
/// width, and the notices badge is inside the right side.
#[test]
fn the_right_side_keeps_to_the_right_edge() {
    for width in [640.0_f32, 900.0, 1300.0, 1700.0, 2000.0] {
        let mut w = Window::with_scan(&long_name(), Chan::Rgb);
        edit(&mut w, |d| d.film.souped = true);
        make_versions(&mut w, 2);
        screen_fell_back(&mut w);
        w.size = egui::vec2(width, 860.0);
        // The very first frame at this width.
        w.run(Vec::new());
        let right = rect_of(&w, "right").unwrap();
        let badge = rect_of(&w, "badge").unwrap();
        assert!(right.left() >= -0.5, "{width}: {right:?}");
        assert!(
            badge.left() >= right.left() && badge.right() <= right.right() + 0.5,
            "{width}: badge {badge:?} outside the right side {right:?}"
        );
        if right.width() < width - 16.0 {
            assert!(
                (right.right() - (width - 8.0)).abs() < 1.5,
                "{width}: the right side ends at {}",
                right.right()
            );
        }
    }
}

/// The left-hand buttons, Open… to the zoom figure, are never cut off in
/// the usual windows (Task 19 check, I1).
#[test]
fn the_buttons_are_not_clipped_in_the_usual_windows() {
    // 1280 (the default): one version and one notice.
    let mut w = Window::with_scan(&long_name(), Chan::Rgb);
    make_versions(&mut w, 1);
    edit(&mut w, |d| d.film.souped = true);
    at(&mut w, 1280.0);
    assert_in_place("one version, one notice", &w);

    // 1280: news about an export, good and bad.
    for last in [
        Ok(std::path::PathBuf::from(
            "/a/very/long/folder/path/and-a-long-export-name.tif",
        )),
        Err("The disk is full, or something equally long and tiresome happened.".to_string()),
    ] {
        w.app.session.set_last_export_for_test(Some(last));
        at(&mut w, 1280.0);
        assert_in_place("export news", &w);
    }

    // A version name of a hundred characters changes nothing: the
    // drop-down has its own width.
    let right_width = |w: &Window| rect_of(w, "right").unwrap().width();
    let mut short = Window::new();
    make_versions(&mut short, 1);
    at(&mut short, 1280.0);
    let mut long = Window::new();
    make_versions(&mut long, 1);
    let current = long
        .app
        .session
        .view()
        .photo
        .as_ref()
        .unwrap()
        .state
        .current_version();
    long.app.session.act(
        Action::RenameVersion(current, "v".repeat(100)),
        Instant::now(),
    );
    long.run(Vec::new());
    {
        let view = long.app.session.view();
        let state = &view.photo.as_ref().unwrap().state;
        let shown = state.version_names()[state.current_version()].len();
        assert_eq!(shown, 100, "the rename did not apply");
    }
    at(&mut long, 1280.0);
    assert!(
        (right_width(&short) - right_width(&long)).abs() < 1.0,
        "the right side grows with the version name: {} against {}",
        right_width(&short),
        right_width(&long)
    );
    long.app
        .session
        .set_last_export_for_test(Some(Ok(std::path::PathBuf::from("/a/b.tif"))));
    edit(&mut long, |d| d.film.souped = true);
    at(&mut long, 1280.0);
    assert_in_place("a 100-character version name", &long);

    // 1100: a plain photo with one version.
    let mut w = Window::new();
    make_versions(&mut w, 1);
    at(&mut w, 1100.0);
    assert_in_place("plain, one version", &w);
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
