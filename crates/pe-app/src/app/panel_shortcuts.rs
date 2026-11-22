#![allow(clippy::unwrap_used)]
//! Cmd+L, M, B, U and Cmd+Alt+Shift+B unfold their panel and scroll the
//! panel column to it (Task 19).
use super::curve_keys::Window;
use super::*;
use pe_testkit::Chan;

fn press(w: &mut Window, key: Key, modifiers: egui::Modifiers) {
    w.run(vec![egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }]);
    // The scroll glides to its place over a few tenths of a second.
    for _ in 0..90 {
        w.run(Vec::new());
    }
}

/// A short window, so the lower panels are below the bottom edge.
fn short() -> Window {
    let mut w = Window::new();
    w.size = egui::vec2(1280.0, 600.0);
    w.run(Vec::new());
    w.run(Vec::new());
    w
}

#[test]
fn cmd_m_unfolds_curves() {
    let mut w = short();
    w.app.curves.panel.open = false;
    w.run(Vec::new());
    w.run(Vec::new());
    press(&mut w, Key::M, egui::Modifiers::COMMAND);
    assert!(w.app.curves.panel.open, "Curves stayed folded");
    assert!(w.app.curves.plot_rect.is_some(), "the plot was not drawn");
}

/// The column scrolls: Curves moves up the window with Cmd+M, and Levels
/// brings it back down again with Cmd+L.
#[test]
fn cmd_m_and_cmd_l_scroll_the_column() {
    let mut w = short();
    let start = w.app.curves.plot_rect.unwrap().top();
    press(&mut w, Key::M, egui::Modifiers::COMMAND);
    let at_curves = w.app.curves.plot_rect.unwrap().top();
    assert!(
        at_curves < start - 20.0,
        "no scroll: {start} -> {at_curves}"
    );
    press(&mut w, Key::L, egui::Modifiers::COMMAND);
    let at_levels = w.app.curves.plot_rect.unwrap().top();
    assert!(
        at_levels > at_curves + 20.0,
        "no scroll back: {at_curves} -> {at_levels}"
    );
}

#[test]
fn the_colour_shortcuts_open_their_own_panel_only() {
    let mut w = short();
    let cmd = egui::Modifiers::COMMAND;
    press(&mut w, Key::B, cmd);
    assert!(w.app.balance_panel.open);
    assert!(!w.app.bw_panel.open, "Cmd+B opened Black-and-white");
    press(&mut w, Key::U, cmd);
    assert!(w.app.saturation_panel.open);
    assert!(!w.app.bw_panel.open);
    press(
        &mut w,
        Key::B,
        egui::Modifiers {
            alt: true,
            shift: true,
            ..cmd
        },
    );
    assert!(w.app.bw_panel.open, "Cmd+Alt+Shift+B did not open it");
}

#[test]
fn colour_panels_stay_folded_on_a_grey_scan_and_nothing_breaks() {
    let mut w = Window::with_scan("grey.tif", Chan::Gray);
    let cmd = egui::Modifiers::COMMAND;
    for key in [Key::B, Key::U] {
        press(&mut w, key, cmd);
    }
    press(
        &mut w,
        Key::B,
        egui::Modifiers {
            alt: true,
            shift: true,
            ..cmd
        },
    );
    assert!(!w.app.balance_panel.open);
    assert!(!w.app.saturation_panel.open);
    assert!(!w.app.bw_panel.open);
    assert!(w.app.reveal.is_none());
    // The ones a grey scan has still work.
    w.app.curves.panel.open = false;
    press(&mut w, Key::M, cmd);
    assert!(w.app.curves.panel.open);
}
