//! The Curves panel (plan, Task 13): a square plot of the picked channel's
//! curve over the histogram of the picture going into Curves, points to
//! press, drag, nudge and delete, and the input and output numbers of the
//! selected point.
//!
//! What a press, a drag or a key does is pure and kept apart from the
//! drawing ([`CurveEditor`]): it works in curve units (0..=1 both ways, y up)
//! and gives the points the channel should have. Everything it gives is
//! already valid (`Tone::validate`): a point it places or moves is on the
//! 0–255 grid and stays at least one grid step from its neighbours, so
//! `make_valid` (which would drop a point that is too close) never has
//! anything to do and a selected point never changes under the user.

use crate::drag::{DragDriver, DragToken};
use crate::panels::histogram::{HEIGHT as HISTOGRAM_HEIGHT, draw_bins, strength};
use crate::panels::levels::Eyedropper;
use crate::panels::tool_panel::{IMAGE_TOOLS_BUILT, ToolPanel};
use crate::session::Action;
use crate::tools::{CurveChannel, eyedroppers_offered};
use crate::worker::PhotoId;
use eframe::egui::{self, Color32, EventFilter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use pe_engine::{Curve, Curves, EditDoc, Histogram, MAX_CURVE_POINTS};

/// One step of the 0–255 grid, in curve units.
pub const STEP: f32 = 1.0 / 255.0;
/// How far from a point a press still takes it, in curve units (about 9
/// points of a 240-point plot).
pub const REACH: f32 = 0.035;
/// A drag this far outside the box (any side) takes a point away.
pub const REMOVE_MARGIN: f32 = 0.1;

/// A key the editor answers to, with whether Shift was held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurveKey {
    pub key: CurveKeyKind,
    pub shift: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveKeyKind {
    Left,
    Right,
    Up,
    Down,
    /// Delete and Backspace.
    Delete,
    /// `+` (and `=`), as in Photoshop: the next point.
    NextPoint,
    /// `−`: the previous point.
    PreviousPoint,
}

/// What the editor asks the window to do.
#[derive(Clone, Debug, PartialEq)]
pub enum CurveEdit {
    /// The channel's new points. `dragging`: this is a step of a drag
    /// (a press that added a point, or a point being moved), so all the
    /// steps are one undo step; otherwise an edit on its own.
    SetPoints {
        channel: CurveChannel,
        points: Vec<[f32; 2]>,
        dragging: bool,
    },
    /// The mouse button went up after a press in the plot.
    EndDrag,
    ResetChannel(CurveChannel),
    ResetAll,
}

/// A press in the plot that is still down. `offset` is from the pointer to
/// the selected point at the press, so the point keeps its place under the
/// pointer and a pointer that does not move moves nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    offset: [f32; 2],
}

/// The editor's state, kept by the window between frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CurveEditor {
    pub channel: CurveChannel,
    /// The point selected, an index into the picked channel's points.
    pub selected: Option<usize>,
    drag: Option<Drag>,
}

/// The whole-step place of a value on the 0–255 grid.
fn step_of(value: f32) -> i32 {
    (value * 255.0).round() as i32
}

fn at_step(step: i32) -> f32 {
    step.clamp(0, 255) as f32 / 255.0
}

/// The smallest and largest whole step an input may take between two
/// neighbours (`None` for an end of the curve): at least one grid step from
/// each, as `Tone::validate` counts it (the difference, rounded), with a
/// margin so a neighbour that is not on the grid is still cleared.
fn input_range(before: Option<f32>, after: Option<f32>) -> (i32, i32) {
    let low = before.map_or(0, |x| (x * 255.0 + 0.6).ceil() as i32);
    let high = after.map_or(255, |x| (x * 255.0 - 0.6).floor() as i32);
    (low.max(0), high.min(255))
}

/// The points that must be valid, by construction; this makes sure.
fn checked(points: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    let mut tone = pe_engine::Tone::default();
    tone.curves.master.points = points.clone();
    tone.make_valid();
    debug_assert_eq!(
        tone.curves.master.points, points,
        "the editor made an invalid curve"
    );
    tone.curves.master.points
}

/// What a press on the image has taken (Task 14): the point's index, and
/// the points the curve gets when a point was added (`None` when one that
/// was there is taken, which changes nothing).
#[derive(Clone, Debug, PartialEq)]
pub struct Grab {
    pub index: usize,
    pub points: Option<Vec<[f32; 2]>>,
}

/// A press on the image whose sample is `input` on `curve`'s scale (decision
/// 118): the point already within 2/255 of it is taken, changing nothing;
/// otherwise a point is added at the nearest grid input, with the curve's
/// own output there (so the curve keeps its shape), as a press in the plot
/// does. Where none can be added (16 points already, or the input is
/// outside the end points, or there is no room), the nearest point is taken
/// instead.
pub fn grab_at_input(curve: &Curve, input: f32) -> Grab {
    let input = match input.is_nan() {
        true => 0.0,
        false => input.clamp(0.0, 1.0),
    };
    let distance = |p: &[f32; 2]| (p[0] - input).abs();
    let nearest = curve
        .points
        .iter()
        .enumerate()
        .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))
        .map_or(0, |(i, _)| i);
    let take = Grab {
        index: nearest,
        points: None,
    };
    let Some(near) = curve.points.get(nearest) else {
        return take;
    };
    if distance(near) <= 2.0 * STEP + 1.0e-6 || curve.points.len() >= MAX_CURVE_POINTS {
        return take;
    }
    // Between two points only: not left of the first or right of the last.
    let Some(place) = curve.points.iter().position(|p| p[0] > input) else {
        return take;
    };
    if place == 0 {
        return take;
    }
    let (low, high) = input_range(
        Some(curve.points[place - 1][0]),
        Some(curve.points[place][0]),
    );
    if low > high {
        return take;
    }
    let x = at_step(step_of(input).clamp(low, high));
    let mut points = curve.points.clone();
    points.insert(place, [x, curve.eval(x)]);
    Grab {
        index: place,
        points: Some(checked(points)),
    }
}

/// `curve` with point `i`'s output at `out` (on the 0–255 grid, kept in
/// the box), its input where it is: the points of a drag on the image.
/// `None` where that is the place it already has, so a pointer that does
/// not move changes nothing.
pub fn moved_output(curve: &Curve, i: usize, out: f32) -> Option<Vec<[f32; 2]>> {
    let out = match out.is_nan() {
        true => 0.0,
        false => out.clamp(0.0, 1.0),
    };
    let point = curve.points.get(i)?;
    let y = step_of(out);
    if y == step_of(point[1]) {
        return None;
    }
    let mut points = curve.points.clone();
    points[i][1] = at_step(y);
    Some(checked(points))
}

impl CurveEditor {
    /// The selected point, if it is still one of `curve`'s.
    fn selection(&mut self, curve: &Curve) -> Option<usize> {
        match self.selected {
            Some(i) if i < curve.points.len() => Some(i),
            _ => {
                self.selected = None;
                None
            }
        }
    }

    fn set(&self, points: Vec<[f32; 2]>, dragging: bool) -> CurveEdit {
        CurveEdit::SetPoints {
            channel: self.channel,
            points: checked(points),
            dragging,
        }
    }

