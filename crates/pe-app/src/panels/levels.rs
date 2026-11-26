//! The Levels panel (plan, Task 11): the picked channel's histogram with
//! three input handles under it, an output gradient with two handles,
//! numbers for all five values, and the eyedropper buttons (Task 12).
//!
//! The mapping between handles and values is pure and kept apart from the
//! drawing: the handles are on a 0–255 scale, snapped to whole steps of
//! 1/255, and a handle being dragged stops 2/255 short of the other by
//! itself, so what the panel makes is already valid and never leans on
//! `make_valid` (which would make the other handle jump).

use crate::panels::histogram::{HEIGHT as HISTOGRAM_HEIGHT, draw_bins, strength};
use crate::panels::tool_panel::IMAGE_TOOLS_BUILT;
use crate::tools::eyedroppers_offered;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use pe_engine::{Histogram, Levels, LevelsChannel};

/// Input black stays this far below input white (`Tone::validate`).
pub const GAP: f32 = 2.0 / 255.0;
/// Gamma's limits, as the engine states them.
pub const GAMMA_MIN: f32 = 0.10;
pub const GAMMA_MAX: f32 = 9.99;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LevelsChannelPick {
    #[default]
    Master,
    Red,
    Green,
    Blue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputHandle {
    Black,
    Grey,
    White,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputHandle {
    Black,
    White,
}

/// Where the grey handle sits, 0..=1 on the same scale as the other two:
/// at the input value that comes out half way, which is
/// `black + (white − black) × 0.5^gamma`. It is always between black and
/// white, and when they move it moves with them (the gamma is unchanged).
pub fn grey_position(ch: &LevelsChannel) -> f32 {
    ch.in_black + (ch.in_white - ch.in_black) * 0.5_f32.powf(ch.gamma)
}

/// The input handles: black, grey, white.
pub fn input_positions(ch: &LevelsChannel) -> [f32; 3] {
    [ch.in_black, grey_position(ch), ch.in_white]
}

/// `ch` with an input handle moved to `pos` (0..=1).
pub fn with_input(ch: &LevelsChannel, handle: InputHandle, pos: f32) -> LevelsChannel {
    let mut out = ch.clone();
    match handle {
        // On the grid, and no closer than the gap. The limit is worked out
        // from the other handle as it is, grid or not, so the gap holds on
        // the grid however the arithmetic rounds (`Tone::validate`).
        InputHandle::Black => {
            out.in_black = snap(pos).min(ch.in_white - GAP).max(0.0);
        }
        InputHandle::White => {
            out.in_white = snap(pos).max(ch.in_black + GAP).min(1.0);
        }
        InputHandle::Grey => {
            // The inverse of `grey_position`: where `pos` is between black
            // and white gives the gamma that puts the half-way output
            // there, to the two places it is shown with.
            let u = (pos - ch.in_black) / (ch.in_white - ch.in_black);
            let gamma = match u > 0.0 {
                true => -u.log2(),
                false => GAMMA_MAX,
            };
            out.gamma = clean_gamma(gamma);
        }
    }
    out
}

/// A gamma as shown and kept: to two places, within the limits.
pub fn clean_gamma(gamma: f32) -> f32 {
    ((gamma * 100.0).round() / 100.0).clamp(GAMMA_MIN, GAMMA_MAX)
}

/// A value 0..=1 to the nearest step of 1/255.
fn snap(pos: f32) -> f32 {
    (pos.clamp(0.0, 1.0) * 255.0).round() / 255.0
}

/// `ch` with an output handle moved to `pos` (0..=1).
pub fn with_output(ch: &LevelsChannel, handle: OutputHandle, pos: f32) -> LevelsChannel {
    let mut out = ch.clone();
    match handle {
        OutputHandle::Black => out.out_black = snap(pos),
        OutputHandle::White => out.out_white = snap(pos),
    }
    out
}

/// The channel `pick` names.
pub fn channel(levels: &Levels, pick: LevelsChannelPick) -> &LevelsChannel {
    match pick {
        LevelsChannelPick::Master => &levels.master,
        LevelsChannelPick::Red => &levels.red,
        LevelsChannelPick::Green => &levels.green,
        LevelsChannelPick::Blue => &levels.blue,
    }
}

/// The channel `pick` names, to be changed.
pub fn channel_mut(levels: &mut Levels, pick: LevelsChannelPick) -> &mut LevelsChannel {
    match pick {
        LevelsChannelPick::Master => &mut levels.master,
        LevelsChannelPick::Red => &mut levels.red,
        LevelsChannelPick::Green => &mut levels.green,
        LevelsChannelPick::Blue => &mut levels.blue,
    }
}

/// A value 0..=1 as an x in a bar `width` wide starting at `left`.
pub fn x_of(pos: f32, left: f32, width: f32) -> f32 {
    left + pos * width
}

/// The value 0..=1 under `x` in a bar `width` wide starting at `left`,
/// kept inside the bar.
pub fn pos_of(x: f32, left: f32, width: f32) -> f32 {
    ((x - left) / width).clamp(0.0, 1.0)
}

/// Which eyedropper (what each does: [`crate::tools::levels_eyedropper`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eyedropper {
    Black,
    Grey,
    White,
}

/// Which tool an image tool belongs to (`ImageTool::Eyedropper { panel,
/// which }`, and the sample's purpose). The Curves panel is Task 13.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Levels,
    Curves,
}

/// What the panel shows.
pub struct LevelsView<'a> {
    pub levels: &'a Levels,
    pub pick: LevelsChannelPick,
    /// The histogram to draw, if there is one: of the picture going into
    /// Levels (`PhotoView::shown_levels_histogram`), so it stays put under
    /// the handles as they move, as in Photoshop (Ste, 17 November).
    pub histogram: Option<&'a Histogram>,
    /// It is of what goes into Levels now (otherwise drawn dimmed).
    pub histogram_current: bool,
    /// A grey scan: the master channel alone.
    pub gray: bool,
    /// The eyedropper in use, drawn pressed in.
    pub eyedropper: Option<Eyedropper>,
    /// What the last eyedropper click had to say (the grey point's "Pick a
    /// mid-tone"), under the buttons.
    pub note: Option<&'a str>,
}

