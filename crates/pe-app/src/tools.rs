//! The image tools (plan, Task 12): what a sample from the image is for,
//! how long a use of a tool lives, the Levels eyedroppers' maths, and the
//! clipping overlay's switch.
//!
//! The rules about when a late reply counts are the session's
//! ([`crate::session::Session`]); the maths here is pure.

use crate::drag::{DragDriver, DragToken};
use crate::panels::levels::{
    Eyedropper, GAMMA_MAX, GAMMA_MIN, GAP, LevelsChange, ToolKind, channel_mut,
};
use crate::session::{Action, Effect, Session};
use pe_engine::encode::{decode, encode_f64};
use pe_engine::{EditDoc, Levels, LevelsChannel, Overlay, ToneTrace, colour::luminance_f32};
use std::time::Instant;

/// One use of an image tool (S2-M3). Its lifetime depends on what it is
/// for (S2-M3-R1):
/// - an eyedropper: from choosing the tool until Esc, another tool,
///   Undo/Redo, or a photo, version or document switch. A click is
///   complete at the press: its reply may come after the release and
///   still applies.
/// - a curve point: from the press until the release (a provisional
///   drag). A reply after the release is dropped.
/// - the curve marker: while the pointer is over the image, the Curves
///   panel is open and the picked channel is unchanged. A mouse release
///   doesn't affect it.
///
/// The session holds at most one live per purpose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolUse(pub u64);

/// The curve editor's picked channel; used by Task 13.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CurveChannel {
    #[default]
    Master,
    Red,
    Green,
    Blue,
}

/// What a sample is for, with what was picked when it was asked (S2-M3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SamplePurpose {
    Eyedropper(ToolKind, Eyedropper),
    CurveMarker(CurveChannel),
    CurvePoint {
        channel: CurveChannel,
        drag: DragToken,
    },
}

/// Which kind of purpose a sample has, apart from what it was picked
/// with: the session holds at most one live use of each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PurposeKind {
    Eyedropper,
    CurveMarker,
    CurvePoint,
}

impl SamplePurpose {
    pub fn kind(&self) -> PurposeKind {
        match self {
            SamplePurpose::Eyedropper(..) => PurposeKind::Eyedropper,
            SamplePurpose::CurveMarker(_) => PurposeKind::CurveMarker,
            SamplePurpose::CurvePoint { .. } => PurposeKind::CurvePoint,
        }
    }
}

/// A use of an image tool that is live, as the window sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveToolUse {
    pub id: ToolUse,
    pub purpose: SamplePurpose,
}

/// What a click on the image does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageTool {
    None,
    Eyedropper { panel: ToolKind, which: Eyedropper },
    CurvePoint,
}

/// What the grey eyedropper says when it can't work.
pub const MID_TONE: &str = "Pick a mid-tone for the grey point";

/// The eyedroppers a scan is offered: all three for colour, black and white
/// alone for grey, where only the master channel is used (design 4.2).
pub fn eyedroppers_offered(gray: bool) -> &'static [Eyedropper] {
    match gray {
        true => &[Eyedropper::Black, Eyedropper::White],
        false => &[Eyedropper::Black, Eyedropper::Grey, Eyedropper::White],
    }
}

