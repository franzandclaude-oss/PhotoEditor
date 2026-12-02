//! The slider row the tone panels share (plan, Tasks 15 and 16): a label, a
//! track with a round handle (a colour gradient, if given), and a number
//! beside it. Every value is whole, within the row's [`Range`].
//!
//! A click on the track does not move the handle, so that a double-click
//! (back to the reset value) is never preceded by a step of its own. Only a press on the
//! handle starts a drag, and the handle then moves by as much as the
//! pointer does (as in Levels), so an off-centre press changes nothing.
//! A drag is one undo step.

use crate::drag::{DragDriver, DragToken};
use crate::session::Action;
use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use pe_engine::EditDoc;

/// What a row's values may be, where double-click puts them back, and
/// where the track has its centre mark (none for no mark).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub min: f32,
    pub max: f32,
    pub reset: f32,
    pub mark: Option<f32>,
    /// A value past either end wraps round (a hue: 360 is 0) rather than
    /// being held at the end. The track itself still runs `min..=max`.
    pub wraps: bool,
    /// How many whole steps make one displayed unit: 1 for the usual
    /// whole numbers; 20 for exposure, whose steps are 0.05 of a stop (the
    /// row works in steps, and shows and reads the number divided by this).
    pub divisor: f32,
}

impl Range {
    /// The same range with another reset value.
    pub const fn resetting_to(self, reset: f32) -> Range {
        Range { reset, ..self }
    }
}

/// −100..=100, back to 0, marked at 0: Colour balance, Saturation, the
/// toning balance.
pub const PERCENT: Range = Range {
    min: -100.0,
    max: 100.0,
    reset: 0.0,
    mark: Some(0.0),
    wraps: false,
    divisor: 1.0,
};

/// Exposure in stops, −3.0..=3.0 in steps of 0.05: the row works in steps
/// (−60..=60) and shows them divided by 20.
pub const EXPOSURE: Range = Range {
    min: -60.0,
    max: 60.0,
    reset: 0.0,
    mark: Some(0.0),
    wraps: false,
    divisor: 20.0,
};

/// The black-and-white mix: −200..=300 %. The reset is each channel's own.
pub const MIX: Range = Range {
    min: -200.0,
    max: 300.0,
    reset: 0.0,
    mark: Some(0.0),
    wraps: false,
    divisor: 1.0,
};

/// A toning strength, 0..=100.
pub const STRENGTH: Range = Range {
    min: 0.0,
    max: 100.0,
    reset: 0.0,
    mark: None,
    wraps: false,
    divisor: 1.0,
};

/// A toning hue in whole degrees, 0..=359; 360 and more wrap round.
pub const HUE: Range = Range {
    min: 0.0,
    max: 359.0,
    reset: 0.0,
    mark: None,
    wraps: true,
    divisor: 1.0,
};

const TRACK_HEIGHT: f32 = 18.0;
const HANDLE: f32 = 7.0;
const NUMBER_WIDTH: f32 = 52.0;

/// How far (in points) from the handle's centre a press still takes it.
const GRAB: f32 = HANDLE + 2.0;

/// A drag in progress: where the handle is from the press, or none when the
/// press was not on the handle (the drag then means nothing).
#[derive(Clone, Copy)]
struct Grab {
    offset: Option<f32>,
}

/// What a slider row reported.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SliderEvent {
    /// The value is now `value`. `dragging`: by the handle or by dragging
    /// the number, so the steps are one undo step; a typed number is one
    /// edit.
    Set { value: f32, dragging: bool },
    /// Double-click: back to the range's reset value.
    Reset,
}

/// Whole numbers within the range, whatever is given (never NaN). NaN is
/// the reset value. Past the ends a value is held there, or, for a range
/// that wraps, taken round the circle (a hue of 360 is 0, −10 is 350).
pub fn clamp_value(range: &Range, value: f32) -> f32 {
    if value.is_nan() {
        return range.reset;
    }
    match range.wraps {
        false => value.round().clamp(range.min, range.max),
        true if value.is_finite() => {
            let period = range.max - range.min + 1.0;
            range.min + (value.round() - range.min).rem_euclid(period)
        }
        true => range.reset,
    }
}