    /// `curve` with point `i` at whole steps `(x, y)`, the input held
    /// between its neighbours. `None` if that changes nothing.
    fn moved(&self, curve: &Curve, i: usize, x: i32, y: i32) -> Option<Vec<[f32; 2]>> {
        let points = &curve.points;
        let before = i.checked_sub(1).map(|j| points[j][0]);
        let after = points.get(i + 1).map(|p| p[0]);
        let (low, high) = input_range(before, after);
        if low > high {
            return None;
        }
        let x = x.clamp(low, high);
        let y = y.clamp(0, 255);
        // The same place on the grid: nothing to do (and a point added
        // exactly on the curve is not snapped by a still pointer).
        if (x, y) == (step_of(points[i][0]), step_of(points[i][1])) {
            return None;
        }
        let mut new = points.clone();
        new[i] = [at_step(x), at_step(y)];
        (new != *points).then_some(new)
    }

    /// A press in the plot, `at` in curve units (y up). On a point (within
    /// [`REACH`]): selects it, changing nothing. On empty space: adds a point
    /// on the curve at that input and selects it, the first step of a drag.
    /// A press that would make a 17th point, or is off the box, does
    /// nothing.
    pub fn press(&mut self, curve: &Curve, at: [f32; 2]) -> Option<CurveEdit> {
        self.drag = None;
        let nearest = curve
            .points
            .iter()
            .enumerate()
            .map(|(i, p)| (i, (p[0] - at[0]).hypot(p[1] - at[1])))
            .filter(|&(_, distance)| distance <= REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = nearest {
            self.selected = Some(i);
            let point = curve.points[i];
            self.drag = Some(Drag {
                offset: [point[0] - at[0], point[1] - at[1]],
            });
            return None;
        }
        let inside = |v: f32| (0.0..=1.0).contains(&v);
        if curve.points.len() >= MAX_CURVE_POINTS || !inside(at[0]) || !inside(at[1]) {
            return None;
        }
        // Between two points only: not left of the first or right of the
        // last (an end point may have been moved in).
        let place = curve.points.iter().position(|p| p[0] > at[0])?;
        if place == 0 {
            return None;
        }
        let (low, high) = input_range(
            Some(curve.points[place - 1][0]),
            Some(curve.points[place][0]),
        );
        if low > high {
            return None;
        }
        let x = at_step(step_of(at[0]).clamp(low, high));
        let mut points = curve.points.clone();
        let y = curve.eval(x);
        points.insert(place, [x, y]);
        self.selected = Some(place);
        self.drag = Some(Drag {
            offset: [x - at[0], y - at[1]],
        });
        Some(self.set(points, true))
    }

    /// The pointer moved to `at` with the button down: the selected point
    /// follows, between its neighbours and inside the box. More than
    /// [`REMOVE_MARGIN`] outside the box takes it away (not an end point).
    pub fn drag_to(&mut self, curve: &Curve, at: [f32; 2]) -> Option<CurveEdit> {
        let Drag { offset } = self.drag?;
        let i = self.selection(curve)?;
        let last = curve.points.len() - 1;
        let far = |v: f32| !(-REMOVE_MARGIN..=1.0 + REMOVE_MARGIN).contains(&v);
        if (far(at[0]) || far(at[1])) && i != 0 && i != last {
            let mut points = curve.points.clone();
            points.remove(i);
            self.selected = None;
            return Some(self.set(points, true));
        }
        let points = self.moved(
            curve,
            i,
            step_of(at[0] + offset[0]),
            step_of(at[1] + offset[1]),
        )?;
        Some(self.set(points, true))
    }

    /// The button went up: ends the drag, if a press in the plot began one.
    pub fn release(&mut self) -> Option<CurveEdit> {
        self.drag.take().map(|_| CurveEdit::EndDrag)
    }

    /// A key, while the editor has the keyboard.
    pub fn key(&mut self, curve: &Curve, key: CurveKey) -> Option<CurveEdit> {
        let count = curve.points.len();
        match key.key {
            CurveKeyKind::NextPoint | CurveKeyKind::PreviousPoint => {
                let next = key.key == CurveKeyKind::NextPoint;
                self.selected = match (self.selection(curve), next) {
                    (None, true) => Some(0),
                    (None, false) => count.checked_sub(1),
                    (Some(i), true) => Some((i + 1) % count),
                    (Some(i), false) => Some((i + count - 1) % count),
                };
                None
            }
            CurveKeyKind::Delete => {
                let i = self.selection(curve)?;
                if i == 0 || i + 1 == count || count <= 2 {
                    return None;
                }
                let mut points = curve.points.clone();
                points.remove(i);
                self.selected = None;
                Some(self.set(points, false))
            }
            arrow => {
                let i = self.selection(curve)?;
                let by = if key.shift { 10 } else { 1 };
                let (dx, dy) = match arrow {
                    CurveKeyKind::Left => (-by, 0),
                    CurveKeyKind::Right => (by, 0),
                    CurveKeyKind::Up => (0, by),
                    _ => (0, -by),
                };
                let [x, y] = curve.points[i];
                let points = self.moved(curve, i, step_of(x) + dx, step_of(y) + dy)?;
                Some(self.set(points, false))
            }
        }
    }

    /// The input and output numbers of the selected point, on 0..=255.
    pub fn set_numbers(&mut self, curve: &Curve, input: u8, output: u8) -> Option<CurveEdit> {
        let i = self.selection(curve)?;
        let points = self.moved(curve, i, i32::from(input), i32::from(output))?;
        Some(self.set(points, false))
    }

    /// The curve changed from outside (Undo, another photo or version, a
    /// reset): forget the selection and any press (B12).
    pub fn curve_changed(&mut self) {
        self.selected = None;
        self.drag = None;
    }

    /// Another channel is picked: its curve is another curve.
    pub fn set_channel(&mut self, channel: CurveChannel) {
        self.channel = channel;
        self.curve_changed();
    }

    /// A press in the plot is still down.
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }
}

/// The picked channel's curve.
pub fn curve_of(curves: &Curves, channel: CurveChannel) -> &Curve {
    match channel {
        CurveChannel::Master => &curves.master,
        CurveChannel::Red => &curves.red,
        CurveChannel::Green => &curves.green,
        CurveChannel::Blue => &curves.blue,
    }
}

pub fn curve_mut(curves: &mut Curves, channel: CurveChannel) -> &mut Curve {
    match channel {
        CurveChannel::Master => &mut curves.master,
        CurveChannel::Red => &mut curves.red,
        CurveChannel::Green => &mut curves.green,
        CurveChannel::Blue => &mut curves.blue,
    }
}

/// What the window keeps of the panel between frames.
#[derive(Debug)]
pub struct CurvesPanel {
    pub panel: ToolPanel,
    pub editor: CurveEditor,
    /// The plot's widget id, from the last time it was drawn (for the
    /// keyboard focus, and the tests that give it).
    pub plot_id: Option<egui::Id>,
    /// Where the plot was drawn, and the Input field's widget id and where
    /// it was drawn, as of the last frame (for the tests that drive the
    /// real widgets).
    pub plot_rect: Option<Rect>,
    pub input_field: Option<egui::Id>,
    pub input_rect: Option<Rect>,
    /// The curve the window last saw or made: photo, version, channel and
    /// points. When the document's curve is not this, the curve was
    /// changed from outside and the selection is forgotten (B12).
    seen: Option<(PhotoId, usize, CurveChannel, Vec<[f32; 2]>)>,
}

impl Default for CurvesPanel {
    fn default() -> Self {
        CurvesPanel {
            panel: ToolPanel {
                title: "Curves",
                open: true,
            },
            editor: CurveEditor::default(),
            plot_id: None,
            plot_rect: None,
            input_field: None,
            input_rect: None,
            seen: None,
        }
    }
}

