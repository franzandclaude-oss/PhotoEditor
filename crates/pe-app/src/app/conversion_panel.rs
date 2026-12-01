#![allow(clippy::unwrap_used, clippy::field_reassign_with_default)]
//! The Negative Conversion panel (stage 3, Task 10), drawn in the window and
//! used with the real pointer and keyboard, on a generated raw negative of
//! 160 x 128 (B12).
use super::curve_keys::Window;
use super::*;
use crate::panels::conversion::TITLE;
use pe_engine::{BaseFrom, Conversion, Trim};

impl Window {
    /// Where the text `what` was drawn in the last frame.
    /// A panel's title is drawn after a fold arrow, so a text that ends
    /// with `what` after a space counts too.
    pub(super) fn text(&self, what: &str) -> Option<egui::Rect> {
        let arrowed = format!(" {what}");
        let exact = self.texts.iter().find(|(t, _)| t == what);
        let titled = || self.texts.iter().find(|(t, _)| t.ends_with(&arrowed));
        exact.or_else(titled).map(|(_, r)| *r)
    }

    /// The first `what` at or below the Negative Conversion title: the
    /// panel's own button, not another panel's.
    pub(super) fn in_panel(&self, what: &str) -> egui::Rect {
        let title = self.text(TITLE).expect("the panel's title");
        self.texts
            .iter()
            .filter(|(t, r)| t == what && r.top() >= title.top() - 2.0)
            .map(|(_, r)| *r)
            .min_by(|a, b| a.top().total_cmp(&b.top()))
            .unwrap_or_else(|| panic!("{what} is not in the panel"))
    }

    /// The profile list shows the profile in use ("Auto (sRGB …)").
    fn has_profile_picker(&self) -> bool {
        self.texts.iter().any(|(t, _)| t.starts_with("Auto ("))
    }

    fn drawn(&self, what: &str) -> bool {
        self.text(what).is_some()
    }

    pub(super) fn conversion(&self) -> Conversion {
        let view = self.app.session.view();
        view.photo.unwrap().state.doc().conversion.clone().unwrap()
    }

    pub(super) fn can_undo(&self) -> bool {
        self.app.session.view().photo.unwrap().state.can_undo()
    }

