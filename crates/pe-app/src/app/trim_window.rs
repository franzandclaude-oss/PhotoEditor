#![allow(clippy::unwrap_used, clippy::field_reassign_with_default)]
//! The trim on the image (stage 3, Task 12), in the window, with the real
//! pointer and keyboard, on a generated raw negative of 160 x 128 (B12).
use super::curve_keys::Window;
use super::*;
use crate::tools::LiveToolUse;
use pe_engine::Trim;

const SAVED: Trim = Trim {
    x0: 10,
    y0: 20,
    x1: 100,
    y1: 110,
};

const TRIM: &str = "Trim\u{2026}";

impl Window {
    fn doc(&self) -> EditDoc {
        (**self.app.session.view().photo.unwrap().state.doc()).clone()
    }

    fn trim(&self) -> Option<Trim> {
        self.doc().geometry.trim
    }

    fn set_trim(&mut self, trim: Trim) {
        self.app.session.act(
            Action::Edit(Box::new(move |doc: &mut EditDoc| {
                doc.geometry.trim = Some(trim)
            })),
            Instant::now(),
        );
        self.run(Vec::new());
        self.run(Vec::new());
    }

    fn uses(&self) -> Vec<LiveToolUse> {
        self.app.session.view().photo.unwrap().tool_uses
    }

    fn trimming(&self) -> bool {
        self.uses().iter().any(|u| u.purpose == SamplePurpose::Trim)
    }

    /// The *Trim…* button, with the frames the viewer needs to fit the
    /// whole scan.
    fn start_trim(&mut self) {
        self.click_in_panel(TRIM);
        for _ in 0..4 {
            self.run(Vec::new());
        }
        assert!(self.trimming(), "the trim tool started");
    }

    /// The place on screen of a point of the seen whole scan.
    fn at(&self, x: f32, y: f32) -> egui::Pos2 {
        self.app.viewer.screen_of([x, y]).expect("drawn")
    }

    /// A press at `from`, a drag to `to` in several frames, a release.
    fn drag(&mut self, from: egui::Pos2, to: egui::Pos2) {
        self.pointer(from, None);
        self.pointer(from, Some(true));
        for i in 1..=6 {
            self.pointer(from + (to - from) * (i as f32 / 6.0), None);
        }
        self.pointer(to, Some(false));
        self.run(Vec::new());
    }

    fn enter(&mut self) {
        self.press(Key::Enter, false);
        self.run(Vec::new());
    }

    fn escape(&mut self) {
        self.press(Key::Escape, false);
        self.run(Vec::new());
    }

    fn current_photo(&self) -> PathBuf {
        self.app
            .session
            .view()
            .photo
            .unwrap()
            .state
            .scan_path
            .clone()
    }