impl CurvesPanel {
    /// Call each frame with the document's curves: if the picked channel's
    /// curve is not the one last seen or made (an Undo or Redo, another
    /// photo or version, a reset), the selection is forgotten.
    pub fn observe(&mut self, photo: PhotoId, version: usize, curves: &Curves) {
        let channel = self.editor.channel;
        let now = (
            photo,
            version,
            channel,
            curve_of(curves, channel).points.clone(),
        );
        if self.seen.as_ref().is_some_and(|seen| *seen != now) {
            self.editor.curve_changed();
        }
        self.seen = Some(now);
    }

    /// An edit the editor made is about to be acted on: the curve it makes
    /// is what will be seen next, not an outside change.
    pub fn made(&mut self, edit: &CurveEdit) {
        if let CurveEdit::SetPoints {
            channel, points, ..
        } = edit
            && let Some(seen) = &mut self.seen
            && seen.2 == *channel
        {
            seen.3 = points.clone();
        }
    }
}

/// What the panel shows.
pub struct CurvesView<'a> {
    pub curves: &'a Curves,
    /// The histogram of the picture going into Curves
    /// (`PhotoView::shown_curves_histogram`), if there is one. For the
    /// master channel the bins are the luminance of that picture, as the
    /// Levels graph's are.
    pub histogram: Option<&'a Histogram>,
    /// It is of what goes into Curves now (otherwise drawn dimmed).
    pub histogram_current: bool,
    /// A grey scan: the master channel alone.
    pub gray: bool,
    /// The Curves eyedropper in use, drawn pressed in.
    pub eyedropper: Option<Eyedropper>,
    /// The on-image button is pressed in.
    pub on_image: bool,
    /// The marker's input on the picked channel's curve, if the pointer is
    /// over the photo and its sample has come: a vertical line there and a
    /// dot where the curve sends it (Task 14).
    pub marker: Option<f32>,
    /// A press on the photo with the on-image button ended this frame
    /// while the plot had the keyboard. Its release is a click on the
    /// photo, which egui takes for a click away from the plot; the plot
    /// keeps the keyboard all the same while its point is picked, so the
    /// arrow keys nudge the point and do not step the photo (Ste's hand
    /// check of Task 14, step 4; decision 125).
    pub keep_keyboard: bool,
}

/// What the user did in the panel.
#[derive(Clone, Debug, PartialEq)]
pub enum CurvesChange {
    Pick(CurveChannel),
    Edit(CurveEdit),
    /// An eyedropper button was pressed (to use it, or to put it down).
    Eyedropper(Eyedropper),
    /// The on-image button was pressed.
    OnImage,
}

/// The edit as actions for the session: a step of a drag goes through the
/// drag driver (one undo step for the whole drag); the rest are edits on
/// their own. The drag's end is the driver's, when the button is up.
pub fn curve_edit_actions(
    edit: CurveEdit,
    drag: &mut DragDriver,
    new_token: impl FnOnce() -> Option<DragToken>,
) -> Vec<Action> {
    match edit {
        CurveEdit::SetPoints {
            channel,
            points,
            dragging,
        } => {
            let set = move |doc: &mut EditDoc| {
                curve_mut(&mut doc.tone.curves, channel).points = points;
            };
            match dragging {
                true => drag.step(new_token, "curves", set),
                false => vec![Action::Edit(Box::new(set))],
            }
        }
        CurveEdit::EndDrag => Vec::new(),
        CurveEdit::ResetChannel(channel) => vec![Action::Edit(Box::new(move |doc| {
            *curve_mut(&mut doc.tone.curves, channel) = Curve::identity();
        }))],
        CurveEdit::ResetAll => vec![Action::Edit(Box::new(|doc| {
            let on = doc.tone.curves.on;
            doc.tone.curves = Curves {
                on,
                ..Curves::default()
            };
        }))],
    }
}

/// A key press as the editor takes it: arrows, Delete and Backspace, `+`
/// (or `=`) and `−`, with no Ctrl, Alt or Command (those belong to
/// shortcuts).
pub fn key_of(key: egui::Key, modifiers: egui::Modifiers) -> Option<CurveKey> {
    use egui::Key;
    if modifiers.ctrl || modifiers.alt || modifiers.command || modifiers.mac_cmd {
        return None;
    }
    let kind = match key {
        Key::ArrowLeft => CurveKeyKind::Left,
        Key::ArrowRight => CurveKeyKind::Right,
        Key::ArrowUp => CurveKeyKind::Up,
        Key::ArrowDown => CurveKeyKind::Down,
        Key::Delete | Key::Backspace => CurveKeyKind::Delete,
        Key::Plus | Key::Equals => CurveKeyKind::NextPoint,
        Key::Minus => CurveKeyKind::PreviousPoint,
        _ => return None,
    };
    Some(CurveKey {
        key: kind,
        shift: modifiers.shift,
    })
}

/// Takes the editor's keys out of this frame's input.
fn take_keys(ui: &Ui) -> Vec<CurveKey> {
    ui.input_mut(|input| {
        let mut taken = Vec::new();
        input.events.retain(|event| match event {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => match key_of(*key, *modifiers) {
                Some(key) => {
                    taken.push(key);
                    false
                }
                None => true,
            },
            _ => true,
        });
        taken
    })
}

/// The bins of the picked channel.
pub fn bins_for(histogram: &Histogram, channel: CurveChannel) -> &[u32; 256] {
    match channel {
        CurveChannel::Master => &histogram.luma,
        CurveChannel::Red => &histogram.red,
        CurveChannel::Green => &histogram.green,
        CurveChannel::Blue => &histogram.blue,
    }
}

fn label(channel: CurveChannel) -> &'static str {
    match channel {
        CurveChannel::Master => "Master",
        CurveChannel::Red => "Red",
        CurveChannel::Green => "Green",
        CurveChannel::Blue => "Blue",
    }
}

/// The colour curves to outline faintly behind the Master curve: those
/// changed from a straight line, when `channel` is the Master view of a
/// colour scan, so the Curves eyedroppers (which set red, green and blue,
/// decision 119) are seen to have done something (Ste's idea from the
/// Task 14 hand check).
pub fn outlined_channels(curves: &Curves, channel: CurveChannel, gray: bool) -> Vec<CurveChannel> {
    if gray || channel != CurveChannel::Master {
        return Vec::new();
    }
    [CurveChannel::Red, CurveChannel::Green, CurveChannel::Blue]
        .into_iter()
        .filter(|c| !curve_of(curves, *c).is_identity())
        .collect()
}

/// A colour curve's outline on the Master view: its own colour, faint.
fn outline_colour(channel: CurveChannel) -> Color32 {
    let colour = match channel {
        CurveChannel::Red => Color32::from_rgb(235, 80, 80),
        CurveChannel::Green => Color32::from_rgb(80, 205, 80),
        CurveChannel::Blue => Color32::from_rgb(100, 140, 255),
        CurveChannel::Master => Color32::from_gray(200),
    };
    colour.gamma_multiply(0.6)
}

fn fill(channel: CurveChannel) -> Color32 {
    match channel {
        CurveChannel::Master => Color32::from_rgba_premultiplied(150, 150, 150, 200),
        CurveChannel::Red => Color32::from_rgba_premultiplied(190, 50, 50, 200),
        CurveChannel::Green => Color32::from_rgba_premultiplied(40, 160, 40, 200),
        CurveChannel::Blue => Color32::from_rgba_premultiplied(60, 90, 210, 200),
    }
}

