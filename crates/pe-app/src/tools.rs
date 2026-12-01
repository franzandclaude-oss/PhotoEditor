//! The image tools (plan, Task 12): what a sample from the image is for,
//! how long a use of a tool lives, the Levels eyedroppers' maths, and the
//! clipping overlay's switch.
//!
//! The rules about when a late reply counts are the session's
//! ([`crate::session::Session`]); the maths here is pure.

use crate::drag::{DragDriver, DragToken};
use crate::panels::curves::{
    CurveEdit, Grab, STEP as CURVE_STEP, curve_mut, curve_of, grab_at_input, moved_output,
};
use crate::panels::levels::{
    Eyedropper, GAMMA_MAX, GAMMA_MIN, GAP, LevelsChange, ToolKind, channel_mut,
};
use crate::session::{Action, Effect, Session};
use crate::view::viewer::ImageClick;
use pe_engine::encode::{decode, encode_f64};
use pe_engine::{
    BALANCE_DENSITY, BASE_MIN, BaseFrom, Conversion, ConversionError, ConversionTrace, Curve,
    Curves, DENSITY_MAX, EditDoc, Levels, LevelsChannel, MAX_CURVE_POINTS, Overlay, Tone,
    ToneTrace, colour::luminance_f32,
};
use std::sync::Arc;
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CurveChannel {
    #[default]
    Master,
    Red,
    Green,
    Blue,
}

/// The conversion's three eyedroppers (Task 11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConversionDropper {
    /// Click the film border: the base becomes the square's mean.
    Base,
    /// Click what should be black: each channel's black point is set so
    /// that the sample's `t` is 0.
    Black,
    /// The same for white, `t` = 1.
    White,
}

/// What a scanner-side sample gives (`Renderer::sample_both`'s scanner
/// product), with the film-border check's median when it is the film
/// base that is asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScannerSample {
    /// The mean of the scanner values of the square, one per channel.
    pub scanner: [f32; 3],
    /// The conversion's working of `scanner`; `None` when there is no
    /// conversion plan (it is off).
    pub conversion: Option<ConversionTrace>,
    /// The 50th percentile of transmission of the measured area (Auto's
    /// `median_transmission`), for the base eyedropper's check; `None` if it
    /// could not be worked out.
    pub median: Option<[f32; 3]>,
}

/// What a sample is for, with what was picked when it was asked (S2-M3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SamplePurpose {
    Eyedropper(ToolKind, Eyedropper),
    /// The Negative Conversion panel's film base, black and white
    /// eyedroppers (stage 3, Task 11). One of the eyedroppers, so at most
    /// one is armed (it shares [`PurposeKind::Eyedropper`]).
    Conversion(ConversionDropper),
    /// The trim tool (Task 12). Never sampled: it is a use of the session's
    /// like the eyedroppers, so that everything that puts an eyedropper
    /// down puts it down, and so that it is one choice with them.
    Trim,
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
            SamplePurpose::Eyedropper(..) | SamplePurpose::Conversion(_) | SamplePurpose::Trim => {
                PurposeKind::Eyedropper
            }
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
    Eyedropper {
        panel: ToolKind,
        which: Eyedropper,
    },
    /// The Negative Conversion panel's eyedropper (Task 11).
    Conversion(ConversionDropper),
    /// The trim tool (Task 12): the whole scan, with handles.
    Trim,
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
///   sample's luminance (all three come out equal at Levels' output, which
///   is all Levels can see: the Curves that follow are the user's own and
///   are not undone, decision 124); when either is within 1/255 of 0 or 1
///   it does nothing and says [`MID_TONE`]. Gamma is kept within 0.10 to
///   9.99.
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

/// What the conversion eyedroppers say when they turn a point down.
pub const BLACK_NOT_DARKER: &str =
    "That point isn't darker than the white point: set the white point first";
pub const WHITE_NOT_LIGHTER: &str =
    "That point isn't lighter than the black point: set the black point first";
pub const CLEARER_THAN_BASE: &str = "That point is clearer than the film base: pick the base again";
pub const TOO_DENSE: &str = "That point is too dark to be the black point";
pub const NOT_BORDER: &str = "That isn't film border: it is darker than the border of this scan";
pub const NO_BORDER_CHECK: &str = "Couldn't check that point against this scan's border. Use the roll setting for the film base instead";
pub const CANT_USE: &str = "That point can't be used for the conversion";
pub const NO_CHANGE: &str = "That changes nothing: the conversion already has it";
pub const NO_CONVERSION: &str = "There is no conversion to set yet: wait for Auto, or press Auto";
pub const CANT_READ: &str = "Couldn't read that point of the scan: try again";
pub const OFF_PICTURE: &str = "That click wasn't on the picture";