/// What the user changed.
#[derive(Clone, Debug, PartialEq)]
pub enum LevelsChange {
    /// A channel's new values. `dragging`: a handle or number is being
    /// dragged, so the steps are one undo step (B4); otherwise this is one
    /// edit on its own (a number typed in).
    ///
    /// `alt`: this step is of an input black or white handle dragged with
    /// Alt held, which shows the clipping overlay for as long as it lasts
    /// (call C9; B12, decision 91). It is said again with every step of
    /// the drag, so letting Alt go turns it off at once, and the drag's end,
    /// which sends no step, does too.
    Set {
        channel: LevelsChannelPick,
        value: LevelsChannel,
        dragging: bool,
        alt: bool,
    },
    Pick(LevelsChannelPick),
    /// An eyedropper button was pressed (to use it, or to put it down).
    Eyedropper(Eyedropper),
}

/// Whether dragging `handle` with Alt held (`alt`) shows the clipping
/// overlay: the input black and white do, the grey handle does not.
pub fn alt_shows_clipping(handle: InputHandle, alt: bool) -> bool {
    alt && matches!(handle, InputHandle::Black | InputHandle::White)
}

/// The channel shown: a grey scan has the master alone.
pub fn effective_pick(pick: LevelsChannelPick, gray: bool) -> LevelsChannelPick {
    match gray {
        true => LevelsChannelPick::Master,
        false => pick,
    }
}

/// The bins of the picked channel: the master's are the luminance's.
pub fn bins_for(histogram: &Histogram, pick: LevelsChannelPick) -> &[u32; 256] {
    match pick {
        LevelsChannelPick::Master => &histogram.luma,
        LevelsChannelPick::Red => &histogram.red,
        LevelsChannelPick::Green => &histogram.green,
        LevelsChannelPick::Blue => &histogram.blue,
    }
}

fn pick_label(pick: LevelsChannelPick) -> &'static str {
    match pick {
        LevelsChannelPick::Master => "Master",
        LevelsChannelPick::Red => "Red",
        LevelsChannelPick::Green => "Green",
        LevelsChannelPick::Blue => "Blue",
    }
}

/// Where the colour channels' own Levels have moved, shown faintly on the
/// Master view so a change made there (by an eyedropper, which sets red,
/// green and blue, or on a channel's own tab) is seen without switching
/// tabs (Ste's idea from the Task 14 hand check).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelMarks {
    /// On the input scale: each channel's black, grey and white handle
    /// that is not where it starts (0, the middle, 1).
    pub input: Vec<(LevelsChannelPick, f32)>,
    /// On the output scale: each channel's output black and white that is
    /// not 0 or 1.
    pub output: Vec<(LevelsChannelPick, f32)>,
}

/// The marks to draw for `levels` when `pick` is on show: none unless it
/// is the Master view of a colour scan.
pub fn channel_marks(levels: &Levels, pick: LevelsChannelPick, gray: bool) -> ChannelMarks {
    let mut marks = ChannelMarks::default();
    if gray || pick != LevelsChannelPick::Master {
        return marks;
    }
    let start = LevelsChannel::default();
    for colour in [
        LevelsChannelPick::Red,
        LevelsChannelPick::Green,
        LevelsChannelPick::Blue,
    ] {
        let ch = channel(levels, colour);
        for (at, from) in input_positions(ch).into_iter().zip(input_positions(&start)) {
            if at != from {
                marks.input.push((colour, at));
            }
        }
        for (at, from) in [
            (ch.out_black, start.out_black),
            (ch.out_white, start.out_white),
        ] {
            if at != from {
                marks.output.push((colour, at));
            }
        }
    }
    marks
}

fn pick_fill(pick: LevelsChannelPick) -> Color32 {
    match pick {
        LevelsChannelPick::Master => Color32::from_rgba_premultiplied(150, 150, 150, 200),
        LevelsChannelPick::Red => Color32::from_rgba_premultiplied(190, 50, 50, 200),
        LevelsChannelPick::Green => Color32::from_rgba_premultiplied(40, 160, 40, 200),
        LevelsChannelPick::Blue => Color32::from_rgba_premultiplied(60, 90, 210, 200),
    }
}

/// A colour channel's mark on the Master view: its own colour, bright
/// enough to see on the histogram and on the output bar, and half clear.
fn mark_colour(pick: LevelsChannelPick) -> Color32 {
    let colour = match pick {
        LevelsChannelPick::Red => Color32::from_rgb(235, 80, 80),
        LevelsChannelPick::Green => Color32::from_rgb(80, 205, 80),
        LevelsChannelPick::Blue => Color32::from_rgb(100, 140, 255),
        LevelsChannelPick::Master => Color32::from_gray(200),
    };
    colour.gamma_multiply(0.85)
}

/// How tall an input mark is, up from the foot of the histogram.
const MARK_HEIGHT: f32 = 10.0;

/// How tall a strip of handles is, and how far a handle's grip reaches
/// either side of its point.
const STRIP: f32 = 16.0;
const GRIP: f32 = 7.0;

/// Where a press on a strip of handles has got to.
#[derive(Clone, Copy, Debug)]
struct Grab {
    press_x: f32,
    /// The handle taken (an index into the strip's handles), once the
    /// pointer has moved far enough to say which way it is going.
    taken: Option<usize>,
    /// The press was out of reach of every handle.
    empty: bool,
    /// From the pointer to the handle's centre at that moment: the handle
    /// keeps its place under the pointer instead of jumping to it.
    offset: f32,
}