/// What the Levels eyedropper `which` does to `levels` for the sample
/// `trace`: it works on the values at Levels' input, per channel R, G and B
/// (the master alone on a grey scan), each first clamped to 0..=1 (R-C5).
/// It is worked out from `levels` as they are given, so the caller gives it
/// the document as it is when the edit is made, not as it was when the
/// sample was asked for.
///
/// - Black sets each channel's input black to the sample; where that would
///   come within 2/255 of its input white, it stops 2/255 below. The sample
///   is the exact one (`levels_in_exact`), rounded up to the next f32, so
///   the pixel chosen is at or below the black point and comes out black
///   however steep the gamma (S2-I2).
/// - White sets input white, the same way round (rounded down).
/// - Grey sets each channel's gamma so that the sample maps to the
///   sample's luminance (all three come out equal); when either is within
///   1/255 of 0 or 1 it does nothing and says [`MID_TONE`]. Gamma is kept
///   within 0.10 to 9.99.
///
/// Whatever it makes, the document validates.
pub fn levels_eyedropper(
    levels: &mut Levels,
    gray: bool,
    which: Eyedropper,
    trace: &ToneTrace,
) -> Result<(), &'static str> {
    let sample = trace.levels_in.map(unit);
    match which {
        Eyedropper::Black | Eyedropper::White => {
            let exact = trace.levels_in_exact.map(unit_f64);
            let clipping = match which {
                Eyedropper::Black => exact.map(at_or_above),
                // The top of the scale encodes a hair under 1 (1.055 −
                // 0.055 in f64): that is 1. At this end Levels is never
                // steeper than 1/0.10 times its span, so the pixel is at
                // most a few 1e-7 short of white; never done at black.
                _ => exact.map(|v| match v >= 1.0 - 1e-9 {
                    true => 1.0,
                    false => at_or_below(v),
                }),
            };
            for (channel, v) in channels(levels, gray, clipping) {
                match which {
                    // On the grid or not, the sample as it is, but no
                    // closer than the gap, and kept on the scale.
                    Eyedropper::Black => {
                        channel.in_black = match channel.in_white - v < GAP {
                            true => (channel.in_white - GAP).max(0.0),
                            false => v,
                        };
                    }
                    _ => {
                        channel.in_white = match v - channel.in_black < GAP {
                            true => (channel.in_black + GAP).min(1.0),
                            false => v,
                        };
                    }
                }
            }
            Ok(())
        }
        // Not offered on a grey scan, where there is one channel: nothing
        // to neutralise.
        Eyedropper::Grey if gray => Ok(()),
        Eyedropper::Grey => {
            let target = f64::from(luminance_of(sample));
            let mut gammas = [0.0f32; 3];
            for ((channel, v), gamma) in channels(levels, false, sample).zip(&mut gammas) {
                *gamma = grey_gamma(channel, v, target).ok_or(MID_TONE)?;
            }
            // Every channel can be done: now change them.
            for ((channel, _), gamma) in channels(levels, false, sample).zip(gammas) {
                channel.gamma = gamma;
            }
            Ok(())
        }
    }
}

/// What a current reply to a sample comes to.
pub enum SampleOutcome {
    /// An edit to make, worked out on the document it is given when it is
    /// made.
    Edit(Box<dyn FnOnce(&mut EditDoc)>),
    /// Nothing is changed, and this is to be said.
    Message(&'static str),
    /// Nothing (the purpose is not one for an edit, or it did nothing).
    Nothing,
}

/// What the window does with a sample that came back and is current: the
/// edit it makes (Levels eyedroppers), against `doc` as it is now.
pub fn handle_sample(
    doc: &EditDoc,
    gray: bool,
    purpose: SamplePurpose,
    trace: ToneTrace,
) -> SampleOutcome {
    // A sample that isn't a number says nothing to act on (an edit made
    // from it would be made from a clamp of nothing).
    if !(trace.levels_in.iter().all(|v| v.is_finite())
        && trace.levels_in_exact.iter().all(|v| v.is_finite()))
    {
        return SampleOutcome::Nothing;
    }
    match purpose {
        SamplePurpose::Eyedropper(ToolKind::Levels, which) => {
            // Said before the edit is made, from the document as it is.
            let mut probe = doc.tone.levels.clone();
            match levels_eyedropper(&mut probe, gray, which, &trace) {
                Err(why) => SampleOutcome::Message(why),
                Ok(()) => SampleOutcome::Edit(Box::new(move |doc| {
                    // Worked out again on the document it is made on.
                    let _ = levels_eyedropper(&mut doc.tone.levels, gray, which, &trace);
                })),
            }
        }
        // The Curves eyedroppers, the curve marker and a curve point are
        // Task 14's.
        SamplePurpose::Eyedropper(ToolKind::Curves, _)
        | SamplePurpose::CurveMarker(_)
        | SamplePurpose::CurvePoint { .. } => SampleOutcome::Nothing,
    }
}

/// Whether the clipping overlay is drawn (call C9): the histogram's *Clip*
/// button, one toggle for both ends (decision 90); or an Alt-drag of an
/// input black or white handle, for as long as the drag lasts (decision
/// 91). It is the window's own view setting: not in the edits, not saved,
/// and not part of any export.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClippingControl {
    toggle: bool,
    alt: bool,
}

