//! The Negative Conversion panel (stage 3, Task 10): the film base and
//! where it came from, *Detect* and *Auto*, exposure, contrast, and the
//! shadow and highlight balances. Drawn for a raw negative only, after Film
//! Setup. The film-base, black and white eyedroppers (Task 11), *Trim…*
//! (Task 12) and the film stock (Task 13) are not here yet.

use crate::drag::{DragDriver, DragToken};
use crate::panels::slider::{
    EXPOSURE, PERCENT, Range, SliderEvent, clamp_value, set_actions, slider_row,
};
use crate::panels::tool_panel::{PanelChange, ToolPanel, tool_panel_with};
use crate::session::Action;
use eframe::egui::{self, Color32, Ui};
use pe_engine::{BaseFrom, Conversion, EditDoc};

/// The panel's title.
pub const TITLE: &str = "Negative Conversion";

/// What the panel says while Auto works (call C9).
pub const WORKING_TEXT: &str = "Working out the conversion…";

/// Which end of the tonal range a balance moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Shadows,
    Highlights,
}

/// A slider of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConversionSlider {
    Exposure,
    Contrast,
    /// A zone's balance in one channel (0 red, 1 green, 2 blue).
    Balance(Zone, usize),
}

/// What the panel's body was used for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ConversionChange {
    /// The slider's value (exposure in steps of 0.05 of a stop, as the row
    /// gives it). `dragging`: by the handle, so the steps are one undo step.
    Set {
        which: ConversionSlider,
        value: f32,
        dragging: bool,
    },
    /// Double-click: the slider back to its own default.
    ResetOne(ConversionSlider),
    /// *Auto*: work the conversion out again.
    Auto,
    /// *Detect*: the film base from the border again, the base only.
    Detect,
    /// *Use for this roll*: store this conversion as the folder's roll
    /// setting.
    UseForRoll,
}

/// What the panel shows, read from the open photo.
pub struct ConversionView<'a> {
    pub conversion: &'a Conversion,
    /// A grey scan has no balances.
    pub gray: bool,
    /// Auto is working: the panel is greyed and says so.
    pub working: bool,
}

const RED: [Color32; 3] = [
    Color32::from_rgb(70, 190, 190),
    Color32::from_rgb(200, 200, 200),
    Color32::from_rgb(230, 70, 70),
];
const GREEN: [Color32; 3] = [
    Color32::from_rgb(200, 70, 200),
    Color32::from_rgb(200, 200, 200),
    Color32::from_rgb(70, 200, 90),
];
const BLUE: [Color32; 3] = [
    Color32::from_rgb(230, 200, 60),
    Color32::from_rgb(200, 200, 200),
    Color32::from_rgb(70, 110, 240),
];
const CHANNEL_LABELS: [&str; 3] = ["Red", "Green", "Blue"];

/// Where the base came from, in words.
pub fn source_label(from: BaseFrom) -> &'static str {
    match from {
        BaseFrom::Default => "not measured",
        BaseFrom::Border => "from the border",
        BaseFrom::Roll => "the roll's",
        BaseFrom::Estimated => "estimated",
        BaseFrom::Picked => "picked",
        BaseFrom::Preset => "from a preset",
    }
}

/// The film base as a colour for the swatch: the linear scanner value,
/// brightened to a screen's gamma (a swatch to see, not a measurement).
fn swatch_colour(base: [f32; 3]) -> Color32 {
    let to_u8 = |v: f32| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8;
    Color32::from_rgb(to_u8(base[0]), to_u8(base[1]), to_u8(base[2]))
}

fn range_of(which: ConversionSlider) -> Range {
    match which {
        ConversionSlider::Exposure => EXPOSURE,
        _ => PERCENT,
    }
}

fn value_of(c: &Conversion, which: ConversionSlider) -> f32 {
    match which {
        ConversionSlider::Exposure => c.exposure * EXPOSURE.divisor,
        ConversionSlider::Contrast => c.contrast,
        ConversionSlider::Balance(Zone::Shadows, ch) => c.shadow_balance[ch.min(2)],
        ConversionSlider::Balance(Zone::Highlights, ch) => c.highlight_balance[ch.min(2)],
    }
}