/// A strip of handles (triangles pointing up), `items` being each one's
/// meaning, place (0..=1), fill and outline, in the order they are drawn.
/// One drag is taken by one handle: the nearest the press, told apart from
/// ones as near by `can_move` (see [`pick_handle`]); it is chosen once the
/// pointer has moved, so a press that doesn't move changes nothing, and
/// the handle then moves by as much as the pointer does. Returns the handle
/// being dragged and its new place.
fn handles<H: Copy>(
    ui: &mut Ui,
    strip: Rect,
    id: egui::Id,
    items: &[(H, f32, Color32, Color32)],
    can_move: impl Fn(H, bool) -> bool,
) -> Option<(H, f32)> {
    // Reaches a little beyond the strip, so a handle at either end can be
    // taken.
    let response = ui.interact(strip.expand2(Vec2::new(GRIP, 0.0)), id, Sense::drag());
    let xs: Vec<(usize, f32)> = items
        .iter()
        .enumerate()
        .map(|(i, (_, pos, _, _))| (i, x_of(*pos, strip.left(), strip.width())))
        .collect();
    let key = id.with("grab");
    let mut result = None;
    let mut lit = None;
    if response.drag_started()
        && let Some(at) = response.interact_pointer_pos()
    {
        let grab = Grab {
            press_x: at.x,
            taken: None,
            empty: false,
            offset: 0.0,
        };
        ui.data_mut(|data| data.insert_temp(key, grab));
    }
    if response.dragged()
        && let Some(at) = response.interact_pointer_pos()
        && let Some(mut grab) = ui.data(|data| data.get_temp::<Grab>(key))
    {
        if grab.taken.is_none() && !grab.empty && (at.x - grab.press_x).abs() >= 1.0 {
            let right = at.x > grab.press_x;
            grab.taken = pick_handle(grab.press_x, &xs, right, |i, right| {
                can_move(items[i].0, right)
            });
            grab.empty = grab.taken.is_none();
            if let Some(i) = grab.taken {
                grab.offset = xs[i].1 - grab.press_x;
            }
        }
        if let Some(i) = grab.taken {
            let pos = pos_of(at.x + grab.offset, strip.left(), strip.width());
            result = Some((items[i].0, pos));
            lit = Some(i);
        }
        ui.data_mut(|data| data.insert_temp(key, grab));
    } else if let Some(at) = response.hover_pos() {
        lit = pick_handle(at.x, &xs, true, |_, _| true);
    }
    if response.drag_stopped() {
        ui.data_mut(|data| data.remove::<Grab>(key));
    }
    for (i, (_, _, fill, outline)) in items.iter().enumerate() {
        let x = xs[i].1;
        let outline = match lit == Some(i) {
            true => Color32::from_rgb(120, 170, 255),
            false => *outline,
        };
        let triangle = vec![
            Pos2::new(x, strip.top() + 1.0),
            Pos2::new(x - 5.0, strip.bottom() - 1.0),
            Pos2::new(x + 5.0, strip.bottom() - 1.0),
        ];
        ui.painter().add(Shape::convex_polygon(
            triangle,
            *fill,
            Stroke::new(1.0, outline),
        ));
    }
    result
}

/// A black-to-white bar, `rect` wide, for the output scale.
fn gradient(ui: &Ui, rect: Rect) {
    // One mesh, with the colour running smoothly along it.
    let mut mesh = egui::Mesh::default();
    let top_left = Color32::BLACK;
    let top_right = Color32::WHITE;
    let base = mesh.vertices.len() as u32;
    for (pos, colour) in [
        (rect.left_top(), top_left),
        (rect.right_top(), top_right),
        (rect.right_bottom(), top_right),
        (rect.left_bottom(), top_left),
    ] {
        mesh.colored_vertex(pos, colour);
    }
    mesh.add_triangle(base, base + 1, base + 2);
    mesh.add_triangle(base, base + 2, base + 3);
    ui.painter().add(Shape::mesh(mesh));
}

/// A whole number of the 0–255 scale, for a field.
fn steps(value: f32) -> i32 {
    (value * 255.0).round() as i32
}

/// Whether an input handle can move any further to the right or left.
pub fn can_move(ch: &LevelsChannel, handle: InputHandle, right: bool) -> bool {
    let (black, white) = (steps(ch.in_black), steps(ch.in_white));
    match (handle, right) {
        // Two steps stay between black and white.
        (InputHandle::Black, true) | (InputHandle::White, false) => white - black > 2,
        (InputHandle::Black, false) => black > 0,
        (InputHandle::White, true) => white < 255,
        // A smaller gamma puts the grey handle further right.
        (InputHandle::Grey, true) => ch.gamma > GAMMA_MIN,
        (InputHandle::Grey, false) => ch.gamma < GAMMA_MAX,
    }
}

/// Which of `handles` (each with its x) a press at `press_x` takes, when
/// the pointer then moves `right` or left: the one whose centre is nearest
/// the press, if it is within reach (`GRIP`); handles about as near as each
/// other (within half a point) are told apart by which can move that way,
/// and then by order.
pub fn pick_handle<H: Copy>(
    press_x: f32,
    handles: &[(H, f32)],
    right: bool,
    can_move: impl Fn(H, bool) -> bool,
) -> Option<H> {
    let near: Vec<(H, f32)> = handles
        .iter()
        .map(|&(handle, x)| (handle, (x - press_x).abs()))
        .filter(|(_, distance)| *distance <= GRIP)
        .collect();
    let nearest = near.iter().map(|(_, d)| *d).fold(f32::INFINITY, f32::min);
    let tied: Vec<H> = near
        .iter()
        .filter(|(_, distance)| distance - nearest < 0.5)
        .map(|(handle, _)| *handle)
        .collect();
    tied.iter()
        .copied()
        .find(|handle| can_move(*handle, right))
        .or_else(|| tied.first().copied())
}