impl ClippingControl {
    /// At the start of each frame, before the panel is drawn: an Alt-drag
    /// shows the overlay only in the frames that say so, so it is off
    /// when the drag ends, whatever ended it.
    pub fn begin_frame(&mut self) {
        self.alt = false;
    }

    /// The *Clip* button.
    pub fn set_toggle(&mut self, on: bool) {
        self.toggle = on;
    }

    pub fn toggle(&self) -> bool {
        self.toggle
    }

    /// What is drawn over the tiles now.
    pub fn overlay(&self) -> Overlay {
        Overlay {
            clipping: self.toggle || self.alt,
        }
    }
}

/// What the window does with a change the Levels panel reported, which is
/// a step of a handle or number (anything else is for the window to
/// settle): the actions to take, in order. A step the drag driver doesn't
/// take (the drag was ended by an Undo or a switch, and the button is
/// still down, R-C11) does nothing, and shows no overlay either.
pub fn levels_change_actions(
    change: LevelsChange,
    drag: &mut DragDriver,
    clip: &mut ClippingControl,
    new_token: impl FnOnce() -> Option<DragToken>,
) -> Vec<Action> {
    let LevelsChange::Set {
        channel,
        value,
        dragging,
        alt,
    } = change
    else {
        return Vec::new();
    };
    let edit = move |doc: &mut EditDoc| {
        *channel_mut(&mut doc.tone.levels, channel) = value;
    };
    if !dragging {
        return vec![Action::Edit(Box::new(edit))];
    }
    let actions = drag.step(new_token, "levels", edit);
    clip.alt = alt && !actions.is_empty();
    actions
}

/// What a press on the photo is for now, from the uses that are live: an
/// eyedropper first, then a curve point.
pub fn image_tool(uses: &[LiveToolUse]) -> ImageTool {
    match eyedropper_in_use(uses) {
        Some((_, panel, which)) => ImageTool::Eyedropper { panel, which },
        None if uses
            .iter()
            .any(|used| used.purpose.kind() == PurposeKind::CurvePoint) =>
        {
            ImageTool::CurvePoint
        }
        None => ImageTool::None,
    }
}

/// The eyedropper in use, if there is one: its use, its panel and which.
pub fn eyedropper_in_use(uses: &[LiveToolUse]) -> Option<(ToolUse, ToolKind, Eyedropper)> {
    uses.iter().find_map(|used| match used.purpose {
        SamplePurpose::Eyedropper(panel, which) => Some((used.id, panel, which)),
        _ => None,
    })
}

/// What the window's note under the eyedropper buttons does after the
/// samples that came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteChange {
    Keep,
    Clear,
    Say(&'static str),
}