fn set_value(c: &mut Conversion, which: ConversionSlider, value: f32) {
    match which {
        ConversionSlider::Exposure => c.exposure = value / EXPOSURE.divisor,
        ConversionSlider::Contrast => c.contrast = value,
        ConversionSlider::Balance(Zone::Shadows, ch) => c.shadow_balance[ch.min(2)] = value,
        ConversionSlider::Balance(Zone::Highlights, ch) => c.highlight_balance[ch.min(2)] = value,
    }
}

fn tag_of(which: ConversionSlider) -> &'static str {
    match which {
        ConversionSlider::Exposure => "conversion exposure",
        ConversionSlider::Contrast => "conversion contrast",
        ConversionSlider::Balance(Zone::Shadows, _) => "conversion shadows",
        ConversionSlider::Balance(Zone::Highlights, _) => "conversion highlights",
    }
}

fn event_of(
    which: ConversionSlider,
    event: Option<SliderEvent>,
    change: &mut Option<ConversionChange>,
) {
    match event {
        Some(SliderEvent::Set { value, dragging }) => {
            *change = Some(ConversionChange::Set {
                which,
                value,
                dragging,
            })
        }
        Some(SliderEvent::Reset) => *change = Some(ConversionChange::ResetOne(which)),
        None => {}
    }
}

/// The panel's body.
pub fn conversion_ui(ui: &mut Ui, view: &ConversionView) -> Option<ConversionChange> {
    let mut change = None;
    let c = view.conversion;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(28.0, 18.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 3.0, swatch_colour(c.base));
        ui.label(format!("Film base: {}", source_label(c.base_from)));
    });
    ui.horizontal(|ui| {
        if ui
            .button("Detect")
            .on_hover_text("Read the film base from the border again (the base only)")
            .clicked()
        {
            change = Some(ConversionChange::Detect);
        }
        if ui
            .button("Auto")
            .on_hover_text(
                "Work the conversion out again; exposure, contrast and the balances stay",
            )
            .clicked()
        {
            change = Some(ConversionChange::Auto);
        }
    });
    ui.add_space(4.0);
    for (which, label, range) in [
        (ConversionSlider::Exposure, "Exposure", EXPOSURE),
        (ConversionSlider::Contrast, "Contrast", PERCENT),
    ] {
        let event = slider_row(
            ui,
            "conversion",
            label,
            &range,
            value_of(c, which),
            &[],
            None,
        );
        event_of(which, event, &mut change);
    }
    if !view.gray {
        let stops: [&[Color32; 3]; 3] = [&RED, &GREEN, &BLUE];
        for (zone, title, salt) in [
            (Zone::Shadows, "Shadows", "conversion shadows"),
            (Zone::Highlights, "Highlights", "conversion highlights"),
        ] {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(title).strong());
            for (ch, label) in CHANNEL_LABELS.into_iter().enumerate() {
                let which = ConversionSlider::Balance(zone, ch);
                let event = slider_row(
                    ui,
                    salt,
                    label,
                    &PERCENT,
                    value_of(c, which),
                    stops[ch],
                    None,
                );
                event_of(which, event, &mut change);
            }
        }
    }
    ui.add_space(6.0);
    if ui
        .button("Use for this roll")
        .on_hover_text("Keep this conversion as the setting for the rest of this folder")
        .clicked()
    {
        change = Some(ConversionChange::UseForRoll);
    }
    change
}

/// The whole panel, header and body.
pub fn conversion_panel(
    ui: &mut Ui,
    panel: &mut ToolPanel,
    view: &ConversionView,
) -> (Option<PanelChange>, Option<ConversionChange>) {
    let unavailable = view.working.then_some(WORKING_TEXT);
    let (header, body) = tool_panel_with(ui, panel, view.conversion.on, unavailable, |ui| {
        conversion_ui(ui, view)
    });
    (header, body.flatten())
}

/// Changes the open document's conversion, if it has one, and keeps it
/// valid: a balance moves the points the picture is drawn with, so the
/// span and reach rules are met before the edit lands.
fn edit_conversion(f: impl FnOnce(&mut Conversion) + 'static) -> impl FnOnce(&mut EditDoc) {
    move |doc: &mut EditDoc| {
        if let Some(c) = doc.conversion.as_mut() {
            f(c);
            c.make_valid();
        }
    }
}