/// A whole-number field. It changes its value when Enter is pressed or the
/// field is left, not on every key typed (that would be an undo step for
/// each). Returns the new value and whether it came from dragging the
/// number.
fn int_field(
    ui: &mut Ui,
    current: i32,
    range: std::ops::RangeInclusive<i32>,
) -> Option<(i32, bool)> {
    let mut value = current;
    let response = ui.add(
        egui::DragValue::new(&mut value)
            .range(range)
            .speed(0.5)
            .update_while_editing(false),
    );
    response.changed().then_some((value, response.dragged()))
}

/// The gamma field, as [`int_field`].
fn gamma_field(ui: &mut Ui, current: f32) -> Option<(f32, bool)> {
    let mut value = current;
    let response = ui.add(
        egui::DragValue::new(&mut value)
            .range(GAMMA_MIN..=GAMMA_MAX)
            .speed(0.01)
            .fixed_decimals(2)
            .update_while_editing(false),
    );
    response.changed().then_some((value, response.dragged()))
}

/// Draws the panel's body. Returns what was changed, if anything.
pub fn levels_ui(ui: &mut Ui, view: &LevelsView) -> Option<LevelsChange> {
    let mut change = None;
    let pick = effective_pick(view.pick, view.gray);
    let ch = channel(view.levels, pick).clone();

    // The channel.
    if !view.gray {
        ui.horizontal(|ui| {
            for candidate in [
                LevelsChannelPick::Master,
                LevelsChannelPick::Red,
                LevelsChannelPick::Green,
                LevelsChannelPick::Blue,
            ] {
                if ui
                    .selectable_label(pick == candidate, pick_label(candidate))
                    .clicked()
                    && pick != candidate
                {
                    change = Some(LevelsChange::Pick(candidate));
                }
            }
        });
    }

    let set = |value: LevelsChannel, dragging: bool| LevelsChange::Set {
        channel: pick,
        value,
        dragging,
        alt: false,
    };
    let width = ui.available_width();

    // The histogram of the picked channel, and the input handles under it.
    let (plot, _) =
        ui.allocate_exact_size(Vec2::new(width, HISTOGRAM_HEIGHT * 0.8), Sense::hover());
    ui.painter().rect_filled(plot, 2.0, Color32::from_gray(24));
    if let Some(histogram) = view.histogram {
        let painter = ui.painter_at(plot);
        let fill = pick_fill(pick).gamma_multiply(strength(view.histogram_current));
        draw_bins(&painter, plot, bins_for(histogram, pick), fill);
    }
    let marks = channel_marks(view.levels, pick, view.gray);
    for (colour, at) in &marks.input {
        let x = x_of(*at, plot.left(), plot.width());
        ui.painter().line_segment(
            [
                Pos2::new(x, plot.bottom() - MARK_HEIGHT),
                Pos2::new(x, plot.bottom()),
            ],
            Stroke::new(2.0, mark_colour(*colour)),
        );
    }
    let (strip, _) = ui.allocate_exact_size(Vec2::new(width, STRIP), Sense::hover());
    let base = ui.scope_id().with("levels_handles").with(pick as u8);
    let [black, grey, white] = input_positions(&ch);
    // Black, grey, white: the order a tie is settled in (and the order
    // they are drawn, so white is on top at the right).
    let items = [
        (
            InputHandle::Black,
            black,
            Color32::BLACK,
            Color32::from_gray(200),
        ),
        (
            InputHandle::Grey,
            grey,
            Color32::from_gray(128),
            Color32::from_gray(200),
        ),
        (
            InputHandle::White,
            white,
            Color32::WHITE,
            Color32::from_gray(90),
        ),
    ];
    let movable = |handle, right| can_move(&ch, handle, right);
    if let Some((which, at)) = handles(ui, strip, base.with("input"), &items, movable) {
        let alt = alt_shows_clipping(which, ui.input(|i| i.modifiers.alt));
        change = Some(match set(with_input(&ch, which, at), true) {
            LevelsChange::Set {
                channel,
                value,
                dragging,
                ..
            } => LevelsChange::Set {
                channel,
                value,
                dragging,
                alt,
            },
            other => other,
        });
    }

    // The input numbers.
    ui.horizontal(|ui| {
        ui.label("Input");
        if let Some((black, dragged)) = int_field(ui, steps(ch.in_black), 0..=253) {
            let value = with_input(&ch, InputHandle::Black, black as f32 / 255.0);
            change = Some(set(value, dragged));
        }
        if let Some((gamma, dragged)) = gamma_field(ui, ch.gamma) {
            let gamma = clean_gamma(gamma);
            change = Some(set(
                LevelsChannel {
                    gamma,
                    ..ch.clone()
                },
                dragged,
            ));
        }
        if let Some((white, dragged)) = int_field(ui, steps(ch.in_white), 2..=255) {
            let value = with_input(&ch, InputHandle::White, white as f32 / 255.0);
            change = Some(set(value, dragged));
        }
    });

    // The output scale, its handles and numbers.
    ui.add_space(4.0);
    let (bar, _) = ui.allocate_exact_size(Vec2::new(width, 12.0), Sense::hover());
    gradient(ui, bar);
    for (colour, at) in &marks.output {
        let x = x_of(*at, bar.left(), bar.width());
        ui.painter().line_segment(
            [Pos2::new(x, bar.top()), Pos2::new(x, bar.bottom())],
            Stroke::new(2.0, mark_colour(*colour)),
        );
    }
    let (out_strip, _) = ui.allocate_exact_size(Vec2::new(width, STRIP), Sense::hover());
    let items = [
        (
            OutputHandle::Black,
            ch.out_black,
            Color32::BLACK,
            Color32::from_gray(200),
        ),
        (
            OutputHandle::White,
            ch.out_white,
            Color32::WHITE,
            Color32::from_gray(90),
        ),
    ];
    if let Some((which, at)) = handles(ui, out_strip, base.with("output"), &items, |_, _| true) {
        change = Some(set(with_output(&ch, which, at), true));
    }
    ui.horizontal(|ui| {
        ui.label("Output");
        if let Some((out_black, dragged)) = int_field(ui, steps(ch.out_black), 0..=255) {
            let value = with_output(&ch, OutputHandle::Black, out_black as f32 / 255.0);
            change = Some(set(value, dragged));
        }
        if let Some((out_white, dragged)) = int_field(ui, steps(ch.out_white), 0..=255) {
            let value = with_output(&ch, OutputHandle::White, out_white as f32 / 255.0);
            change = Some(set(value, dragged));
        }
    });

    // The eyedroppers: one pressed in is in use, until Esc, another tool,
    // Undo or a switch. A grey scan has the master's black and white alone.
    ui.add_space(4.0);
    ui.add_enabled_ui(IMAGE_TOOLS_BUILT, |ui| {
        ui.horizontal(|ui| {
            for &which in eyedroppers_offered(view.gray) {
                let (label, hint) = match which {
                    Eyedropper::Black => ("Black", "Click the darkest part of the picture"),
                    Eyedropper::Grey => ("Grey", "Click a mid-tone that should be neutral"),
                    Eyedropper::White => ("White", "Click the brightest part of the picture"),
                };
                let in_use = view.eyedropper == Some(which);
                let button = egui::Button::new(label).selected(in_use);
                let hint = format!("{hint}. Esc puts it down.");
                if ui.add(button).on_hover_text(hint).clicked() {
                    change = Some(LevelsChange::Eyedropper(which));
                }
            }
        });
    });
    if let Some(note) = view.note {
        ui.label(egui::RichText::new(note).small().weak());
    }
    change
}