/// The plot's widget id: the keyboard focus belongs to it.
pub fn plot_id() -> egui::Id {
    egui::Id::NULL.with("curves_plot")
}

/// The plot is no wider than this, in points.
const PLOT_MAX: f32 = 240.0;
/// A point's square, and the selected point's.
const MARK: f32 = 7.0;

/// A whole-number field on 0..=255, changing its value when Enter is
/// pressed or the field is left; and whether it came from dragging it.
/// Text typed and not committed is dropped when another point is selected,
/// because the field's id (salted by the caller) belongs to the point.
/// With the field's widget id and where it was drawn.
fn number(ui: &mut Ui, current: u8) -> (Option<(u8, bool)>, egui::Id, Rect) {
    let mut value = i32::from(current);
    let response = ui.add(
        egui::DragValue::new(&mut value)
            .range(0..=255)
            .speed(0.5)
            .update_while_editing(false),
    );
    let typed = response
        .changed()
        .then_some((value.clamp(0, 255) as u8, response.dragged()));
    (typed, response.id, response.rect)
}

fn plot(
    ui: &mut Ui,
    state: &mut CurvesPanel,
    view: &CurvesView,
    curve: &Curve,
) -> (Option<CurveEdit>, Curve) {
    let side = ui.available_width().clamp(HISTOGRAM_HEIGHT, PLOT_MAX);
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    // A steady id of its own, not one made from where it was laid out.
    let response = ui.interact(rect, plot_id(), Sense::click_and_drag());
    state.plot_id = Some(response.id);
    state.plot_rect = Some(rect);
    if view.keep_keyboard && !response.has_focus() && state.editor.selected.is_some() {
        response.request_focus();
    }
    let to_curve = |at: Pos2| {
        [
            (at.x - rect.left()) / rect.width(),
            (rect.bottom() - at.y) / rect.height(),
        ]
    };
    let to_screen = |[x, y]: [f32; 2]| {
        Pos2::new(
            rect.left() + x * rect.width(),
            rect.bottom() - y * rect.height(),
        )
    };
    let channel = state.editor.channel;

    // The pointer and the keys, worked on a copy of the curve so several in
    // one frame follow one another; the last edit has all of them.
    let mut edit = None;
    let mut working = curve.clone();
    fn apply(working: &mut Curve, edit: &mut Option<CurveEdit>, step: Option<CurveEdit>) {
        if let Some(CurveEdit::SetPoints { points, .. }) = &step {
            working.points = points.clone();
        }
        if step.is_some() {
            *edit = step;
        }
    }
    if response.enabled() {
        let (pressed, down, at) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.latest_pos(),
            )
        });
        if pressed && response.contains_pointer() {
            response.request_focus();
            if let Some(at) = at {
                let step = state.editor.press(&working, to_curve(at));
                apply(&mut working, &mut edit, step);
            }
        } else if state.editor.is_dragging() {
            let step = match (down, at) {
                (true, Some(at)) => state.editor.drag_to(&working, to_curve(at)),
                (true, None) => None,
                (false, _) => state.editor.release(),
            };
            apply(&mut working, &mut edit, step);
        }
        if response.has_focus() {
            // Arrow keys belong to the plot while it has the keyboard,
            // not to focus movement.
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..EventFilter::default()
                    },
                )
            });
            for key in take_keys(ui) {
                let step = state.editor.key(&working, key);
                apply(&mut working, &mut edit, step);
            }
            // The keyboard is kept while a point is selected, and given
            // back when none is (so the arrow keys step through photos).
            if state.editor.selected.is_none() {
                response.surrender_focus();
            }
        }
    }

    // Drawing.
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, Color32::from_gray(24));
    if let Some(histogram) = view.histogram {
        let fill = fill(channel).gamma_multiply(0.55 * strength(view.histogram_current));
        draw_bins(&painter, rect, bins_for(histogram, channel), fill);
    }
    let grid = Stroke::new(1.0, Color32::from_gray(62));
    for quarter in [0.25, 0.5, 0.75] {
        painter.line_segment([to_screen([quarter, 0.0]), to_screen([quarter, 1.0])], grid);
        painter.line_segment([to_screen([0.0, quarter]), to_screen([1.0, quarter])], grid);
    }
    painter.line_segment(
        [to_screen([0.0, 0.0]), to_screen([1.0, 1.0])],
        Stroke::new(1.0, Color32::from_gray(80)),
    );
    // On the Master view, the changed colour curves, faint, under it.
    let trace = |spline: &pe_engine::Spline| -> Vec<Pos2> {
        (0..=128)
            .map(|i| {
                let x = i as f32 / 128.0;
                to_screen([x, spline.eval(f64::from(x)) as f32])
            })
            .collect()
    };
    for colour in outlined_channels(view.curves, channel, view.gray) {
        let spline = curve_of(view.curves, colour).spline();
        painter.add(Shape::line(
            trace(&spline),
            Stroke::new(1.0, outline_colour(colour)),
        ));
    }
    let spline = working.spline();
    let line: Vec<Pos2> = (0..=128)
        .map(|i| {
            let x = i as f32 / 128.0;
            to_screen([x, spline.eval(f64::from(x)) as f32])
        })
        .collect();
    painter.add(Shape::line(line, Stroke::new(1.5, Color32::from_gray(235))));
    if let Some(x) = view.marker.filter(|x| x.is_finite()) {
        let x = x.clamp(0.0, 1.0);
        let marker = Color32::from_rgb(250, 200, 60);
        painter.line_segment(
            [to_screen([x, 0.0]), to_screen([x, 1.0])],
            Stroke::new(1.0, marker.gamma_multiply(0.8)),
        );
        let y = spline.eval(f64::from(x)) as f32;
        painter.circle(
            to_screen([x, y]),
            3.5,
            marker,
            Stroke::new(1.0, Color32::from_gray(24)),
        );
    }
    let selected = state.editor.selected.filter(|&i| i < working.points.len());
    for (i, point) in working.points.iter().enumerate() {
        let square = Rect::from_center_size(to_screen(*point), Vec2::splat(MARK));
        match selected == Some(i) {
            true => {
                painter.rect_filled(square, 0.0, Color32::WHITE);
                painter.rect_stroke(
                    square.expand(2.0),
                    0.0,
                    Stroke::new(1.0, Color32::from_rgb(250, 200, 60)),
                    egui::StrokeKind::Middle,
                );
            }
            false => {
                painter.rect_filled(square, 0.0, Color32::from_gray(24));
                painter.rect_stroke(
                    square,
                    0.0,
                    Stroke::new(1.0, Color32::from_gray(235)),
                    egui::StrokeKind::Middle,
                );
            }
        }
    }
    painter.rect_stroke(
        rect,
        2.0,
        Stroke::new(1.0, Color32::from_gray(90)),
        egui::StrokeKind::Inside,
    );
    (edit, working)
}

