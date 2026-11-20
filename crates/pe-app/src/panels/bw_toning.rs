//! The Black-and-white and Toning panels (plan, Task 16).
//!
//! Black-and-white: the header's switch is the conversion itself; Red,
//! Green and Blue are shares of the photo's brightness, −200..=300 %, with
//! filter presets. Not drawn for a grey scan.
//!
//! Toning: one tint, or a highlight and a shadow tint (`split`) with a
//! balance between them. Offered on a grey scan, or on a colour photo with
//! black-and-white on (call C2); otherwise drawn greyed, with a line saying
//! what to do.

use crate::drag::{DragDriver, DragToken};
use crate::panels::slider::{
    HUE, MIX, PERCENT, Range, STRENGTH, SliderEvent, clamp_value, set_actions, slider_row,
};
use crate::panels::tool_panel::{PanelChange, ToolPanel, tool_panel, tool_panel_with};
use crate::session::Action;
use eframe::egui::{Color32, RichText, Ui};
use pe_engine::{BwMix, EditDoc, Tint, Toning, hue_colour};

// ---- Black-and-white -----------------------------------------------------

/// A black-and-white preset: the three shares, in percent (call C4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BwPreset {
    pub name: &'static str,
    pub red: f32,
    pub green: f32,
    pub blue: f32,
}

/// The presets, in the order they are shown. Each totals 100.
pub const BW_PRESETS: [BwPreset; 5] = [
    BwPreset {
        name: "Neutral",
        red: 21.0,
        green: 72.0,
        blue: 7.0,
    },
    BwPreset {
        name: "Red filter",
        red: 80.0,
        green: 30.0,
        blue: -10.0,
    },
    BwPreset {
        name: "Orange filter",
        red: 60.0,
        green: 50.0,
        blue: -10.0,
    },
    BwPreset {
        name: "Yellow filter",
        red: 40.0,
        green: 70.0,
        blue: -10.0,
    },
    BwPreset {
        name: "Green filter",
        red: 10.0,
        green: 100.0,
        blue: -10.0,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BwChannel {
    Red,
    Green,
    Blue,
}

impl BwChannel {
    const ALL: [BwChannel; 3] = [BwChannel::Red, BwChannel::Green, BwChannel::Blue];

    fn label(self) -> &'static str {
        match self {
            BwChannel::Red => "Red",
            BwChannel::Green => "Green",
            BwChannel::Blue => "Blue",
        }
    }

    fn tag(self) -> &'static str {
        match self {
            BwChannel::Red => "bw red",
            BwChannel::Green => "bw green",
            BwChannel::Blue => "bw blue",
        }
    }

    fn of(self, bw: &BwMix) -> f32 {
        match self {
            BwChannel::Red => bw.red,
            BwChannel::Green => bw.green,
            BwChannel::Blue => bw.blue,
        }
    }

    /// The slider's range: double-click goes to this channel's own default.
    fn range(self) -> Range {
        MIX.resetting_to(self.of(&BwMix::default()))
    }
}

