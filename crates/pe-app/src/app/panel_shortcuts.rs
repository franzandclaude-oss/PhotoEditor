#![allow(clippy::unwrap_used)]
//! Cmd+L, M, B, U and Cmd+Alt+Shift+B unfold their panel and scroll the
//! panel column to it (Task 19); pressed again once it is on show, they
//! fold it.
use super::curve_keys::Window;
use super::*;
use pe_testkit::Chan;

/// Presses and lets go of `key`, as a keyboard does: a press of a key egui
/// still has down counts as a repeat, which a panel shortcut ignores.
fn press(w: &mut Window, key: Key, modifiers: egui::Modifiers) {
    let event = |pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    };
    w.run(vec![event(true)]);
    w.run(vec![event(false)]);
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

fn is_open(app: &PhotoEditorApp, target: PanelTarget) -> bool {
    match target {
        PanelTarget::Levels => app.levels_panel.open,
        PanelTarget::Curves => app.curves.panel.open,
        PanelTarget::ColourBalance => app.balance_panel.open,
        PanelTarget::Saturation => app.saturation_panel.open,
        PanelTarget::BlackAndWhite => app.bw_panel.open,
        PanelTarget::Conversion => app.conversion_panel.open,
    }
}

/// A second press folds the panel, as a click on its title would.
#[test]
fn cmd_m_twice_folds_curves() {
    let mut w = short();
    w.app.curves.panel.open = false;
    w.run(Vec::new());
    w.run(Vec::new());
    press(&mut w, Key::M, egui::Modifiers::COMMAND);
    assert!(w.app.curves.panel.open, "the first press did not unfold it");
    press(&mut w, Key::M, egui::Modifiers::COMMAND);
    assert!(!w.app.curves.panel.open, "the second press did not fold it");
    assert!(w.app.reveal.is_none(), "a fold should not ask for a scroll");
}

/// Curves is open with its title on show but most of it below the bottom
/// edge: the press brings it into view and leaves it open; the next one,
/// now it can be seen, folds it.
#[test]
fn cmd_m_on_an_open_curves_scrolled_away_scrolls_to_it() {
    let mut w = short();
    assert!(w.app.curves.panel.open);
    let start = w.app.curves.plot_rect.unwrap().top();
    press(&mut w, Key::M, egui::Modifiers::COMMAND);
    assert!(w.app.curves.panel.open, "it was folded out of sight");
    let at_curves = w.app.curves.plot_rect.unwrap().top();
    assert!(
        at_curves < start - 20.0,
        "no scroll: {start} -> {at_curves}"
    );
    press(&mut w, Key::M, egui::Modifiers::COMMAND);
    assert!(!w.app.curves.panel.open, "now in view, it should fold");
}

/// The same for Levels, which is at the top: scrolled away by Curves, it
/// is brought back first and folded by the next press.
#[test]
fn cmd_l_on_an_open_levels_scrolled_away_scrolls_to_it() {
    let mut w = short();
    press(&mut w, Key::M, egui::Modifiers::COMMAND);
    press(&mut w, Key::L, egui::Modifiers::COMMAND);
    assert!(w.app.levels_panel.open, "it was folded out of sight");
    press(&mut w, Key::L, egui::Modifiers::COMMAND);
    assert!(!w.app.levels_panel.open);
}

#[test]
fn all_five_panels_fold_on_a_second_press() {
    let cmd = egui::Modifiers::COMMAND;
    let bw = egui::Modifiers {
        alt: true,
        shift: true,
        ..cmd
    };
    for (target, key, modifiers) in [
        (PanelTarget::Levels, Key::L, cmd),
        (PanelTarget::Curves, Key::M, cmd),
        (PanelTarget::ColourBalance, Key::B, cmd),
        (PanelTarget::Saturation, Key::U, cmd),
        (PanelTarget::BlackAndWhite, Key::B, bw),
    ] {
        let mut w = short();
        w.app.levels_panel.open = false;
        w.app.curves.panel.open = false;
        w.app.balance_panel.open = false;
        w.app.saturation_panel.open = false;
        w.app.bw_panel.open = false;
        w.run(Vec::new());
        w.run(Vec::new());
        press(&mut w, key, modifiers);
        assert!(is_open(&w.app, target), "{target:?}: first press");
        press(&mut w, key, modifiers);
        assert!(!is_open(&w.app, target), "{target:?}: second press");
        press(&mut w, key, modifiers);
        assert!(is_open(&w.app, target), "{target:?}: third press");
    }
}

