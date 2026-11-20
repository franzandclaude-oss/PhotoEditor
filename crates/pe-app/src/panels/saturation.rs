//! The Saturation and Vibrance panel (plan, Task 15): two sliders,
//! −100..=100. Not drawn for a grey scan.

use crate::drag::{DragDriver, DragToken};
use crate::panels::slider::{SliderEvent, clamp_value, set_actions, slider_row};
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
        match slider_row(ui, label, value, &[]) {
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
            let value = clamp_value(value);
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