/// Draws the panel's body. Returns what was changed, if anything.
pub fn curves_ui(ui: &mut Ui, state: &mut CurvesPanel, view: &CurvesView) -> Option<CurvesChange> {
    let mut change = None;
    if view.gray && state.editor.channel != CurveChannel::Master {
        state.editor.set_channel(CurveChannel::Master);
    }
    let channel = state.editor.channel;

    // The channel: a grey scan has the master alone.
    if !view.gray {
        ui.horizontal(|ui| {
            for candidate in [
                CurveChannel::Master,
                CurveChannel::Red,
                CurveChannel::Green,
                CurveChannel::Blue,
            ] {
                if ui
                    .selectable_label(channel == candidate, label(candidate))
                    .clicked()
                    && channel != candidate
                {
                    change = Some(CurvesChange::Pick(candidate));
                }
            }
        });
    }

    let curve = curve_of(view.curves, channel).clone();
    let (edit, working) = plot(ui, state, view, &curve);
    let edited = matches!(edit, Some(CurveEdit::SetPoints { .. }));
    if let Some(edit) = edit {
        change = Some(CurvesChange::Edit(edit));
    }

    // The selected point's numbers, of the curve as the plot has just made
    // it (not the document's, which is a step behind). A number committed in
    // a frame where the plot made an edit is dropped.
    let plot = plot_id();
    let selected = state.editor.selected.and_then(|i| working.points.get(i));
    ui.horizontal(|ui| match selected {
        Some(point) => {
            let (input, output) = (step_of(point[0]) as u8, step_of(point[1]) as u8);
            ui.label("Input");
            let salt = (channel, state.editor.selected);
            let (typed_input, input_id, input_rect) =
                ui.push_id((salt, "input"), |ui| number(ui, input)).inner;
            state.input_field = Some(input_id);
            state.input_rect = Some(input_rect);
            ui.label("Output");
            let (typed_output, _, _) = ui.push_id((salt, "output"), |ui| number(ui, output)).inner;
            if !edited && (typed_input.is_some() || typed_output.is_some()) {
                let dragged =
                    typed_input.is_some_and(|(_, d)| d) || typed_output.is_some_and(|(_, d)| d);
                let input = typed_input.map_or(input, |(v, _)| v);
                let output = typed_output.map_or(output, |(v, _)| v);
                // The keyboard goes back to the plot, where the selected
                // point is: the arrow keys then nudge it, not the photo.
                ui.memory_mut(|m| m.request_focus(plot));
                if let Some(CurveEdit::SetPoints {
                    channel, points, ..
                }) = state.editor.set_numbers(&working, input, output)
                {
                    change = Some(CurvesChange::Edit(CurveEdit::SetPoints {
                        channel,
                        points,
                        dragging: dragged,
                    }));
                }
            }
        }
        None => {
            ui.label(
                egui::RichText::new("Click the curve to add a point.")
                    .small()
                    .weak(),
            );
        }
    });
    // The image tools: an eyedropper pressed in is in use, and so is
    // *On image*, until Esc, another tool, Undo or a switch. A grey scan
    // has the master's black and white alone.
    ui.add_enabled_ui(IMAGE_TOOLS_BUILT, |ui| {
        ui.horizontal(|ui| {
            for &which in eyedroppers_offered(view.gray) {
                let (name, hint) = match which {
                    Eyedropper::Black => ("Black", "Click the darkest part of the picture"),
                    Eyedropper::Grey => ("Grey", "Click a mid-tone that should be neutral"),
                    Eyedropper::White => ("White", "Click the brightest part of the picture"),
                };
                let button = egui::Button::new(name).selected(view.eyedropper == Some(which));
                let hint = format!("{hint}. Esc puts it down.");
                if ui.add(button).on_hover_text(hint).clicked() {
                    change = Some(CurvesChange::Eyedropper(which));
                }
            }
            let button = egui::Button::new("On image").selected(view.on_image);
            let hint = "Press on the picture, then drag up or down to change \
                        the curve there. Esc puts it down.";
            if ui.add(button).on_hover_text(hint).clicked() {
                change = Some(CurvesChange::OnImage);
            }
        });
    });
    ui.horizontal(|ui| {
        if ui
            .small_button("Reset channel")
            .on_hover_text("Put this channel's curve back to a straight line")
            .clicked()
        {
            change = Some(CurvesChange::Edit(CurveEdit::ResetChannel(channel)));
        }
    });

    // And what is drawn matches where the keys go: a point stays selected
    // only while the plot has the keyboard, or a field of the panel has it
    // (or a button is down on its way to one). Asked here, after the
    // fields, not in the plot: on the frame a click on a field is let go,
    // egui takes the keyboard from the plot before the field takes it, and
    // a Tab from the plot hands it on to the next widget drawn; both need
    // the fields drawn (decision 115).
    if ui.is_enabled() {
        let focused = ui.ctx().memory(|m| m.focused());
        let held = ui.input(|i| i.pointer.any_down());
        if focused.is_none()
            && !held
            && !state.editor.is_dragging()
            && state.editor.selected.is_some()
        {
            state.editor.selected = None;
            // The point and its fields were drawn selected this frame.
            ui.ctx().request_repaint();
        }
    }
    change
}

#[cfg(test)]
mod tests {
    use super::*;
    use pe_engine::Tone;

    #[test]
    fn the_master_view_outlines_the_changed_colour_curves() {
        let curves = pe_engine::Curves {
            red: curve(&[[0.0, 0.0], [s(100), s(140)], [1.0, 1.0]]),
            blue: curve(&[[0.0, s(20)], [1.0, 1.0]]),
            ..pe_engine::Curves::default()
        };
        assert_eq!(
            outlined_channels(&curves, CurveChannel::Master, false),
            vec![CurveChannel::Red, CurveChannel::Blue]
        );
        // Only on the Master view of a colour scan.
        assert!(outlined_channels(&curves, CurveChannel::Red, false).is_empty());
        assert!(outlined_channels(&curves, CurveChannel::Master, true).is_empty());
        // A changed master curve alone outlines nothing.
        let curves = pe_engine::Curves {
            master: curve(&[[0.0, 0.0], [s(100), s(140)], [1.0, 1.0]]),
            ..pe_engine::Curves::default()
        };
        assert!(outlined_channels(&curves, CurveChannel::Master, false).is_empty());
    }

    fn curve(points: &[[f32; 2]]) -> Curve {
        Curve {
            points: points.to_vec(),
        }
    }

    fn s(k: u32) -> f32 {
        k as f32 / 255.0
    }

    /// Whether `points` are a valid master curve and survive `make_valid`
    /// unchanged (a point it would drop shows as a changed count).
    fn valid(points: &[[f32; 2]]) -> bool {
        let mut tone = Tone::default();
        tone.curves.master.points = points.to_vec();
        let ok = tone.validate().is_ok();
        let before = tone.clone();
        tone.make_valid();
        ok && tone == before
    }

    fn points(edit: Option<CurveEdit>) -> Vec<[f32; 2]> {
        match edit {
            Some(CurveEdit::SetPoints { points, .. }) => points,
            other => panic!("expected new points, got {other:?}"),
        }
    }

    fn three() -> Curve {
        curve(&[[0.0, 0.0], [s(100), s(160)], [1.0, 1.0]])
    }

    #[test]
    fn click_on_empty_space_adds_a_point_on_the_curve() {
        let c = three();
        let mut ed = CurveEditor::default();
        let at = [0.75, 0.2];
        let new = points(ed.press(&c, at));
        assert_eq!(new.len(), 4);
        let added = new[2];
        assert!((added[0] - 0.75).abs() <= STEP / 2.0 + 1e-6, "{added:?}");
        assert!((added[1] - c.eval(added[0])).abs() < 1e-6, "on the curve");
        assert_eq!(ed.selected, Some(2));
        assert!(valid(&new));
        // The curve is the same where the point was added.
        let after = curve(&new);
        for x in [0.1, 0.5, 0.9] {
            assert!((after.eval(x) - c.eval(x)).abs() < 0.02, "{x}");
        }
    }

