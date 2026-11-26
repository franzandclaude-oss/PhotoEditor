//! S2-A3: the Curves black and white eyedroppers clip the pixel chosen,
//! however steep the curves after the point, on colour and grey scans,
//! with or without Levels and balance, from Curves that were unchanged
//! before the pick as well as steep ones, whichever way the f32 nearest
//! the exact input lies.

#![allow(clippy::unwrap_used)]

use pe_app::panels::levels::Eyedropper;
use pe_app::tools::curves_eyedropper;
use pe_engine::{Tone, ToneStage};

/// Linear working values from just above 0 up to about 0.2.
fn near_black() -> Vec<f32> {
    let mut v = Vec::new();
    let mut x = 1.0e-5_f32;
    while x < 0.2 {
        v.push(x);
        x *= 1.013;
    }
    v
}

/// Linear working values from about 0.6 up to 1, and the few f32s just
/// below 1.
fn near_white() -> Vec<f32> {
    let mut v = Vec::new();
    let mut x = 0.6_f32;
    while x < 0.9999 {
        v.push(x);
        x += (1.0 - x) * 0.013 + 1.0e-6;
    }
    let mut top = 1.0_f32;
    for _ in 0..8 {
        v.push(top);
        top = top.next_down();
    }
    v
}

/// The master curve, steep at the end the eyedropper works on, or
/// unchanged.
fn master(which: Eyedropper, steep: bool) -> Vec<[f32; 2]> {
    match (steep, which) {
        (false, _) => vec![[0.0, 0.0], [1.0, 1.0]],
        (true, Eyedropper::Black) => vec![[0.0, 0.0], [1.0 / 255.0, 1.0], [1.0, 1.0]],
        (true, _) => vec![[0.0, 0.0], [254.0 / 255.0, 0.0], [1.0, 1.0]],
    }
}

/// Steep or unchanged Curves, under Levels (gamma 3, 0.3 or none) and,
/// on colour, balance, saturation alone, or neither. A tone with nothing
/// in it has no stage and is left out.
fn tones(gray: bool, which: Eyedropper) -> Vec<Tone> {
    let mut out = Vec::new();
    for steep in [true, false] {
        for gamma in [1.0_f32, 3.0, 0.3] {
            for (temperature, saturation) in [(0.0_f32, 0.0_f32), (37.0, 0.0), (0.0, 40.0)] {
                if gray && (temperature != 0.0 || saturation != 0.0) {
                    continue;
                }
                let mut tone = Tone::default();
                tone.curves.master.points = master(which, steep);
                tone.levels.master.gamma = gamma;
                tone.balance.temperature = temperature;
                tone.saturation.on = saturation != 0.0;
                tone.saturation.saturation = saturation;
                tone.validate().unwrap();
                let channels = if gray { 1 } else { 3 };
                if ToneStage::new(&tone, channels).is_some() {
                    out.push(tone);
                }
            }
        }
    }
    out
}

/// The pixel for value `v`: grey, or three different colour values.
fn pixel(v: f32, gray: bool) -> Vec<f32> {
    match gray {
        true => vec![v],
        false => vec![v, v * 0.83, v * 1.11],
    }
}

/// Picks `which` on `px` under `tone`, checks the document, and gives the
/// linear result of the new stage on `px`.
fn pick(tone: &Tone, gray: bool, which: Eyedropper, px: &[f32]) -> (Vec<f32>, Tone) {
    let channels = if gray { 1 } else { 3 };
    let trace = ToneStage::new(tone, channels).unwrap().trace(px);
    let mut picked = tone.clone();
    curves_eyedropper(&mut picked.curves, gray, which, &trace);
    assert!(picked.validate().is_ok(), "{picked:?}");
    let stage = ToneStage::new(&picked, channels).unwrap();
    let mut out = vec![0.0; usize::from(stage.out_channels())];
    stage.apply(px, &mut out);
    (out, picked)
}

/// How many exact inputs had their nearest f32 below and above them.
fn sides(tone: &Tone, gray: bool, values: &[f32]) -> (usize, usize) {
    let channels = if gray { 1 } else { 3 };
    let stage = ToneStage::new(tone, channels).unwrap();
    let (mut below, mut above) = (0, 0);
    for &v in values {
        let t = stage.trace(&pixel(v, gray));
        for c in 0..usize::from(channels) {
            let near = f64::from(t.curves_in[c]);
            below += usize::from(near < t.curves_in_exact[c]);
            above += usize::from(near > t.curves_in_exact[c]);
        }
    }
    (below, above)
}

/// Whether the pick has room: the sample is clear of the curve's other end
/// by the gap, so the point can be put at it.
fn room(tone: &Tone, gray: bool, which: Eyedropper, px: &[f32]) -> bool {
    let channels = if gray { 1 } else { 3 };
    let t = ToneStage::new(tone, channels).unwrap().trace(px);
    let gap = 2.0 / 255.0;
    t.curves_in_exact.iter().all(|e| match which {
        Eyedropper::Black => *e < 1.0 - gap,
        _ => *e > gap && *e < 1.0,
    })
}

#[test]
fn curves_black_eyedropper_clips_its_pixel_both_sides_of_the_f32_grid() {
    for gray in [false, true] {
        for tone in tones(gray, Eyedropper::Black) {
            let values = near_black();
            let (below, above) = sides(&tone, gray, &values);
            assert!(
                below > 10 && above > 10,
                "both roundings met: {below} {above}"
            );
            for &v in &values {
                let px = pixel(v, gray);
                if !room(&tone, gray, Eyedropper::Black, &px) {
                    continue;
                }
                let (out, picked) = pick(&tone, gray, Eyedropper::Black, &px);
                assert!(
                    out.iter().all(|o| *o == 0.0),
                    "gray {gray}, v {v}: {out:?} with {:?} from {:?}",
                    picked.curves,
                    tone
                );
            }
        }
    }
}

#[test]
fn curves_white_eyedropper_clips_its_pixel_both_sides_of_the_f32_grid() {
    for gray in [false, true] {
        for tone in tones(gray, Eyedropper::White) {
            let values = near_white();
            let (below, above) = sides(&tone, gray, &values);
            assert!(
                below > 10 && above > 10,
                "both roundings met: {below} {above}"
            );
            for &v in &values {
                let px = pixel(v, gray);
                if !room(&tone, gray, Eyedropper::White, &px) {
                    continue;
                }
                let (out, picked) = pick(&tone, gray, Eyedropper::White, &px);
                assert!(
                    out.iter().all(|o| *o == 1.0),
                    "gray {gray}, v {v}: {out:?} with {:?} from {:?}",
                    picked.curves,
                    tone
                );
            }
        }
    }
}