#[cfg(test)]
mod tests {
    use super::*;
    use pe_engine::Tone;

    #[test]
    fn the_master_view_marks_where_the_colour_channels_have_moved() {
        let levels = Levels {
            red: ch(26, 255, 1.0, 0, 255),
            green: ch(0, 255, 1.0, 0, 230),
            blue: ch(0, 255, 2.0, 0, 255),
            ..Levels::default()
        };
        let marks = channel_marks(&levels, LevelsChannelPick::Master, false);
        assert_eq!(
            marks.input,
            vec![
                (LevelsChannelPick::Red, 26.0 / 255.0),
                (LevelsChannelPick::Red, grey_position(&levels.red)),
                (LevelsChannelPick::Blue, 0.25),
            ]
        );
        assert_eq!(
            marks.output,
            vec![(LevelsChannelPick::Green, 230.0 / 255.0)]
        );
        // Only on the Master view of a colour scan.
        for (pick, gray) in [
            (LevelsChannelPick::Red, false),
            (LevelsChannelPick::Blue, false),
            (LevelsChannelPick::Master, true),
        ] {
            assert_eq!(channel_marks(&levels, pick, gray), ChannelMarks::default());
        }
        // Nothing moved, nothing marked; Master's own handles are not marks.
        let levels = Levels {
            master: ch(20, 240, 1.4, 5, 250),
            ..Levels::default()
        };
        assert_eq!(
            channel_marks(&levels, LevelsChannelPick::Master, false),
            ChannelMarks::default()
        );
    }

    fn ch(black: u32, white: u32, gamma: f32, out_black: u32, out_white: u32) -> LevelsChannel {
        LevelsChannel {
            in_black: black as f32 / 255.0,
            in_white: white as f32 / 255.0,
            gamma,
            out_black: out_black as f32 / 255.0,
            out_white: out_white as f32 / 255.0,
        }
    }

    fn valid(channel: &LevelsChannel) -> bool {
        let mut tone = Tone::default();
        tone.levels.master = channel.clone();
        tone.validate().is_ok()
    }

    #[test]
    fn handle_positions_round_trip() {
        for black in [0, 3, 100, 250] {
            for white in [black + 2, black + 40, 255] {
                if white > 255 {
                    continue;
                }
                for gamma in [0.10, 0.45, 1.0, 2.2, 9.99] {
                    let c = ch(black, white, gamma, 7, 200);
                    let [b, g, w] = input_positions(&c);
                    // Each handle, put back where it is, changes nothing.
                    assert_eq!(with_input(&c, InputHandle::Black, b), c, "{c:?}");
                    assert_eq!(with_input(&c, InputHandle::White, w), c, "{c:?}");
                    assert_eq!(with_input(&c, InputHandle::Grey, g), c, "{c:?}");
                }
            }
        }
        // A handle moved somewhere else is read back from there.
        let c = ch(30, 220, 1.0, 0, 255);
        for black in [0, 1, 77, 218] {
            let moved = with_input(&c, InputHandle::Black, black as f32 / 255.0);
            assert_eq!(input_positions(&moved)[0], black as f32 / 255.0);
        }
        for white in [32, 100, 254, 255] {
            let moved = with_input(&c, InputHandle::White, white as f32 / 255.0);
            assert_eq!(input_positions(&moved)[2], white as f32 / 255.0);
        }
        for gamma in [0.10, 0.37, 1.0, 1.01, 2.2, 5.55, 9.99] {
            let there = LevelsChannel { gamma, ..c.clone() };
            let moved = with_input(&c, InputHandle::Grey, grey_position(&there));
            assert_eq!(moved.gamma, gamma);
        }
        // The output handles, either way round.
        for (a, b) in [(0, 255), (30, 220), (255, 0), (90, 90)] {
            let c = ch(10, 240, 1.4, a, b);
            assert_eq!(with_output(&c, OutputHandle::Black, c.out_black), c);
            assert_eq!(with_output(&c, OutputHandle::White, c.out_white), c);
        }
        // Handles go to the pointer and come back from it.
        for pos in [0.0, 0.25, 1.0 / 3.0, 0.999, 1.0] {
            let x = x_of(pos, 12.5, 200.0);
            assert!((pos_of(x, 12.5, 200.0) - pos).abs() < 1e-6);
        }
        assert_eq!(pos_of(-50.0, 12.5, 200.0), 0.0, "off the left end");
        assert_eq!(pos_of(900.0, 12.5, 200.0), 1.0, "off the right end");
    }

