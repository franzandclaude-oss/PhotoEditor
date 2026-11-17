//! The clipping overlay's switch (Task 12): Alt-dragging an input black or
//! white handle shows it for as long as the drag lasts (call C9; B12), the
//! histogram's *Clip* button is one toggle, and the overlay is the window's
//! own view setting, never in the edits or the saved files.
//!
//! Each frame here is the window's own: a real egui context with a
//! scripted pointer and Alt, the real Levels panel, the window's drag
//! driver and clipping switch, and a real `Session` behind them.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use eframe::egui::{self, Event, Modifiers, Pos2, Rect, Vec2};
use pe_app::drag::DragDriver;
use pe_app::panels::levels::{LevelsChannelPick, LevelsView, levels_ui};
use pe_app::session::Action;
use pe_app::tools::{ClippingControl, escape_actions, levels_change_actions};
use pe_testkit::Chan;
use std::path::PathBuf;

/// The window's pieces that decide the overlay, and the panel they work on.
struct Rig {
    w: World,
    ctx: egui::Context,
    time: f64,
    drag: DragDriver,
    clip: ClippingControl,
    /// Where the strip of input handles is, once a frame has been drawn.
    strip: Rect,
    gray: bool,
    button_down: bool,
    /// Alt as egui last was told.
    alt_down: bool,
    /// Which strip `at` points on: the output handles' instead of the
    /// input handles'.
    output: bool,
}

impl Rig {
    fn new(gray: bool) -> (Rig, PathBuf) {
        let mut w = World::new();
        let chan = if gray { Chan::Gray } else { Chan::Rgb };
        let a = w.scan_in(&w.scans(), "a.tif", 700, 500, chan);
        w.open(&a);
        let mut rig = Rig {
            w,
            ctx: egui::Context::default(),
            time: 0.0,
            drag: DragDriver::default(),
            clip: ClippingControl::default(),
            strip: Rect::NOTHING,
            gray,
            button_down: false,
            alt_down: false,
            output: false,
        };
        // Twice: where the strips are is read back from the frame before.
        rig.frame(vec![], false);
        rig.frame(vec![], false);
        (rig, a)
    }