    #[test]
    fn click_on_a_point_selects_it() {
        let c = three();
        let mut ed = CurveEditor::default();
        let near = [s(100) + 0.01, s(160) - 0.01];
        assert_eq!(ed.press(&c, near), None, "selecting changes nothing");
        assert_eq!(ed.selected, Some(1));
        // The end points too.
        ed.release();
        assert_eq!(ed.press(&c, [0.01, 0.01]), None);
        assert_eq!(ed.selected, Some(0));
    }

    #[test]
    fn a_point_cannot_pass_its_neighbours() {
        let c = three();
        let mut ed = CurveEditor::default();
        ed.press(&c, [s(100), s(160)]);
        let way_right = points(ed.drag_to(&c, [1.0, 0.5]));
        assert_eq!(way_right[1][0], s(254), "one step short of the end point");
        assert_eq!(way_right.len(), 3);
        assert!(valid(&way_right));
        let way_left = points(ed.drag_to(&c, [0.0, 0.5]));
        assert_eq!(way_left[1][0], s(1));
        assert!(valid(&way_left));
        // Next to a neighbour that isn't on the grid.
        let odd = curve(&[[0.0, 0.0], [s(50), 0.5], [0.5019, 0.6], [1.0, 1.0]]);
        let mut ed = CurveEditor::default();
        ed.press(&odd, [s(50), 0.5]);
        let held = points(ed.drag_to(&odd, [0.9, 0.5]));
        assert_eq!(held[1][0], s(127));
        assert!(valid(&held));
    }

    #[test]
    fn dragging_off_the_box_removes_it() {
        let c = three();
        let mut ed = CurveEditor::default();
        ed.press(&c, [s(100), s(160)]);
        // Just outside: the point stays (clamped into the box).
        let inside = points(ed.drag_to(&c, [0.5, 1.05]));
        assert_eq!(inside.len(), 3);
        assert_eq!(inside[1][1], 1.0);
        // More than 0.1 out: gone, nothing selected.
        let gone = points(ed.drag_to(&c, [0.5, 1.2]));
        assert_eq!(gone, vec![[0.0, 0.0], [1.0, 1.0]]);
        assert_eq!(ed.selected, None);
        assert_eq!(ed.drag_to(&c, [0.5, 0.5]), None, "nothing left to drag");
        assert!(valid(&gone));
    }

    #[test]
    fn end_points_cannot_be_removed() {
        let c = three();
        for (grab, far) in [([0.0, 0.0], [-0.5, -0.5]), ([1.0, 1.0], [1.5, 1.5])] {
            let mut ed = CurveEditor::default();
            ed.press(&c, grab);
            // It is already in the corner: held there, so no edit at all.
            assert_eq!(ed.drag_to(&c, far), None);
            assert!(ed.selected.is_some(), "an end point is never removed");
            // From elsewhere on the same side, it is clamped into the box.
            let kept = points(ed.drag_to(&c, [far[0], 0.5]));
            assert_eq!(kept.len(), 3, "an end point is never removed");
            assert!(valid(&kept));
            ed.release();
        }
        // Nor by Delete or Backspace.
        for selected in [0, 2] {
            let mut ed = CurveEditor {
                selected: Some(selected),
                ..CurveEditor::default()
            };
            let delete = CurveKey {
                key: CurveKeyKind::Delete,
                shift: false,
            };
            assert_eq!(ed.key(&c, delete), None);
            assert_eq!(ed.selected, Some(selected));
        }
        // An end point moves within its neighbours.
        let mut ed = CurveEditor::default();
        ed.press(&c, [0.0, 0.0]);
        let moved = points(ed.drag_to(&c, [0.9, 0.3]));
        assert_eq!(moved[0][0], s(99), "one step short of its neighbour");
        assert_eq!(moved[0][1], s(77));
        assert!(valid(&moved));
    }

    fn key(kind: CurveKeyKind, shift: bool) -> CurveKey {
        CurveKey { key: kind, shift }
    }

    #[test]
    fn arrow_keys_nudge() {
        let c = three();
        let mut ed = CurveEditor {
            selected: Some(1),
            ..CurveEditor::default()
        };
        let up = points(ed.key(&c, key(CurveKeyKind::Up, false)));
        assert_eq!(up[1], [s(100), s(161)]);
        let down_ten = points(ed.key(&c, key(CurveKeyKind::Down, true)));
        assert_eq!(down_ten[1], [s(100), s(150)]);
        let right = points(ed.key(&c, key(CurveKeyKind::Right, false)));
        assert_eq!(right[1], [s(101), s(160)]);
        let left_ten = points(ed.key(&c, key(CurveKeyKind::Left, true)));
        assert_eq!(left_ten[1], [s(90), s(160)]);
        // Every nudge keeps the curve valid, wherever the point is, and
        // stops at its neighbours and the edges of the box.
        for selected in 0..3 {
            for kind in [
                CurveKeyKind::Left,
                CurveKeyKind::Right,
                CurveKeyKind::Up,
                CurveKeyKind::Down,
            ] {
                for shift in [false, true] {
                    let mut now = three();
                    let mut ed = CurveEditor {
                        selected: Some(selected),
                        ..CurveEditor::default()
                    };
                    for _ in 0..40 {
                        if let Some(CurveEdit::SetPoints { points, .. }) =
                            ed.key(&now, key(kind, shift))
                        {
                            assert!(valid(&points), "{kind:?} {shift} {points:?}");
                            assert_eq!(points.len(), 3);
                            now = curve(&points);
                        }
                    }
                }
            }
        }
        // Against a limit it says nothing.
        let mut ed = CurveEditor {
            selected: Some(2),
            ..CurveEditor::default()
        };
        assert_eq!(ed.key(&c, key(CurveKeyKind::Up, false)), None);
        assert_eq!(ed.key(&c, key(CurveKeyKind::Right, true)), None);
    }

    #[test]
    fn delete_removes_the_selected_point() {
        let c = three();
        let mut ed = CurveEditor {
            selected: Some(1),
            ..CurveEditor::default()
        };
        let gone = points(ed.key(&c, key(CurveKeyKind::Delete, false)));
        assert_eq!(gone, vec![[0.0, 0.0], [1.0, 1.0]]);
        assert_eq!(ed.selected, None);
        assert!(valid(&gone));
        // Nothing selected: nothing happens. And two points are the least.
        assert_eq!(ed.key(&c, key(CurveKeyKind::Delete, false)), None);
        let two = Curve::identity();
        let mut ed = CurveEditor {
            selected: Some(0),
            ..CurveEditor::default()
        };
        assert_eq!(ed.key(&two, key(CurveKeyKind::Delete, false)), None);
    }

    #[test]
    fn plus_and_minus_move_the_selection() {
        let c = three();
        let mut ed = CurveEditor::default();
        assert_eq!(ed.key(&c, key(CurveKeyKind::NextPoint, false)), None);
        assert_eq!(ed.selected, Some(0), "from nothing: the first");
        ed.key(&c, key(CurveKeyKind::NextPoint, false));
        assert_eq!(ed.selected, Some(1));
        ed.key(&c, key(CurveKeyKind::NextPoint, false));
        assert_eq!(ed.selected, Some(2));
        ed.key(&c, key(CurveKeyKind::NextPoint, false));
        assert_eq!(ed.selected, Some(0), "round to the first");
        ed.key(&c, key(CurveKeyKind::PreviousPoint, false));
        assert_eq!(ed.selected, Some(2), "and back round to the last");
        ed.key(&c, key(CurveKeyKind::PreviousPoint, false));
        assert_eq!(ed.selected, Some(1));
        let mut none = CurveEditor::default();
        none.key(&c, key(CurveKeyKind::PreviousPoint, false));
        assert_eq!(none.selected, Some(2), "from nothing: the last");
    }