    #[test]
    fn grey_handle_follows_black_and_white() {
        for gamma in [0.10, 0.5, 1.0, 2.2, 9.99] {
            let mut c = ch(0, 255, gamma, 0, 255);
            // Gamma 1 is the middle; a bigger gamma brightens, so the
            // handle goes left of it.
            if gamma == 1.0 {
                assert_eq!(grey_position(&c), 0.5);
            }
            let before = (grey_position(&c) - c.in_black) / (c.in_white - c.in_black);
            // Black pushed up to white, then white pulled down to black:
            // the grey handle is between them the whole way, in the same
            // proportion, and gamma is unchanged.
            for black in (0..=253).step_by(11).chain([253]) {
                c = with_input(&c, InputHandle::Black, black as f32 / 255.0);
                let [b, g, w] = input_positions(&c);
                assert!(b < g && g < w, "gamma {gamma}, black {black}: {b} {g} {w}");
                assert_eq!(c.gamma, gamma);
                assert!(valid(&c));
                let here = (g - b) / (w - b);
                assert!((here - before).abs() < 1e-3, "{here} vs {before}");
            }
            for white in (2..=255).rev().step_by(13).chain([2]) {
                c = with_input(&c, InputHandle::White, white as f32 / 255.0);
                let [b, g, w] = input_positions(&c);
                assert!(b < g && g < w, "gamma {gamma}, white {white}: {b} {g} {w}");
                assert!(valid(&c));
            }
        }
        // The grey handle itself can't leave the space between the others:
        // dragged past them it stops at the gamma's limits.
        let c = ch(40, 200, 1.0, 0, 255);
        let past_white = with_input(&c, InputHandle::Grey, 1.0);
        let past_black = with_input(&c, InputHandle::Grey, 0.0);
        assert_eq!(past_white.gamma, GAMMA_MIN);
        assert_eq!(past_black.gamma, GAMMA_MAX);
        for moved in [&past_white, &past_black] {
            assert_eq!((moved.in_black, moved.in_white), (c.in_black, c.in_white));
            assert!(valid(moved));
        }
        // Half way is gamma 1, shown to two places.
        let middle = with_input(&c, InputHandle::Grey, 120.0 / 255.0);
        assert_eq!(middle.gamma, 1.0);
    }

    #[test]
    fn a_dragged_input_handle_stops_two_steps_short_of_the_other() {
        let c = ch(20, 120, 1.0, 0, 255);
        // Black dragged past, and to, white's place.
        for pos in [1.0, 120.0 / 255.0, 119.0 / 255.0, 118.5 / 255.0] {
            let moved = with_input(&c, InputHandle::Black, pos);
            assert_eq!(moved.in_white, c.in_white, "the other handle stays");
            assert_eq!(moved.in_black, 118.0 / 255.0, "pos {pos}");
            assert!(valid(&moved));
        }
        // White dragged past black's place.
        for pos in [0.0, 20.0 / 255.0, 21.0 / 255.0] {
            let moved = with_input(&c, InputHandle::White, pos);
            assert_eq!(moved.in_black, c.in_black);
            assert_eq!(moved.in_white, 22.0 / 255.0, "pos {pos}");
            assert!(valid(&moved));
        }
        // Black pulled to the left end and white to the right.
        assert_eq!(with_input(&c, InputHandle::Black, -1.0).in_black, 0.0);
        assert_eq!(with_input(&c, InputHandle::White, 2.0).in_white, 1.0);
        // Off the grid: snapped to a step.
        let snapped = with_input(&c, InputHandle::Black, 50.4 / 255.0);
        assert_eq!(snapped.in_black, 50.0 / 255.0);
        // A handle already off the grid (an eyedropper's value) next to the
        // one being moved still leaves a valid gap.
        let off = LevelsChannel {
            in_white: 0.5039,
            ..c.clone()
        };
        assert!(valid(&with_input(&off, InputHandle::Black, 1.0)));
        let off = LevelsChannel {
            in_black: 0.0961,
            ..c
        };
        assert!(valid(&with_input(&off, InputHandle::White, 0.0)));
    }

    #[test]
    fn output_handles_go_anywhere_and_either_way_round() {
        let c = ch(0, 255, 1.0, 0, 255);
        let inverted = with_output(&c, OutputHandle::Black, 1.0);
        assert_eq!((inverted.out_black, inverted.out_white), (1.0, 1.0));
        let inverted = with_output(&inverted, OutputHandle::White, 0.2);
        assert_eq!(
            (inverted.out_black, inverted.out_white),
            (1.0, 51.0 / 255.0)
        );
        assert_eq!(with_output(&c, OutputHandle::White, 7.0).out_white, 1.0);
        assert_eq!(with_output(&c, OutputHandle::Black, -7.0).out_black, 0.0);
        assert!(valid(&inverted));
    }

    #[test]
    fn a_channel_is_found_by_its_pick() {
        let mut levels = Levels::default();
        for (pick, gamma) in [
            (LevelsChannelPick::Master, 1.1),
            (LevelsChannelPick::Red, 1.2),
            (LevelsChannelPick::Green, 1.3),
            (LevelsChannelPick::Blue, 1.4),
        ] {
            channel_mut(&mut levels, pick).gamma = gamma;
        }
        assert_eq!(levels.master.gamma, 1.1);
        assert_eq!(levels.blue.gamma, 1.4);
        assert_eq!(channel(&levels, LevelsChannelPick::Green).gamma, 1.3);
    }