/// What the window does with the `Effect::Sampled`s in `effects`, which it
/// takes out of the list: each is turned into an edit worked out on the
/// document as it is when made (or into what the eyedropper has to say),
/// and acted on `session`. The window and the tests run this same code.
pub fn take_samples(session: &mut Session, effects: &mut Vec<Effect>, now: Instant) -> NoteChange {
    let mut sampled = Vec::new();
    effects.retain(|effect| match effect {
        Effect::Sampled { purpose, trace } => {
            sampled.push((*purpose, *trace));
            false
        }
        _ => true,
    });
    let mut note = NoteChange::Keep;
    for (purpose, trace) in sampled {
        let (doc, gray) = {
            let view = session.view();
            let Some(photo) = &view.photo else {
                continue;
            };
            (
                (**photo.state.doc()).clone(),
                photo.scan.level0.channels == 1,
            )
        };
        match handle_sample(&doc, gray, purpose, trace) {
            SampleOutcome::Edit(edit) => {
                note = NoteChange::Clear;
                effects.extend(session.act(Action::Edit(edit), now));
            }
            SampleOutcome::Message(why) => note = NoteChange::Say(why),
            SampleOutcome::Nothing => {}
        }
    }
    note
}

/// What Esc does: puts down every image tool in use, and ends the drag that
/// is open, if any (so an Alt-drag's overlay goes off with it; the edits
/// the drag has made stay, as one undo step). Nothing when neither is.
pub fn escape_actions(open_drag: Option<DragToken>, tool_in_use: bool) -> Vec<Action> {
    let mut actions = Vec::new();
    if tool_in_use {
        actions.push(Action::EndImageTools);
    }
    if let Some(token) = open_drag {
        actions.push(Action::EndDrag(token));
    }
    actions
}

/// A sample value on the scale 0..=1; one that isn't a number is 0.
fn unit(v: f32) -> f32 {
    match v.is_nan() {
        true => 0.0,
        false => v.clamp(0.0, 1.0),
    }
}

/// [`unit`] in f64.
fn unit_f64(v: f64) -> f64 {
    match v.is_nan() {
        true => 0.0,
        false => v.clamp(0.0, 1.0),
    }
}

/// The smallest f32 at or above `v`: a black point there clips `v`.
fn at_or_above(v: f64) -> f32 {
    let near = v as f32;
    match f64::from(near) < v {
        true => near.next_up(),
        false => near,
    }
}

/// The largest f32 at or below `v`: a white point there clips `v`.
fn at_or_below(v: f64) -> f32 {
    let near = v as f32;
    match f64::from(near) > v {
        true => near.next_down(),
        false => near,
    }
}

/// The channels an eyedropper works on, each with its sample value: red,
/// green and blue, or the master alone on a grey scan.
fn channels(
    levels: &mut Levels,
    gray: bool,
    sample: [f32; 3],
) -> std::vec::IntoIter<(&mut LevelsChannel, f32)> {
    let Levels {
        master,
        red,
        green,
        blue,
        ..
    } = levels;
    match gray {
        true => vec![(master, sample[0])],
        false => vec![(red, sample[0]), (green, sample[1]), (blue, sample[2])],
    }
    .into_iter()
}

/// The luminance of a colour given as perceptual values, as a perceptual
/// value: worked out on the linear values (A6).
fn luminance_of(perceptual: [f32; 3]) -> f32 {
    encode_f64(f64::from(luminance_f32(perceptual.map(decode)))) as f32
}

/// Whether `v` is within 1/255 of 0 or 1.
fn at_an_end(v: f64) -> bool {
    let near = 1.0 / 255.0;
    v <= near || v >= 1.0 - near
}