    #[test]
    fn numbers_move_the_point() {
        let c = three();
        let mut ed = CurveEditor {
            selected: Some(1),
            ..CurveEditor::default()
        };
        let moved = points(ed.set_numbers(&c, 120, 30));
        assert_eq!(moved[1], [s(120), s(30)]);
        assert!(valid(&moved));
        // Past a neighbour: held one step short of it.
        let held = points(ed.set_numbers(&c, 255, 255));
        assert_eq!(held[1], [s(254), 1.0]);
        // No point selected: nothing.
        let mut none = CurveEditor::default();
        assert_eq!(none.set_numbers(&c, 5, 5), None);
        // Not an edit when nothing changes.
        assert_eq!(ed.set_numbers(&c, 100, 160), None);
        // Not on a dragged edit (the window says so for a dragged number).
        assert!(matches!(
            CurveEditor {
                selected: Some(1),
                ..CurveEditor::default()
            }
            .set_numbers(&c, 101, 160),
            Some(CurveEdit::SetPoints {
                dragging: false,
                ..
            })
        ));
    }

    #[test]
    fn the_seventeenth_point_is_not_added() {
        let sixteen: Vec<[f32; 2]> = (0..MAX_CURVE_POINTS as u32)
            .map(|i| [s(i * 16 + 1).min(1.0), s(i * 16)])
            .collect();
        let mut pts = sixteen;
        pts[0][0] = 0.0;
        pts[15][0] = 1.0;
        let c = curve(&pts);
        assert!(valid(&pts));
        let mut ed = CurveEditor::default();
        // Empty space between two points, outside every point's reach.
        assert_eq!(ed.press(&c, [s(8), 0.9]), None);
        assert_eq!(ed.selected, None);
        assert!(!ed.is_dragging(), "no drag was started");
        assert_eq!(ed.drag_to(&c, [0.5, 0.5]), None);
        // Fifteen points: the sixteenth is added.
        let mut fifteen = pts.clone();
        fifteen.remove(5);
        let mut ed = CurveEditor::default();
        let added = points(ed.press(&curve(&fifteen), [s(88), 0.9]));
        assert_eq!(added.len(), 16);
        assert!(valid(&added));
    }

    #[test]
    fn selection_is_forgotten_when_the_curve_changes_outside() {
        let c = three();
        let mut ed = CurveEditor::default();
        ed.press(&c, [s(100), s(160)]);
        assert_eq!(ed.selected, Some(1));
        ed.curve_changed();
        assert_eq!(ed.selected, None);
        assert!(!ed.is_dragging());
        // A channel change does the same.
        ed.selected = Some(1);
        ed.set_channel(CurveChannel::Red);
        assert_eq!(ed.channel, CurveChannel::Red);
        assert_eq!(ed.selected, None);
        // A selection past the end of a shorter curve is harmless.
        ed.selected = Some(5);
        assert_eq!(ed.key(&c, key(CurveKeyKind::Up, false)), None);
        assert_eq!(ed.selected, None);
    }

    #[test]
    fn a_drag_is_one_edit_stream_then_end() {
        let mut c = three();
        let mut ed = CurveEditor::default();
        // A press that adds a point is the first step of the drag.
        let first = ed.press(&c, [0.3, 0.3]);
        assert!(matches!(
            first,
            Some(CurveEdit::SetPoints { dragging: true, .. })
        ));
        c = curve(&points(first));
        assert!(ed.is_dragging());
        for at in [[0.32, 0.35], [0.34, 0.4], [0.36, 0.45]] {
            let step = ed.drag_to(&c, at);
            assert!(matches!(
                step,
                Some(CurveEdit::SetPoints { dragging: true, .. })
            ));
            c = curve(&points(step));
        }
        assert_eq!(ed.release(), Some(CurveEdit::EndDrag));
        assert!(!ed.is_dragging());
        assert_eq!(ed.release(), None, "one end only");
        assert_eq!(ed.drag_to(&c, [0.5, 0.5]), None, "no drag, no move");
        assert_eq!(c.points.len(), 4);
    }

    /// Every point the editor can make, at the narrowest spacing it
    /// allows, passes the engine's rules and survives `make_valid`.
    #[test]
    fn the_narrowest_spacing_the_editor_makes_is_valid() {
        // Sixteen points one step apart: each added in the widest gap, then
        // dragged hard against its left neighbour.
        let mut c = Curve::identity();
        while c.points.len() < MAX_CURVE_POINTS {
            let (left, right) = c
                .points
                .windows(2)
                .map(|p| (p[0][0], p[1][0]))
                .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
                .unwrap();
            let x = (left + right) / 2.0;
            let mut ed = CurveEditor::default();
            let added = ed.press(&c, [x, c.eval(x)]);
            c = curve(&points(added));
            let y = c.points[ed.selected.unwrap()][1];
            if let Some(CurveEdit::SetPoints { points, .. }) = ed.drag_to(&c, [left, y]) {
                assert!(valid(&points), "{points:?}");
                c = curve(&points);
            }
            ed.release();
        }
        assert_eq!(c.points.len(), MAX_CURVE_POINTS);
        assert!(valid(&c.points), "{:?}", c.points);
        let gaps: Vec<f32> = c
            .points
            .windows(2)
            .map(|p| (p[1][0] - p[0][0]) * 255.0)
            .collect();
        assert!(gaps.iter().all(|g| g.round() >= 1.0), "{gaps:?}");
        // And the saved file reads back the same.
        let mut tone = Tone::default();
        tone.curves.master = c.clone();
        let json = serde_json::to_string(&tone).unwrap();
        let back: Tone = serde_json::from_str(&json).unwrap();
        assert_eq!(back, tone);
        assert!(back.validate().is_ok());
    }

    #[test]
    fn a_press_outside_the_end_points_adds_nothing_and_does_not_panic() {
        // The black end point moved right: a press left of it.
        let c = curve(&[[s(99), 0.0], [s(150), 0.5], [1.0, 1.0]]);
        let mut ed = CurveEditor::default();
        assert_eq!(ed.press(&c, [0.1, 0.9]), None);
        assert!(!ed.is_dragging());
        // The white end point moved left: a press right of it.
        let c = curve(&[[0.0, 0.0], [s(50), 0.5], [s(150), 1.0]]);
        assert_eq!(ed.press(&c, [0.9, 0.1]), None);
        assert!(!ed.is_dragging());
    }

    #[test]
    fn a_press_that_does_not_move_edits_nothing() {
        let c = three();
        // Selecting: a still pointer, even off the point's centre.
        let mut ed = CurveEditor::default();
        let near = [s(100) + 0.01, s(160) - 0.01];
        assert_eq!(ed.press(&c, near), None);
        assert_eq!(ed.drag_to(&c, near), None);
        assert_eq!(ed.drag_to(&c, near), None);
        // Then moving by an amount moves by that amount.
        let moved = points(ed.drag_to(&c, [near[0] + 0.1, near[1]]));
        assert_eq!(moved[1], [at_step(step_of(s(100) + 0.1)), s(160)]);
        // Adding: the point is on the curve, the pointer is not.
        let mut ed = CurveEditor::default();
        let at = [0.75, 0.2];
        let added = ed.press(&c, at);
        let c2 = curve(&points(added));
        assert_eq!(ed.drag_to(&c2, at), None);
        assert_eq!(ed.drag_to(&c2, at), None);
    }

