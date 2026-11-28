#![allow(clippy::unwrap_used)]
//! Enter in the version dialogs' name field does what their button does
//! (the PC's Task 19 hand check: it did nothing, since stage 1).
use super::curve_keys::Window;
use super::*;

fn enter(w: &mut Window) {
    for pressed in [true, false] {
        w.run(vec![egui::Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        }]);
    }
    w.run(Vec::new());
}

fn names(w: &Window) -> Vec<String> {
    let view = w.app.session.view();
    let state = &view.photo.as_ref().unwrap().state;
    state
        .version_names()
        .iter()
        .map(|n| n.to_string())
        .collect()
}

#[test]
fn enter_makes_the_new_version() {
    let mut w = Window::new();
    w.app.version_dialog = Some(VersionDialog::New("Warmer".to_string()));
    w.run(Vec::new());
    w.run(Vec::new());
    enter(&mut w);
    assert!(w.app.version_dialog.is_none(), "the window is still open");
    assert_eq!(names(&w).last().map(String::as_str), Some("Warmer"));
}

#[test]
fn enter_renames_the_version() {
    let mut w = Window::new();
    w.app.version_dialog = Some(VersionDialog::Rename(0, "Final".to_string()));
    w.run(Vec::new());
    w.run(Vec::new());
    enter(&mut w);
    assert!(w.app.version_dialog.is_none(), "the window is still open");
    assert_eq!(names(&w)[0], "Final");
}
