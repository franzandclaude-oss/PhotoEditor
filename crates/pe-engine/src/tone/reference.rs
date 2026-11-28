//! The tone stage's references (Task 7): the slow order of design 4.2 [C],
//! written apart from the stage, straight from the definitions, so the
//! tests never compare the stage with its own code. For tests only.

use super::colour::{bw_mix, saturate, tone_grey};
use super::encode::{decode_by_powf, encode_by_powf};
use super::stage::{Counts, is_gray};
use super::{Curve, LevelsChannel, Tone, balance_gains};

/// Levels on one perceptual value, from the definition (Task 5), written
/// apart from the stage's `levels_f64`: clamp the input to 0..=1, subtract
/// the input black, divide by the span (at least 1/255), clamp, raise to
/// 1/gamma, and map onto the output points.
fn reference_levels(ch: &LevelsChannel, v: f64) -> f64 {
    let black = f64::from(ch.in_black);
    let span = (f64::from(ch.in_white) - black).max(1.0 / 255.0);
    let u = ((v.clamp(0.0, 1.0) - black) / span).clamp(0.0, 1.0);
    let t = u.powf(f64::from(ch.gamma).recip());
    let (low, high) = (f64::from(ch.out_black), f64::from(ch.out_white));
    low + t * (high - low)
}

/// A curve at one value, from the definition (Task 5), written apart from
/// the stage's `Spline`: the natural cubic spline through the points (the
/// second derivatives `m` solved on every call, zero at both ends), in the
/// textbook form, the result clamped to 0..=1, flat beyond the end points.
/// Points that aren't finite, or don't rise in x, are left out; no points
/// is the identity and one point is flat.
fn reference_curve(curve: &Curve, x: f64) -> f64 {
    let mut px: Vec<f64> = Vec::new();
    let mut py: Vec<f64> = Vec::new();
    for p in &curve.points {
        let (a, b) = (f64::from(p[0]), f64::from(p[1]));
        if a.is_finite() && b.is_finite() && px.last().is_none_or(|&last| a > last) {
            px.push(a);
            py.push(b);
        }
    }
    if px.is_empty() {
        return x.clamp(0.0, 1.0);
    }
    let n = px.len();
    if x.is_nan() {
        return x;
    }
    if n == 1 || x <= px[0] {
        return py[0].clamp(0.0, 1.0);
    }
    if x >= px[n - 1] {
        return py[n - 1].clamp(0.0, 1.0);
    }
    // h[i-1] m[i-1] + 2 (h[i-1] + h[i]) m[i] + h[i] m[i+1] = 6 (slope[i] - slope[i-1]),
    // m[0] = m[n-1] = 0; forward elimination, then back substitution.
    let h: Vec<f64> = px.windows(2).map(|w| w[1] - w[0]).collect();
    let mut m = vec![0.0_f64; n];
    if n > 2 {
        let mut diag = vec![0.0_f64; n];
        let mut rhs = vec![0.0_f64; n];
        for i in 1..n - 1 {
            diag[i] = 2.0 * (h[i - 1] + h[i]);
            rhs[i] = 6.0 * ((py[i + 1] - py[i]) / h[i] - (py[i] - py[i - 1]) / h[i - 1]);
        }
        for i in 2..n - 1 {
            let f = h[i - 1] / diag[i - 1];
            diag[i] -= f * h[i - 1];
            rhs[i] -= f * rhs[i - 1];
        }
        for i in (1..n - 1).rev() {
            m[i] = (rhs[i] - h[i] * m[i + 1]) / diag[i];
        }
    }
    let mut i = 0;
    while px[i + 1] <= x {
        i += 1;
    }
    let (a, b) = (px[i + 1] - x, x - px[i]);
    let hi = h[i];
    let y = m[i] * a * a * a / (6.0 * hi)
        + m[i + 1] * b * b * b / (6.0 * hi)
        + (py[i] / hi - m[i] * hi / 6.0) * a
        + (py[i + 1] / hi - m[i + 1] * hi / 6.0) * b;
    y.clamp(0.0, 1.0)
}