/// In a window too short for all of Curves, the press scrolls its title to
/// the top, where it fills the column; that counts as on show, so the next
/// press folds it.
#[test]
fn a_curves_taller_than_the_column_folds_after_the_scroll() {
    let mut w = Window::new();
    w.size = egui::vec2(1280.0, 350.0);
    w.run(Vec::new());
    w.run(Vec::new());
    assert!(w.app.curves.panel.open);
    press(&mut w, Key::M, egui::Modifiers::COMMAND);
    assert!(w.app.curves.panel.open, "it was folded before it was shown");
    press(&mut w, Key::M, egui::Modifiers::COMMAND);
    assert!(
        !w.app.curves.panel.open,
        "filling the column, it should fold"
    );
}

/// A short window with a converted generated raw negative of `channels`
/// channels open.
fn short_negative(channels: u8) -> Window {
    let mut w = Window::with_raw_negative(channels);
    w.size = egui::vec2(1280.0, 600.0);
    w.run(Vec::new());
    w.run(Vec::new());
    w
}

fn cmd_shift() -> egui::Modifiers {
    egui::Modifiers {
        shift: true,
        ..egui::Modifiers::COMMAND
    }
}

/// Cmd/Ctrl+Shift+N opens Negative Conversion on a raw negative, colour or
/// grey, and a second press folds it (decision 163).
#[test]
fn cmd_shift_n_opens_negative_conversion() {
    for channels in [3, 1] {
        let mut w = short_negative(channels);
        w.app.conversion_panel.open = false;
        w.run(Vec::new());
        w.run(Vec::new());
        press(&mut w, Key::N, cmd_shift());
        assert!(
            w.app.conversion_panel.open,
            "{channels} channels: the first press did not unfold it"
        );
        press(&mut w, Key::N, cmd_shift());
        assert!(
            !w.app.conversion_panel.open,
            "{channels} channels: the second press did not fold it"
        );
        assert!(w.app.reveal.is_none(), "a fold should not ask for a scroll");
    }
}

/// Open but out of sight (Levels is above it in a short window): the press
/// scrolls to it and leaves it open; the next folds it.
#[test]
fn cmd_shift_n_scrolls_to_an_open_panel_out_of_sight() {
    let mut w = short_negative(3);
    assert!(w.app.conversion_panel.open);
    w.app.levels_panel.open = true;
    w.run(Vec::new());
    w.run(Vec::new());
    let press_once = |w: &mut Window| {
        let event = |pressed| egui::Event::Key {
            key: Key::N,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: cmd_shift(),
        };
        w.run(vec![event(true)]);
        w.run(vec![event(false)]);
    };
    // Out of sight to begin with (the title is below the window's middle),
    // so the first press scrolls it up. (`reveal` is spent in the frame it
    // is asked in, so the move of the title is the evidence.)
    let title = crate::panels::conversion::TITLE;
    let before = w.text(title).map(|r| r.top());
    press_once(&mut w);
    for _ in 0..90 {
        w.run(Vec::new());
    }
    assert!(w.app.conversion_panel.open, "it was folded out of sight");
    let after = w.text(title).map(|r| r.top());
    assert!(
        before.zip(after).is_some_and(|(b, a)| a < b - 20.0),
        "no scroll: {before:?} -> {after:?}"
    );
    press(&mut w, Key::N, cmd_shift());
    assert!(!w.app.conversion_panel.open, "now in view, it should fold");
}

/// On a positive the key does nothing: the panel isn't there.
#[test]
fn cmd_shift_n_on_a_positive_does_nothing() {
    let mut w = short();
    w.app.conversion_panel.open = false;
    w.run(Vec::new());
    w.run(Vec::new());
    press(&mut w, Key::N, cmd_shift());
    assert!(!w.app.conversion_panel.open);
    assert!(w.app.reveal.is_none());
    // Nor does Cmd+N alone, on anything.
    let mut w = short_negative(3);
    w.app.conversion_panel.open = false;
    press(&mut w, Key::N, egui::Modifiers::COMMAND);
    assert!(!w.app.conversion_panel.open);
}
