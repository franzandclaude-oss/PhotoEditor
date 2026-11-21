#![allow(clippy::unwrap_used)]
//! An edit doesn't move the photo or the panels: the top bar's
//! "Saving…" that follows it must not change the bar's height, or a fitted
//! photo shrinks by a step and grows back when the save is done.
use super::curve_keys::Window;
use super::*;
use crate::disk_writer::DiskStep;
use std::time::Duration;

/// The fitted zoom of the open photo at each width, after a frame or two
/// to settle.
fn zooms(w: &mut Window, widths: &[f32]) -> Vec<f32> {
    widths
        .iter()
        .map(|&width| {
            w.size = egui::vec2(width, 860.0);
            w.run(Vec::new());
            w.run(Vec::new());
            w.app.viewer.zoom().unwrap()
        })
        .collect()
}

#[test]
fn saving_after_an_edit_leaves_the_fitted_photo_alone() {
    let mut w = Window::new();
    let widths: Vec<f32> = (0..=45).map(|i| 700.0 + 20.0 * i as f32).collect();
    let idle = zooms(&mut w, &widths);
    assert!(!w.app.session.view().queue.busy);

    // An edit, and its save held back so "Saving…" stays up.
    w.disk.block(DiskStep::Write);
    w.app.session.act(
        Action::Edit(Box::new(|d: &mut EditDoc| {
            d.tone.levels.on = !d.tone.levels.on
        })),
        Instant::now(),
    );
    let start = Instant::now();
    while !w.app.session.view().queue.busy {
        assert!(start.elapsed() < Duration::from_secs(10), "no save began");
        w.run(Vec::new());
        std::thread::yield_now();
    }
    let saving = zooms(&mut w, &widths);
    w.disk.release();
    while w.app.session.view().queue.busy {
        w.run(Vec::new());
        std::thread::yield_now();
    }
    let after = zooms(&mut w, &widths);
    assert_eq!(idle, after, "the edit itself moved the photo");

    let moved: Vec<_> = widths
        .iter()
        .zip(idle.iter().zip(&saving))
        .filter(|(_, (a, b))| a != b)
        .map(|(width, (a, b))| format!("{width}: {a} -> {b}"))
        .collect();
    assert!(
        moved.is_empty(),
        "the photo changed size while saving at {moved:?}"
    );
}