/// The gamma that takes `v` (a perceptual value) through `channel`'s Levels
/// to `target`, kept within the limits; `None` where that can't be done
/// (the sample, the target, or either as the channel sees it, is within
/// 1/255 of an end, or the channel's output is a single value).
fn grey_gamma(channel: &LevelsChannel, v: f32, target: f64) -> Option<f32> {
    let (black, white) = (f64::from(channel.in_black), f64::from(channel.in_white));
    let (out_black, out_white) = (f64::from(channel.out_black), f64::from(channel.out_white));
    let span = (white - black).max(1.0 / 255.0);
    let out_span = out_white - out_black;
    if out_span.abs() < 1.0e-6 {
        return None;
    }
    // Where the sample is on the input scale, and where its target is on
    // the output scale: `u ^ (1 / gamma) = t`.
    let u = (f64::from(v) - black) / span;
    let t = (target - out_black) / out_span;
    if [f64::from(v), target, u, t].into_iter().any(at_an_end) {
        return None;
    }
    let gamma = u.ln() / t.ln();
    gamma
        .is_finite()
        .then(|| (gamma as f32).clamp(GAMMA_MIN, GAMMA_MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pe_engine::Tone;

    fn trace(levels_in: [f32; 3]) -> ToneTrace {
        ToneTrace {
            levels_in,
            levels_in_exact: levels_in.map(f64::from),
            curves_in: levels_in,
            out: levels_in,
        }
    }

    fn valid(levels: &Levels) -> bool {
        let tone = Tone {
            levels: levels.clone(),
            ..Tone::default()
        };
        tone.validate().is_ok()
    }

    #[test]
    fn esc_puts_down_the_tools_and_ends_the_open_drag() {
        let token = DragToken {
            photo: 1,
            version: 0,
            id: 4,
        };
        assert!(escape_actions(None, false).is_empty());
        let names = |actions: Vec<Action>| -> Vec<String> {
            actions.iter().map(|a| format!("{a:?}")).collect()
        };
        assert_eq!(names(escape_actions(None, true)), ["EndImageTools"]);
        assert_eq!(names(escape_actions(Some(token), false)), ["EndDrag"]);
        assert_eq!(
            names(escape_actions(Some(token), true)),
            ["EndImageTools", "EndDrag"]
        );
        match escape_actions(Some(token), false).pop() {
            Some(Action::EndDrag(t)) => assert_eq!(t, token),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn what_a_press_on_the_photo_is_for_follows_the_live_uses() {
        let live = |id, purpose| LiveToolUse {
            id: ToolUse(id),
            purpose,
        };
        let eyedropper = SamplePurpose::Eyedropper(ToolKind::Levels, Eyedropper::Grey);
        let marker = SamplePurpose::CurveMarker(CurveChannel::Master);
        let point = SamplePurpose::CurvePoint {
            channel: CurveChannel::Red,
            drag: DragToken {
                photo: 1,
                version: 0,
                id: 1,
            },
        };
        assert_eq!(image_tool(&[]), ImageTool::None);
        // The marker follows the pointer; it is not a press.
        assert_eq!(image_tool(&[live(1, marker)]), ImageTool::None);
        assert_eq!(image_tool(&[live(1, point)]), ImageTool::CurvePoint);
        let tool = ImageTool::Eyedropper {
            panel: ToolKind::Levels,
            which: Eyedropper::Grey,
        };
        assert_eq!(image_tool(&[live(2, eyedropper)]), tool);
        assert_eq!(image_tool(&[live(1, point), live(2, eyedropper)]), tool);
        assert_eq!(
            eyedropper_in_use(&[live(1, marker), live(2, eyedropper)]),
            Some((ToolUse(2), ToolKind::Levels, Eyedropper::Grey))
        );
        assert_eq!(eyedropper_in_use(&[live(1, marker)]), None);
    }

    #[test]
    fn a_sample_that_is_not_a_number_makes_no_edit() {
        let doc = EditDoc::default();
        for which in [Eyedropper::Black, Eyedropper::Grey, Eyedropper::White] {
            let purpose = SamplePurpose::Eyedropper(ToolKind::Levels, which);
            for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                for at in 0..3 {
                    let mut levels_in = [0.4; 3];
                    levels_in[at] = bad;
                    let out = handle_sample(&doc, false, purpose, trace(levels_in));
                    assert!(
                        matches!(out, SampleOutcome::Nothing),
                        "{which:?} {bad} in channel {at}"
                    );
                }
            }
        }
        // A real one still makes an edit.
        let purpose = SamplePurpose::Eyedropper(ToolKind::Levels, Eyedropper::Black);
        let out = handle_sample(&doc, false, purpose, trace([0.1, 0.2, 0.3]));
        assert!(matches!(out, SampleOutcome::Edit(_)));
    }

    #[test]
    fn black_eyedropper_sets_input_blacks() {
        let mut levels = Levels::default();
        levels_eyedropper(
            &mut levels,
            false,
            Eyedropper::Black,
            &trace([0.1, 0.2, 0.3]),
        )
        .unwrap();
        assert_eq!(levels.red.in_black, 0.1);
        assert_eq!(levels.green.in_black, 0.2);
        assert_eq!(levels.blue.in_black, 0.3);
        // Nothing else changed, and the master is left alone.
        assert_eq!(levels.master, LevelsChannel::default());
        for c in [&levels.red, &levels.green, &levels.blue] {
            assert_eq!(
                (c.in_white, c.gamma, c.out_black, c.out_white),
                (1.0, 1.0, 0.0, 1.0)
            );
        }
        assert!(valid(&levels));
    }

    #[test]
    fn white_eyedropper_sets_input_whites() {
        let mut levels = Levels::default();
        levels_eyedropper(
            &mut levels,
            false,
            Eyedropper::White,
            &trace([0.9, 0.8, 0.7]),
        )
        .unwrap();
        assert_eq!(levels.red.in_white, 0.9);
        assert_eq!(levels.green.in_white, 0.8);
        assert_eq!(levels.blue.in_white, 0.7);
        assert_eq!(levels.master, LevelsChannel::default());
        assert!(valid(&levels));
    }

    #[test]
    fn a_grey_scan_has_master_black_and_white_alone() {
        assert_eq!(
            eyedroppers_offered(true),
            [Eyedropper::Black, Eyedropper::White]
        );
        assert_eq!(
            eyedroppers_offered(false),
            [Eyedropper::Black, Eyedropper::Grey, Eyedropper::White]
        );
        let mut levels = Levels::default();
        levels_eyedropper(&mut levels, true, Eyedropper::Black, &trace([0.2; 3])).unwrap();
        levels_eyedropper(&mut levels, true, Eyedropper::White, &trace([0.7; 3])).unwrap();
        assert_eq!((levels.master.in_black, levels.master.in_white), (0.2, 0.7));
        for c in [&levels.red, &levels.green, &levels.blue] {
            assert_eq!(
                *c,
                LevelsChannel::default(),
                "the colour channels are not used"
            );
        }
        // The grey point isn't offered, and does nothing if asked.
        let before = levels.clone();
        assert_eq!(
            levels_eyedropper(&mut levels, true, Eyedropper::Grey, &trace([0.5; 3])),
            Ok(())
        );
        assert_eq!(levels, before);
    }

    #[test]
    fn black_stops_two_steps_below_white_and_white_two_above_black() {
        let gap = 2.0 / 255.0;
        let mut levels = Levels::default();
        levels.red.in_white = 0.5;
        levels.green.in_black = 0.4;
        // Black above white, on white, and just inside the gap.
        for v in [0.9, 0.5, 0.5 - 1.0 / 255.0] {
            let mut l = levels.clone();
            levels_eyedropper(&mut l, false, Eyedropper::Black, &trace([v, 0.1, 0.1])).unwrap();
            assert_eq!(l.red.in_black, 0.5 - gap, "sample {v}");
            assert!(valid(&l));
        }
        // Just outside the gap it takes the sample.
        let mut l = levels.clone();
        levels_eyedropper(&mut l, false, Eyedropper::Black, &trace([0.4, 0.1, 0.1])).unwrap();
        assert_eq!(l.red.in_black, 0.4);
        // White below black, on black, and inside the gap.
        for v in [0.1, 0.4, 0.4 + 1.0 / 255.0] {
            let mut l = levels.clone();
            levels_eyedropper(&mut l, false, Eyedropper::White, &trace([0.9, v, 0.9])).unwrap();
            assert_eq!(l.green.in_white, 0.4 + gap, "sample {v}");
            assert!(valid(&l));
        }
    }

    #[test]
    fn grey_eyedropper_neutralises_the_sample() {
        // A colour that is not grey: after the grey point, the three
        // channels come out equal (Levels alone, which is all the
        // eyedropper touches).
        let sample = [0.62, 0.45, 0.30];
        let mut levels = Levels::default();
        levels_eyedropper(&mut levels, false, Eyedropper::Grey, &trace(sample)).unwrap();
        let tone = Tone {
            levels: levels.clone(),
            ..Tone::default()
        };
        assert!(tone.validate().is_ok());
        let out: Vec<f32> = [&levels.red, &levels.green, &levels.blue]
            .iter()
            .zip(sample)
            .map(|(c, v)| pe_engine::levels(c, v))
            .collect();
        for c in 1..3 {
            assert!((out[c] - out[0]).abs() < 1e-3, "{out:?}");
        }
        // The luminance is kept: the grey it comes out as is the sample's.
        let linear = sample.map(decode);
        let target = encode_f64(f64::from(luminance_f32(linear))) as f32;
        assert!((out[0] - target).abs() < 1e-3, "{out:?} vs {target}");
        // Only gamma changed.
        for c in [&levels.red, &levels.green, &levels.blue] {
            assert_eq!(
                (c.in_black, c.in_white, c.out_black, c.out_white),
                (0.0, 1.0, 0.0, 1.0)
            );
        }
        assert_eq!(levels.master, LevelsChannel::default());
    }

    /// Through the real tone stage, with Levels already set on the master
    /// and on the channels (an input range, a gamma and an output range
    /// each): the traced output of the sampled pixel has R = G = B within
    /// 1e-3 after the grey point. It assumes the curves are the identity
    /// (decision 98): Task 14 must revisit it.
    #[test]
    fn grey_eyedropper_neutralises_the_traced_output_with_levels_already_set() {
        use pe_engine::ToneStage;
        let linear = [0.36f32, 0.17, 0.07];
        let mut tone = Tone::default();
        tone.levels.master = LevelsChannel {
            in_black: 0.05,
            in_white: 0.92,
            gamma: 1.25,
            out_black: 0.02,
            out_white: 0.97,
        };
        tone.levels.red = LevelsChannel {
            in_black: 0.08,
            in_white: 0.95,
            gamma: 1.1,
            out_black: 0.0,
            out_white: 1.0,
        };
        tone.levels.green = LevelsChannel {
            in_black: 0.0,
            in_white: 0.9,
            gamma: 0.8,
            out_black: 0.05,
            out_white: 0.9,
        };
        let before = ToneStage::new(&tone, 3).unwrap().trace(&linear);
        // The channels differ in the picture now.
        assert!((before.out[0] - before.out[2]).abs() > 0.05);
        // Click on that pixel with the grey point.
        let mut levels = tone.levels.clone();
        levels_eyedropper(&mut levels, false, Eyedropper::Grey, &before).unwrap();
        let after_tone = Tone {
            levels: levels.clone(),
            ..tone.clone()
        };
        assert!(after_tone.validate().is_ok());
        let after = ToneStage::new(&after_tone, 3).unwrap().trace(&linear);
        for c in 1..3 {
            assert!(
                (after.out[c] - after.out[0]).abs() < 1e-3,
                "{:?}",
                after.out
            );
        }
        // The master is not touched.
        assert_eq!(levels.master, tone.levels.master);
    }

    #[test]
    fn grey_eyedropper_asks_for_a_mid_tone_at_the_extremes() {
        let cases: [[f32; 3]; 8] = [
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
            [0.002, 0.5, 0.5],
            [0.5, 0.997, 0.5],
            [0.5, 0.5, 0.0],
            [1.0, 0.5, 0.5],
            [2.0, 2.0, 2.0],
            [-1.0, 0.3, 0.3],
        ];
        for sample in cases {
            let mut levels = Levels::default();
            let before = levels.clone();
            let said = levels_eyedropper(&mut levels, false, Eyedropper::Grey, &trace(sample));
            assert_eq!(said, Err(MID_TONE), "{sample:?}");
            assert_eq!(levels, before, "{sample:?}: nothing changed");
        }
        // Just inside 1/255 of the ends it works.
        let mut levels = Levels::default();
        let ok = levels_eyedropper(
            &mut levels,
            false,
            Eyedropper::Grey,
            &trace([0.3, 0.4, 0.5]),
        );
        assert_eq!(ok, Ok(()));
    }

    #[test]
    fn grey_gamma_is_kept_within_its_limits_and_not_rounded() {
        // A sample whose channels are far apart wants an extreme gamma.
        let mut levels = Levels::default();
        levels_eyedropper(
            &mut levels,
            false,
            Eyedropper::Grey,
            &trace([0.98, 0.5, 0.02]),
        )
        .unwrap();
        for c in [&levels.red, &levels.green, &levels.blue] {
            assert!((GAMMA_MIN..=GAMMA_MAX).contains(&c.gamma), "{c:?}");
        }
        assert!(valid(&levels));
        // Not rounded to the two places the panel shows: that could move
        // the neutral result by more than the check allows.
        let mut levels = Levels::default();
        levels_eyedropper(
            &mut levels,
            false,
            Eyedropper::Grey,
            &trace([0.61, 0.43, 0.37]),
        )
        .unwrap();
        assert!(levels.red.gamma * 100.0 != (levels.red.gamma * 100.0).round());
    }

    #[test]
    fn eyedroppers_at_the_extremes_stay_valid() {
        let samples: [[f32; 3]; 9] = [
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
            [1.7, 3.0, 1.0e9],
            [-0.4, -2.0, -1.0e9],
            [f32::NAN, 0.5, f32::INFINITY],
            [f32::NEG_INFINITY, f32::NAN, 0.5],
            [0.0, 1.0, 0.5],
            [1.0, 0.0, 0.5],
            [0.5039, 0.0961, 0.99],
        ];
        // From the default, and from Levels already set (so black can be
        // picked above white and the other way round).
        let mut set = Levels::default();
        for c in [&mut set.master, &mut set.red, &mut set.green, &mut set.blue] {
            c.in_black = 0.4;
            c.in_white = 0.6;
            c.gamma = 3.0;
        }
        for start in [Levels::default(), set] {
            for gray in [false, true] {
                for which in [Eyedropper::Black, Eyedropper::Grey, Eyedropper::White] {
                    for sample in samples {
                        let mut levels = start.clone();
                        let _ = levels_eyedropper(&mut levels, gray, which, &trace(sample));
                        assert!(
                            valid(&levels),
                            "{which:?} {sample:?} gray {gray}: {levels:?}"
                        );
                        // And through the tone's own rule, nothing moves.
                        let mut tone = Tone {
                            levels: levels.clone(),
                            ..Tone::default()
                        };
                        tone.make_valid();
                        assert_eq!(tone.levels, levels, "{which:?} {sample:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_edit_is_worked_out_on_the_levels_it_is_given() {
        // The sample says black 0.3. Applied to Levels whose white has
        // since moved to 0.31, the black stops 2/255 below *that* white.
        let sample = trace([0.3, 0.3, 0.3]);
        let mut now = Levels::default();
        now.red.in_white = 0.305;
        now.green.gamma = 2.0;
        levels_eyedropper(&mut now, false, Eyedropper::Black, &sample).unwrap();
        assert_eq!(now.red.in_black, 0.305 - 2.0 / 255.0);
        assert_eq!(now.green.gamma, 2.0, "what the sample didn't concern stays");
        assert!(valid(&now));
    }
}