/// The actions for a change from the body. `Auto`, `Detect` and
/// `UseForRoll` are the session's own actions.
pub fn conversion_change_actions(
    change: ConversionChange,
    drag: &mut DragDriver,
    new_token: impl FnOnce() -> Option<DragToken>,
) -> Vec<Action> {
    match change {
        ConversionChange::Set {
            which,
            value,
            dragging,
        } => {
            let value = clamp_value(&range_of(which), value);
            let edit = edit_conversion(move |c| set_value(c, which, value));
            set_actions(dragging, drag, tag_of(which), new_token, edit)
        }
        ConversionChange::ResetOne(which) => {
            let value = range_of(which).reset;
            vec![Action::Edit(Box::new(edit_conversion(move |c| {
                set_value(c, which, value)
            })))]
        }
        ConversionChange::Auto => vec![Action::AutoAgain],
        ConversionChange::Detect => vec![Action::DetectBase],
        ConversionChange::UseForRoll => vec![Action::UseForRoll],
    }
}

/// What the header does to the settings: the switch, and Reset, which
/// gives the neutral conversion on the same base (the base, where it came
/// from, and the on switch stay; the trim is not part of it).
pub fn conversion_header_edit(change: PanelChange) -> Box<dyn FnOnce(&mut EditDoc)> {
    match change {
        PanelChange::On(on) => Box::new(edit_conversion(move |c| c.on = on)),
        PanelChange::Reset => Box::new(edit_conversion(|c| {
            *c = Conversion {
                on: c.on,
                ..Conversion::neutral(c.base, c.base_from)
            }
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token() -> DragToken {
        DragToken {
            photo: 1,
            version: 0,
            id: 1,
        }
    }

    fn doc_after(change: ConversionChange, dragging_too: bool) -> EditDoc {
        let mut doc = EditDoc {
            conversion: Some(Conversion::neutral([0.3, 0.15, 0.056], BaseFrom::Border)),
            ..EditDoc::default()
        };
        let mut drag = DragDriver::default();
        for action in conversion_change_actions(change, &mut drag, || Some(token())) {
            if let Action::Edit(edit) | Action::EditDrag { edit, .. } = action {
                edit(&mut doc);
            }
        }
        assert!(doc.conversion.as_ref().unwrap().validate().is_ok());
        let _ = dragging_too;
        doc
    }

    #[test]
    fn exposure_goes_in_steps_of_a_twentieth_of_a_stop_within_three_stops() {
        for dragging in [false, true] {
            for (steps, stops) in [(30.0, 1.5), (1.0, 0.05), (-7.0, -0.35), (99.0, 3.0)] {
                let doc = doc_after(
                    ConversionChange::Set {
                        which: ConversionSlider::Exposure,
                        value: steps,
                        dragging,
                    },
                    dragging,
                );
                let got = doc.conversion.unwrap().exposure;
                assert!((got - stops).abs() < 1e-6, "{steps}: {got}");
            }
        }
        assert_eq!(EXPOSURE.min / EXPOSURE.divisor, -3.0);
        assert_eq!(EXPOSURE.max / EXPOSURE.divisor, 3.0);
    }

    #[test]
    fn contrast_and_balances_map_to_their_own_fields_and_clamp() {
        let doc = doc_after(
            ConversionChange::Set {
                which: ConversionSlider::Contrast,
                value: 250.0,
                dragging: false,
            },
            false,
        );
        assert_eq!(doc.conversion.unwrap().contrast, 100.0);
        for zone in [Zone::Shadows, Zone::Highlights] {
            for ch in 0..3 {
                let doc = doc_after(
                    ConversionChange::Set {
                        which: ConversionSlider::Balance(zone, ch),
                        value: -250.0,
                        dragging: false,
                    },
                    false,
                );
                let c = doc.conversion.unwrap();
                let (own, other) = match zone {
                    Zone::Shadows => (c.shadow_balance, c.highlight_balance),
                    Zone::Highlights => (c.highlight_balance, c.shadow_balance),
                };
                for k in 0..3 {
                    assert_eq!(own[k], if k == ch { -100.0 } else { 0.0 });
                    assert_eq!(other[k], 0.0);
                }
            }
        }
    }

    /// A balance moves the points the picture is drawn with; the edit must
    /// leave the conversion in a state that can be saved.
    #[test]
    fn a_balance_at_either_end_keeps_the_conversion_valid() {
        for zone in [Zone::Shadows, Zone::Highlights] {
            for value in [-100.0, 100.0] {
                for ch in 0..3 {
                    let mut doc = EditDoc {
                        conversion: Some(Conversion {
                            shadows: [0.02; 3],
                            highlights: [0.15; 3],
                            ..Conversion::neutral([0.3, 0.15, 0.056], BaseFrom::Border)
                        }),
                        ..EditDoc::default()
                    };
                    let actions = conversion_change_actions(
                        ConversionChange::Set {
                            which: ConversionSlider::Balance(zone, ch),
                            value,
                            dragging: false,
                        },
                        &mut DragDriver::default(),
                        || None,
                    );
                    for action in actions {
                        if let Action::Edit(edit) = action {
                            edit(&mut doc);
                        }
                    }
                    let c = doc.conversion.unwrap();
                    assert!(c.validate().is_ok(), "{zone:?} {ch} {value}: {c:?}");
                }
            }
        }
    }

    #[test]
    fn double_click_puts_a_slider_back_to_its_default() {
        let mut doc = EditDoc {
            conversion: Some(Conversion {
                exposure: 1.0,
                contrast: 30.0,
                shadow_balance: [0.0, 40.0, 0.0],
                ..Conversion::neutral([0.3, 0.15, 0.056], BaseFrom::Border)
            }),
            ..EditDoc::default()
        };
        for which in [
            ConversionSlider::Exposure,
            ConversionSlider::Contrast,
            ConversionSlider::Balance(Zone::Shadows, 1),
        ] {
            for action in conversion_change_actions(
                ConversionChange::ResetOne(which),
                &mut DragDriver::default(),
                || None,
            ) {
                if let Action::Edit(edit) = action {
                    edit(&mut doc);
                }
            }
        }
        let c = doc.conversion.unwrap();
        assert_eq!(
            (c.exposure, c.contrast, c.shadow_balance),
            (0.0, 0.0, [0.0; 3])
        );
    }

    #[test]
    fn the_base_says_where_it_came_from() {
        let labels: Vec<&str> = [
            BaseFrom::Default,
            BaseFrom::Border,
            BaseFrom::Roll,
            BaseFrom::Estimated,
            BaseFrom::Picked,
            BaseFrom::Preset,
        ]
        .into_iter()
        .map(source_label)
        .collect();
        for (i, a) in labels.iter().enumerate() {
            assert!(!a.is_empty());
            assert!(labels[i + 1..].iter().all(|b| a != b), "{a}");
        }
        assert!(labels.contains(&"from the border") && labels.contains(&"the roll's"));
        assert!(labels.contains(&"estimated") && labels.contains(&"picked"));
        assert!(labels.contains(&"from a preset"));
    }

    #[test]
    fn the_buttons_are_the_sessions_own_actions() {
        let mut drag = DragDriver::default();
        let kinds: Vec<String> = [
            ConversionChange::Auto,
            ConversionChange::Detect,
            ConversionChange::UseForRoll,
        ]
        .into_iter()
        .flat_map(|c| conversion_change_actions(c, &mut drag, || None))
        .map(|a| format!("{a:?}"))
        .collect();
        assert_eq!(kinds, ["AutoAgain", "DetectBase", "UseForRoll"]);
    }

    /// The header's Reset is the neutral conversion on the same base; the
    /// switch changes nothing else.
    #[test]
    fn the_header_resets_to_neutral_on_the_same_base() {
        let mut doc = EditDoc {
            conversion: Some(Conversion {
                on: false,
                exposure: 1.0,
                contrast: 5.0,
                shadows: [0.4; 3],
                ..Conversion::neutral([0.3, 0.15, 0.056], BaseFrom::Picked)
            }),
            ..EditDoc::default()
        };
        conversion_header_edit(PanelChange::Reset)(&mut doc);
        let c = doc.conversion.clone().unwrap();
        assert_eq!(
            c,
            Conversion {
                on: false,
                ..Conversion::neutral([0.3, 0.15, 0.056], BaseFrom::Picked)
            }
        );
        conversion_header_edit(PanelChange::On(true))(&mut doc);
        assert!(doc.conversion.unwrap().on);
    }
}