    fn set(dragging: bool) -> CurveEdit {
        CurveEdit::SetPoints {
            channel: CurveChannel::Master,
            points: vec![[0.0, 0.0], [1.0, 1.0]],
            dragging,
        }
    }

    fn token() -> DragToken {
        DragToken {
            photo: 1,
            version: 0,
            id: 7,
        }
    }

    #[test]
    fn a_drag_of_curve_steps_is_start_edits_then_one_end() {
        let mut driver = DragDriver::default();
        let names = |actions: &[Action]| -> Vec<&'static str> {
            actions
                .iter()
                .map(|a| match a {
                    Action::StartDrag(_) => "start",
                    Action::EditDrag { .. } => "edit",
                    Action::EndDrag(_) => "end",
                    Action::Edit(_) => "plain",
                    _ => "other",
                })
                .collect()
        };
        let first = curve_edit_actions(set(true), &mut driver, || Some(token()));
        assert_eq!(names(&first), ["start", "edit"]);
        let second = curve_edit_actions(set(true), &mut driver, || panic!("no new token"));
        assert_eq!(names(&second), ["edit"]);
        // The end is the driver's, once the button is up.
        assert!(curve_edit_actions(CurveEdit::EndDrag, &mut driver, || None).is_empty());
        let end = driver.frame(false, false, Some(token()));
        assert!(matches!(end, Some(Action::EndDrag(t)) if t == token()));
        // An edit that is not a drag step is one edit on its own.
        let plain = curve_edit_actions(set(false), &mut driver, || None);
        assert_eq!(names(&plain), ["plain"]);
        for reset in [
            CurveEdit::ResetChannel(CurveChannel::Red),
            CurveEdit::ResetAll,
        ] {
            let actions = curve_edit_actions(reset, &mut driver, || None);
            assert_eq!(names(&actions), ["plain"]);
        }
    }

    #[test]
    fn the_panel_forgets_the_selection_only_for_outside_changes() {
        let mut panel = CurvesPanel::default();
        let mut curves = Curves::default();
        panel.observe(1, 0, &curves);
        panel.editor.selected = Some(1);
        panel.observe(1, 0, &curves);
        assert_eq!(panel.editor.selected, Some(1), "nothing changed");
        // The editor's own edit, then the document showing it.
        let mine = CurveEdit::SetPoints {
            channel: CurveChannel::Master,
            points: vec![[0.0, 0.0], [0.5, 0.7], [1.0, 1.0]],
            dragging: true,
        };
        panel.made(&mine);
        curves.master.points = vec![[0.0, 0.0], [0.5, 0.7], [1.0, 1.0]];
        panel.observe(1, 0, &curves);
        assert_eq!(panel.editor.selected, Some(1), "its own edit");
        // An Undo (the curve is as it was), another version, another photo.
        curves.master = Curve::identity();
        panel.observe(1, 0, &curves);
        assert_eq!(panel.editor.selected, None, "undo");
        for (photo, version) in [(1, 1), (2, 1)] {
            panel.editor.selected = Some(0);
            panel.observe(photo, version, &curves);
            assert_eq!(panel.editor.selected, None, "{photo} {version}");
        }
    }

    #[test]
    fn keys_as_the_editor_takes_them() {
        use eframe::egui::{Key, Modifiers};
        let plain = Modifiers::NONE;
        let shift = Modifiers::SHIFT;
        let kind = |key, modifiers| key_of(key, modifiers).map(|k| (k.key, k.shift));
        assert_eq!(
            kind(Key::ArrowLeft, plain),
            Some((CurveKeyKind::Left, false))
        );
        assert_eq!(kind(Key::ArrowUp, shift), Some((CurveKeyKind::Up, true)));
        assert_eq!(
            kind(Key::Backspace, plain),
            Some((CurveKeyKind::Delete, false))
        );
        assert_eq!(
            kind(Key::Delete, plain),
            Some((CurveKeyKind::Delete, false))
        );
        assert_eq!(
            kind(Key::Plus, plain),
            Some((CurveKeyKind::NextPoint, false))
        );
        assert_eq!(
            kind(Key::Equals, shift),
            Some((CurveKeyKind::NextPoint, true))
        );
        assert_eq!(
            kind(Key::Minus, plain),
            Some((CurveKeyKind::PreviousPoint, false))
        );
        assert_eq!(kind(Key::ArrowLeft, Modifiers::COMMAND), None);
        assert_eq!(kind(Key::ArrowLeft, Modifiers::ALT), None);
        assert_eq!(kind(Key::Escape, plain), None, "Esc is not the editor's");
        assert_eq!(kind(Key::Tab, plain), None, "Tab is egui's");
    }

    #[test]
    fn a_press_on_the_image_takes_a_point_within_two_steps_and_adds_beyond() {
        let curve = three();
        let mid = curve.points[1][0];
        // Within 2/255 either side: the point is taken, nothing added.
        for delta in [0.0, 1.0, -1.0, 2.0, -2.0] {
            let grab = grab_at_input(&curve, mid + delta / 255.0);
            assert_eq!(
                grab,
                Grab {
                    index: 1,
                    points: None
                },
                "{delta}"
            );
        }
        // Three steps away is a new point, at the nearest grid input, on
        // the curve.
        let input = mid + 3.0 / 255.0;
        let grab = grab_at_input(&curve, input);
        let points = grab.points.expect("a point is added");
        assert_eq!(points.len(), 4);
        assert_eq!(grab.index, 2);
        assert_eq!(points[2][0], at_step(step_of(input)));
        assert!((points[2][1] - curve.eval(points[2][0])).abs() < 1e-6);
        assert!(valid(&points));
        // Outside the end points (one moved in): the nearest end is taken.
        let moved = curve_of_points(&[[0.2, 0.1], [0.6, 0.5], [0.9, 0.9]]);
        assert_eq!(
            grab_at_input(&moved, 0.05),
            Grab {
                index: 0,
                points: None
            }
        );
        assert_eq!(
            grab_at_input(&moved, 0.99),
            Grab {
                index: 2,
                points: None
            }
        );
        // Not a number: the start.
        assert_eq!(grab_at_input(&curve, f32::NAN).points, None);
    }

    fn curve_of_points(points: &[[f32; 2]]) -> Curve {
        Curve {
            points: points.to_vec(),
        }
    }

    #[test]
    fn a_press_on_the_image_never_makes_a_seventeenth_point() {
        let full: Vec<[f32; 2]> = (0..16)
            .map(|i| [i as f32 / 15.0, i as f32 / 15.0])
            .collect();
        let curve = curve_of_points(&full);
        for k in 0..60 {
            let grab = grab_at_input(&curve, k as f32 / 59.0);
            assert_eq!(grab.points, None, "{k}");
            assert!(grab.index < 16);
        }
    }

    #[test]
    fn a_drag_on_the_image_moves_the_output_only() {
        let curve = three();
        let x = curve.points[1][0];
        let points = moved_output(&curve, 1, 0.9).unwrap();
        assert_eq!(points[1][0], x);
        assert_eq!(step_of(points[1][1]), step_of(0.9));
        assert!(valid(&points));
        // The same grid place, or no such point: nothing.
        assert_eq!(moved_output(&curve, 1, curve.points[1][1]), None);
        assert_eq!(moved_output(&curve, 9, 0.5), None);
        // Held in the box.
        assert_eq!(moved_output(&curve, 1, 7.0).unwrap()[1][1], 1.0);
        assert_eq!(moved_output(&curve, 1, -7.0).unwrap()[1][1], 0.0);
    }
}