/// Where the handle sits along a track of this width, from its left edge.
pub fn handle_x(range: &Range, value: f32, left: f32, width: f32) -> f32 {
    let t = (clamp_value(range, value) - range.min) / (range.max - range.min);
    left + HANDLE + t * (width - 2.0 * HANDLE)
}

/// The value for a pointer at `x` along a track: held at the ends, even
/// for a range that wraps.
pub fn value_at(range: &Range, x: f32, left: f32, width: f32) -> f32 {
    let t = (x - left - HANDLE) / (width - 2.0 * HANDLE);
    (range.min + t * (range.max - range.min))
        .clamp(range.min, range.max)
        .round()
}

fn sample(stops: &[Color32], t: f32) -> Color32 {
    let scaled = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let i = (scaled.floor() as usize).min(stops.len() - 2);
    stops[i].lerp_to_gamma(stops[i + 1], scaled - i as f32)
}

/// Where along the gradient (0 to 1) the x of a track's point is: the
/// gradient runs over the handle's travel, so the colour under the handle
/// is the colour of its value; each end is flat beyond it.
fn track_t(x: f32, left: f32, width: f32) -> f32 {
    ((x - left - HANDLE) / (width - 2.0 * HANDLE)).clamp(0.0, 1.0)
}

fn paint_track(ui: &Ui, rect: Rect, stops: &[Color32]) {
    let track = rect.shrink2(Vec2::new(0.0, 5.0));
    let enabled = ui.is_enabled();
    let dim = |c: Color32| match enabled {
        true => c,
        false => c.gamma_multiply(0.4),
    };
    let painter = ui.painter();
    if stops.len() < 2 {
        painter.rect_filled(track, 3.0, dim(Color32::from_gray(60)));
        return;
    }
    const SEGMENTS: u32 = 32;
    // The two ends, then the handle's travel in segments.
    let mut xs = vec![track.left()];
    xs.extend((0..=SEGMENTS).map(|i| {
        let t = i as f32 / SEGMENTS as f32;
        track.left() + HANDLE + t * (track.width() - 2.0 * HANDLE)
    }));
    xs.push(track.right());
    let mut mesh = Mesh::default();
    for (i, x) in xs.iter().enumerate() {
        let colour = dim(sample(stops, track_t(*x, track.left(), track.width())));
        mesh.colored_vertex(Pos2::new(*x, track.top()), colour);
        mesh.colored_vertex(Pos2::new(*x, track.bottom()), colour);
        if i > 0 {
            let base = 2 * (i as u32 - 1);
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base + 1, base + 3, base + 2);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// The track's width in this row.
pub fn track_width(ui: &Ui) -> f32 {
    (ui.available_width() - NUMBER_WIDTH - ui.spacing().item_spacing.x).max(60.0)
}

/// One row: the label, then the track and the number. `salt` keeps two
/// rows with the same label (two "Hue"s) apart: their ids and grabs never
/// meet. `stops`: the track's colours from the left (none for a plain
/// track). `swatch`: a small square of a colour beside the label.
pub fn slider_row(
    ui: &mut Ui,
    salt: &str,
    label: &str,
    range: &Range,
    value: f32,
    stops: &[Color32],
    swatch: Option<Color32>,
) -> Option<SliderEvent> {
    let mut event = None;
    match swatch {
        None => {
            ui.label(label);
        }
        Some(colour) => {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter().rect_filled(rect, 2.0, colour);
                ui.label(label);
            });
        }
    }
    ui.horizontal(|ui| {
        let width = track_width(ui);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, TRACK_HEIGHT), Sense::hover());
        let id = ui.make_persistent_id(("slider", salt, label));
        let response = ui.interact(rect, id, Sense::CLICK | Sense::DRAG);
        paint_track(ui, rect, stops);
        let painter = ui.painter();
        if let Some(mark) = range.mark {
            let x = handle_x(range, mark, rect.left(), rect.width());
            painter.line_segment(
                [
                    Pos2::new(x, rect.top() + 2.0),
                    Pos2::new(x, rect.bottom() - 2.0),
                ],
                Stroke::new(1.0, Color32::from_gray(150)),
            );
        }
        let at = Pos2::new(
            handle_x(range, value, rect.left(), rect.width()),
            rect.center().y,
        );
        let (fill, edge) = match (ui.is_enabled(), response.hovered() || response.dragged()) {
            (false, _) => (Color32::from_gray(120), Color32::from_gray(70)),
            (true, true) => (Color32::WHITE, Color32::BLACK),
            (true, false) => (Color32::from_gray(225), Color32::BLACK),
        };
        painter.circle(at, HANDLE - 1.0, fill, Stroke::new(1.5, edge));
        if response.double_clicked() {
            if value != range.reset {
                event = Some(SliderEvent::Reset);
            }
        } else if response.dragged() {
            let key = id.with("grab");
            if response.drag_started() {
                let press = ui.input(|i| i.pointer.press_origin());
                let offset = press
                    .filter(|press| (press.x - at.x).abs() <= GRAB)
                    .map(|press| at.x - press.x);
                ui.data_mut(|data| data.insert_temp(key, Grab { offset }));
            }
            let grab = ui.data(|data| data.get_temp::<Grab>(key));
            if let (
                Some(Grab {
                    offset: Some(offset),
                }),
                Some(pointer),
            ) = (grab, response.interact_pointer_pos())
            {
                let new = value_at(range, pointer.x + offset, rect.left(), rect.width());
                if new != clamp_value(range, value) {
                    event = Some(SliderEvent::Set {
                        value: new,
                        dragging: true,
                    });
                }
            }
        }
        let mut number = clamp_value(range, value) as i32;
        let mut drag_value = egui::DragValue::new(&mut number)
            .speed(0.5)
            .update_while_editing(false);
        if range.divisor != 1.0 {
            let div = f64::from(range.divisor);
            drag_value = drag_value
                .custom_formatter(move |n, _| format!("{:.2}", n / div))
                .custom_parser(move |text| {
                    text.trim().parse::<f64>().ok().map(|v| (v * div).round())
                });
        }
        // A number that wraps may be typed past the ends: the row wraps it.
        let drag_value = match range.wraps {
            true => drag_value,
            false => drag_value.range(range.min as i32..=range.max as i32),
        };
        // Exactly the width the track left for it: a number wider than that
        // ("-2.75") would widen the row, and the panel with it, every frame.
        let field = ui.add_sized(
            Vec2::new(NUMBER_WIDTH, ui.spacing().interact_size.y),
            drag_value,
        );
        if field.changed() {
            event = Some(SliderEvent::Set {
                value: clamp_value(range, number as f32),
                dragging: field.dragged(),
            });
        }
    });
    event
}