/// Step 3 from the definitions: own Levels, master Levels, own curve,
/// master curve, each only if it counts; `own` is `None` for master only.
fn reference_channel(tone: &Tone, counts: &Counts, own: Option<usize>, v: f64) -> f64 {
    let levels = [&tone.levels.red, &tone.levels.green, &tone.levels.blue];
    let curves = [&tone.curves.red, &tone.curves.green, &tone.curves.blue];
    let mut v = v.clamp(0.0, 1.0);
    if let Some(c) = own.filter(|&c| c < 3 && counts.levels[c + 1]) {
        v = reference_levels(levels[c], v);
    }
    if counts.levels[0] {
        v = reference_levels(&tone.levels.master, v);
    }
    if let Some(c) = own.filter(|&c| c < 3 && counts.curves[c + 1]) {
        v = reference_curve(curves[c], v);
    }
    if counts.curves[0] {
        v = reference_curve(&tone.curves.master, v);
    }
    v
}

/// The slow order of design 4.2 [C], pixel by pixel, in f64, with the exact
/// encode and decode functions and no tables. For tests.
///
/// Written apart from the stage: Levels and Curves come from their
/// definitions here (its own clamp, power and spline solve); balance comes
/// from `balance_gains` (the gains, rounded to f32, are the setting's
/// definition), and saturation, the black-and-white mix and toning from the
/// reference free functions (`saturate`, `bw_mix`, `tone_grey`), which take
/// and give f32. `px` holds the scan's channels; the result holds
/// `tone.output_channels(scan_channels)` linear values.
#[doc(hidden)]
pub fn reference_tone(tone: &Tone, scan_channels: u8, px: &[f32]) -> Vec<f64> {
    let gray = is_gray(scan_channels);
    let counts = Counts::of(tone, gray);
    let n = usize::from(counts.in_channels());
    let gains = if counts.balance {
        balance_gains(&tone.balance)
    } else {
        [1.0; 3]
    };
    let mut lin: Vec<f64> = (0..n)
        .map(|c| f64::from(px[c]) * f64::from(gains[c]))
        .collect();
    if counts.levels_or_curves() || counts.saturation {
        let mut enc: Vec<f64> = lin.iter().map(|&x| encode_by_powf(x)).collect();
        if counts.levels_or_curves() {
            for (c, e) in enc.iter_mut().enumerate() {
                *e = reference_channel(tone, &counts, (!gray).then_some(c), *e);
            }
        }
        lin = if counts.saturation {
            let e = [enc[0] as f32, enc[1] as f32, enc[2] as f32];
            saturate(e, &tone.saturation).map(f64::from).to_vec()
        } else {
            enc.iter().map(|&e| decode_by_powf(e)).collect()
        };
    }
    if counts.bw {
        let rgb = [lin[0] as f32, lin[1] as f32, lin[2] as f32];
        lin = vec![f64::from(bw_mix(rgb, &tone.bw))];
    }
    if counts.toning {
        lin = tone_grey(lin[0] as f32, &tone.toning)
            .map(f64::from)
            .to_vec();
    }
    lin
}

/// The per-channel part alone (Levels then Curves, call C6) on a perceptual
/// value, in f64, from the definitions. For tests. `channel` 0, 1, 2 is red,
/// green, blue: that channel's own Levels and curve, then master's; any
/// other `channel` gives master's only (a grey scan's path). The groups
/// that count are those of a colour scan.
///
/// **Grey numbering differs from a grey stage's.** On a stage built for a
/// grey scan, `ToneStage::levels_curves(0, v)` is master only; here
/// channel 0 is always red then master. To check a grey stage, pass
/// channel 3 here.
#[doc(hidden)]
pub fn reference_levels_curves(tone: &Tone, channel: usize, v: f64) -> f64 {
    let counts = Counts::of(tone, false);
    reference_channel(tone, &counts, (channel < 3).then_some(channel), v)
}
