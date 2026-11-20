//! The Saturation and Vibrance panel (plan, Task 15): two sliders,
//! −100..=100. Not drawn for a grey scan.

use crate::drag::{DragDriver, DragToken};
use crate::panels::slider::{PERCENT, SliderEvent, clamp_value, set_actions, slider_row};
use crate::panels::tool_panel::{PanelChange, ToolPanel, tool_panel};
use crate::session::Action;
use eframe::egui::Ui;
use pe_engine::{EditDoc, Saturation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaturationSlider {
    Saturation,
    Vibrance,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SaturationChange {
    Set {
        which: SaturationSlider,
        value: f32,
        dragging: bool,
    },
    ResetOne(SaturationSlider),
}

pub struct SaturationView<'a> {
    pub saturation: &'a Saturation,
}

fn field(s: &mut Saturation, which: SaturationSlider) -> &mut f32 {
    match which {
        SaturationSlider::Saturation => &mut s.saturation,
        SaturationSlider::Vibrance => &mut s.vibrance,
    }
}

/// The panel's body: the two sliders.
pub fn saturation_ui(ui: &mut Ui, view: &SaturationView) -> Option<SaturationChange> {
    let mut change = None;
    for (which, label, value) in [
        (
            SaturationSlider::Saturation,
            "Saturation",
            view.saturation.saturation,
        ),
        (
            SaturationSlider::Vibrance,
            "Vibrance",
            view.saturation.vibrance,
        ),
    ] {
        match slider_row(ui, "saturation", label, &PERCENT, value, &[], None) {
            Some(SliderEvent::Set { value, dragging }) => {
                change = Some(SaturationChange::Set {
                    which,
                    value,
                    dragging,
                })
            }
            Some(SliderEvent::Reset) => change = Some(SaturationChange::ResetOne(which)),
            None => {}
        }
    }
    change
}

/// The whole panel, header and body; nothing at all for a grey scan.
pub fn saturation_panel(
    ui: &mut Ui,
    panel: &mut ToolPanel,
    view: &SaturationView,
    gray: bool,
) -> (Option<PanelChange>, Option<SaturationChange>) {
    if gray {
        return (None, None);
    }
    let (header, body) = tool_panel(ui, panel, view.saturation.on, |ui| saturation_ui(ui, view));
    (header, body.flatten())
}

/// The actions for a change from the body.
pub fn saturation_change_actions(
    change: SaturationChange,
    drag: &mut DragDriver,
    new_token: impl FnOnce() -> Option<DragToken>,
) -> Vec<Action> {
    match change {
        SaturationChange::Set {
            which,
            value,
            dragging,
        } => {
            let tag = match which {
                SaturationSlider::Saturation => "saturation",
                SaturationSlider::Vibrance => "vibrance",
            };
            let value = clamp_value(&PERCENT, value);
            let edit = move |doc: &mut EditDoc| *field(&mut doc.tone.saturation, which) = value;
            set_actions(dragging, drag, tag, new_token, edit)
        }
        SaturationChange::ResetOne(which) => {
            vec![Action::Edit(Box::new(move |doc: &mut EditDoc| {
                *field(&mut doc.tone.saturation, which) = 0.0
            }))]
        }
    }
}

/// What the header does to the settings.
pub fn saturation_header_edit(change: PanelChange) -> Box<dyn FnOnce(&mut EditDoc)> {
    match change {
        PanelChange::On(on) => Box::new(move |doc| doc.tone.saturation.on = on),
        PanelChange::Reset => Box::new(|doc| {
            let on = doc.tone.saturation.on;
            doc.tone.saturation = Saturation {
                on,
                ..Saturation::default()
            };
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::slider::test_support::{Frames, button};
    use eframe::egui::{Event, Pos2};

    fn doc_after(actions: Vec<Action>) -> EditDoc {
        let mut doc = EditDoc::default();
        doc.tone.saturation.saturation = 40.0;
        doc.tone.saturation.vibrance = 30.0;
        for action in actions {
            match action {
                Action::Edit(edit) | Action::EditDrag { edit, .. } => edit(&mut doc),
                _ => {}
            }
        }
        doc
    }

    #[test]
    fn sliders_clamp_to_their_range_and_map_to_their_fields() {
        let token = DragToken {
            photo: 1,
            version: 0,
            id: 1,
        };
        for dragging in [false, true] {
            for (which, value, want) in [
                (SaturationSlider::Saturation, 9999.0, (100.0, 30.0)),
                (SaturationSlider::Saturation, -9999.0, (-100.0, 30.0)),
                (SaturationSlider::Vibrance, 9999.0, (40.0, 100.0)),
                (SaturationSlider::Vibrance, f32::NAN, (40.0, 0.0)),
            ] {
                let actions = saturation_change_actions(
                    SaturationChange::Set {
                        which,
                        value,
                        dragging,
                    },
                    &mut DragDriver::default(),
                    || Some(token),
                );
                let doc = doc_after(actions);
                assert_eq!(
                    (doc.tone.saturation.saturation, doc.tone.saturation.vibrance),
                    want,
                    "{which:?} {value}"
                );
                assert!(doc.tone.validate().is_ok());
            }
        }
    }

    #[test]
    fn reset_one_touches_only_its_own_field() {
        for (which, want) in [
            (SaturationSlider::Saturation, (0.0, 30.0)),
            (SaturationSlider::Vibrance, (40.0, 0.0)),
        ] {
            let doc = doc_after(saturation_change_actions(
                SaturationChange::ResetOne(which),
                &mut DragDriver::default(),
                || None,
            ));
            assert_eq!(
                (doc.tone.saturation.saturation, doc.tone.saturation.vibrance),
                want
            );
        }
    }

    #[test]
    fn double_click_on_the_second_slider_resets_vibrance() {
        let saturation = Saturation {
            on: true,
            saturation: 40.0,
            vibrance: 30.0,
        };
        let view = SaturationView {
            saturation: &saturation,
        };
        let mut frames = Frames::new();
        // The first row's track is at y about 26; the second is below it.
        let mut seen = Vec::new();
        let mut rows = Vec::new();
        frames.run(vec![], |ui| {
            let top = ui.cursor().min.y;
            rows.push(top);
            saturation_ui(ui, &view);
        });
        let on = Pos2::new(30.0, rows[0] + 26.0 + 36.0);
        let mut step = |frames: &mut Frames, events: Vec<Event>| {
            if let Some(c) = frames.run(events, |ui| saturation_ui(ui, &view)) {
                seen.push(c);
            }
        };
        step(&mut frames, vec![Event::PointerMoved(on)]);
        step(&mut frames, vec![]);
        for _ in 0..2 {
            step(&mut frames, vec![button(on, true)]);
            step(&mut frames, vec![button(on, false)]);
        }
        step(&mut frames, vec![]);
        assert_eq!(
            seen,
            [SaturationChange::ResetOne(SaturationSlider::Vibrance)]
        );
    }
}
