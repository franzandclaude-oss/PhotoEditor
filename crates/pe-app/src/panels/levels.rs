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
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use pe_engine::{Histogram, Levels, LevelsChannel};

/// One step of the 0–255 scale.
pub const STEP: f32 = 1.0 / 255.0;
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
            out.gamma = ((gamma * 100.0).round() / 100.0).clamp(GAMMA_MIN, GAMMA_MAX);
        }
    }
    out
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

/// Which eyedropper (what each does: Task 12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eyedropper {
    Black,
    Grey,
    White,
}

/// Which tool an image tool belongs to (Task 12; the curve editor is Task
/// 13).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Levels,
    Curves,
}

/// What the panel shows.
pub struct LevelsView<'a> {
    pub levels: &'a Levels,
    pub pick: LevelsChannelPick,
    /// The histogram to draw, if there is one.
    pub histogram: Option<&'a Histogram>,
    /// It is of the document on screen (otherwise drawn dimmed).
    pub histogram_current: bool,
    /// A grey scan: the master channel alone.
    pub gray: bool,
}

/// What the user changed.
#[derive(Clone, Debug, PartialEq)]
pub enum LevelsChange {
    /// A channel's new values. `dragging`: a handle or number is being
    /// dragged, so the steps are one undo step (B4); otherwise this is one
    /// edit on its own (a number typed in).
    Set {
        channel: LevelsChannelPick,
        value: LevelsChannel,
        dragging: bool,
    },
    Pick(LevelsChannelPick),
    Eyedropper(Eyedropper),
    ShowClipping(bool),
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

fn pick_fill(pick: LevelsChannelPick) -> Color32 {
    match pick {
        LevelsChannelPick::Master => Color32::from_rgba_premultiplied(150, 150, 150, 200),
        LevelsChannelPick::Red => Color32::from_rgba_premultiplied(190, 50, 50, 200),
        LevelsChannelPick::Green => Color32::from_rgba_premultiplied(40, 160, 40, 200),
        LevelsChannelPick::Blue => Color32::from_rgba_premultiplied(60, 90, 210, 200),
    }
}

/// How tall a strip of handles is, and how far a handle's grip reaches
/// either side of its point.
const STRIP: f32 = 16.0;
const GRIP: f32 = 7.0;

/// One handle: a triangle pointing up at `x`, over a strip, that can be
/// dragged. Returns the pointer's place as a value 0..=1 while it is
/// dragged.
fn handle(
    ui: &mut Ui,
    strip: Rect,
    id: egui::Id,
    pos: f32,
    fill: Color32,
    outline: Color32,
) -> Option<f32> {
    let x = x_of(pos, strip.left(), strip.width());
    let grip = Rect::from_min_max(
        Pos2::new(x - GRIP, strip.top()),
        Pos2::new(x + GRIP, strip.bottom()),
    );
    let response = ui.interact(grip, id, Sense::drag());
    let outline = match response.hovered() || response.dragged() {
        true => Color32::from_rgb(120, 170, 255),
        false => outline,
    };
    let triangle = vec![
        Pos2::new(x, strip.top() + 1.0),
        Pos2::new(x - 5.0, strip.bottom() - 1.0),
        Pos2::new(x + 5.0, strip.bottom() - 1.0),
    ];
    ui.painter().add(Shape::convex_polygon(
        triangle,
        fill,
        Stroke::new(1.0, outline),
    ));
    match response.dragged() {
        true => response
            .interact_pointer_pos()
            .map(|at| pos_of(at.x, strip.left(), strip.width())),
        false => None,
    }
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
    let (strip, _) = ui.allocate_exact_size(Vec2::new(width, STRIP), Sense::hover());
    let base = ui.scope_id().with("levels_handles").with(pick as u8);
    let [black, grey, white] = input_positions(&ch);
    // Grey first, so black and white are on top when they meet it.
    for (which, id, pos, fill, outline) in [
        (
            InputHandle::Grey,
            base.with("grey"),
            grey,
            Color32::from_gray(128),
            Color32::from_gray(200),
        ),
        (
            InputHandle::Black,
            base.with("black"),
            black,
            Color32::BLACK,
            Color32::from_gray(200),
        ),
        (
            InputHandle::White,
            base.with("white"),
            white,
            Color32::WHITE,
            Color32::from_gray(90),
        ),
    ] {
        if let Some(at) = handle(ui, strip, id, pos, fill, outline) {
            change = Some(set(with_input(&ch, which, at), true));
        }
    }

    // The input numbers.
    ui.horizontal(|ui| {
        ui.label("Input");
        let mut black = steps(ch.in_black);
        let response = ui.add(egui::DragValue::new(&mut black).range(0..=253).speed(0.5));
        if response.changed() {
            let value = with_input(&ch, InputHandle::Black, black as f32 / 255.0);
            change = Some(set(value, response.dragged()));
        }
        let mut gamma = ch.gamma;
        let response = ui.add(
            egui::DragValue::new(&mut gamma)
                .range(GAMMA_MIN..=GAMMA_MAX)
                .speed(0.01)
                .fixed_decimals(2),
        );
        if response.changed() {
            let gamma = ((gamma * 100.0).round() / 100.0).clamp(GAMMA_MIN, GAMMA_MAX);
            change = Some(set(
                LevelsChannel {
                    gamma,
                    ..ch.clone()
                },
                response.dragged(),
            ));
        }
        let mut white = steps(ch.in_white);
        let response = ui.add(egui::DragValue::new(&mut white).range(2..=255).speed(0.5));
        if response.changed() {
            let value = with_input(&ch, InputHandle::White, white as f32 / 255.0);
            change = Some(set(value, response.dragged()));
        }
    });

    // The output scale, its handles and numbers.
    ui.add_space(4.0);
    let (bar, _) = ui.allocate_exact_size(Vec2::new(width, 12.0), Sense::hover());
    gradient(ui, bar);
    let (out_strip, _) = ui.allocate_exact_size(Vec2::new(width, STRIP), Sense::hover());
    for (which, id, pos, fill, outline) in [
        (
            OutputHandle::Black,
            base.with("out_black"),
            ch.out_black,
            Color32::BLACK,
            Color32::from_gray(200),
        ),
        (
            OutputHandle::White,
            base.with("out_white"),
            ch.out_white,
            Color32::WHITE,
            Color32::from_gray(90),
        ),
    ] {
        if let Some(at) = handle(ui, out_strip, id, pos, fill, outline) {
            change = Some(set(with_output(&ch, which, at), true));
        }
    }
    ui.horizontal(|ui| {
        ui.label("Output");
        let mut out_black = steps(ch.out_black);
        let response = ui.add(
            egui::DragValue::new(&mut out_black)
                .range(0..=255)
                .speed(0.5),
        );
        if response.changed() {
            let value = with_output(&ch, OutputHandle::Black, out_black as f32 / 255.0);
            change = Some(set(value, response.dragged()));
        }
        let mut out_white = steps(ch.out_white);
        let response = ui.add(
            egui::DragValue::new(&mut out_white)
                .range(0..=255)
                .speed(0.5),
        );
        if response.changed() {
            let value = with_output(&ch, OutputHandle::White, out_white as f32 / 255.0);
            change = Some(set(value, response.dragged()));
        }
    });

    // The eyedroppers and the clipping overlay: drawn now, working in Task
    // 12 (until then disabled).
    ui.add_space(4.0);
    ui.add_enabled_ui(IMAGE_TOOLS_BUILT, |ui| {
        ui.horizontal(|ui| {
            for (which, label, hint) in [
                (
                    Eyedropper::Black,
                    "Black",
                    "Click the darkest part of the picture",
                ),
                (
                    Eyedropper::Grey,
                    "Grey",
                    "Click a mid-tone that should be neutral",
                ),
                (
                    Eyedropper::White,
                    "White",
                    "Click the brightest part of the picture",
                ),
            ] {
                if ui.button(label).on_hover_text(hint).clicked() {
                    change = Some(LevelsChange::Eyedropper(which));
                }
            }
        });
    });
    change
}

#[cfg(test)]
mod tests {
    use super::*;
    use pe_engine::Tone;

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
            let mut result = Some(Some(LevelsChange::ShowClipping(true)));
            let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let view = LevelsView {
                    levels: &levels,
                    pick: LevelsChannelPick::Red,
                    histogram,
                    histogram_current: true,
                    gray,
                };
                result = Some(levels_ui(ui, &view));
            });
            output.drop_without_applying_deltas();
            assert_eq!(result, Some(None), "gray {gray}");
        }
    }
}
