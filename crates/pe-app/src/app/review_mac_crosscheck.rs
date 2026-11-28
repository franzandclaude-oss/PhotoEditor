//! Independent cross-check of C-1 in the supplied Mac stage review.
#![allow(clippy::unwrap_used)]
use super::curve_keys::Window;
use super::*;

fn pointer(at: egui::Pos2, pressed: Option<bool>) -> Vec<egui::Event> {
    let mut events = vec![egui::Event::PointerMoved(at)];
    if let Some(pressed) = pressed {
        events.push(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    events
}
fn key(key: Key) -> Vec<egui::Event> {
    vec![egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]
}

#[test]
fn a_typed_output_is_not_put_on_the_next_point_clicked() {
    let mut w = Window::new();
    let s = |v: f32| v / 255.0;
    let set = vec![
        [0.0, 0.0],
        [s(64.0), s(128.0)],
        [s(192.0), s(128.0)],
        [1.0, 1.0],
    ];
    let pts = set.clone();
    w.app.session.act(
        Action::Edit(Box::new(move |d: &mut EditDoc| {
            d.tone.curves.master.points = pts
        })),
        Instant::now(),
    );
    w.run(Vec::new());
    w.run(Vec::new());
    let rect = w.app.curves.plot_rect.unwrap();
    let at = |p: [f32; 2]| {
        egui::pos2(
            rect.left() + p[0] * rect.width(),
            rect.bottom() - p[1] * rect.height(),
        )
    };
    for pressed in [None, Some(true), Some(false)] {
        w.run(pointer(at(set[1]), pressed));
    }
    w.run(Vec::new());
    assert_eq!(w.app.curves.editor.selected, Some(1));
    w.run(key(Key::Tab));
    w.run(Vec::new());
    assert_eq!(
        w.ctx.memory(|m| m.focused()),
        w.app.curves.input_field,
        "first Tab focuses Input"
    );
    w.run(key(Key::Tab));
    w.run(Vec::new());
    assert!(w.ctx.text_edit_focused(), "second Tab focuses a text field");
    assert_ne!(
        w.ctx.memory(|m| m.focused()),
        w.app.curves.input_field,
        "second Tab leaves Input for Output"
    );
    w.run(vec![egui::Event::Text("200".into())]);
    w.run(Vec::new());
    for pressed in [None, Some(true), Some(false)] {
        w.run(pointer(at(set[2]), pressed));
    }
    w.run(Vec::new());
    let after = w
        .app
        .session
        .view()
        .photo
        .unwrap()
        .state
        .doc()
        .tone
        .curves
        .master
        .points
        .clone();
    eprintln!(
        "point A output: {} -> {}, point B output: {} -> {} (0..255)",
        set[1][1] * 255.0,
        after[1][1] * 255.0,
        set[2][1] * 255.0,
        after[2][1] * 255.0
    );
    assert_eq!(
        after[2], set[2],
        "point B was changed by the number typed for A"
    );
}