    /// Frames until Auto has answered and the photo takes edits again.
    pub(super) fn settled(&mut self) {
        for _ in 0..200 {
            let waiting = self.app.session.view().photo.unwrap().working.is_some();
            self.run(Vec::new());
            if !waiting {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("Auto never answered");
    }

    /// The centre of the slider handle drawn under the label `label`.
    fn handle_under(&self, label: &str) -> egui::Pos2 {
        let at = self
            .text(label)
            .unwrap_or_else(|| panic!("{label} is not drawn"));
        *self
            .circles
            .iter()
            .filter(|c| c.y > at.top() && c.x > at.left())
            .min_by(|a, b| a.y.total_cmp(&b.y))
            .unwrap_or_else(|| panic!("no handle under {label}"))
    }

    /// A drag of a slider handle to the right and back a little, in many
    /// frames, with the real pointer.
    fn drag_handle(&mut self, label: &str, by: f32) {
        let from = self.handle_under(label);
        self.pointer(from, None);
        self.pointer(from, Some(true));
        for i in 1..=6 {
            let to = from + egui::vec2(by * i as f32 / 6.0, 0.0);
            self.pointer(to, None);
            self.run(Vec::new());
        }
        self.pointer(from + egui::vec2(by, 0.0), Some(false));
        self.run(Vec::new());
    }

    pub(super) fn click_text(&mut self, what: &str) {
        let at = self
            .text(what)
            .unwrap_or_else(|| panic!("{what} is not drawn"))
            .center();
        self.click(at);
        self.run(Vec::new());
    }

    /// A click on the panel header's on/off switch: the widget just left
    /// of the Reset button in the header row.
    pub(super) fn click_switch(&mut self) {
        let reset = self.in_panel("Reset");
        self.click(egui::pos2(reset.left() - 17.0, reset.center().y));
        self.run(Vec::new());
    }

    /// A click on the panel's own `what`.
    pub(super) fn click_in_panel(&mut self, what: &str) {
        let at = self.in_panel(what).center();
        self.click(at);
        self.run(Vec::new());
    }
}

#[test]
fn the_panel_is_there_for_raw_negatives_only() {
    let w = Window::with_raw_negative(3);
    assert!(w.drawn(TITLE), "a colour raw negative");
    let w = Window::with_raw_negative(1);
    assert!(w.drawn(TITLE), "a grey raw negative");
    let w = Window::new();
    assert!(!w.drawn(TITLE), "a developed scan");
    // A raw positive has no conversion either.
    let mut w = Window::new();
    w.app.session.act(
        Action::Edit(Box::new(|doc: &mut EditDoc| {
            doc.film.scan_type = pe_engine::ScanType::RawPositive
        })),
        Instant::now(),
    );
    w.run(Vec::new());
    assert!(!w.drawn(TITLE), "a raw positive");
}

#[test]
fn it_comes_after_film_setup() {
    let mut w = Window::with_raw_negative(3);
    // Levels folded, so every title is within the window (the Trim row,
    // Task 12, made the panel taller).
    w.app.levels_panel.open = false;
    w.run(Vec::new());
    let y = |what: &str| w.text(what).unwrap_or_else(|| panic!("{what}")).top();
    assert!(y("Film Setup") < y(TITLE));
    assert!(y(TITLE) < y("Colour Balance"));
}

#[test]
fn the_profile_picker_is_hidden_for_raw_negatives() {
    let mut w = Window::with_raw_negative(3);
    // Levels folded, so Film Setup's contents are within the window.
    w.app.levels_panel.open = false;
    w.run(Vec::new());
    w.click_text("Film Setup");
    assert!(w.drawn("Scan") && w.drawn("Film"), "Film Setup is open");
    assert!(!w.has_profile_picker());
    assert!(!w.drawn("From file…"));
    // The control: a developed scan still offers it (Film Setup open).
    let mut w = Window::new();
    w.app.levels_panel.open = false;
    w.run(Vec::new());
    w.click_text("Film Setup");
    assert!(w.has_profile_picker());
}

#[test]
fn balance_rows_are_hidden_for_a_grey_scan() {
    let w = Window::with_raw_negative(3);
    assert!(w.drawn("Shadows") && w.drawn("Highlights"));
    let w = Window::with_raw_negative(1);
    assert!(w.drawn("Exposure") && w.drawn("Contrast"));
    assert!(!w.drawn("Shadows") && !w.drawn("Highlights"));
}

#[test]
fn a_conversion_drag_is_one_undo_step() {
    let mut w = Window::with_raw_negative(3);
    assert!(!w.can_undo(), "the control: nothing to undo yet");
    let before = w.conversion();
    w.drag_handle("Exposure", 40.0);
    let after = w.conversion();
    assert!(after.exposure > 0.0, "{:?}", after.exposure);
    assert_eq!(after.contrast, before.contrast);
    assert!(w.can_undo());
    w.app.session.act(Action::Undo, Instant::now());
    assert_eq!(w.conversion(), before, "one Undo takes the whole drag back");
    assert!(!w.can_undo());
}

#[test]
fn typing_a_number_is_one_step() {
    let mut w = Window::with_raw_negative(3);
    let before = w.conversion();
    // The exposure's number box reads 0.00.
    let at = w.text("0.00").expect("the exposure number").center();
    w.click(at);
    w.run(Vec::new());
    w.type_and_enter("1.5");
    assert_eq!(w.conversion().exposure, 1.5);
    assert!(w.can_undo());
    w.app.session.act(Action::Undo, Instant::now());
    assert_eq!(w.conversion(), before);
    assert!(!w.can_undo(), "one step");
}

#[test]
fn off_shows_the_negative_and_on_brings_it_back() {
    let mut w = Window::with_raw_negative(3);
    // A tone tool is set: it stays applied while the conversion is off.
    w.app.session.act(
        Action::Edit(Box::new(|doc: &mut EditDoc| {
            doc.tone.saturation.on = true;
            doc.tone.saturation.saturation = 60.0;
        })),
        Instant::now(),
    );
    w.run(Vec::new());
    let doc_on = std::sync::Arc::clone(w.app.session.view().photo.unwrap().state.doc());
    w.click_switch();
    assert!(!w.conversion().on, "the drawn switch turned it off");
    let doc_off = std::sync::Arc::clone(w.app.session.view().photo.unwrap().state.doc());
    let view = w.app.session.view();
    let photo = view.photo.as_ref().unwrap();
    let sample = |doc: &EditDoc| photo.renderer.sample_both(doc, 0, 80, 64, 2).unwrap();
    let (on, off) = (sample(&doc_on), sample(&doc_off));
    assert_ne!(on.tone, off.tone, "off draws something else");
    assert_eq!(off.conversion, None, "off: no conversion at work");
    let mut off_plain = (*doc_off).clone();
    off_plain.tone.saturation.saturation = 0.0;
    assert_ne!(
        off.tone,
        sample(&off_plain).tone,
        "the tone tool is still applied while off"
    );
    drop(view);
    w.click_switch();
    assert!(w.conversion().on);
    assert_eq!(**w.app.session.view().photo.unwrap().state.doc(), *doc_on);
}

#[test]
fn reset_keeps_the_base_and_trim() {
    let mut w = Window::with_raw_negative(3);
    let trim = Trim {
        x0: 10,
        y0: 8,
        x1: 140,
        y1: 110,
    };
    w.app.session.act(
        Action::Edit(Box::new(move |doc: &mut EditDoc| {
            doc.geometry.trim = Some(trim);
            let c = doc.conversion.as_mut().unwrap();
            c.exposure = 1.0;
            c.contrast = 20.0;
            c.shadow_balance = [10.0, 0.0, -10.0];
            c.shadows = [0.3; 3];
        })),
        Instant::now(),
    );
    w.run(Vec::new());
    let base = (w.conversion().base, w.conversion().base_from);
    w.click_in_panel("Reset");
    let c = w.conversion();
    assert_eq!(c, Conversion::neutral(base.0, base.1));
    assert_eq!(
        w.app
            .session
            .view()
            .photo
            .unwrap()
            .state
            .doc()
            .geometry
            .trim,
        Some(trim),
        "the trim stays"
    );
}

#[test]
fn auto_again_is_one_undo_step_and_keeps_the_adjustments() {
    let mut w = Window::with_raw_negative(3);
    w.app.session.act(
        Action::Edit(Box::new(|doc: &mut EditDoc| {
            let c = doc.conversion.as_mut().unwrap();
            c.exposure = 1.0;
            c.contrast = 15.0;
            c.highlight_balance = [5.0, 0.0, 0.0];
            c.shadows = [0.6; 3];
        })),
        Instant::now(),
    );
    w.run(Vec::new());
    let before = w.conversion();
    w.click_in_panel("Auto");
    w.settled();
    let after = w.conversion();
    assert_ne!(after.shadows, before.shadows, "the points were worked out");
    assert_eq!(after.exposure, 1.0);
    assert_eq!(after.contrast, 15.0);
    assert_eq!(after.highlight_balance, [5.0, 0.0, 0.0]);
    w.app.session.act(Action::Undo, Instant::now());
    assert_eq!(w.conversion(), before, "one step");
}

#[test]
fn detect_changes_only_the_base() {
    let mut w = Window::with_raw_negative(3);
    w.app.session.act(
        Action::Edit(Box::new(|doc: &mut EditDoc| {
            let c = doc.conversion.as_mut().unwrap();
            c.base = [0.5; 3];
            c.base_from = BaseFrom::Picked;
            c.exposure = 0.5;
            c.shadows = [0.4; 3];
        })),
        Instant::now(),
    );
    w.run(Vec::new());
    let before = w.conversion();
    w.click_in_panel("Detect");
    w.settled();
    let after = w.conversion();
    assert_eq!(after.base_from, BaseFrom::Border);
    assert_ne!(after.base, before.base);
    assert_eq!(
        Conversion {
            base: before.base,
            base_from: before.base_from,
            ..after
        },
        before,
        "nothing but the base"
    );
    w.app.session.act(Action::Undo, Instant::now());
    assert_eq!(w.conversion(), before, "one step, 'detect base'");
}

#[test]
fn use_for_this_roll_writes_the_roll_setting_once() {
    let mut w = Window::with_raw_negative(3);
    let config = w.config.clone();
    let scans = w.a.parent().unwrap().to_path_buf();
    assert_eq!(w.app.session.folder_writes_asked(), 0);
    w.app.session.act(
        Action::Edit(Box::new(|doc: &mut EditDoc| {
            let c = doc.conversion.as_mut().unwrap();
            c.exposure = 0.5;
        })),
        Instant::now(),
    );
    w.run(Vec::new());
    // Sliders and edits write nothing.
    assert_eq!(w.app.session.folder_writes_asked(), 0);
    let kept = w.conversion();
    w.click_in_panel("Use for this roll");
    assert_eq!(w.app.session.folder_writes_asked(), 1, "one file write");
    crate::test_support::wait_until("the roll setting to be written", || {
        crate::export::folder_memory::load_folder_memory(&config, &scans)
            .roll
            .is_some()
    });
    let roll = crate::export::folder_memory::load_folder_memory(&config, &scans)
        .roll
        .unwrap();
    assert_eq!(
        roll.conversion,
        Conversion {
            on: true,
            ..kept.clone()
        },
        "stored on"
    );
    assert_eq!(roll.channels, 3);
    // It says so in the top bar.
    let view = w.app.session.view();
    assert!(
        view.photo
            .as_ref()
            .unwrap()
            .badges
            .iter()
            .any(|b| b == crate::notices::ROLL_SAVED_TEXT),
        "the top bar says so"
    );
    drop(view);
    // Stored on whatever the switch said: with the conversion off, too.
    w.app.session.act(
        Action::Edit(Box::new(|doc: &mut EditDoc| {
            doc.conversion.as_mut().unwrap().on = false
        })),
        Instant::now(),
    );
    w.app.session.act(Action::UseForRoll, Instant::now());
    assert_eq!(w.app.session.folder_writes_asked(), 2);
    crate::test_support::wait_until("the second write", || {
        let memory = crate::export::folder_memory::load_folder_memory(&config, &scans);
        memory.roll.is_some_and(|r| r.conversion.on)
    });
    w.app.session.act(Action::Undo, Instant::now());
    // Not an edit: the one Undo takes back the exposure edit made before.
    w.app.session.act(Action::Undo, Instant::now());
    assert!(
        w.conversion().on,
        "Undo took back the switch edit, not the roll"
    );
    while w.can_undo() {
        w.app.session.act(Action::Undo, Instant::now());
    }
    assert_eq!(
        w.conversion().exposure,
        0.0,
        "and the exposure edit before it"
    );
}

/// Waits for a histogram of the document on screen to be drawn.
fn current_graphs(w: &mut Window) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        w.run(Vec::new());
        let view = w.app.session.view();
        let photo = view.photo.as_ref().unwrap();
        let levels = photo.shown_levels_histogram().is_some_and(|s| s.current);
        let curves = photo.shown_curves_histogram().is_some_and(|s| s.current);
        drop(view);
        if levels && curves {
            return;
        }
        assert!(std::time::Instant::now() < deadline, "no histogram");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn graphs(w: &Window) -> (bool, bool) {
    let view = w.app.session.view();
    let photo = view.photo.as_ref().unwrap();
    (
        photo.shown_levels_histogram().is_some_and(|s| s.current),
        photo.shown_curves_histogram().is_some_and(|s| s.current),
    )
}

#[test]
fn a_conversion_change_makes_the_graphs_stale() {
    let mut w = Window::with_raw_negative(3);
    current_graphs(&mut w);
    w.app.session.act(
        Action::Edit(Box::new(|doc: &mut EditDoc| {
            doc.conversion.as_mut().unwrap().exposure = 1.0
        })),
        Instant::now(),
    );
    assert_eq!(graphs(&w), (false, false), "stale at once");
    current_graphs(&mut w);
    assert_eq!(graphs(&w), (true, true), "current again with new counts");
}

#[test]
fn a_trim_change_makes_the_graphs_stale() {
    let mut w = Window::with_raw_negative(3);
    current_graphs(&mut w);
    let trim = Trim {
        x0: 20,
        y0: 16,
        x1: 130,
        y1: 100,
    };
    w.app.session.act(
        Action::Edit(Box::new(move |doc: &mut EditDoc| {
            doc.geometry.trim = Some(trim)
        })),
        Instant::now(),
    );
    assert_eq!(graphs(&w), (false, false), "stale at once");
    current_graphs(&mut w);
    assert_eq!(graphs(&w), (true, true));
}

/// B15: the panel's shortcut target is offered for a raw negative only.
#[test]
fn the_panel_is_offered_for_raw_negatives_only() {
    let mut w = Window::new();
    let ctx = w.ctx.clone();
    w.app.conversion_panel.open = false;
    w.app.show_panel(&ctx, PanelTarget::Conversion);
    assert!(!w.app.conversion_panel.open, "a positive: nothing happens");
    assert!(w.app.reveal.is_none());
    let mut w = Window::with_raw_negative(3);
    w.app.conversion_panel.open = false;
    let ctx = w.ctx.clone();
    w.app.show_panel(&ctx, PanelTarget::Conversion);
    assert!(w.app.conversion_panel.open);
    assert_eq!(w.app.reveal, Some(PanelTarget::Conversion));
}

/// Call C9: while Auto works the panel says so (and is greyed).
#[test]
fn the_panel_says_so_while_auto_works() {
    use crate::panels::conversion::WORKING_TEXT;
    let mut w = Window::with_raw_negative(3);
    assert!(!w.drawn(WORKING_TEXT));
    w.jobs.hold_nth(crate::worker::JobKind::Auto, 1);
    w.click_in_panel("Auto");
    for _ in 0..50 {
        w.run(Vec::new());
        if w.jobs.reached_nth(crate::worker::JobKind::Auto, 1) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    w.run(Vec::new());
    assert!(w.drawn(WORKING_TEXT), "Auto is working");
    w.jobs.release_nth(crate::worker::JobKind::Auto, 1);
    w.settled();
    assert!(
        !w.drawn(WORKING_TEXT),
        "and it is gone when Auto has answered"
    );
}

/// A typed exposure is rounded to the nearest 0.05, not cut short.
#[test]
fn a_typed_exposure_is_rounded_to_the_nearest_step() {
    for (typed, want) in [("0.33", 0.35), ("-0.38", -0.40), ("0.37", 0.35)] {
        let mut w = Window::with_raw_negative(3);
        let at = w.text("0.00").expect("the exposure number").center();
        w.click(at);
        w.run(Vec::new());
        w.type_and_enter(typed);
        let got = w.conversion().exposure;
        assert!((got - want).abs() < 1e-5, "{typed}: {got}");
    }
}

/// Task 11, in the window: the base button shows the whole scan (the trim
/// cut the border away), a real click on the border picks the base, the
/// trimmed view comes back, and the trim is as it was.
#[test]
fn the_base_button_shows_the_whole_scan_and_a_click_on_the_border_picks_it() {
    let mut w = Window::with_raw_negative(3);
    let trim = Trim {
        x0: 40,
        y0: 40,
        x1: 120,
        y1: 110,
    };
    w.app.session.act(
        Action::Edit(Box::new(move |doc: &mut EditDoc| {
            doc.geometry.trim = Some(trim);
            let c = doc.conversion.as_mut().unwrap();
            c.base = [0.9; 3];
            c.base_from = BaseFrom::Default;
            c.make_valid();
        })),
        Instant::now(),
    );
    w.run(Vec::new());
    w.run(Vec::new());
    assert!(!w.app.viewer.shows_whole_scan());
    w.click_in_panel("Pick base");
    w.run(Vec::new());
    w.run(Vec::new());
    assert!(w.app.viewer.shows_whole_scan(), "the whole scan is on show");
    // A pixel of the left border, which the trim has cut away.
    let at = w.app.viewer.screen_of([8.5, 60.5]).expect("drawn");
    w.click(at);
    for _ in 0..200 {
        if w.conversion().base_from == BaseFrom::Picked {
            break;
        }
        w.run(Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let c = w.conversion();
    assert_eq!(c.base_from, BaseFrom::Picked);
    assert!((c.base[0] - 0.3).abs() < 0.01, "{:?}", c.base);
    w.run(Vec::new());
    w.run(Vec::new());
    assert!(!w.app.viewer.shows_whole_scan(), "the trimmed view is back");
    let view = w.app.session.view();
    let photo = view.photo.unwrap();
    assert_eq!(photo.state.doc().geometry.trim, Some(trim));
    assert!(
        photo
            .tool_uses
            .iter()
            .all(|used| !matches!(used.purpose, SamplePurpose::Conversion(_))),
        "the pick is done"
    );
}

/// Switching the Conversion panel off puts down an armed Black or White
/// eyedropper, as Levels does with its own.
#[test]
fn switching_the_panel_off_puts_the_eyedropper_down() {
    let mut w = Window::with_raw_negative(3);
    w.click_in_panel("Black");
    w.run(Vec::new());
    let armed = |w: &Window| {
        let view = w.app.session.view();
        let photo = view.photo.unwrap();
        crate::tools::conversion_dropper_in_use(&photo.tool_uses).is_some()
    };
    assert!(armed(&w), "Black is armed");
    w.click_switch();
    w.run(Vec::new());
    assert!(!w.conversion().on, "the panel is off");
    assert!(!armed(&w), "the eyedropper was put down");
}