    /// Frames until the view is sharp.
    fn sharp(&mut self) {
        for _ in 0..400 {
            self.run(Vec::new());
            if self.app.viewer.sharp() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the view never went sharp");
    }
}

/// A window with the saved trim and the tool started.
fn trimming() -> Window {
    let mut w = Window::with_raw_negative(3);
    w.set_trim(SAVED);
    w.start_trim();
    w
}

#[test]
fn the_whole_scan_shows_while_trimming() {
    let mut w = Window::with_raw_negative(3);
    w.set_trim(SAVED);
    assert!(!w.app.viewer.shows_whole_scan());
    w.start_trim();
    assert!(w.app.viewer.shows_whole_scan(), "the whole scan is on show");
    // The scan's own corner is on screen, which the trimmed view hides.
    let corner = w.at(0.0, 0.0);
    let other = w.at(160.0, 128.0);
    assert!(other.x > corner.x && other.y > corner.y);
    assert_eq!(w.trim(), Some(SAVED), "the saved trim is untouched");
    w.escape();
    w.run(Vec::new());
    assert!(!w.app.viewer.shows_whole_scan(), "the trimmed view is back");
}

#[test]
fn the_whole_scan_view_goes_sharp_and_stays() {
    let mut w = trimming();
    w.sharp();
    let (generation, zoom, corner) = (
        w.app.viewer.generation(),
        w.app.viewer.zoom(),
        w.at(0.0, 0.0),
    );
    for _ in 0..20 {
        w.run(Vec::new());
    }
    assert!(w.app.viewer.sharp());
    assert_eq!(w.app.viewer.generation(), generation, "nothing redrawn");
    // A whole drag of a handle changes nothing about the view either: no
    // refit, no redraw.
    let from = w.at(10.0, 64.0);
    let to = w.at(30.0, 64.0);
    w.drag(from, to);
    assert!(w.app.viewer.sharp());
    assert_eq!(w.app.viewer.generation(), generation, "still the same");
    assert_eq!(w.app.viewer.zoom(), zoom);
    assert_eq!(w.at(0.0, 0.0), corner, "the picture did not move");
    // And the handle did move, so the stillness is not for want of a drag.
    w.enter();
    assert_eq!(w.trim(), Some(Trim { x0: 30, ..SAVED }));
}

#[test]
fn enter_commits_one_step() {
    let mut w = trimming();
    let before = w.doc();
    // The left edge from 10 to 30.
    w.drag(w.at(10.0, 64.0), w.at(30.0, 64.0));
    assert_eq!(w.trim(), Some(SAVED), "nothing is saved until Enter");
    w.enter();
    let want = Trim { x0: 30, ..SAVED };
    assert_eq!(w.trim(), Some(want));
    assert!(!w.trimming(), "the tool is done");
    assert!(!w.app.viewer.shows_whole_scan());
    // One undo step takes it back to what it was.
    w.app.session.act(Action::Undo, Instant::now());
    assert_eq!(w.doc(), before);
}

#[test]
fn the_done_button_commits_too() {
    let mut w = trimming();
    w.drag(w.at(100.0, 64.0), w.at(80.0, 64.0));
    w.click_in_panel("Done");
    assert_eq!(w.trim(), Some(Trim { x1: 80, ..SAVED }));
    assert!(!w.trimming());
}

#[test]
fn no_trim_takes_it_off_in_one_step() {
    let mut w = trimming();
    w.click_in_panel("No trim");
    assert_eq!(w.trim(), Some(SAVED), "held until it is committed");
    assert!(w.trimming(), "the tool stays up");
    w.enter();
    assert_eq!(w.trim(), None);
    w.app.session.act(Action::Undo, Instant::now());
    assert_eq!(w.trim(), Some(SAVED));
}

#[test]
fn leaving_the_handles_at_the_edges_saves_no_trim() {
    let mut w = Window::with_raw_negative(3);
    let before = w.doc();
    let could_undo = w.can_undo();
    w.start_trim();
    w.enter();
    assert!(!w.trimming());
    assert_eq!(w.doc(), before, "no trim yet, none made, no step");
    assert_eq!(w.can_undo(), could_undo, "no undo step was added");
}

#[test]
fn enter_in_a_text_field_does_not_commit() {
    let mut w = trimming();
    w.drag(w.at(10.0, 64.0), w.at(30.0, 64.0));
    let at = w.text("0.00").expect("the exposure number").center();
    w.click(at);
    w.run(Vec::new());
    w.type_and_enter("0.30");
    assert!(w.trimming(), "Enter went to the field");
    assert_eq!(w.trim(), Some(SAVED));
    assert!(
        (w.conversion().exposure - 0.30).abs() < 1e-5,
        "the field took it"
    );
    // With nothing typing, Enter does commit.
    w.run(Vec::new());
    w.enter();
    assert_eq!(w.trim(), Some(Trim { x0: 30, ..SAVED }));
}

#[test]
fn esc_changes_nothing() {
    let mut w = trimming();
    let before = w.doc();
    w.drag(w.at(10.0, 64.0), w.at(30.0, 64.0));
    w.escape();
    assert!(!w.trimming());
    assert_eq!(w.doc(), before);
    assert!(!w.app.viewer.shows_whole_scan());
    // And Enter now has nothing to commit.
    w.enter();
    assert_eq!(w.doc(), before);
}

#[test]
fn undo_while_trimming_ends_the_tool_without_committing() {
    let mut w = Window::with_raw_negative(3);
    w.app.session.act(
        Action::Edit(Box::new(|doc: &mut EditDoc| {
            doc.conversion.as_mut().unwrap().exposure = 0.5
        })),
        Instant::now(),
    );
    w.set_trim(SAVED);
    w.start_trim();
    w.drag(w.at(10.0, 64.0), w.at(30.0, 64.0));
    w.app.session.act(Action::Undo, Instant::now());
    w.run(Vec::new());
    assert!(!w.trimming(), "Undo ended the tool");
    assert_eq!(
        w.trim(),
        None,
        "the trim edit was undone, the held one not made"
    );
    w.enter();
    assert_eq!(w.trim(), None, "nothing left to commit");
    // Redo too.
    let mut w = trimming();
    w.drag(w.at(10.0, 64.0), w.at(30.0, 64.0));
    w.app.session.act(Action::Undo, Instant::now());
    w.app.session.act(Action::Redo, Instant::now());
    w.run(Vec::new());
    assert!(!w.trimming());
    assert_eq!(w.trim(), Some(SAVED));
}

#[test]
fn a_switch_while_trimming_changes_nothing() {
    let mut w = trimming();
    let before = w.doc();
    w.drag(w.at(10.0, 64.0), w.at(30.0, 64.0));
    let a = w.current_photo();
    let b = w
        .app
        .strip
        .scans()
        .iter()
        .find(|p| **p != a)
        .cloned()
        .unwrap();
    w.app.open(b.clone());
    for _ in 0..200 {
        w.run(Vec::new());
        if w.current_photo() == b {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(w.current_photo(), b);
    w.run(Vec::new());
    assert!(!w.trimming());
    w.enter();
    assert_eq!(w.trim(), None, "the other photo has no trim");
    // And the first photo was not trimmed either.
    w.app.open(a.clone());
    for _ in 0..200 {
        w.run(Vec::new());
        if w.current_photo() == a {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(w.current_photo(), a);
    assert_eq!(w.doc().geometry.trim, before.geometry.trim);
}

#[test]
fn split_view_closes_while_trimming() {
    let mut w = Window::with_raw_negative(3);
    w.set_trim(SAVED);
    let split = |w: &mut Window| {
        w.run(vec![egui::Event::Key {
            key: Key::Pipe,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::SHIFT,
        }]);
        w.run(Vec::new());
    };
    split(&mut w);
    assert!(w.app.viewer.split(), "the control: it opens");
    w.start_trim();
    assert!(!w.app.viewer.split(), "closed while trimming");
    split(&mut w);
    assert!(!w.app.viewer.split(), "and it does not open again");
    // `\` held does nothing.
    w.run(vec![egui::Event::Key {
        key: Key::Backslash,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    w.run(Vec::new());
    assert!(!w.app.viewer.shows_before(), "no before picture");
    assert!(w.app.viewer.shows_whole_scan());
}

#[test]
fn space_drag_pans_over_a_handle() {
    let mut w = trimming();
    w.sharp();
    let corner = w.at(0.0, 0.0);
    let from = w.at(10.0, 64.0);
    let to = from + egui::vec2(40.0, 25.0);
    let space = |pressed| egui::Event::Key {
        key: Key::Space,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    w.run(vec![space(true)]);
    w.drag(from, to);
    w.run(vec![space(false)]);
    assert_eq!(w.trim(), Some(SAVED));
    let moved = w.at(0.0, 0.0);
    assert!(
        (moved.x - corner.x - 40.0).abs() < 1.5 && (moved.y - corner.y - 25.0).abs() < 1.5,
        "the picture panned: {corner:?} to {moved:?}"
    );
    // The handle was never moved: committing keeps the trim.
    w.enter();
    assert_eq!(w.trim(), Some(SAVED));
}

#[test]
fn a_middle_drag_pans_over_a_handle() {
    let mut w = trimming();
    w.sharp();
    let corner = w.at(0.0, 0.0);
    let from = w.at(10.0, 64.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Middle,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    w.pointer(from, None);
    w.run(vec![button(from, true)]);
    for i in 1..=4 {
        w.pointer(from + egui::vec2(10.0 * i as f32, 0.0), None);
    }
    w.run(vec![button(from + egui::vec2(40.0, 0.0), false)]);
    assert_ne!(w.at(0.0, 0.0), corner, "it panned");
    w.enter();
    assert_eq!(w.trim(), Some(SAVED), "and the handle stayed");
}

#[test]
fn handles_work_on_a_turned_photo() {
    let mut w = Window::with_raw_negative(3);
    w.app.session.act(
        Action::Edit(Box::new(|doc: &mut EditDoc| {
            doc.geometry = doc.geometry.rotate_cw()
        })),
        Instant::now(),
    );
    w.set_trim(SAVED);
    w.start_trim();
    // Seen turned a quarter, the scan is 128 wide and 160 high, and the
    // trim is seen as [18, 10] to [108, 100]: its right edge is x = 108.
    w.drag(w.at(108.0, 55.0), w.at(90.0, 55.0));
    w.enter();
    // Seen x = 90 is the unturned y = 128 - 90 = 38, kept unturned.
    assert_eq!(w.trim(), Some(Trim { y0: 38, ..SAVED }));
    // And a bottom edge seen at 100 is the unturned x1 = 100 - ... : the
    // seen y is the unturned x.
    w.start_trim();
    w.drag(w.at(60.0, 100.0), w.at(60.0, 80.0));
    w.enter();
    assert_eq!(
        w.trim(),
        Some(Trim {
            y0: 38,
            x1: 80,
            ..SAVED
        })
    );
}

#[test]
fn a_dragged_handle_stays_inside_the_scan_and_at_least_64() {
    let mut w = trimming();
    // The right edge far out to the right of the picture, and the bottom
    // far below: stopped at the scan.
    w.drag(
        w.at(100.0, 64.0),
        w.at(100.0, 64.0) + egui::vec2(400.0, 0.0),
    );
    w.drag(
        w.at(60.0, 110.0),
        w.at(60.0, 110.0) + egui::vec2(0.0, 300.0),
    );
    w.enter();
    assert_eq!(
        w.trim(),
        Some(Trim {
            x1: 160,
            y1: 128,
            ..SAVED
        })
    );
    // Squeezed far past the opposite edge: 64 stay.
    w.start_trim();
    w.drag(w.at(10.0, 70.0), w.at(10.0, 70.0) + egui::vec2(900.0, 0.0));
    w.enter();
    let t = w.trim().unwrap();
    assert_eq!((t.x0, t.x1), (96, 160));
    w.start_trim();
    w.drag(
        w.at(96.0, 20.0),
        w.at(96.0, 20.0) + egui::vec2(-2000.0, 0.0),
    );
    w.enter();
    assert_eq!(w.trim().map(|t| t.x0), Some(0));
}

#[test]
fn arrows_while_trimming_do_not_change_photo() {
    let mut w = trimming();
    let a = w.current_photo();
    // A button just clicked has the keyboard, which alone stops the
    // arrows: let it go, so the tool is what is tested.
    let drop_focus = |w: &mut Window| {
        if let Some(id) = w.ctx.memory(|m| m.focused()) {
            w.ctx.memory_mut(|m| m.surrender_focus(id));
        }
    };
    drop_focus(&mut w);
    w.press(Key::ArrowRight, false);
    w.press(Key::ArrowLeft, false);
    w.press(Key::ArrowRight, true);
    assert_eq!(w.current_photo(), a);
    assert!(w.trimming());
    // The control: with the tool put down, the arrows step.
    w.escape();
    drop_focus(&mut w);
    // The raw negative is the last in the folder: left steps.
    w.press(Key::ArrowLeft, false);
    for _ in 0..200 {
        w.run(Vec::new());
        if w.current_photo() != a {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_ne!(w.current_photo(), a, "it steps when the tool is down");
}

#[test]
fn another_tool_or_closing_the_panel_puts_the_trim_down() {
    let mut w = trimming();
    w.click_in_panel("Black");
    assert!(!w.trimming(), "an eyedropper ended it");
    w.start_trim();
    w.click_in_panel("Pick base");
    assert!(!w.trimming(), "so did the base pick");
    w.escape();
    w.start_trim();
    let title = w.text(crate::panels::conversion::TITLE).unwrap().center();
    w.click(title);
    w.run(Vec::new());
    assert!(!w.app.conversion_panel.open, "the panel folded");
    assert!(!w.trimming(), "closing the panel ended it");
    assert_eq!(w.trim(), Some(SAVED));
}

/// A raw positive, with Film Setup unfolded (Levels folded, so it is
/// within the window).
fn raw_positive() -> Window {
    let mut w = Window::with_raw_negative(3);
    w.app.session.act(
        Action::Edit(Box::new(|doc: &mut EditDoc| {
            doc.film.scan_type = pe_engine::ScanType::RawPositive
        })),
        Instant::now(),
    );
    w.app.levels_panel.open = false;
    w.run(Vec::new());
    w.run(Vec::new());
    w.click_text("Film Setup");
    w.run(Vec::new());
    w
}

#[test]
fn a_raw_positive_is_trimmed_from_film_setup() {
    let mut w = raw_positive();
    let before = w.doc();
    let could_undo = w.can_undo();
    w.click_text(TRIM);
    for _ in 0..4 {
        w.run(Vec::new());
    }
    assert!(w.trimming(), "the tool started from Film Setup");
    assert!(w.app.viewer.shows_whole_scan());
    // No trim yet: the handles start at the scan's edges.
    w.drag(w.at(0.0, 64.0), w.at(20.0, 64.0));
    w.click_text("Done");
    let want = Trim {
        x0: 20,
        y0: 0,
        x1: 160,
        y1: 128,
    };
    assert_eq!(w.trim(), Some(want));
    assert!(!w.trimming());
    w.app.session.act(Action::Undo, Instant::now());
    assert_eq!(w.doc(), before, "one undo step");
    assert_eq!(w.can_undo(), could_undo);
}

#[test]
fn closing_film_setup_puts_the_trim_down_without_committing() {
    let mut w = raw_positive();
    w.click_text(TRIM);
    for _ in 0..4 {
        w.run(Vec::new());
    }
    assert!(w.trimming());
    w.drag(w.at(0.0, 64.0), w.at(20.0, 64.0));
    w.click_text("Film Setup");
    // The panel folds over a few frames.
    for _ in 0..30 {
        w.run(Vec::new());
    }
    assert!(!w.trimming(), "folding Film Setup ended it");
    assert_eq!(w.trim(), None, "nothing was committed");
    w.enter();
    assert_eq!(w.trim(), None);
}

#[test]
fn no_trim_tool_on_a_developed_scan() {
    let mut w = Window::with_raw_negative(3);
    w.app.session.act(
        Action::Edit(Box::new(|doc: &mut EditDoc| {
            doc.film.scan_type = pe_engine::ScanType::DevelopedPositive
        })),
        Instant::now(),
    );
    w.app.levels_panel.open = false;
    w.run(Vec::new());
    w.run(Vec::new());
    w.click_text("Film Setup");
    w.run(Vec::new());
    assert!(
        w.text("Colour profile of the scan").is_some(),
        "Film Setup is open"
    );
    assert!(w.text(TRIM).is_none(), "no Trim… row for a developed scan");
    w.app
        .session
        .act(Action::BeginToolUse(SamplePurpose::Trim), Instant::now());
    assert!(!w.trimming(), "the session turns it away");
}

#[test]
fn pressing_space_mid_drag_does_not_make_the_handle_jump() {
    let mut w = trimming();
    let from = w.at(10.0, 64.0);
    w.pointer(from, None);
    w.pointer(from, Some(true));
    w.pointer(w.at(30.0, 64.0), None);
    let space = |pressed| egui::Event::Key {
        key: Key::Space,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    w.run(vec![space(true)]);
    w.pointer(w.at(60.0, 64.0), None);
    w.run(vec![space(false)]);
    w.pointer(w.at(90.0, 64.0), None);
    w.pointer(w.at(90.0, 64.0), Some(false));
    w.enter();
    assert_eq!(
        w.trim(),
        Some(Trim { x0: 30, ..SAVED }),
        "the handle stayed where it was when Space went down"
    );
}

#[test]
fn switching_the_conversion_off_puts_the_trim_down_without_committing() {
    let mut w = trimming();
    w.drag(w.at(10.0, 64.0), w.at(30.0, 64.0));
    let steps = w.doc();
    w.click_switch();
    w.run(Vec::new());
    assert!(!w.conversion().on, "the panel is off");
    assert!(!w.trimming(), "the trim tool was put down");
    assert!(!w.app.viewer.shows_whole_scan(), "the trimmed view is back");
    assert_eq!(w.trim(), Some(SAVED), "the held trim was not committed");
    // The switch was the only edit: one Undo puts the document back.
    w.app.session.act(Action::Undo, Instant::now());
    assert_eq!(w.doc(), steps);
}

/// A click with the film base eyedropper that is not on the picture says
/// so, and the eyedropper stays armed (it used to be dropped silently).
#[test]
fn a_base_click_off_the_picture_says_so() {
    let mut w = Window::with_raw_negative(3);
    w.click_in_panel("Pick base");
    for _ in 0..3 {
        w.run(Vec::new());
    }
    let off = w.at(0.0, 64.0) - egui::vec2(20.0, 0.0);
    w.click(off);
    w.run(Vec::new());
    assert_eq!(
        w.app.session.view().refusal,
        Some(crate::session::Refusal::Dropper(crate::tools::OFF_PICTURE))
    );
    let view = w.app.session.view();
    let armed = crate::tools::conversion_dropper_in_use(&view.photo.unwrap().tool_uses);
    assert!(armed.is_some(), "still armed, for another try");
}