fn bw_field(bw: &mut BwMix, which: BwChannel) -> &mut f32 {
    match which {
        BwChannel::Red => &mut bw.red,
        BwChannel::Green => &mut bw.green,
        BwChannel::Blue => &mut bw.blue,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BwChange {
    Set {
        which: BwChannel,
        value: f32,
        dragging: bool,
    },
    /// Double-click: this channel's own default.
    ResetOne(BwChannel),
    /// An index into [`BW_PRESETS`].
    Preset(usize),
}

pub struct BwView<'a> {
    pub bw: &'a BwMix,
}

/// The panel's body: the three sliders, their total, and the presets.
pub fn bw_ui(ui: &mut Ui, view: &BwView) -> Option<BwChange> {
    let mut change = None;
    for which in BwChannel::ALL {
        let range = which.range();
        match slider_row(
            ui,
            "bw",
            which.label(),
            &range,
            which.of(view.bw),
            &[],
            None,
        ) {
            Some(SliderEvent::Set { value, dragging }) => {
                change = Some(BwChange::Set {
                    which,
                    value,
                    dragging,
                })
            }
            Some(SliderEvent::Reset) => change = Some(BwChange::ResetOne(which)),
            None => {}
        }
    }
    let total = view.bw.red + view.bw.green + view.bw.blue;
    let text = format!("Total {total:.0} %");
    if (total - 100.0).abs() < 0.5 {
        ui.label(text);
    } else {
        ui.colored_label(ui.visuals().warn_fg_color, text)
            .on_hover_text(
                "A total other than 100 % makes the photo lighter or darker than the original.",
            );
    }
    ui.horizontal_wrapped(|ui| {
        for (i, preset) in BW_PRESETS.iter().enumerate() {
            if ui.small_button(preset.name).clicked() {
                change = Some(BwChange::Preset(i));
            }
        }
    });
    change
}

/// The whole panel, header and body; nothing at all for a grey scan.
pub fn bw_panel(
    ui: &mut Ui,
    panel: &mut ToolPanel,
    view: &BwView,
    gray: bool,
) -> (Option<PanelChange>, Option<BwChange>) {
    if gray {
        return (None, None);
    }
    let (header, body) = tool_panel(ui, panel, view.bw.on, |ui| bw_ui(ui, view));
    (header, body.flatten())
}

/// The actions for a change from the body.
pub fn bw_change_actions(
    change: BwChange,
    drag: &mut DragDriver,
    new_token: impl FnOnce() -> Option<DragToken>,
) -> Vec<Action> {
    match change {
        BwChange::Set {
            which,
            value,
            dragging,
        } => {
            let value = clamp_value(&which.range(), value);
            let edit = move |doc: &mut EditDoc| *bw_field(&mut doc.tone.bw, which) = value;
            set_actions(dragging, drag, which.tag(), new_token, edit)
        }
        BwChange::ResetOne(which) => {
            let value = which.of(&BwMix::default());
            vec![Action::Edit(Box::new(move |doc: &mut EditDoc| {
                *bw_field(&mut doc.tone.bw, which) = value
            }))]
        }
        BwChange::Preset(i) => {
            let preset = BW_PRESETS[i.min(BW_PRESETS.len() - 1)];
            vec![Action::Edit(Box::new(move |doc: &mut EditDoc| {
                doc.tone.bw.red = preset.red;
                doc.tone.bw.green = preset.green;
                doc.tone.bw.blue = preset.blue;
            }))]
        }
    }
}

/// What the header does to the settings. Reset keeps the switch.
pub fn bw_header_edit(change: PanelChange) -> Box<dyn FnOnce(&mut EditDoc)> {
    match change {
        PanelChange::On(on) => Box::new(move |doc| doc.tone.bw.on = on),
        PanelChange::Reset => Box::new(|doc| {
            let on = doc.tone.bw.on;
            doc.tone.bw = BwMix {
                on,
                ..BwMix::default()
            };
        }),
    }
}

// ---- Toning --------------------------------------------------------------

/// Whether toning can be used: on a grey scan, or on a colour photo with
/// black-and-white on (call C2; the same rule as the tone stage's).
pub fn toning_offered(gray: bool, bw_on: bool) -> bool {
    gray || bw_on
}

const NOT_OFFERED: &str = "Turn on black-and-white to tone";

/// A toning preset: one tint (call C8).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToningPreset {
    pub name: &'static str,
    pub hue: f32,
    pub strength: f32,
}