/// The actions for a value set by a slider: a drag's steps are one undo
/// step (`tag` names it); anything else is one edit. A step the drag
/// driver doesn't take does nothing.
pub fn set_actions(
    dragging: bool,
    drag: &mut DragDriver,
    tag: &'static str,
    new_token: impl FnOnce() -> Option<DragToken>,
    edit: impl FnOnce(&mut EditDoc) + 'static,
) -> Vec<Action> {
    match dragging {
        true => drag.step(new_token, tag, edit),
        false => vec![Action::Edit(Box::new(edit))],
    }
}

/// One egui context run frame by frame with scripted events, for the
/// panels' tests.
#[cfg(test)]
pub mod test_support {
    use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, Rect, Ui, Vec2};

    #[derive(Default)]
    pub struct Frames {
        ctx: egui::Context,
        time: f64,
    }

    impl Frames {
        pub fn new() -> Self {
            Self::default()
        }

        pub fn run<R>(&mut self, events: Vec<Event>, mut show: impl FnMut(&mut Ui) -> R) -> R {
            self.time += 0.05;
            let input = egui::RawInput {
                events,
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 400.0))),
                ..Default::default()
            };
            let mut out = None;
            let full = self.ctx.run_ui(input, |ui| out = Some(show(ui)));
            full.drop_without_applying_deltas();
            out.unwrap()
        }
    }

    impl Frames {
        /// One frame; the texts it drew.
        pub fn run_texts(&mut self, mut show: impl FnMut(&mut Ui)) -> Vec<String> {
            self.time += 0.05;
            let input = egui::RawInput {
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 400.0))),
                ..Default::default()
            };
            let full = self.ctx.run_ui(input, |ui| show(ui));
            let mut texts = Vec::new();
            fn walk(shape: &egui::Shape, texts: &mut Vec<String>) {
                match shape {
                    egui::Shape::Text(t) => texts.push(t.galley.text().to_string()),
                    egui::Shape::Vec(all) => all.iter().for_each(|s| walk(s, texts)),
                    _ => {}
                }
            }
            for clipped in &full.shapes {
                walk(&clipped.shape, &mut texts);
            }
            full.drop_without_applying_deltas();
            texts
        }
    }

    pub fn button(at: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_whole_and_held_in_range() {
        assert_eq!(clamp_value(&PERCENT, 250.0), 100.0);
        assert_eq!(clamp_value(&PERCENT, -250.0), -100.0);
        assert_eq!(clamp_value(&PERCENT, f32::NAN), 0.0);
        assert_eq!(clamp_value(&PERCENT, f32::INFINITY), 100.0);
        assert_eq!(clamp_value(&PERCENT, 12.6), 13.0);
    }

    #[test]
    fn the_colour_under_the_handle_is_the_colour_of_its_value() {
        let stops = [
            Color32::from_rgb(255, 0, 0),
            Color32::from_rgb(0, 255, 0),
            Color32::from_rgb(0, 0, 255),
        ];
        let (left, width) = (10.0, 190.0);
        for range in [PERCENT, super::HUE] {
            for v in [range.min, 35.0_f32.clamp(range.min, range.max), range.max] {
                let t = track_t(handle_x(&range, v, left, width), left, width);
                let want = (v - range.min) / (range.max - range.min);
                assert!((t - want).abs() < 1e-5, "{v}: {t} vs {want}");
                assert_eq!(
                    sample(&stops, t),
                    sample(&stops, want.clamp(0.0, 1.0)),
                    "{v}"
                );
            }
        }
        // Flat at each end, beyond the handle's travel.
        assert_eq!(track_t(left, left, width), 0.0);
        assert_eq!(track_t(left + width, left, width), 1.0);
    }

    #[test]
    fn the_handle_and_the_pointer_agree() {
        for v in [-100.0, -37.0, 0.0, 64.0, 100.0] {
            let x = handle_x(&PERCENT, v, 10.0, 200.0);
            assert_eq!(value_at(&PERCENT, x, 10.0, 200.0), v);
        }
        // Past either end of the track: held at the end.
        assert_eq!(value_at(&PERCENT, -500.0, 10.0, 200.0), PERCENT.min);
        assert_eq!(value_at(&PERCENT, 900.0, 10.0, 200.0), PERCENT.max);
    }

    #[test]
    fn a_wide_number_does_not_widen_the_row() {
        let mut frames = test_support::Frames::new();
        for value in [0.0_f32, -275.0, 300.0, -300.0] {
            let mut widths = Vec::new();
            for _ in 0..3 {
                widths.push(frames.run(Vec::new(), |ui| {
                    ui.set_max_width(260.0);
                    let before = ui.min_rect().width();
                    let _ = slider_row(ui, "t", "Exposure", &EXPOSURE, value, &[], None);
                    (ui.min_rect().width(), before)
                }));
            }
            for (width, _) in widths {
                assert!(
                    width <= 260.5,
                    "value {value}: the row is {width} wide in 260"
                );
            }
        }
    }

    /// Every row, at every end of its range, fits the panel and stays put
    /// frame after frame: a row that overflows widens the panel, and the
    /// track with it, until the panel fills the window (Exposure at "-2.75",
    /// found by hand, 2 December).
    #[test]
    fn every_slider_fits_the_panel_at_both_ends_of_its_range() {
        const PANEL: f32 = 260.0;
        for (name, range) in [
            ("percent", PERCENT),
            ("exposure", EXPOSURE),
            ("mix", MIX),
            ("strength", STRENGTH),
            ("hue", HUE),
        ] {
            let mid = (range.min + range.max) / 2.0;
            for value in [range.min, range.max, range.reset, mid, -1.0, 1.0] {
                let mut frames = test_support::Frames::new();
                let mut last = None;
                for frame in 0..4 {
                    let width = frames.run(Vec::new(), |ui| {
                        ui.set_max_width(PANEL);
                        let _ = slider_row(ui, "t", name, &range, value, &[], None);
                        ui.min_rect().width()
                    });
                    assert!(
                        width <= PANEL + 0.5,
                        "{name} at {value}, frame {frame}: the row is {width} wide in {PANEL}"
                    );
                    if let Some(before) = last {
                        assert_eq!(width, before, "{name} at {value}: the row's width moves");
                    }
                    last = Some(width);
                }
            }
        }
    }
}