/// Sets the black (or white) point of every channel of `conv` so that the
/// sample's `t` is 0 (or 1), the balances unchanged and the other end kept.
/// Refused, changing nothing, where `make_valid` would have to move the
/// point (the plan's three sentences).
pub fn conversion_end(
    conv: &mut Conversion,
    which: ConversionDropper,
    trace: &ConversionTrace,
    channels: usize,
) -> Result<(), &'static str> {
    if which == ConversionDropper::Base {
        return Err(CANT_USE);
    }
    let n = channels.clamp(1, 3);
    if trace.density[..n].iter().any(|d| !d.is_finite()) {
        return Err(CANT_USE);
    }
    // A sample clearer than the base has a density below zero (the read
    // grid's half step is let through).
    if trace.density[..n]
        .iter()
        .any(|d| (d * 1000.0).round() < 0.0)
    {
        return Err(CLEARER_THAN_BASE);
    }
    let mut candidate = conv.clone();
    for c in 0..3 {
        let d = trace.density[c.min(n - 1)];
        match which {
            ConversionDropper::Black => {
                let balance =
                    f64::from(candidate.shadow_balance[c]) / 100.0 * f64::from(BALANCE_DENSITY);
                let stored = d - balance;
                // Below zero once its balance is taken off: the sample is
                // clearer than the base allows (f32 noise is let through).
                if stored < -1.0e-6 {
                    return Err(CLEARER_THAN_BASE);
                }
                let stored = stored.max(0.0) as f32;
                if stored > DENSITY_MAX {
                    return Err(TOO_DENSE);
                }
                candidate.shadows[c] = stored;
            }
            ConversionDropper::White | ConversionDropper::Base => {
                let balance =
                    f64::from(candidate.highlight_balance[c]) / 100.0 * f64::from(BALANCE_DENSITY);
                candidate.highlights[c] = (d - balance) as f32;
                // The densest sample sits at the reach, and rounding the
                // stored value to f32 can tip it a last bit past: step it
                // down (not a move of the point in any sense that shows).
                let reach = candidate.reachable_density(c);
                for _ in 0..64 {
                    if candidate.effective_ends(c).1 <= reach {
                        break;
                    }
                    candidate.highlights[c] = candidate.highlights[c].next_down();
                }
            }
        }
    }
    match candidate.validate() {
        Ok(()) => {
            *conv = candidate;
            Ok(())
        }
        Err(ConversionError::Span { .. }) => Err(match which {
            ConversionDropper::Black => BLACK_NOT_DARKER,
            ConversionDropper::White | ConversionDropper::Base => WHITE_NOT_LIGHTER,
        }),
        Err(ConversionError::BlackBelowZero { .. }) => Err(CLEARER_THAN_BASE),
        Err(_) => Err(CANT_USE),
    }
}

/// The film base eyedropper: the base becomes the sample's mean scanner
/// values, `Picked`, made valid for it (as *Detect* does; a new base moves
/// what a white can reach). Refused when the sample is darker than the
/// median of the measured area in any channel.
pub fn pick_base(
    conv: &mut Conversion,
    sample: &ScannerSample,
    channels: usize,
) -> Result<(), &'static str> {
    let n = channels.clamp(1, 3);
    let median = sample.median.ok_or(NO_BORDER_CHECK)?;
    if sample.scanner[..n].iter().any(|v| !v.is_finite()) {
        return Err(CANT_USE);
    }
    if (0..n).any(|c| sample.scanner[c] < median[c]) {
        return Err(NOT_BORDER);
    }
    let mut candidate = Conversion {
        base: std::array::from_fn(|c| sample.scanner[c.min(n - 1)].clamp(BASE_MIN, 1.0)),
        base_from: BaseFrom::Picked,
        ..conv.clone()
    };
    candidate.make_valid();
    *conv = candidate;
    Ok(())
}

/// What the window does with a conversion eyedropper's sample: the edit it
/// makes against the document as it is when made, or what the top bar says
/// about a point that can't be used.
pub fn handle_conversion_sample(
    doc: &EditDoc,
    gray: bool,
    dropper: ConversionDropper,
    sample: ScannerSample,
) -> SampleOutcome {
    // Never a silent end: a pick that can't be used says why.
    let Some(current) = &doc.conversion else {
        return SampleOutcome::Message(NO_CONVERSION);
    };
    let n = if gray { 1 } else { 3 };
    let work = move |conv: &mut Conversion| match dropper {
        ConversionDropper::Base => pick_base(conv, &sample, n),
        ConversionDropper::Black | ConversionDropper::White => match &sample.conversion {
            Some(trace) => conversion_end(conv, dropper, trace, n),
            None => Err(CANT_USE),
        },
    };
    // Said before the edit is made, from the document as it is.
    if dropper != ConversionDropper::Base && sample.conversion.is_none() {
        return SampleOutcome::Message(CANT_USE);
    }
    let mut probe = current.clone();
    match work(&mut probe) {
        Err(why) => SampleOutcome::Message(why),
        // The same values again: no edit, no undo step, so say so.
        Ok(()) if probe == *current => SampleOutcome::Message(NO_CHANGE),
        Ok(()) => SampleOutcome::Edit(Box::new(move |doc| {
            // Worked out again on the document it is made on.
            if let Some(conv) = doc.conversion.as_mut() {
                let _ = work(conv);
            }
        })),
    }
}

