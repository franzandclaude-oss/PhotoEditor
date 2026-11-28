//! The Colour balance panel (plan, Task 15): Temperature (blue to yellow)
//! and Tint (green to magenta), −100..=100. Not drawn for a grey scan.

use crate::drag::{DragDriver, DragToken};
use crate::panels::slider::{PERCENT, SliderEvent, clamp_value, set_actions, slider_row};
use crate::panels::tool_panel::{PanelChange, ToolPanel, tool_panel};
use crate::session::Action;
use eframe::egui::{Color32, Ui};
use pe_engine::{Balance, EditDoc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BalanceSlider {
    Temperature,
    Tint,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BalanceChange {
    Set {
        which: BalanceSlider,
        value: f32,
        dragging: bool,
    },
    ResetOne(BalanceSlider),
}

pub struct BalanceView<'a> {
    pub balance: &'a Balance,
}

const TEMPERATURE: [Color32; 3] = [
    Color32::from_rgb(70, 120, 230),
    Color32::from_rgb(200, 200, 200),
    Color32::from_rgb(240, 190, 60),
];
const TINT: [Color32; 3] = [
    Color32::from_rgb(70, 190, 90),
    Color32::from_rgb(200, 200, 200),
    Color32::from_rgb(220, 80, 200),
];

fn field(balance: &mut Balance, which: BalanceSlider) -> &mut f32 {
    match which {
        BalanceSlider::Temperature => &mut balance.temperature,
        BalanceSlider::Tint => &mut balance.tint,
    }
}

/// The panel's body: the two sliders.
pub fn balance_ui(ui: &mut Ui, view: &BalanceView) -> Option<BalanceChange> {
    let mut change = None;
    for (which, label, stops, value) in [
        (
            BalanceSlider::Temperature,
            "Temperature",
            &TEMPERATURE,
            view.balance.temperature,
        ),
        (BalanceSlider::Tint, "Tint", &TINT, view.balance.tint),
    ] {
        match slider_row(ui, "balance", label, &PERCENT, value, stops, None) {
            Some(SliderEvent::Set { value, dragging }) => {
                change = Some(BalanceChange::Set {
                    which,
                    value,
                    dragging,
                })
            }
            Some(SliderEvent::Reset) => change = Some(BalanceChange::ResetOne(which)),
            None => {}
        }
    }
    change
}

/// The whole panel, header and body; nothing at all for a grey scan.
pub fn balance_panel(
    ui: &mut Ui,
    panel: &mut ToolPanel,
    view: &BalanceView,
    gray: bool,
) -> (Option<PanelChange>, Option<BalanceChange>) {
    if gray {
        return (None, None);
    }
    let (header, body) = tool_panel(ui, panel, view.balance.on, |ui| balance_ui(ui, view));
    (header, body.flatten())
}

/// The actions for a change from the body.
pub fn balance_change_actions(
    change: BalanceChange,
    drag: &mut DragDriver,
    new_token: impl FnOnce() -> Option<DragToken>,
) -> Vec<Action> {
    match change {
        BalanceChange::Set {
            which,
            value,
            dragging,
        } => {
            let tag = match which {
                BalanceSlider::Temperature => "temperature",
                BalanceSlider::Tint => "tint",
            };
            let value = clamp_value(&PERCENT, value);
            let edit = move |doc: &mut EditDoc| *field(&mut doc.tone.balance, which) = value;
            set_actions(dragging, drag, tag, new_token, edit)
        }
        BalanceChange::ResetOne(which) => vec![Action::Edit(Box::new(move |doc: &mut EditDoc| {
            *field(&mut doc.tone.balance, which) = 0.0
        }))],
    }
}

/// What the header does to the settings.
pub fn balance_header_edit(change: PanelChange) -> Box<dyn FnOnce(&mut EditDoc)> {
    match change {
        PanelChange::On(on) => Box::new(move |doc| doc.tone.balance.on = on),
        PanelChange::Reset => Box::new(|doc| {
            let on = doc.tone.balance.on;
            doc.tone.balance = Balance {
                on,
                ..Balance::default()
            };
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::slider::test_support::{Frames, button};
    use eframe::egui::{Event, Pos2, Vec2};

    fn doc_after(actions: Vec<Action>) -> EditDoc {
        let mut doc = EditDoc::default();
        doc.tone.balance.temperature = 40.0;
        doc.tone.balance.tint = 30.0;
        for action in actions {
            match action {
                Action::Edit(edit) | Action::EditDrag { edit, .. } => edit(&mut doc),
                _ => {}
            }
        }
        doc
    }

    #[test]
    fn sliders_clamp_to_their_range() {
        let token = DragToken {
            photo: 1,
            version: 0,
            id: 1,
        };
        for dragging in [false, true] {
            for (which, value, want) in [
                (BalanceSlider::Temperature, 9999.0, (100.0, 30.0)),
                (BalanceSlider::Temperature, -9999.0, (-100.0, 30.0)),
                (BalanceSlider::Tint, 9999.0, (40.0, 100.0)),
                (BalanceSlider::Tint, f32::NAN, (40.0, 0.0)),
            ] {
                let actions = balance_change_actions(
                    BalanceChange::Set {
                        which,
                        value,
                        dragging,
                    },
                    &mut DragDriver::default(),
                    || Some(token),
                );
                let doc = doc_after(actions);
                assert_eq!(
                    (doc.tone.balance.temperature, doc.tone.balance.tint),
                    want,
                    "{which:?} {value}"
                );
                assert!(doc.tone.validate().is_ok());
            }
        }
    }

    #[test]
    fn double_click_resets_one_slider() {
        let mut frames = Frames::new();
        let balance = Balance {
            on: true,
            temperature: 40.0,
            tint: 30.0,
        };
        let view = BalanceView { balance: &balance };
        let mut seen = Vec::new();
        let mut step = |frames: &mut Frames, events: Vec<Event>| {
            if let Some(change) = frames.run(events, |ui| balance_ui(ui, &view)) {
                seen.push(change);
            }
        };
        // On the first row's track, well left of its handle.
        let on = Pos2::new(30.0, 26.0);
        step(&mut frames, vec![Event::PointerMoved(on)]);
        step(&mut frames, vec![]);
        for _ in 0..2 {
            step(&mut frames, vec![button(on, true)]);
            step(&mut frames, vec![button(on, false)]);
        }
        step(&mut frames, vec![]);
        // No step of a drag first: just the one reset, one undo step.
        assert_eq!(seen, [BalanceChange::ResetOne(BalanceSlider::Temperature)]);
        let doc = doc_after(balance_change_actions(
            seen[0],
            &mut DragDriver::default(),
            || None,
        ));
        assert_eq!(doc.tone.balance.temperature, 0.0);
        assert_eq!(doc.tone.balance.tint, 30.0, "the other is as it was");
    }

    /// The first row's handle (temperature 40) and the track's x extent,
    /// found by drawing one frame.
    fn handle_and_track() -> (f32, f32, f32) {
        use crate::panels::slider::{PERCENT, handle_x, track_width};
        let balance = Balance::default();
        let view = BalanceView { balance: &balance };
        Frames::new().run(vec![], |ui| {
            let left = ui.cursor().min.x;
            let width = track_width(ui);
            balance_ui(ui, &view);
            (handle_x(&PERCENT, 40.0, left, width), left, width)
        })
    }

    fn handle_x_now() -> f32 {
        handle_and_track().0
    }

    fn drive(events: &[Vec<Event>]) -> Vec<BalanceChange> {
        let balance = Balance {
            on: true,
            temperature: 40.0,
            tint: 30.0,
        };
        let view = BalanceView { balance: &balance };
        let mut frames = Frames::new();
        let mut seen = Vec::new();
        for frame in events {
            if let Some(change) = frames.run(frame.clone(), |ui| balance_ui(ui, &view)) {
                seen.push(change);
            }
        }
        seen
    }

    #[test]
    fn a_press_off_the_handle_then_a_move_gives_nothing() {
        let from = Pos2::new(30.0, 26.0);
        let seen = drive(&[
            vec![Event::PointerMoved(from)],
            vec![button(from, true)],
            vec![Event::PointerMoved(from + Vec2::new(40.0, 0.0))],
            vec![Event::PointerMoved(from + Vec2::new(80.0, 0.0))],
            vec![button(from, false)],
        ]);
        assert_eq!(seen, []);
    }

    #[test]
    fn an_off_centre_press_on_the_handle_held_still_gives_nothing() {
        let at = Pos2::new(handle_x_now() + 4.0, 26.0);
        let mut frames = vec![vec![Event::PointerMoved(at)], vec![button(at, true)]];
        // Held for well over 0.8 s (frames are 0.05 s apart).
        frames.extend((0..30).map(|_| vec![]));
        frames.push(vec![button(at, false)]);
        assert_eq!(drive(&frames), []);
    }

    #[test]
    fn a_drag_from_the_handle_moves_it_by_the_pointers_movement() {
        let at = Pos2::new(handle_x_now() + 3.0, 26.0);
        let seen = drive(&[
            vec![Event::PointerMoved(at)],
            vec![button(at, true)],
            vec![Event::PointerMoved(at + Vec2::new(10.0, 0.0))],
            vec![Event::PointerMoved(at + Vec2::new(40.0, 0.0))],
            vec![button(at, false)],
        ]);
        let Some(BalanceChange::Set {
            which: BalanceSlider::Temperature,
            value,
            dragging: true,
        }) = seen.last().copied()
        else {
            panic!("{seen:?}");
        };
        // 200 steps of value over the track less the handle's margins.
        let (_, _, width) = handle_and_track();
        let per_point = 200.0 / (width - 14.0);
        assert!((value - (40.0 + 40.0 * per_point)).abs() <= 1.5, "{value}");
    }

    #[test]
    fn panels_hidden_for_grey() {
        use crate::panels::saturation::{SaturationView, saturation_panel};
        let balance = Balance::default();
        let saturation = pe_engine::Saturation::default();
        for (gray, drawn) in [(false, true), (true, false)] {
            let mut panel = ToolPanel {
                title: "Panel",
                open: true,
            };
            let mut frames = Frames::new();
            let grew = frames.run(vec![], |ui| {
                let before = ui.min_rect().height();
                let a = balance_panel(ui, &mut panel, &BalanceView { balance: &balance }, gray);
                let b = saturation_panel(
                    ui,
                    &mut panel,
                    &SaturationView {
                        saturation: &saturation,
                    },
                    gray,
                );
                assert_eq!((a.0, a.1, b.0, b.1), (None, None, None, None));
                ui.min_rect().height() > before + 1.0
            });
            assert_eq!(grew, drawn, "gray {gray}");
        }
    }
}