    #[test]
    fn the_picked_channels_bins_are_shown() {
        let mut h = Histogram::empty();
        h.luma[1] = 1;
        h.red[2] = 2;
        h.green[3] = 3;
        h.blue[4] = 4;
        assert_eq!(bins_for(&h, LevelsChannelPick::Master)[1], 1);
        assert_eq!(bins_for(&h, LevelsChannelPick::Red)[2], 2);
        assert_eq!(bins_for(&h, LevelsChannelPick::Green)[3], 3);
        assert_eq!(bins_for(&h, LevelsChannelPick::Blue)[4], 4);
    }

    #[test]
    fn a_grey_scan_has_the_master_channel_alone() {
        for pick in [
            LevelsChannelPick::Master,
            LevelsChannelPick::Red,
            LevelsChannelPick::Green,
            LevelsChannelPick::Blue,
        ] {
            assert_eq!(effective_pick(pick, true), LevelsChannelPick::Master);
            assert_eq!(effective_pick(pick, false), pick);
        }
    }

    /// One frame of the panel, without a screen: nothing is changed by
    /// being drawn, for colour and for grey, with and without a histogram.
    #[test]
    fn the_panel_draws_and_changes_nothing_by_itself() {
        let levels = Levels::default();
        let mut histogram = Histogram::empty();
        histogram.luma[100] = 50;
        histogram.pixels = 50;
        for (gray, histogram) in [
            (false, None),
            (false, Some(&histogram)),
            (true, Some(&histogram)),
        ] {
            let ctx = egui::Context::default();
            let mut result = Some(Some(LevelsChange::Pick(LevelsChannelPick::Master)));
            let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let view = LevelsView {
                    levels: &levels,
                    pick: LevelsChannelPick::Red,
                    histogram,
                    histogram_current: true,
                    gray,
                    eyedropper: None,
                    note: None,
                };
                result = Some(levels_ui(ui, &view));
            });
            output.drop_without_applying_deltas();
            assert_eq!(result, Some(None), "gray {gray}");
        }
    }

    // ---- the pointer, headless: frames of events through a real egui context

    use eframe::egui::{Event, Key, Modifiers, PointerButton};

    /// One egui context run frame by frame with scripted events.
    struct Frames {
        ctx: egui::Context,
        time: f64,
    }

    impl Frames {
        fn new() -> Self {
            Frames {
                ctx: egui::Context::default(),
                time: 0.0,
            }
        }

        fn run<R>(&mut self, events: Vec<Event>, mut show: impl FnMut(&mut Ui) -> R) -> R {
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

    fn moved(at: Pos2) -> Event {
        Event::PointerMoved(at)
    }

    fn button(at: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn pressing_a_handle_off_centre_without_moving_changes_nothing() {
        let mut frames = Frames::new();
        let id = egui::Id::NULL.with("handle");
        let show = |frames: &mut Frames, events: Vec<Event>| -> (Rect, Option<f32>) {
            frames.run(events, |ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(260.0, STRIP), Sense::hover());
                let items = [(0, 0.5, Color32::BLACK, Color32::WHITE)];
                (
                    rect,
                    handles(ui, rect, id, &items, |_, _| true).map(|(_, pos)| pos),
                )
            })
        };
        let (strip, _) = show(&mut frames, vec![]);
        // The handle is half way along; the press is 3 points to its right.
        let press = Pos2::new(strip.left() + 130.0 + 3.0, strip.center().y);
        let seen = [
            show(&mut frames, vec![moved(press)]).1,
            show(&mut frames, vec![button(press, true)]).1,
            show(&mut frames, vec![]).1,
            show(&mut frames, vec![button(press, false)]).1,
            show(&mut frames, vec![]).1,
        ];
        assert!(seen.iter().all(Option::is_none), "{seen:?}");
    }

    #[test]
    fn a_dragged_handle_moves_by_as_much_as_the_pointer_does() {
        let mut frames = Frames::new();
        let id = egui::Id::NULL.with("handle");
        let show = |frames: &mut Frames, events: Vec<Event>| -> (Rect, Option<(usize, f32)>) {
            frames.run(events, |ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(260.0, STRIP), Sense::hover());
                let items = [
                    (0, 0.25, Color32::BLACK, Color32::WHITE),
                    (1, 0.5, Color32::WHITE, Color32::BLACK),
                ];
                (rect, handles(ui, rect, id, &items, |_, _| true))
            })
        };
        let (strip, _) = show(&mut frames, vec![]);
        // Pressed 3 points right of the second handle, then moved 10 right.
        let press = Pos2::new(strip.left() + 130.0 + 3.0, strip.center().y);
        let there = press + Vec2::new(10.0, 0.0);
        show(&mut frames, vec![moved(press)]);
        show(&mut frames, vec![button(press, true)]);
        let (_, first) = show(&mut frames, vec![moved(there)]);
        let (which, pos) = first.expect("the pointer moved");
        assert_eq!(which, 1, "the handle nearest the press");
        assert!(
            (pos - 140.0 / 260.0).abs() < 1e-5,
            "{pos}: by 10, not to the pointer"
        );
        // Back where it started: back where the handle started.
        let (_, back) = show(&mut frames, vec![moved(press)]);
        assert!((back.unwrap().1 - 0.5).abs() < 1e-5);
        show(&mut frames, vec![button(press, false)]);
        let (_, after) = show(&mut frames, vec![]);
        assert_eq!(after, None, "nothing once it is let go");
    }

    #[test]
    fn a_number_typed_changes_the_value_once_when_entered() {
        let mut frames = Frames::new();
        let show = |frames: &mut Frames, events: Vec<Event>| -> (Rect, Option<i32>) {
            frames.run(events, |ui| {
                let start = ui.cursor().min;
                let changed = int_field(ui, 100, 0..=253).map(|(value, _)| value);
                (Rect::from_min_size(start, Vec2::new(40.0, 20.0)), changed)
            })
        };
        let (rect, _) = show(&mut frames, vec![]);
        let centre = rect.center();
        let mut changes = Vec::new();
        let next = |frames: &mut Frames, changes: &mut Vec<i32>, events: Vec<Event>| {
            if let Some(value) = show(frames, events).1 {
                changes.push(value);
            }
        };
        next(&mut frames, &mut changes, vec![moved(centre)]);
        next(&mut frames, &mut changes, vec![button(centre, true)]);
        next(&mut frames, &mut changes, vec![button(centre, false)]);
        // Typed one key a frame, as a person does.
        for key in ["1", "2", "7"] {
            next(&mut frames, &mut changes, vec![Event::Text(key.into())]);
        }
        let typing = changes.clone();
        next(
            &mut frames,
            &mut changes,
            vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        next(&mut frames, &mut changes, vec![]);
        assert!(
            typing.is_empty(),
            "nothing changes while typing: {typing:?}"
        );
        assert_eq!(changes, [127], "one change, when Enter is pressed");
    }

    #[test]
    fn the_nearest_handle_is_taken() {
        let handles = [("black", 100.0), ("grey", 106.0), ("white", 140.0)];
        let any = |_, _| true;
        assert_eq!(pick_handle(101.0, &handles, true, any), Some("black"));
        assert_eq!(pick_handle(105.0, &handles, true, any), Some("grey"));
        assert_eq!(pick_handle(137.0, &handles, false, any), Some("white"));
        // Out of reach of all of them: none.
        assert_eq!(pick_handle(60.0, &handles, true, any), None);
        assert_eq!(pick_handle(200.0, &handles, true, any), None);
    }

    #[test]
    fn handles_as_near_as_each_other_are_told_apart_by_where_they_can_go() {
        // Black and white two steps apart, over a bar 260 points wide: their
        // centres are 2 points apart, with grey between. A press on each
        // takes that one.
        let c = ch(100, 102, 1.0, 0, 255);
        let width = 260.0;
        let [b, g, w] = input_positions(&c);
        let at = |pos: f32| x_of(pos, 0.0, width);
        let handles = [
            (InputHandle::Black, at(b)),
            (InputHandle::Grey, at(g)),
            (InputHandle::White, at(w)),
        ];
        let movable = |h, right| can_move(&c, h, right);
        assert_eq!(
            pick_handle(at(b), &handles, true, movable),
            Some(InputHandle::Black)
        );
        assert_eq!(
            pick_handle(at(g), &handles, true, movable),
            Some(InputHandle::Grey)
        );
        assert_eq!(
            pick_handle(at(w), &handles, false, movable),
            Some(InputHandle::White)
        );

        // The grey handle under black at gamma 9.99: the same press.
        let c = ch(100, 200, 9.99, 0, 255);
        let [b, g, w] = input_positions(&c);
        let handles = [
            (InputHandle::Black, at(b)),
            (InputHandle::Grey, at(g)),
            (InputHandle::White, at(w)),
        ];
        let movable = |h, right| can_move(&c, h, right);
        // Grey is already as far left as it goes: leftwards is black's.
        assert_eq!(
            pick_handle(at(b), &handles, false, movable),
            Some(InputHandle::Black)
        );
        // Rightwards both can go: the first in order, black.
        assert_eq!(
            pick_handle(at(b), &handles, true, movable),
            Some(InputHandle::Black)
        );
        // Two handles at the same place, only the second able to go right.
        let same = [("a", 50.0), ("b", 50.2)];
        assert_eq!(pick_handle(50.0, &same, true, |h, _| h == "b"), Some("b"));
        assert_eq!(pick_handle(50.0, &same, false, |h, _| h == "a"), Some("a"));
        // Not as near as each other: the nearer, whatever can move.
        let apart = [("a", 50.0), ("b", 51.0)];
        assert_eq!(pick_handle(50.0, &apart, true, |h, _| h == "b"), Some("a"));
    }

    #[test]
    fn can_move_knows_the_ends() {
        let c = ch(100, 102, 1.0, 0, 255);
        assert!(
            !can_move(&c, InputHandle::Black, true),
            "white is in the way"
        );
        assert!(can_move(&c, InputHandle::Black, false));
        assert!(!can_move(&c, InputHandle::White, false));
        assert!(can_move(&c, InputHandle::White, true));
        let c = ch(0, 255, GAMMA_MIN, 0, 255);
        assert!(!can_move(&c, InputHandle::Black, false), "at the left end");
        assert!(!can_move(&c, InputHandle::White, true), "at the right end");
        assert!(
            !can_move(&c, InputHandle::Grey, true),
            "gamma at its smallest is as far right as grey goes"
        );
        assert!(can_move(&c, InputHandle::Grey, false));
        let c = ch(0, 255, GAMMA_MAX, 0, 255);
        assert!(!can_move(&c, InputHandle::Grey, false));
        assert!(can_move(&c, InputHandle::Grey, true));
    }

    #[test]
    fn only_the_input_black_and_white_handles_show_clipping_with_alt() {
        assert!(alt_shows_clipping(InputHandle::Black, true));
        assert!(alt_shows_clipping(InputHandle::White, true));
        assert!(!alt_shows_clipping(InputHandle::Grey, true));
        for handle in [InputHandle::Black, InputHandle::Grey, InputHandle::White] {
            assert!(!alt_shows_clipping(handle, false), "{handle:?} without Alt");
        }
    }

    #[test]
    fn the_gamma_helper_rounds_and_clamps() {
        assert_eq!(clean_gamma(1.004), 1.0);
        assert_eq!(clean_gamma(0.0), GAMMA_MIN);
        assert_eq!(clean_gamma(50.0), GAMMA_MAX);
    }
}
