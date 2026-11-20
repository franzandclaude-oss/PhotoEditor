//! The slider row the Colour balance and Saturation panels share (plan,
//! Task 15): a label, a track with a round handle (a colour gradient, if
//! given), and a number beside it. Every value is whole, −100..=100.
//!
//! A click on the track does not move the handle, so that a double-click
//! (back to 0) is never preceded by a step of its own. Only a press on the
//! handle starts a drag, and the handle then moves by as much as the
//! pointer does (as in Levels), so an off-centre press changes nothing.
//! A drag is one undo step.

use crate::drag::{DragDriver, DragToken};
use crate::session::Action;
use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use pe_engine::EditDoc;

pub const MIN: f32 = -100.0;
pub const MAX: f32 = 100.0;

const TRACK_HEIGHT: f32 = 18.0;
const HANDLE: f32 = 7.0;
const NUMBER_WIDTH: f32 = 44.0;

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
    /// Double-click: back to 0.
    Reset,
}

/// Whole numbers within the range, whatever is given (never NaN).
pub fn clamp_value(value: f32) -> f32 {
    match value.is_nan() {
        true => 0.0,
        false => value.round().clamp(MIN, MAX),
    }
}

/// Where the handle sits along a track of this width, from its left edge.
pub fn handle_x(value: f32, left: f32, width: f32) -> f32 {
    let t = (clamp_value(value) - MIN) / (MAX - MIN);
    left + HANDLE + t * (width - 2.0 * HANDLE)
}

/// The value for a pointer at `x` along a track.
pub fn value_at(x: f32, left: f32, width: f32) -> f32 {
    let t = (x - left - HANDLE) / (width - 2.0 * HANDLE);
    clamp_value(MIN + t * (MAX - MIN))
}

fn sample(stops: &[Color32], t: f32) -> Color32 {
    let scaled = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let i = (scaled.floor() as usize).min(stops.len() - 2);
    stops[i].lerp_to_gamma(stops[i + 1], scaled - i as f32)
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
    let mut mesh = Mesh::default();
    for i in 0..=SEGMENTS {
        let t = i as f32 / SEGMENTS as f32;
        let x = track.left() + t * track.width();
        let colour = dim(sample(stops, t));
        mesh.colored_vertex(Pos2::new(x, track.top()), colour);
        mesh.colored_vertex(Pos2::new(x, track.bottom()), colour);
        if i > 0 {
            let base = 2 * (i - 1);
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

/// One row: the label, then the track and the number. `stops`: the track's
/// colours from the left (none for a plain track).
pub fn slider_row(ui: &mut Ui, label: &str, value: f32, stops: &[Color32]) -> Option<SliderEvent> {
    let mut event = None;
    ui.label(label);
    ui.horizontal(|ui| {
        let width = track_width(ui);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, TRACK_HEIGHT), Sense::hover());
        let id = ui.make_persistent_id(("slider", label));
        let response = ui.interact(rect, id, Sense::CLICK | Sense::DRAG);
        paint_track(ui, rect, stops);
        let painter = ui.painter();
        let centre = Pos2::new(handle_x(0.0, rect.left(), rect.width()), rect.center().y);
        painter.line_segment(
            [
                Pos2::new(centre.x, rect.top() + 2.0),
                Pos2::new(centre.x, rect.bottom() - 2.0),
            ],
            Stroke::new(1.0, Color32::from_gray(150)),
        );
        let at = Pos2::new(handle_x(value, rect.left(), rect.width()), rect.center().y);
        let (fill, edge) = match (ui.is_enabled(), response.hovered() || response.dragged()) {
            (false, _) => (Color32::from_gray(120), Color32::from_gray(70)),
            (true, true) => (Color32::WHITE, Color32::BLACK),
            (true, false) => (Color32::from_gray(225), Color32::BLACK),
        };
        painter.circle(at, HANDLE - 1.0, fill, Stroke::new(1.5, edge));
        if response.double_clicked() {
            if value != 0.0 {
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
                let new = value_at(pointer.x + offset, rect.left(), rect.width());
                if new != clamp_value(value) {
                    event = Some(SliderEvent::Set {
                        value: new,
                        dragging: true,
                    });
                }
            }
        }
        let mut number = clamp_value(value) as i32;
        let field = ui.add(
            egui::DragValue::new(&mut number)
                .range(MIN as i32..=MAX as i32)
                .speed(0.5)
                .update_while_editing(false),
        );
        if field.changed() {
            event = Some(SliderEvent::Set {
                value: clamp_value(number as f32),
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
        assert_eq!(clamp_value(250.0), 100.0);
        assert_eq!(clamp_value(-250.0), -100.0);
        assert_eq!(clamp_value(f32::NAN), 0.0);
        assert_eq!(clamp_value(f32::INFINITY), 100.0);
        assert_eq!(clamp_value(12.6), 13.0);
    }

    #[test]
    fn the_handle_and_the_pointer_agree() {
        for v in [-100.0, -37.0, 0.0, 64.0, 100.0] {
            assert_eq!(value_at(handle_x(v, 10.0, 200.0), 10.0, 200.0), v);
        }
        // Past either end of the track: held at the end.
        assert_eq!(value_at(-500.0, 10.0, 200.0), MIN);
        assert_eq!(value_at(900.0, 10.0, 200.0), MAX);
    }
}