    /// One frame of the window's Levels panel, as `app.rs` runs it:
    /// the drag driver first, then the panel, then what it changed.
    fn frame(&mut self, mut events: Vec<Event>, alt: bool) {
        self.time += 0.05;
        let modifiers = if alt { Modifiers::ALT } else { Modifiers::NONE };
        // egui keeps the modifiers from the last it was told of.
        if alt != self.alt_down {
            events.insert(0, Event::ModifiersChanged(modifiers));
            self.alt_down = alt;
        }
        let pressed = events
            .iter()
            .any(|e| matches!(e, Event::PointerButton { pressed: true, .. }));
        let released = events
            .iter()
            .any(|e| matches!(e, Event::PointerButton { pressed: false, .. }));
        let input = egui::RawInput {
            events,
            time: Some(self.time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 400.0))),
            ..Default::default()
        };
        // Down for this frame: pressed in it, or held from before and not
        // released in it.
        let down = pressed || (self.button_down && !released);
        let open_drag = self.w.session.view().photo.and_then(|p| p.drag);
        if let Some(end) = self.drag.frame(down, pressed, open_drag) {
            self.w.act(end);
        }
        self.button_down = down;
        self.clip.begin_frame();

        let doc = (**self.w.state().doc()).clone();
        let gray = self.gray;
        let mut change = None;
        let mut strip = self.strip;
        let output = self.output;
        let full = self.ctx.run_ui(input, |ui| {
            let view = LevelsView {
                levels: &doc.tone.levels,
                pick: LevelsChannelPick::Master,
                histogram: None,
                histogram_current: true,
                gray,
                eyedropper: None,
                note: None,
            };
            // Where the strip of handles was last frame, from egui: the
            // panel's own id for it (its grab reaches 7 points past either
            // end).
            let base = ui.scope_id().with("levels_handles").with(0u8);
            let id = base.with(if output { "output" } else { "input" });
            if let Some(found) = ui.ctx().read_response(id) {
                strip = found.rect.shrink2(Vec2::new(7.0, 0.0));
            }
            change = levels_ui(ui, &view);
        });
        full.drop_without_applying_deltas();
        self.strip = strip;
        if let Some(change) = change {
            let actions = levels_change_actions(change, &mut self.drag, &mut self.clip, || {
                self.w.session.drag_token()
            });
            for action in actions {
                self.w.act(action);
            }
        }
    }

    /// The point on the strip at `pos` (0..=1 along it).
    fn at(&self, pos: f32) -> Pos2 {
        Pos2::new(
            self.strip.left() + pos * self.strip.width(),
            self.strip.center().y,
        )
    }

    fn press(&mut self, at: Pos2, alt: bool) {
        self.frame(vec![Event::PointerMoved(at)], alt);
        self.frame(
            vec![Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
            alt,
        );
    }

    fn move_to(&mut self, at: Pos2, alt: bool) {
        self.frame(vec![Event::PointerMoved(at)], alt);
    }

    fn release(&mut self, at: Pos2, alt: bool) {
        self.frame(
            vec![Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            alt,
        );
        // And the frame after it.
        self.frame(vec![], alt);
    }

    /// Esc, as the window handles it (before the panel is drawn).
    fn esc(&mut self) {
        let (drag, tool) = {
            let view = self.w.session.view();
            let photo = view.photo.unwrap();
            (photo.drag, !photo.tool_uses.is_empty())
        };
        for action in escape_actions(drag, tool) {
            self.w.act(action);
        }
    }

    fn clipping(&self) -> bool {
        self.clip.overlay().clipping
    }

    fn black(&self) -> f32 {
        self.w.state().doc().tone.levels.master.in_black
    }

    fn white(&self) -> f32 {
        self.w.state().doc().tone.levels.master.in_white
    }
}

/// Where a handle is dragged to, in steps along the strip, with a little
/// shaking in the first so the drag is taken.
fn drag_along(rig: &mut Rig, from: f32, to: f32, alt: bool) -> Vec<bool> {
    let start = rig.at(from);
    rig.press(start, alt);
    let mut seen = Vec::new();
    for i in 1..=6 {
        let pos = from + (to - from) * i as f32 / 6.0;
        let at = rig.at(pos);
        rig.move_to(at, alt);
        seen.push(rig.clipping());
    }
    seen
}

#[test]
fn alt_drag_of_an_input_handle_shows_clipping_until_the_drag_ends() {
    /// What the handle dragged is, and how to tell that the drag took it.
    #[derive(Clone, Copy, PartialEq)]
    enum Handle {
        Black,
        White,
        Grey,
        OutputBlack,
        OutputWhite,
    }
    use Handle::*;
    for (name, handle, from, to, alt) in [
        ("black", Black, 0.0, 0.3, true),
        ("white", White, 1.0, 0.7, true),
        // The grey handle sits half way at gamma 1; Alt doesn't matter.
        ("grey", Grey, 0.5, 0.6, true),
        // Nor do the output handles.
        ("output black", OutputBlack, 0.0, 0.3, true),
        ("output white", OutputWhite, 1.0, 0.7, true),
        // Without Alt, no handle shows it.
        ("black without Alt", Black, 0.0, 0.3, false),
        ("white without Alt", White, 1.0, 0.7, false),
        ("output black without Alt", OutputBlack, 0.0, 0.3, false),
    ] {
        let (mut rig, _a) = Rig::new(true);
        let output = matches!(handle, OutputBlack | OutputWhite);
        rig.output = output;
        rig.frame(vec![], false);
        assert!(!rig.clipping(), "{name}: off at the start");
        let moved = drag_along(&mut rig, from, to, alt);
        let shown = alt && matches!(handle, Black | White);
        assert!(
            moved.iter().all(|on| *on == shown),
            "{name}: while dragging {moved:?}"
        );
        // The drag really took the handle and edited the picture (so a
        // press that grabbed nothing can't pass for "never shows it").
        let master = rig.w.state().doc().tone.levels.master.clone();
        let took = match handle {
            Black => master.in_black != 0.0,
            White => master.in_white != 1.0,
            Grey => master.gamma != 1.0,
            OutputBlack => master.out_black != 0.0,
            OutputWhite => master.out_white != 1.0,
        };
        assert!(took, "{name}: the handle did not move: {master:?}");
        // Off after the drag's end, and for the frame after.
        let at = rig.at(to);
        rig.release(at, alt);
        assert!(!rig.clipping(), "{name}: still on after the release");
    }
}

#[test]
fn esc_during_an_alt_drag_turns_clipping_off_and_keeps_the_edits() {
    let (mut rig, _a) = Rig::new(true);
    let start = rig.at(0.0);
    rig.press(start, true);
    rig.move_to(rig.at(0.2), true);
    rig.move_to(rig.at(0.3), true);
    assert!(rig.clipping(), "on while dragging");
    let black = rig.black();
    assert!(black > 0.0);
    // Esc, with the button and Alt still down: off at once, and it stays
    // off while the drag is held.
    rig.esc();
    rig.move_to(rig.at(0.4), true);
    assert!(!rig.clipping(), "Esc leaves the overlay on");
    rig.move_to(rig.at(0.5), true);
    assert!(!rig.clipping());
    assert_eq!(rig.black(), black, "the held handle does nothing more");
    let at = rig.at(0.5);
    rig.release(at, true);
    assert!(!rig.clipping());
    // What the drag had done is kept, as one undo step.
    rig.w.act(Action::Undo);
    assert_eq!(rig.black(), 0.0, "the drag so far is one step");
    // A new drag is a new gesture.
    let moved = drag_along(&mut rig, 0.0, 0.3, true);
    assert!(moved.iter().all(|on| *on), "{moved:?}");
}

#[test]
fn alt_let_go_mid_drag_turns_clipping_off() {
    let (mut rig, _a) = Rig::new(true);
    let start = rig.at(0.0);
    rig.press(start, true);
    rig.move_to(rig.at(0.2), true);
    assert!(rig.clipping(), "on at the first step");
    rig.move_to(rig.at(0.25), true);
    assert!(rig.clipping());
    // Alt is let go, the pointer still: off at once.
    rig.frame(vec![], false);
    assert!(!rig.clipping(), "Alt let go");
    // Pressed again mid-drag, it comes on again.
    rig.move_to(rig.at(0.3), true);
    assert!(rig.clipping());
    rig.move_to(rig.at(0.35), false);
    assert!(!rig.clipping());
    let at = rig.at(0.35);
    rig.release(at, false);
    assert!(!rig.clipping());
}

#[test]
fn undo_or_a_switch_during_an_alt_drag_turns_clipping_off() {
    type End = fn(&mut Rig);
    let ends: [(&str, End); 3] = [
        ("Undo", |rig| rig.w.act(Action::Undo)),
        ("Redo", |rig| rig.w.act(Action::Redo)),
        ("SwitchVersion", |rig| {
            rig.w.act(Action::AddVersion("Two".into()));
            rig.w.act(Action::SwitchVersion(0));
        }),
    ];
    for (name, end) in ends {
        let (mut rig, _a) = Rig::new(true);
        // Something to undo and redo behind the drag.
        rig.w.act(Action::Edit(Box::new(|doc| {
            doc.tone.levels.master.gamma = 1.3
        })));
        let start = rig.at(0.0);
        rig.press(start, true);
        rig.move_to(rig.at(0.2), true);
        assert!(rig.clipping(), "{name}: on while dragging");
        end(&mut rig);
        // The button is still down and Alt still held.
        rig.move_to(rig.at(0.3), true);
        assert!(!rig.clipping(), "{name}: still on after it");
        rig.move_to(rig.at(0.4), true);
        assert!(!rig.clipping(), "{name}: back on while the button is held");
        let at = rig.at(0.4);
        rig.release(at, true);
        assert!(!rig.clipping(), "{name}");
        // A new drag is a new gesture: it can show it again.
        // (From where the black handle is now: an Undo put it back, a
        // Redo with nothing to redo left it where the drag had got to.)
        let from = rig.black();
        let moved = drag_along(&mut rig, from, from + 0.1, true);
        assert!(
            moved.iter().all(|on| *on),
            "{name}: the next drag, {moved:?}"
        );
    }
}

#[test]
fn the_clip_button_is_one_toggle_apart_from_alt() {
    let (mut rig, _a) = Rig::new(true);
    assert!(!rig.clipping());
    rig.clip.set_toggle(true);
    assert!(rig.clipping());
    // A drag with and without Alt doesn't turn it off, and it stays after.
    let moved = drag_along(&mut rig, 0.0, 0.3, false);
    assert!(moved.iter().all(|on| *on));
    let at = rig.at(0.3);
    rig.release(at, false);
    assert!(rig.clipping(), "the toggle outlives a drag");
    rig.clip.set_toggle(false);
    assert!(!rig.clipping());
    // Alt-drag with the toggle on: still on after the drag, as the toggle.
    rig.clip.set_toggle(true);
    let moved = drag_along(&mut rig, 0.3, 0.1, true);
    assert!(moved.iter().all(|on| *on));
    let at = rig.at(0.1);
    rig.release(at, true);
    assert!(rig.clipping());
}

#[test]
fn the_overlay_is_not_in_the_edits_or_the_saved_files() {
    // The same drag with Alt and without it, in two apps: the same edits,
    // saved the same, and nothing about an overlay in either.
    let mut docs = Vec::new();
    for alt in [true, false] {
        let (mut rig, a) = Rig::new(true);
        let moved = drag_along(&mut rig, 0.0, 0.3, alt);
        assert!(moved.iter().all(|on| *on == alt));
        let at = rig.at(0.3);
        rig.release(at, alt);
        rig.w.save();
        let stored = common::stored(&a).current_doc().clone();
        let text = serde_json::to_string(&stored).unwrap();
        assert!(!text.to_lowercase().contains("clip"), "{text}");
        docs.push(stored);
    }
    assert_eq!(docs[0], docs[1], "an Alt drag edits what a drag edits");
}
