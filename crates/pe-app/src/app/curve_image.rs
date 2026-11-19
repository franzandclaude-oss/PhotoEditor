#![allow(clippy::unwrap_used, clippy::field_reassign_with_default)]
//! The Curves tools on the image, driven through the real window with
//! pointer and key events (Task 14): the press with the on-image button,
//! the marker under the pointer, and Esc in the frame a reply comes.
use super::curve_keys::Window;
use super::*;
use crate::test_support::wait_until;
use crate::tools::CurveChannel;
use crate::worker::JobKind;

/// A place on the photo (it is fitted in the middle of the window).
const ON_PHOTO: egui::Pos2 = egui::pos2(420.0, 380.0);
/// A place that is not on it: over the tool panels.
const OFF_PHOTO: egui::Pos2 = egui::pos2(1200.0, 300.0);

fn moved(at: egui::Pos2) -> egui::Event {
    egui::Event::PointerMoved(at)
}

fn button(at: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    }
}

fn master(w: &Window) -> Vec<[f32; 2]> {
    let view = w.app.session.view();
    view.photo
        .unwrap()
        .state
        .doc()
        .tone
        .curves
        .master
        .points
        .clone()
}

fn uses(w: &Window) -> Vec<crate::tools::LiveToolUse> {
    w.app.session.view().photo.unwrap().tool_uses
}

#[test]
fn a_press_with_the_on_image_button_adds_a_point_the_panel_keeps() {
    let mut w = Window::new();
    w.app.curve_tools.on_image = true;
    w.run(vec![moved(ON_PHOTO)]);
    w.run(vec![button(ON_PHOTO, true)]);
    // The reply comes later; the button is still down.
    wait_until("the point", || {
        w.run(Vec::new());
        master(&w).len() == 3
    });
    assert_eq!(w.app.curves.editor.selected, Some(1));
    // Told to the panel: the next frames do not take it for a change from
    // outside, and the plot has the keyboard for the arrow keys.
    w.run(Vec::new());
    w.run(Vec::new());
    assert_eq!(w.app.curves.editor.selected, Some(1));
    let plot = w.app.curves.plot_id.unwrap();
    assert_eq!(w.ctx.memory(|m| m.focused()), Some(plot));
    // The release ends the press and the drag; the point stays.
    w.run(vec![button(ON_PHOTO, false)]);
    w.run(Vec::new());
    let view = w.app.session.view();
    assert!(view.photo.as_ref().unwrap().drag.is_none());
    drop(view);
    assert!(
        !uses(&w)
            .iter()
            .any(|used| matches!(used.purpose, SamplePurpose::CurvePoint { .. }))
    );
    assert_eq!(master(&w).len(), 3);
    w.app.session.act(Action::Undo, Instant::now());
    assert_eq!(master(&w).len(), 2, "the press was one undo step");
}

#[test]
fn a_press_without_the_on_image_button_does_nothing() {
    let mut w = Window::new();
    w.run(vec![moved(ON_PHOTO)]);
    w.run(vec![button(ON_PHOTO, true)]);
    w.run(vec![button(ON_PHOTO, false)]);
    for _ in 0..30 {
        w.run(Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(master(&w).len(), 2);
}

#[test]
fn the_marker_follows_the_pointer_over_the_photo_and_goes_with_it() {
    let mut w = Window::new();
    let channel = CurveChannel::Master;
    w.run(vec![moved(ON_PHOTO)]);
    wait_until("the marker's reading", || {
        w.run(Vec::new());
        w.app.curve_tools.marker_input(channel).is_some()
    });
    let reading = w.app.curve_tools.marker_input(channel).unwrap();
    assert!((0.0..=1.0).contains(&reading));
    assert!(
        uses(&w)
            .iter()
            .any(|used| used.purpose == SamplePurpose::CurveMarker(channel))
    );
    // Off the photo: no reading and no live use.
    w.run(vec![moved(OFF_PHOTO)]);
    w.run(Vec::new());
    assert_eq!(w.app.curve_tools.marker_input(channel), None);
    assert!(uses(&w).is_empty());
    // A channel picked: the use is for that channel.
    w.run(vec![moved(ON_PHOTO)]);
    w.app.curves.editor.set_channel(CurveChannel::Red);
    w.run(Vec::new());
    wait_until("the red marker", || {
        w.run(Vec::new());
        w.app.curve_tools.marker_input(CurveChannel::Red).is_some()
    });
    assert_eq!(w.app.curve_tools.marker_input(CurveChannel::Master), None);
}

#[test]
fn escape_in_the_reply_frame_cancels_a_curves_sample_before_editing() {
    let mut w = Window::new();
    let before = master(&w);
    let purpose = SamplePurpose::Eyedropper(ToolKind::Curves, Eyedropper::Black);
    let now = Instant::now();
    w.app.session.act(Action::BeginToolUse(purpose), now);
    let used = uses(&w)[0].id;
    w.jobs.hold(JobKind::Sample);
    w.app.session.act(
        Action::Sample {
            tool_use: used,
            purpose,
            level: 0,
            at: [20, 15],
        },
        now,
    );
    wait_until("the sample to reach the gate", || {
        w.jobs.waiting(JobKind::Sample) > 0
    });
    w.jobs.release(JobKind::Sample);
    // Not pumped: the window pumps the reply in the frame of Escape.
    wait_until("the reply to be queued", || {
        w.app.session.worker().results_waiting() > 0
    });
    w.run(vec![egui::Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::default(),
    }]);
    assert!(
        uses(&w)
            .iter()
            .all(|used| used.purpose.kind() == crate::tools::PurposeKind::CurveMarker)
    );
    let view = w.app.session.view();
    let curves = &view.photo.unwrap().state.doc().tone.curves;
    assert_eq!(curves.master.points, before);
    assert!(curves.red.is_identity() && curves.green.is_identity() && curves.blue.is_identity());
}