pub const TONING_PRESETS: [ToningPreset; 3] = [
    ToningPreset {
        name: "Sepia",
        hue: 35.0,
        strength: 30.0,
    },
    ToningPreset {
        name: "Selenium",
        hue: 320.0,
        strength: 15.0,
    },
    ToningPreset {
        name: "Cyanotype blue",
        hue: 210.0,
        strength: 60.0,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TintSlot {
    Highlights,
    Shadows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToningSlider {
    Hue(TintSlot),
    Strength(TintSlot),
    Balance,
}

impl ToningSlider {
    fn range(self) -> Range {
        match self {
            ToningSlider::Hue(_) => HUE,
            ToningSlider::Strength(_) => STRENGTH,
            ToningSlider::Balance => PERCENT,
        }
    }

    fn tag(self) -> &'static str {
        match self {
            ToningSlider::Hue(TintSlot::Highlights) => "toning hue",
            ToningSlider::Strength(TintSlot::Highlights) => "toning strength",
            ToningSlider::Hue(TintSlot::Shadows) => "shadows hue",
            ToningSlider::Strength(TintSlot::Shadows) => "shadows strength",
            ToningSlider::Balance => "toning balance",
        }
    }
}

fn tint_mut(toning: &mut Toning, slot: TintSlot) -> &mut Tint {
    match slot {
        TintSlot::Highlights => &mut toning.highlights,
        TintSlot::Shadows => &mut toning.shadows,
    }
}

fn toning_field(toning: &mut Toning, which: ToningSlider) -> &mut f32 {
    match which {
        ToningSlider::Hue(slot) => &mut tint_mut(toning, slot).hue,
        ToningSlider::Strength(slot) => &mut tint_mut(toning, slot).strength,
        ToningSlider::Balance => &mut toning.balance,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ToningChange {
    Set {
        which: ToningSlider,
        value: f32,
        dragging: bool,
    },
    /// Double-click: hue, strength and balance go to 0.
    ResetOne(ToningSlider),
    Split(bool),
    /// An index into [`TONING_PRESETS`].
    Preset(usize),
}

pub struct ToningView<'a> {
    pub toning: &'a Toning,
}

/// The track of a hue slider: the sRGB hue circle, with the engine's own
/// colours (as the hue is defined, not through egui's linear HSV). The
/// track runs hue 0..=359, so its colours do too.
fn hue_stops() -> [Color32; 7] {
    std::array::from_fn(|i| hue_swatch(i as f32 * 359.0 / 6.0))
}

/// The colour of a hue, as the track and the swatch both show it.
fn hue_swatch(hue: f32) -> Color32 {
    let rgb = hue_colour(hue);
    let byte = |c: f32| (c * 255.0).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(byte(rgb[0]), byte(rgb[1]), byte(rgb[2]))
}

fn slider_change(which: ToningSlider, event: Option<SliderEvent>) -> Option<ToningChange> {
    match event? {
        SliderEvent::Set { value, dragging } => Some(ToningChange::Set {
            which,
            value,
            dragging,
        }),
        SliderEvent::Reset => Some(ToningChange::ResetOne(which)),
    }
}

/// A tint's Hue and Strength rows.
fn tint_rows(
    ui: &mut Ui,
    salt: &str,
    slot: TintSlot,
    tint: &Tint,
    change: &mut Option<ToningChange>,
) {
    let stops = hue_stops();
    let hue = ToningSlider::Hue(slot);
    let event = slider_row(
        ui,
        salt,
        "Hue",
        &hue.range(),
        tint.hue,
        &stops,
        Some(hue_swatch(tint.hue)),
    );
    *change = slider_change(hue, event).or(*change);
    let strength = ToningSlider::Strength(slot);
    let event = slider_row(
        ui,
        salt,
        "Strength",
        &strength.range(),
        tint.strength,
        &[],
        None,
    );
    *change = slider_change(strength, event).or(*change);
}

/// The panel's body: Split, the tint sliders, and the presets.
pub fn toning_ui(ui: &mut Ui, view: &ToningView) -> Option<ToningChange> {
    let toning = view.toning;
    let mut change = None;
    let mut split = toning.split;
    if ui
        .checkbox(&mut split, "Split")
        .on_hover_text("Tone the highlights and the shadows differently")
        .changed()
    {
        change = Some(ToningChange::Split(split));
    }
    if !toning.split {
        tint_rows(
            ui,
            "toning",
            TintSlot::Highlights,
            &toning.highlights,
            &mut change,
        );
    } else {
        ui.label(RichText::new("Highlights").strong());
        tint_rows(
            ui,
            "toning highlights",
            TintSlot::Highlights,
            &toning.highlights,
            &mut change,
        );
        ui.label(RichText::new("Shadows").strong());
        tint_rows(
            ui,
            "toning shadows",
            TintSlot::Shadows,
            &toning.shadows,
            &mut change,
        );
        let event = slider_row(ui, "toning", "Balance", &PERCENT, toning.balance, &[], None);
        change = slider_change(ToningSlider::Balance, event).or(change);
    }
    ui.horizontal_wrapped(|ui| {
        for (i, preset) in TONING_PRESETS.iter().enumerate() {
            if ui.small_button(preset.name).clicked() {
                change = Some(ToningChange::Preset(i));
            }
        }
    });
    change
}

/// The whole panel. Where toning is not `offered` all of it, header and
/// Reset too, is greyed, and a line says what to do.
pub fn toning_panel(
    ui: &mut Ui,
    panel: &mut ToolPanel,
    view: &ToningView,
    offered: bool,
) -> (Option<PanelChange>, Option<ToningChange>) {
    let unavailable = (!offered).then_some(NOT_OFFERED);
    let (header, body) = tool_panel_with(ui, panel, view.toning.on, unavailable, |ui| {
        toning_ui(ui, view)
    });
    (header, body.flatten())
}

/// The actions for a change from the body.
pub fn toning_change_actions(
    change: ToningChange,
    drag: &mut DragDriver,
    new_token: impl FnOnce() -> Option<DragToken>,
) -> Vec<Action> {
    match change {
        ToningChange::Set {
            which,
            value,
            dragging,
        } => {
            let value = clamp_value(&which.range(), value);
            let edit = move |doc: &mut EditDoc| *toning_field(&mut doc.tone.toning, which) = value;
            set_actions(dragging, drag, which.tag(), new_token, edit)
        }
        ToningChange::ResetOne(which) => {
            vec![Action::Edit(Box::new(move |doc: &mut EditDoc| {
                *toning_field(&mut doc.tone.toning, which) = which.range().reset
            }))]
        }
        ToningChange::Split(split) => vec![Action::Edit(Box::new(move |doc: &mut EditDoc| {
            doc.tone.toning.split = split
        }))],
        ToningChange::Preset(i) => {
            let preset = TONING_PRESETS[i.min(TONING_PRESETS.len() - 1)];
            vec![Action::Edit(Box::new(move |doc: &mut EditDoc| {
                doc.tone.toning.highlights = Tint {
                    hue: preset.hue,
                    strength: preset.strength,
                };
                doc.tone.toning.split = false;
            }))]
        }
    }
}

/// What the header does to the settings. Reset keeps the switch.
pub fn toning_header_edit(change: PanelChange) -> Box<dyn FnOnce(&mut EditDoc)> {
    match change {
        PanelChange::On(on) => Box::new(move |doc| doc.tone.toning.on = on),
        PanelChange::Reset => Box::new(|doc| {
            let on = doc.tone.toning.on;
            doc.tone.toning = Toning {
                on,
                ..Toning::default()
            };
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::slider::test_support::{Frames, button};
    use crate::panels::slider::{HUE, MIX, PERCENT, STRENGTH, handle_x, track_width, value_at};
    use eframe::egui::{Event, Pos2, Vec2};
    use pe_engine::{BwMix, Tint, Toning};

    fn run_actions(doc: &mut EditDoc, actions: Vec<Action>) -> usize {
        let mut edits = 0;
        for action in actions {
            match action {
                Action::Edit(edit) | Action::EditDrag { edit, .. } => {
                    edit(doc);
                    edits += 1;
                }
                _ => {}
            }
        }
        edits
    }

    fn token() -> DragToken {
        DragToken {
            photo: 1,
            version: 0,
            id: 1,
        }
    }

    fn bw_actions(change: BwChange) -> Vec<Action> {
        bw_change_actions(change, &mut DragDriver::default(), || Some(token()))
    }

    fn toning_actions(change: ToningChange) -> Vec<Action> {
        toning_change_actions(change, &mut DragDriver::default(), || Some(token()))
    }

    #[test]
    fn presets_set_the_documented_values() {
        let want_bw = [
            ("Neutral", [21.0, 72.0, 7.0]),
            ("Red filter", [80.0, 30.0, -10.0]),
            ("Orange filter", [60.0, 50.0, -10.0]),
            ("Yellow filter", [40.0, 70.0, -10.0]),
            ("Green filter", [10.0, 100.0, -10.0]),
        ];
        assert_eq!(BW_PRESETS.len(), want_bw.len());
        for (i, (name, mix)) in want_bw.into_iter().enumerate() {
            let mut doc = EditDoc::default();
            doc.tone.bw.on = true;
            doc.tone.bw.red = 1.0;
            let edits = run_actions(&mut doc, bw_actions(BwChange::Preset(i)));
            assert_eq!(edits, 1, "{name}: one edit");
            assert_eq!(BW_PRESETS[i].name, name);
            let bw = &doc.tone.bw;
            assert_eq!([bw.red, bw.green, bw.blue], mix, "{name}");
            assert_eq!(bw.red + bw.green + bw.blue, 100.0, "{name} totals 100");
            assert!(bw.on, "{name} leaves the switch");
            assert!(doc.tone.validate().is_ok(), "{name}");
        }
        let want_toning = [
            ("Sepia", 35.0, 30.0),
            ("Selenium", 320.0, 15.0),
            ("Cyanotype blue", 210.0, 60.0),
        ];
        assert_eq!(TONING_PRESETS.len(), want_toning.len());
        for (i, (name, hue, strength)) in want_toning.into_iter().enumerate() {
            let mut doc = EditDoc::default();
            doc.tone.toning = Toning {
                on: true,
                highlights: Tint {
                    hue: 5.0,
                    strength: 99.0,
                },
                shadows: Tint {
                    hue: 90.0,
                    strength: 40.0,
                },
                split: true,
                balance: -20.0,
            };
            let edits = run_actions(&mut doc, toning_actions(ToningChange::Preset(i)));
            assert_eq!(edits, 1, "{name}: one edit");
            assert_eq!(TONING_PRESETS[i].name, name);
            let t = &doc.tone.toning;
            assert_eq!((t.highlights.hue, t.highlights.strength), (hue, strength));
            assert!(!t.split, "{name} turns split off");
            assert_eq!(
                t.shadows,
                Tint {
                    hue: 90.0,
                    strength: 40.0
                }
            );
            assert_eq!(t.balance, -20.0);
            assert!(t.on);
            assert!(doc.tone.validate().is_ok(), "{name}");
        }
    }

    #[test]
    fn toning_needs_black_and_white_on_a_colour_photo() {
        assert!(!toning_offered(false, false));
        assert!(toning_offered(false, true));
    }

    #[test]
    fn toning_is_offered_on_a_grey_scan() {
        assert!(toning_offered(true, false));
        assert!(toning_offered(true, true));
    }

    #[test]
    fn every_range_round_trips_handle_and_value() {
        for (range, values) in [
            (MIX, [-200.0, -10.0, 21.0, 72.0, 300.0]),
            (STRENGTH, [0.0, 1.0, 15.0, 60.0, 100.0]),
            (PERCENT, [-100.0, -20.0, 0.0, 50.0, 100.0]),
            (HUE, [0.0, 35.0, 210.0, 320.0, 359.0]),
        ] {
            for v in values {
                let x = handle_x(&range, v, 10.0, 200.0);
                assert_eq!(value_at(&range, x, 10.0, 200.0), v, "{range:?} {v}");
            }
            // Past either end of the track the value is held at the end,
            // a hue too (it does not wrap to the other side).
            assert_eq!(value_at(&range, -500.0, 10.0, 200.0), range.min);
            assert_eq!(value_at(&range, 900.0, 10.0, 200.0), range.max);
        }
    }

    #[test]
    fn typed_values_always_make_a_valid_document() {
        use crate::panels::slider::clamp_value;
        assert_eq!(clamp_value(&MIX, 301.0), 300.0);
        assert_eq!(clamp_value(&MIX, -201.0), -200.0);
        assert_eq!(clamp_value(&STRENGTH, 101.0), 100.0);
        assert_eq!(clamp_value(&STRENGTH, -3.0), 0.0);
        assert_eq!(clamp_value(&HUE, 360.0), 0.0);
        assert_eq!(clamp_value(&HUE, -10.0), 350.0);
        assert_eq!(clamp_value(&HUE, 359.6), 0.0);
        assert_eq!(clamp_value(&HUE, 725.0), 5.0);
        assert_eq!(clamp_value(&HUE, f32::NAN), 0.0);
        assert_eq!(clamp_value(&HUE, f32::INFINITY), 0.0);
        assert_eq!(clamp_value(&MIX, f32::NAN), 0.0);

        let channels = [BwChannel::Red, BwChannel::Green, BwChannel::Blue];
        let sliders = [
            ToningSlider::Hue(TintSlot::Highlights),
            ToningSlider::Strength(TintSlot::Highlights),
            ToningSlider::Hue(TintSlot::Shadows),
            ToningSlider::Strength(TintSlot::Shadows),
            ToningSlider::Balance,
        ];
        for value in [
            301.0,
            -201.0,
            101.0,
            360.0,
            -10.0,
            1e9,
            -1e9,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ] {
            for dragging in [false, true] {
                for which in channels {
                    let mut doc = EditDoc::default();
                    run_actions(
                        &mut doc,
                        bw_actions(BwChange::Set {
                            which,
                            value,
                            dragging,
                        }),
                    );
                    assert!(doc.tone.validate().is_ok(), "{which:?} {value}");
                }
                for which in sliders {
                    let mut doc = EditDoc::default();
                    run_actions(
                        &mut doc,
                        toning_actions(ToningChange::Set {
                            which,
                            value,
                            dragging,
                        }),
                    );
                    assert!(doc.tone.validate().is_ok(), "{which:?} {value}");
                }
            }
        }
        // The wrap reaches the document.
        let mut doc = EditDoc::default();
        for (value, want) in [(360.0, 0.0), (-10.0, 350.0)] {
            run_actions(
                &mut doc,
                toning_actions(ToningChange::Set {
                    which: ToningSlider::Hue(TintSlot::Highlights),
                    value,
                    dragging: false,
                }),
            );
            assert_eq!(doc.tone.toning.highlights.hue, want);
        }
    }

    #[test]
    fn each_slider_edits_its_own_field() {
        let mut doc = EditDoc::default();
        let set = |doc: &mut EditDoc, which, value| {
            run_actions(
                doc,
                toning_actions(ToningChange::Set {
                    which,
                    value,
                    dragging: false,
                }),
            );
        };
        set(&mut doc, ToningSlider::Hue(TintSlot::Shadows), 200.0);
        set(&mut doc, ToningSlider::Strength(TintSlot::Shadows), 20.0);
        set(&mut doc, ToningSlider::Balance, -30.0);
        assert_eq!(doc.tone.toning.highlights, Tint::default());
        assert_eq!(doc.tone.toning.shadows.hue, 200.0);
        assert_eq!(doc.tone.toning.shadows.strength, 20.0);
        assert_eq!(doc.tone.toning.balance, -30.0);
        set(&mut doc, ToningSlider::Hue(TintSlot::Highlights), 35.0);
        set(&mut doc, ToningSlider::Strength(TintSlot::Highlights), 30.0);
        assert_eq!(doc.tone.toning.highlights.hue, 35.0);
        assert_eq!(doc.tone.toning.highlights.strength, 30.0);
        assert_eq!(doc.tone.toning.shadows.hue, 200.0);
        // Double-click resets: hue, strength and balance to 0.
        for which in sliders_all() {
            run_actions(&mut doc, toning_actions(ToningChange::ResetOne(which)));
        }
        assert_eq!(doc.tone.toning, Toning::default());
        // The split switch is one plain edit.
        let edits = run_actions(&mut doc, toning_actions(ToningChange::Split(true)));
        assert_eq!(edits, 1);
        assert!(doc.tone.toning.split);
    }

    fn sliders_all() -> [ToningSlider; 5] {
        [
            ToningSlider::Hue(TintSlot::Highlights),
            ToningSlider::Strength(TintSlot::Highlights),
            ToningSlider::Hue(TintSlot::Shadows),
            ToningSlider::Strength(TintSlot::Shadows),
            ToningSlider::Balance,
        ]
    }

    #[test]
    fn double_click_on_a_mix_slider_goes_to_its_own_default() {
        let bw = BwMix {
            on: true,
            red: 21.0,
            green: 50.0,
            blue: 7.0,
        };
        let view = BwView { bw: &bw };
        let mut frames = Frames::new();
        let mut top = 0.0;
        frames.run(vec![], |ui| {
            top = ui.cursor().min.y;
            bw_ui(ui, &view);
        });
        // As the saturation test: the second row's track.
        let on = Pos2::new(30.0, top + 26.0 + 36.0);
        let mut seen = Vec::new();
        let mut step = |frames: &mut Frames, events: Vec<Event>| {
            if let Some(c) = frames.run(events, |ui| bw_ui(ui, &view)) {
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
        assert_eq!(seen, [BwChange::ResetOne(BwChannel::Green)]);
        let mut doc = EditDoc::default();
        doc.tone.bw = bw.clone();
        let edits = run_actions(&mut doc, bw_actions(seen[0]));
        assert_eq!(edits, 1);
        assert_eq!(
            (doc.tone.bw.red, doc.tone.bw.green, doc.tone.bw.blue),
            (21.0, 72.0, 7.0)
        );
        for (which, want) in [
            (BwChannel::Red, [21.0, 50.0, 7.0]),
            (BwChannel::Blue, [21.0, 50.0, 7.0]),
        ] {
            let mut doc = EditDoc::default();
            doc.tone.bw = bw.clone();
            run_actions(&mut doc, bw_actions(BwChange::ResetOne(which)));
            assert_eq!([doc.tone.bw.red, doc.tone.bw.green, doc.tone.bw.blue], want);
        }
    }

    #[test]
    fn a_drag_on_the_shadows_hue_changes_only_the_shadows() {
        // Both hues sit at 100, so both handles are at the same x: only
        // the row tells them apart.
        let toning = Toning {
            on: true,
            highlights: Tint {
                hue: 100.0,
                strength: 50.0,
            },
            shadows: Tint {
                hue: 100.0,
                strength: 50.0,
            },
            split: true,
            balance: 0.0,
        };
        let view = ToningView { toning: &toning };
        let (left, width) = Frames::new().run(vec![], |ui| {
            let left = ui.cursor().min.x;
            let width = track_width(ui);
            (left, width)
        });
        let x = handle_x(&HUE, 100.0, left, width);
        let mut hits: Vec<ToningChange> = Vec::new();
        let mut y = 4.0;
        while y < 520.0 {
            let at = Pos2::new(x, y);
            let mut frames = Frames::new();
            let mut seen = Vec::new();
            for events in [
                vec![Event::PointerMoved(at)],
                vec![button(at, true)],
                vec![Event::PointerMoved(at + Vec2::new(10.0, 0.0))],
                vec![Event::PointerMoved(at + Vec2::new(30.0, 0.0))],
                vec![button(at, false)],
            ] {
                if let Some(c) = frames.run(events, |ui| toning_ui(ui, &view)) {
                    seen.push(c);
                }
            }
            hits.extend(seen.last().copied());
            y += 3.0;
        }
        let hue_of = |slot: TintSlot| {
            hits.iter()
                .filter_map(|c| match c {
                    ToningChange::Set {
                        which: ToningSlider::Hue(s),
                        value,
                        dragging: true,
                    } if *s == slot => Some(*value),
                    _ => None,
                })
                .next()
        };
        let shadows = hue_of(TintSlot::Shadows).expect("the Shadows hue handle can be dragged");
        assert!(hue_of(TintSlot::Highlights).is_some());
        assert!(shadows > 100.0, "{shadows}");
        assert!(
            hits.iter().all(|c| matches!(
                c,
                ToningChange::Set {
                    which: ToningSlider::Hue(_),
                    ..
                }
            )),
            "{hits:?}"
        );
        let mut doc = EditDoc::default();
        doc.tone.toning = toning.clone();
        let change = ToningChange::Set {
            which: ToningSlider::Hue(TintSlot::Shadows),
            value: shadows,
            dragging: true,
        };
        run_actions(&mut doc, toning_actions(change));
        assert_eq!(doc.tone.toning.shadows.hue, shadows);
        assert_eq!(doc.tone.toning.highlights, toning.highlights);
        assert_eq!(doc.tone.toning.shadows.strength, 50.0);
    }

    #[test]
    fn the_black_and_white_panel_is_not_drawn_for_a_grey_scan() {
        let bw = BwMix::default();
        for (gray, drawn) in [(false, true), (true, false)] {
            let mut panel = ToolPanel {
                title: "Black-and-white",
                open: true,
            };
            let grew = Frames::new().run(vec![], |ui| {
                let before = ui.min_rect().height();
                let out = bw_panel(ui, &mut panel, &BwView { bw: &bw }, gray);
                assert_eq!(out, (None, None));
                ui.min_rect().height() > before + 1.0
            });
            assert_eq!(grew, drawn, "gray {gray}");
        }
    }

    /// A click at `x` along the header, on frames of a panel shown by
    /// `show`.
    fn click_header<R>(x: f32, mut show: impl FnMut(&mut Ui) -> R) -> Vec<R> {
        let at = Pos2::new(x, 10.0);
        let mut frames = Frames::new();
        let mut out = Vec::new();
        for events in [
            vec![Event::PointerMoved(at)],
            vec![],
            vec![button(at, true)],
            vec![button(at, false)],
            vec![],
        ] {
            out.push(frames.run(events, &mut show));
        }
        out
    }

    /// Where the header's on/off switch and its Reset button are in a test
    /// frame (600 points wide); the enabled panel proves the clicks land.
    const SWITCH_X: f32 = 530.0;
    const RESET_X: f32 = 580.0;

    #[test]
    fn a_disabled_toning_panel_reports_no_change_for_its_header() {
        let toning = Toning::default();
        let mut panel = ToolPanel {
            title: "Toning",
            open: false,
        };
        for (x, want) in [
            (SWITCH_X, PanelChange::On(true)),
            (RESET_X, PanelChange::Reset),
        ] {
            let view = ToningView { toning: &toning };
            let offered = click_header(x, |ui| toning_panel(ui, &mut panel, &view, true));
            assert!(
                offered.iter().any(|(h, _)| *h == Some(want)),
                "the click lands: {offered:?}"
            );
            let not_offered = click_header(x, |ui| toning_panel(ui, &mut panel, &view, false));
            assert!(not_offered.iter().all(|(h, b)| h.is_none() && b.is_none()));
        }
    }

    #[test]
    fn the_title_of_a_panel_that_is_not_offered_still_opens_it() {
        let toning = Toning::default();
        let view = ToningView { toning: &toning };
        let mut panel = ToolPanel {
            title: "Toning",
            open: false,
        };
        click_header(20.0, |ui| toning_panel(ui, &mut panel, &view, false));
        assert!(panel.open);
        click_header(20.0, |ui| toning_panel(ui, &mut panel, &view, false));
        assert!(!panel.open);
    }

    #[test]
    fn header_reset_keeps_the_switch_on() {
        let mut doc = EditDoc::default();
        doc.tone.bw = BwMix {
            on: true,
            red: 80.0,
            green: 30.0,
            blue: -10.0,
        };
        bw_header_edit(PanelChange::Reset)(&mut doc);
        assert_eq!(
            doc.tone.bw,
            BwMix {
                on: true,
                ..BwMix::default()
            }
        );
        bw_header_edit(PanelChange::On(false))(&mut doc);
        assert!(!doc.tone.bw.on);

        let mut doc = EditDoc::default();
        doc.tone.toning = Toning {
            on: true,
            highlights: Tint {
                hue: 35.0,
                strength: 30.0,
            },
            shadows: Tint {
                hue: 210.0,
                strength: 60.0,
            },
            split: true,
            balance: 40.0,
        };
        toning_header_edit(PanelChange::Reset)(&mut doc);
        assert_eq!(
            doc.tone.toning,
            Toning {
                on: true,
                ..Toning::default()
            }
        );
        toning_header_edit(PanelChange::On(false))(&mut doc);
        assert!(!doc.tone.toning.on);
    }
}