/// What a current reply to a sample comes to.
pub enum SampleOutcome {
    /// An edit to make, worked out on the document it is given when it is
    /// made.
    Edit(Box<dyn FnOnce(&mut EditDoc)>),
    /// Nothing is changed, and this is to be said.
    Message(&'static str),
    /// The curve marker's reading: its channel, and the sample's input on
    /// that channel's curve (decision 117).
    Marker { channel: CurveChannel, input: f32 },
    /// A press on the image for a curve point took (or added) a point
    /// (Task 14): `start_out` is the output the point has, where the drag
    /// up and down starts from.
    Grab {
        token: DragToken,
        channel: CurveChannel,
        grab: Grab,
        start_out: f32,
    },
    /// Nothing (the purpose is not one for an edit, or it did nothing).
    Nothing,
}

/// What the window does with a sample that came back and is current:
/// the edit it makes (the eyedroppers), the marker's reading, or the point a
/// press on the image has taken, against `doc` as it is now.
pub fn handle_sample(
    doc: &EditDoc,
    gray: bool,
    purpose: SamplePurpose,
    trace: ToneTrace,
) -> SampleOutcome {
    // A sample that isn't a number says nothing to act on (an edit made
    // from it would be made from a clamp of nothing). The Levels
    // eyedroppers work from Levels' input, everything of Curves from
    // Curves'.
    let finite = |values: &[f32; 3]| values.iter().all(|v| v.is_finite());
    let usable = match purpose {
        SamplePurpose::Eyedropper(ToolKind::Levels, _) => {
            finite(&trace.levels_in) && trace.levels_in_exact.iter().all(|v| v.is_finite())
        }
        _ => finite(&trace.curves_in) && trace.curves_in_exact.iter().all(|v| v.is_finite()),
    };
    if !usable {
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
        SamplePurpose::Eyedropper(ToolKind::Curves, which) => {
            SampleOutcome::Edit(Box::new(move |doc| {
                curves_eyedropper(&mut doc.tone.curves, gray, which, &trace);
            }))
        }
        // A conversion eyedropper works from the scanner product, not the
        // tone trace: see `handle_conversion_sample`.
        // The trim tool is never sampled.
        SamplePurpose::Conversion(_) | SamplePurpose::Trim => SampleOutcome::Nothing,
        SamplePurpose::CurveMarker(channel) => SampleOutcome::Marker {
            channel,
            input: curve_input(&trace, channel, gray),
        },
        SamplePurpose::CurvePoint { channel, drag } => {
            let curve = curve_of(&doc.tone.curves, channel);
            let grab = grab_at_input(curve, curve_input(&trace, channel, gray));
            let start_out = match &grab.points {
                Some(points) => points.get(grab.index),
                None => curve.points.get(grab.index),
            }
            .map_or(0.0, |point| point[1]);
            SampleOutcome::Grab {
                token: drag,
                channel,
                grab,
                start_out,
            }
        }
    }
}

/// The sample's value at the input of `channel`'s curve, on 0..=1 (decision
/// 117): the channel's own value after Levels, which is where the Curves
/// graph's bins are counted; for the master, the luminance of the three
/// (as the master's graph is), and on a grey scan the one value there is.
pub fn curve_input(trace: &ToneTrace, channel: CurveChannel, gray: bool) -> f32 {
    let value = trace.curves_in.map(unit);
    match (channel, gray) {
        (CurveChannel::Master, false) => luminance_of(value),
        (CurveChannel::Master | CurveChannel::Red, _) => value[0],
        (CurveChannel::Green, _) => value[1],
        (CurveChannel::Blue, _) => value[2],
    }
}

/// What the Curves eyedropper `which` does to `curves` for the sample
/// `trace` (decision 119), on the curves' input values (R-C5: each clamped
/// to 0..=1): on each of the red, green and blue curves, or the master
/// alone on a grey scan, which is offered *Black* and *White* only.
/// - Black moves the curve's first point to the sample, with output 0, and
///   drops the points that leaves behind it; it stops 1/255 short of the
///   last point. The sample is the exact one (`curves_in_exact`), rounded
///   up to the next f32, so the pixel chosen is at or below the point and
///   comes out black however steep the curves after it (S2-A3).
/// - White is the same at the other end, with output 1 (rounded down).
/// - Grey puts a point at the sample with the sample's luminance as its
///   output (the Levels grey point's meaning, decision 116), so all three
///   come out equal. A point within 1/255 is moved there, not doubled; an
///   end point that near keeps its input and takes the output; and when
///   the curve already has 16 points, the nearest inner one is moved.
///
/// The result goes through `make_valid` before it is returned (R-C5).
pub fn curves_eyedropper(curves: &mut Curves, gray: bool, which: Eyedropper, trace: &ToneTrace) {
    let rounded = trace.curves_in.map(unit);
    let target = luminance_of(rounded);
    // Black and white work from the exact input, rounded towards the clip
    // (as Levels' do, S2-I2): a black point up, a white point down, so the
    // pixel chosen comes out black or white however steep the curves after
    // it (S2-A3). Grey works from the sample as it is.
    let exact = trace.curves_in_exact.map(unit_f64);
    let sample = match which {
        Eyedropper::Black => exact.map(at_or_above),
        // Unlike Levels, no snap to 1 near the top: a curve can be steeper
        // than any gamma, so the point is always at or below the pixel.
        Eyedropper::White => exact.map(at_or_below),
        Eyedropper::Grey => rounded,
    };
    let picked: Vec<(&mut Curve, f32)> = {
        let Curves {
            master,
            red,
            green,
            blue,
            ..
        } = curves;
        match gray {
            true => vec![(master, sample[0])],
            false => vec![(red, sample[0]), (green, sample[1]), (blue, sample[2])],
        }
    };
    for (curve, value) in picked {
        match which {
            Eyedropper::Black => black_point(curve, value),
            Eyedropper::White => white_point(curve, value),
            // Not offered on a grey scan: nothing to neutralise.
            Eyedropper::Grey if gray => {}
            Eyedropper::Grey => grey_point(curve, value, target),
        }
    }
    let mut tone = Tone {
        curves: curves.clone(),
        ..Tone::default()
    };
    tone.make_valid();
    *curves = tone.curves;
}

/// The curve's first point at `x` (kept 1/255 short of the last), output 0;
/// the points left of it are gone.
fn black_point(curve: &mut Curve, x: f32) {
    let n = curve.points.len();
    if n < 2 {
        return;
    }
    let last = curve.points[n - 1];
    let x = x.min(last[0] - CURVE_STEP).max(0.0);
    let mut points = vec![[x, 0.0]];
    points.extend(curve.points[1..n - 1].iter().copied().filter(|p| p[0] > x));
    points.push(last);
    curve.points = points;
}

/// The curve's last point at `x` (kept 1/255 beyond the first), output 1.
fn white_point(curve: &mut Curve, x: f32) {
    let n = curve.points.len();
    if n < 2 {
        return;
    }
    let first = curve.points[0];
    let x = x.max(first[0] + CURVE_STEP).min(1.0);
    let mut points = vec![first];
    points.extend(curve.points[1..n - 1].iter().copied().filter(|p| p[0] < x));
    points.push([x, 1.0]);
    curve.points = points;
}

/// A point at `(x, y)`: merged with one within 1/255, never doubled, never
/// the 17th.
fn grey_point(curve: &mut Curve, x: f32, y: f32) {
    let n = curve.points.len();
    if n < 2 {
        return;
    }
    // Beyond the end points there is no curve to put a point on: that
    // channel is left as it is (decision 119).
    if x < curve.points[0][0] - CURVE_STEP || x > curve.points[n - 1][0] + CURVE_STEP {
        return;
    }
    // An end point that near keeps its input and takes the output.
    for end in [0, n - 1] {
        if (curve.points[end][0] - x).abs() <= CURVE_STEP {
            curve.points[end][1] = y;
            return;
        }
    }
    // Inner points that near are merged into the new one.
    let mut points: Vec<[f32; 2]> = curve
        .points
        .iter()
        .enumerate()
        .filter(|&(i, p)| i == 0 || i == n - 1 || (p[0] - x).abs() > CURVE_STEP)
        .map(|(_, p)| *p)
        .collect();
    match points.len() < MAX_CURVE_POINTS {
        true => {
            let place = points.iter().position(|p| p[0] > x).unwrap_or(points.len());
            points.insert(place, [x, y]);
        }
        false => {
            let inner = 1..points.len() - 1;
            if let Some(nearest) = inner.min_by(|&a, &b| {
                (points[a][0] - x)
                    .abs()
                    .total_cmp(&(points[b][0] - x).abs())
            }) {
                points[nearest] = [x, y];
            }
        }
    }
    curve.points = points;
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
/// eyedropper first, then a curve point (`on_image`: the Curves panel's
/// on-image button is pressed in, or a press is under way).
pub fn image_tool(uses: &[LiveToolUse], on_image: bool) -> ImageTool {
    if trim_in_use(uses).is_some() {
        return ImageTool::Trim;
    }
    match eyedropper_in_use(uses) {
        Some((_, panel, which)) => ImageTool::Eyedropper { panel, which },
        None if let Some((_, dropper)) = conversion_dropper_in_use(uses) => {
            ImageTool::Conversion(dropper)
        }
        None if on_image
            || uses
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

/// The trim tool's use, if the tool is in use (Task 12).
pub fn trim_in_use(uses: &[LiveToolUse]) -> Option<ToolUse> {
    uses.iter()
        .find_map(|used| (used.purpose == SamplePurpose::Trim).then_some(used.id))
}

/// The conversion eyedropper in use, if there is one: its use and which.
pub fn conversion_dropper_in_use(uses: &[LiveToolUse]) -> Option<(ToolUse, ConversionDropper)> {
    uses.iter().find_map(|used| match used.purpose {
        SamplePurpose::Conversion(which) => Some((used.id, which)),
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

/// What the window does after the samples that came (see [`take_samples`]).
#[derive(Debug)]
pub struct Taken {
    /// What the note under the eyedropper buttons does.
    pub note: NoteChange,
    /// Edits of the Curves panel's channel that were made from the image:
    /// the panel is told of each (`CurvesPanel::made`) before it is drawn,
    /// or it takes them for a change from outside (decision 113).
    pub made: Vec<CurveEdit>,
    /// The point a press on the image took: the panel selects it and the
    /// plot takes the keyboard.
    pub selected: Option<usize>,
}

/// What the window does with the `Effect::Sampled`s in `effects`, which it
/// takes out of the list: each is turned into an edit worked out on the
/// document as it is when made (or into what the eyedropper has to say),
/// into the marker's reading (kept in `curve`), or into the point a press on
/// the image has taken, which is the first step of that press's drag. The
/// window and the tests run this same code.
pub fn take_samples(
    session: &mut Session,
    effects: &mut Vec<Effect>,
    now: Instant,
    curve: &mut CurveTools,
) -> Taken {
    let mut sampled = Vec::new();
    effects.retain(|effect| match effect {
        Effect::Sampled {
            purpose,
            trace,
            scanner,
        } => {
            sampled.push((*purpose, *trace, scanner.clone()));
            false
        }
        _ => true,
    });
    let mut taken = Taken {
        note: NoteChange::Keep,
        made: Vec::new(),
        selected: None,
    };
    for (purpose, trace, scanner) in sampled {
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
        let outcome = match (purpose, scanner) {
            (SamplePurpose::Conversion(dropper), Some(scanner)) => {
                handle_conversion_sample(&doc, gray, dropper, *scanner)
            }
            // The sample could not be taken.
            (SamplePurpose::Conversion(_), None) => SampleOutcome::Message(CANT_READ),
            _ => handle_sample(&doc, gray, purpose, trace),
        };
        // The film base is picked once: the click's reply, taken or turned
        // down, puts the trimmed view back (the use ends).
        let one_shot = purpose == SamplePurpose::Conversion(ConversionDropper::Base);
        match outcome {
            SampleOutcome::Edit(edit) => {
                taken.note = NoteChange::Clear;
                effects.extend(session.act(Action::Edit(edit), now));
            }
            SampleOutcome::Message(why) => match purpose {
                // The top bar says it, not the note under a panel's buttons.
                SamplePurpose::Conversion(_) => {
                    effects.extend(session.act(Action::Refused(why), now));
                }
                _ => taken.note = NoteChange::Say(why),
            },
            SampleOutcome::Marker { channel, input } => {
                curve.reading = Some((channel, input));
            }
            SampleOutcome::Grab {
                token,
                channel,
                grab,
                start_out,
            } => {
                if let Some(points) = grab.points {
                    let edit = CurveEdit::SetPoints {
                        channel,
                        points: points.clone(),
                        dragging: true,
                    };
                    let set = move |doc: &mut EditDoc| {
                        curve_mut(&mut doc.tone.curves, channel).points = points;
                    };
                    let step = Action::EditDrag {
                        token,
                        tag: "curves",
                        edit: Box::new(set),
                    };
                    effects.extend(session.act(step, now));
                    taken.made.push(edit);
                }
                taken.selected = Some(grab.index);
                curve.hold(token, grab.index, start_out);
            }
            SampleOutcome::Nothing => {}
        }
        if one_shot {
            let live = session.view().photo.and_then(|photo| {
                photo
                    .tool_uses
                    .iter()
                    .find(|used| used.purpose == purpose)
                    .map(|used| used.id)
            });
            if let Some(id) = live {
                effects.extend(session.act(Action::EndToolUse(id), now));
            }
        }
    }
    taken
}

/// What the window keeps of the Curves tools on the image (Task 14): the
/// on-image button, the press that is under way, and the live marker.
#[derive(Debug, Default)]
pub struct CurveTools {
    /// The Curves panel's on-image button is pressed in: a press on the
    /// photo takes or adds a curve point there. Esc puts it down.
    pub on_image: bool,
    press: Option<Press>,
    asked: Option<MarkerAsk>,
    reading: Option<(CurveChannel, f32)>,
    armed_for: Option<(crate::worker::PhotoId, usize)>,
}

/// A press on the photo that is still down: what was fixed at the press
/// (token, use and channel, S2-M3), where the pointer was, and the point
/// the reply has taken.
#[derive(Clone, Copy, Debug)]
struct Press {
    token: DragToken,
    tool_use: ToolUse,
    channel: CurveChannel,
    /// The pointer's height (points, down the screen) at the press, and the
    /// height of a whole drag from 0 to 1 (decision 120).
    y0: f32,
    span: f32,
    held: Option<Held>,
}

#[derive(Clone, Copy, Debug)]
struct Held {
    index: usize,
    start_out: f32,
}

/// What the marker last asked for, so that it asks again only when the
/// pixel, the document or its use has changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MarkerAsk {
    tool_use: ToolUse,
    doc: usize,
    level: u8,
    at: [u32; 2],
}

impl CurveTools {
    /// The marker's input on the picked channel's curve, if it has one.
    /// A reading for another channel is not shown (it is dropped when it
    /// comes, and again here).
    pub fn marker_input(&self, picked: CurveChannel) -> Option<f32> {
        self.reading
            .filter(|&(channel, _)| channel == picked)
            .map(|(_, input)| input)
    }

    /// *On image* stays pressed in only while Curves is on and for the photo
    /// and version it was pressed for (`photo`: its id and version).
    pub fn keep_armed(&mut self, photo: (crate::worker::PhotoId, usize), curves_on: bool) {
        if !self.on_image || !curves_on {
            self.on_image = false;
            self.armed_for = None;
        } else if self.armed_for.is_none() {
            self.armed_for = Some(photo);
        } else if self.armed_for != Some(photo) {
            self.on_image = false;
            self.armed_for = None;
        }
    }

    /// Whether a press on the photo is down.
    pub fn pressed(&self) -> bool {
        self.press.is_some()
    }

    /// No photo is open: nothing is kept.
    pub fn reset(&mut self) {
        self.press = None;
        self.asked = None;
        self.reading = None;
    }

    /// A press on the photo with the on-image tool: a drag opens, its token
    /// and tool use fixed now with the picked `channel`, and the Curves
    /// input is sampled at the pixel. Nothing is edited until the reply
    /// comes (and only if the press is still down then, decision 121).
    /// `pointer_y` is the pointer's height in points, `span` the height of
    /// a whole drag.
    #[allow(clippy::too_many_arguments)]
    pub fn press(
        &mut self,
        session: &mut Session,
        drag: &mut DragDriver,
        channel: CurveChannel,
        click: ImageClick,
        pointer_y: f32,
        span: f32,
        now: Instant,
        effects: &mut Vec<Effect>,
    ) {
        let Some(token) = session.drag_token() else {
            return;
        };
        let opened = drag.begin(token);
        if opened.is_empty() {
            return;
        }
        for action in opened {
            effects.extend(session.act(action, now));
        }
        let purpose = SamplePurpose::CurvePoint {
            channel,
            drag: token,
        };
        effects.extend(session.act(Action::BeginToolUse(purpose), now));
        let Some(live) =
            live_use(session, PurposeKind::CurvePoint).filter(|live| live.purpose == purpose)
        else {
            effects.extend(session.act(Action::EndDrag(token), now));
            return;
        };
        effects.extend(session.act(
            Action::Sample {
                tool_use: live.id,
                purpose,
                level: click.level,
                at: click.at,
            },
            now,
        ));
        self.press = Some(Press {
            token,
            tool_use: live.id,
            channel,
            y0: pointer_y,
            span: span.max(1.0),
            held: None,
        });
    }

    /// The reply to a press has taken a point.
    fn hold(&mut self, token: DragToken, index: usize, start_out: f32) {
        if let Some(press) = self.press.as_mut().filter(|press| press.token == token) {
            press.held = Some(Held { index, start_out });
        }
    }

    /// Each frame while a press may be under way. `down`: the mouse button
    /// is down; `picked`: the channel the panel has picked now. The press
    /// ends, with its use and its drag, when the button is up, the channel
    /// has changed, or the drag or use is gone (Esc, Undo, a switch): a
    /// reply that has not come is then dropped (S2-M3). Otherwise the point
    /// the press took follows the pointer up and down (decision 120). The
    /// edits made are returned, for the panel to be told.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        session: &mut Session,
        drag: &mut DragDriver,
        down: bool,
        pointer_y: Option<f32>,
        picked: CurveChannel,
        now: Instant,
        effects: &mut Vec<Effect>,
    ) -> Vec<CurveEdit> {
        let Some(press) = self.press else {
            return Vec::new();
        };
        let (open, live, curve) = match session.view().photo {
            Some(photo) => (
                photo.drag,
                photo.tool_uses.iter().any(|used| used.id == press.tool_use),
                curve_of(&photo.state.doc().tone.curves, press.channel).clone(),
            ),
            None => (None, false, Curve::identity()),
        };
        let alive = down && picked == press.channel && open == Some(press.token) && live;
        if !alive {
            effects.extend(session.act(Action::EndToolUse(press.tool_use), now));
            if open == Some(press.token) {
                effects.extend(session.act(Action::EndDrag(press.token), now));
            }
            self.press = None;
            return Vec::new();
        }
        let (Some(held), Some(y)) = (press.held, pointer_y) else {
            return Vec::new();
        };
        let out = held.start_out + (press.y0 - y) / press.span;
        let Some(points) = moved_output(&curve, held.index, out) else {
            return Vec::new();
        };
        let channel = press.channel;
        let edit = CurveEdit::SetPoints {
            channel,
            points: points.clone(),
            dragging: true,
        };
        let set = move |doc: &mut EditDoc| {
            curve_mut(&mut doc.tone.curves, channel).points = points;
        };
        let actions = drag.step(|| None, "curves", set);
        let made = !actions.is_empty();
        for action in actions {
            effects.extend(session.act(action, now));
        }
        match made {
            true => vec![edit],
            false => Vec::new(),
        }
    }

    /// The marker (decision 122): while `want` is some (the pointer is over
    /// the photo, at that pixel, with the Curves panel open and `channel`
    /// picked) it has a live use for that channel and samples the pixel,
    /// when `ask` allows it and the pixel or the document is not the one
    /// last asked for. The worker keeps at most one waiting. With none it
    /// is put down and forgets its reading.
    pub fn marker(
        &mut self,
        session: &mut Session,
        want: Option<(CurveChannel, ImageClick)>,
        ask: bool,
        now: Instant,
        effects: &mut Vec<Effect>,
    ) {
        let live = live_use(session, PurposeKind::CurveMarker);
        let Some((channel, click)) = want else {
            if let Some(live) = live {
                effects.extend(session.act(Action::EndToolUse(live.id), now));
            }
            self.asked = None;
            self.reading = None;
            return;
        };
        let purpose = SamplePurpose::CurveMarker(channel);
        let tool_use = match live.filter(|live| live.purpose == purpose) {
            Some(live) => live.id,
            None => {
                effects.extend(session.act(Action::BeginToolUse(purpose), now));
                self.asked = None;
                self.reading = None;
                match live_use(session, PurposeKind::CurveMarker)
                    .filter(|live| live.purpose == purpose)
                {
                    Some(live) => live.id,
                    None => return,
                }
            }
        };
        if !ask {
            return;
        }
        let Some(doc) = session
            .view()
            .photo
            .map(|photo| Arc::as_ptr(photo.state.doc()) as usize)
        else {
            return;
        };
        let key = MarkerAsk {
            tool_use,
            doc,
            level: click.level,
            at: click.at,
        };
        if self.asked == Some(key) {
            return;
        }
        self.asked = Some(key);
        effects.extend(session.act(
            Action::Sample {
                tool_use,
                purpose,
                level: click.level,
                at: click.at,
            },
            now,
        ));
    }
}

/// The open photo's live use of a kind of tool, if it has one.
fn live_use(session: &Session, kind: PurposeKind) -> Option<LiveToolUse> {
    session
        .view()
        .photo?
        .tool_uses
        .into_iter()
        .find(|used| used.purpose.kind() == kind)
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
            curves_in_exact: levels_in.map(f64::from),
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
        assert_eq!(image_tool(&[], false), ImageTool::None);
        // The marker follows the pointer; it is not a press.
        assert_eq!(image_tool(&[live(1, marker)], false), ImageTool::None);
        assert_eq!(image_tool(&[live(1, point)], false), ImageTool::CurvePoint);
        // The on-image button makes a press one for a curve point.
        assert_eq!(image_tool(&[], true), ImageTool::CurvePoint);
        assert_eq!(image_tool(&[live(1, marker)], true), ImageTool::CurvePoint);
        let tool = ImageTool::Eyedropper {
            panel: ToolKind::Levels,
            which: Eyedropper::Grey,
        };
        assert_eq!(image_tool(&[live(2, eyedropper)], false), tool);
        assert_eq!(
            image_tool(&[live(1, point), live(2, eyedropper)], true),
            tool
        );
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
    /// 1e-3 after the grey point. The curves are the identity here: with
    /// curves of its own after Levels the output is what those curves make
    /// of the three equal values (decision 124).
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

    // ---------------------------------------------------- Curves eyedroppers

    fn curves_trace(curves_in: [f32; 3]) -> ToneTrace {
        ToneTrace {
            levels_in: curves_in,
            levels_in_exact: curves_in.map(f64::from),
            curves_in,
            curves_in_exact: curves_in.map(f64::from),
            out: curves_in,
        }
    }

    fn all_valid(curves: &Curves) -> bool {
        let tone = Tone {
            curves: curves.clone(),
            ..Tone::default()
        };
        let mut made = tone.clone();
        made.make_valid();
        tone.validate().is_ok() && made.curves == tone.curves
    }

    #[test]
    fn curve_black_and_white_eyedroppers_move_the_end_points() {
        let step = 1.0 / 255.0;
        let sample = [0.10, 0.20, 0.15];
        let mut curves = Curves::default();
        // A curve with a point inside the range that black will clip.
        curves.red.points = vec![[0.0, 0.0], [0.05, 0.1], [0.5, 0.6], [1.0, 1.0]];
        curves_eyedropper(&mut curves, false, Eyedropper::Black, &curves_trace(sample));
        for (c, curve) in [&curves.red, &curves.green, &curves.blue]
            .iter()
            .enumerate()
        {
            assert_eq!(curve.points[0], [sample[c], 0.0], "channel {c}");
            assert_eq!(*curve.points.last().unwrap(), [1.0, 1.0]);
            // The sampled value maps to 0 through the curve.
            assert_eq!(curve.eval(sample[c]), 0.0);
        }
        // The point left of the new black is gone; the one inside stays.
        assert_eq!(curves.red.points.len(), 3);
        assert_eq!(curves.master, pe_engine::Curve::identity());
        assert!(all_valid(&curves));

        let sample = [0.90, 0.80, 0.95];
        curves_eyedropper(&mut curves, false, Eyedropper::White, &curves_trace(sample));
        for (c, curve) in [&curves.red, &curves.green, &curves.blue]
            .iter()
            .enumerate()
        {
            assert_eq!(
                *curve.points.last().unwrap(),
                [sample[c], 1.0],
                "channel {c}"
            );
            assert_eq!(curve.eval(sample[c]), 1.0);
        }
        assert_eq!(curves.master, pe_engine::Curve::identity());
        assert!(all_valid(&curves));

        // Clamped to 0..=1 and kept 1/255 from the other end.
        let mut curves = Curves::default();
        curves_eyedropper(
            &mut curves,
            false,
            Eyedropper::Black,
            &curves_trace([1.0, 2.5, f32::INFINITY.min(7.0)]),
        );
        for curve in [&curves.red, &curves.green, &curves.blue] {
            assert_eq!(curve.points[0], [1.0 - step, 0.0]);
        }
        assert!(all_valid(&curves));
        let mut curves = Curves::default();
        curves_eyedropper(
            &mut curves,
            false,
            Eyedropper::White,
            &curves_trace([0.0, -3.0, 0.0]),
        );
        for curve in [&curves.red, &curves.green, &curves.blue] {
            assert_eq!(*curve.points.last().unwrap(), [step, 1.0]);
        }
        assert!(all_valid(&curves));

        // A grey scan: the master alone, the sample's first value.
        let mut curves = Curves::default();
        curves_eyedropper(
            &mut curves,
            true,
            Eyedropper::Black,
            &curves_trace([0.2; 3]),
        );
        curves_eyedropper(
            &mut curves,
            true,
            Eyedropper::White,
            &curves_trace([0.7; 3]),
        );
        assert_eq!(curves.master.points, [[0.2, 0.0], [0.7, 1.0]]);
        for curve in [&curves.red, &curves.green, &curves.blue] {
            assert!(curve.is_identity(), "the colour curves are not used");
        }
    }

    #[test]
    fn curve_grey_eyedropper_neutralises_the_sample() {
        use pe_engine::ToneStage;
        // A colour pixel, with a different curve already on every channel
        // and on the master: after the grey point the traced output is
        // neutral.
        let linear = [0.36f32, 0.17, 0.07];
        let mut tone = Tone::default();
        tone.curves.red.points = vec![[0.0, 0.1], [0.5, 0.45], [1.0, 1.0]];
        tone.curves.green.points = vec![[0.0, 0.0], [0.4, 0.55], [1.0, 0.9]];
        tone.curves.master.points = vec![[0.0, 0.0], [0.6, 0.5], [1.0, 1.0]];
        let before = ToneStage::new(&tone, 3).unwrap().trace(&linear);
        assert!(
            (before.out[0] - before.out[2]).abs() > 0.05,
            "{:?}",
            before.out
        );
        let mut curves = tone.curves.clone();
        curves_eyedropper(&mut curves, false, Eyedropper::Grey, &before);
        assert!(all_valid(&curves));
        let after_tone = Tone {
            curves,
            ..tone.clone()
        };
        let after = ToneStage::new(&after_tone, 3).unwrap().trace(&linear);
        for c in 1..3 {
            assert!(
                (after.out[c] - after.out[0]).abs() < 1e-3,
                "{:?}",
                after.out
            );
        }
        // Through the identity master the grey it makes is the sample's
        // luminance (the Levels grey point's, decision 116).
        let mut plain = Curves::default();
        let sample = [0.62, 0.45, 0.30];
        curves_eyedropper(&mut plain, false, Eyedropper::Grey, &curves_trace(sample));
        let target = encode_f64(f64::from(luminance_f32(sample.map(decode)))) as f32;
        for (c, curve) in [&plain.red, &plain.green, &plain.blue].iter().enumerate() {
            assert!((curve.eval(sample[c]) - target).abs() < 1e-6, "channel {c}");
        }
        // Only a point was added to each of R, G and B.
        assert!(plain.master.is_identity());
        assert_eq!(plain.red.points.len(), 3);
        // A grey scan has no grey point.
        let mut grey = Curves::default();
        curves_eyedropper(&mut grey, true, Eyedropper::Grey, &curves_trace([0.5; 3]));
        assert_eq!(grey, Curves::default());
    }

    #[test]
    fn curve_eyedroppers_never_double_a_point_or_pass_16() {
        let step = 1.0 / 255.0;
        // A point already within 1/255 of the sample is moved, not
        // doubled.
        let mut curves = Curves::default();
        curves.red.points = vec![[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]];
        for near in [0.5, 0.5 + 0.9 * step, 0.5 - 0.9 * step] {
            let mut c = curves.clone();
            curves_eyedropper(
                &mut c,
                false,
                Eyedropper::Grey,
                &curves_trace([near, 0.3, 0.3]),
            );
            assert_eq!(c.red.points.len(), 3, "near {near}");
            assert!(all_valid(&c));
        }
        // On an end point: its output moves, the end stays an end.
        let mut c = Curves::default();
        curves_eyedropper(
            &mut c,
            false,
            Eyedropper::Grey,
            &curves_trace([0.002, 0.5, 0.998]),
        );
        assert_eq!(c.red.points.len(), 2);
        assert_eq!(c.red.points[0][0], 0.0);
        assert_eq!(c.blue.points.len(), 2);
        assert_eq!(c.blue.points.last().unwrap()[0], 1.0);
        assert!(all_valid(&c));

        // A full curve gets no 17th point, however often it is clicked.
        let full: Vec<[f32; 2]> = (0..16)
            .map(|i| [i as f32 / 15.0, i as f32 / 15.0])
            .collect();
        let mut c = Curves::default();
        c.red.points = full.clone();
        c.green.points = full.clone();
        c.blue.points = full.clone();
        for k in 0..40 {
            let v = 0.013 + 0.0237 * k as f32;
            let sample = [v % 1.0, (v * 1.7) % 1.0, (v * 2.3) % 1.0];
            for which in [Eyedropper::Black, Eyedropper::Grey, Eyedropper::White] {
                curves_eyedropper(&mut c, false, which, &curves_trace(sample));
                for curve in [&c.red, &c.green, &c.blue] {
                    assert!(curve.points.len() <= 16, "{which:?} {sample:?}");
                    assert!(curve.points.len() >= 2);
                }
                assert!(all_valid(&c), "{which:?} {sample:?}");
            }
        }
        // And the grey point on a full curve takes a place by moving the
        // nearest inner point.
        let mut c = Curves::default();
        c.red.points = full.clone();
        curves_eyedropper(
            &mut c,
            false,
            Eyedropper::Grey,
            &curves_trace([0.3, 0.3, 0.3]),
        );
        // Exactly 16, one of them at the sample, and every other point of
        // the full curve still there (`make_valid` would cut a 17th by
        // dropping one of them).
        assert_eq!(c.red.points.len(), 16);
        assert!(c.red.points.iter().any(|p| (p[0] - 0.3).abs() < 1e-6));
        let kept = full.iter().filter(|p| c.red.points.contains(p)).count();
        assert_eq!(kept, 15, "{:?}", c.red.points);
    }

    #[test]
    fn curves_eyedroppers_work_from_the_curves_input_and_say_nothing_else() {
        let doc = EditDoc::default();
        let purpose = SamplePurpose::Eyedropper(ToolKind::Curves, Eyedropper::Black);
        // A sample that isn't a number makes no edit; a good one does.
        let mut bad = curves_trace([0.1, 0.2, 0.3]);
        bad.curves_in[1] = f32::NAN;
        assert!(matches!(
            handle_sample(&doc, false, purpose, bad),
            SampleOutcome::Nothing
        ));
        let good = curves_trace([0.1, 0.2, 0.3]);
        assert!(matches!(
            handle_sample(&doc, false, purpose, good),
            SampleOutcome::Edit(_)
        ));
    }

    #[test]
    fn curve_grey_point_leaves_a_channel_alone_beyond_its_end_points() {
        // Black moved red's first point to 0.30; a grey sample whose red is
        // 0.20 is left of it: red is unchanged (no dip), green and blue,
        // whose curves reach there, take their points.
        let mut curves = Curves::default();
        curves_eyedropper(
            &mut curves,
            false,
            Eyedropper::Black,
            &curves_trace([0.30; 3]),
        );
        let before = curves.clone();
        curves_eyedropper(
            &mut curves,
            false,
            Eyedropper::Grey,
            &curves_trace([0.20, 0.5, 0.5]),
        );
        assert_eq!(curves.red, before.red);
        assert_eq!(curves.green.points.len(), 3);
        // The same beyond the last point, and on a full curve.
        let mut curves = Curves::default();
        curves_eyedropper(
            &mut curves,
            false,
            Eyedropper::White,
            &curves_trace([0.6; 3]),
        );
        let before = curves.clone();
        curves_eyedropper(
            &mut curves,
            false,
            Eyedropper::Grey,
            &curves_trace([0.9, 0.3, 0.3]),
        );
        assert_eq!(curves.red, before.red);
        let mut full: Vec<[f32; 2]> = (0..16).map(|i| [0.3 + i as f32 * 0.04, 0.5]).collect();
        full[0][0] = 0.3;
        let mut curves = Curves::default();
        curves.red.points = full.clone();
        curves_eyedropper(
            &mut curves,
            false,
            Eyedropper::Grey,
            &curves_trace([0.1, 0.5, 0.5]),
        );
        assert_eq!(curves.red.points, full);
    }
}
