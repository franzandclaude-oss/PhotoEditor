//! S2-I2: the Levels black and white eyedroppers clip the pixel chosen,
//! however steep the gamma, on colour and grey scans, with or without
//! balance, whichever way the f32 nearest the exact input lies.

#![allow(clippy::unwrap_used)]

use pe_app::panels::levels::{Eyedropper, GAP};
use pe_app::tools::levels_eyedropper;
use pe_engine::{Tone, ToneStage};

/// Linear working values from just above 0 up to about 0.2, stepping so
/// that the exact Levels input falls between f32s both ways.
fn near_black() -> Vec<f32> {
    let mut v = Vec::new();
    let mut x = 1.0e-5_f32;
    while x < 0.2 {
        v.push(x);
        x *= 1.013;
    }
    v
}

/// Linear working values from about 0.6 up to just below 1.
fn near_white() -> Vec<f32> {
    let mut v = Vec::new();
    let mut x = 0.6_f32;
    while x < 0.9999 {
        v.push(x);
        x += (1.0 - x) * 0.013 + 1.0e-6;
    }
    v
}

fn tones(gray: bool) -> Vec<Tone> {
    let mut out = Vec::new();
    for gamma in [9.99_f32, 3.0, 1.0, 0.1] {
        for temperature in [0.0_f32, 37.0] {
            // Levels must count for the stage to exist (a grey scan has no
            // balance).
            if gamma == 1.0 && (gray || temperature == 0.0) {
                continue;
            }
            let mut tone = Tone::default();
            if gray {
                tone.levels.master.gamma = gamma;
            } else {
                tone.levels.red.gamma = gamma;
                tone.levels.green.gamma = gamma;
                tone.levels.blue.gamma = gamma;
                tone.balance.temperature = temperature;
            }
            out.push(tone);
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
    levels_eyedropper(&mut picked.levels, gray, which, &trace).unwrap();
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
            let near = f64::from(t.levels_in[c]);
            below += usize::from(near < t.levels_in_exact[c]);
            above += usize::from(near > t.levels_in_exact[c]);
        }
    }
    (below, above)
}

#[test]
fn black_eyedropper_clips_its_pixel_both_sides_of_the_f32_grid() {
    for gray in [false, true] {
        for tone in tones(gray) {
            let values = near_black();
            let (below, above) = sides(&tone, gray, &values);
            assert!(
                below > 10 && above > 10,
                "both roundings met: {below} {above}"
            );
            for &v in &values {
                let px = pixel(v, gray);
                let (out, picked) = pick(&tone, gray, Eyedropper::Black, &px);
                assert!(
                    out.iter().all(|o| *o == 0.0),
                    "gray {gray}, v {v}: {out:?} with {:?}",
                    picked.levels
                );
            }
        }
    }
}

#[test]
fn white_eyedropper_clips_its_pixel_both_sides_of_the_f32_grid() {
    for gray in [false, true] {
        for tone in tones(gray) {
            let values = near_white();
            let (below, above) = sides(&tone, gray, &values);
            assert!(
                below > 10 && above > 10,
                "both roundings met: {below} {above}"
            );
            for &v in &values {
                let px = pixel(v, gray);
                // Colour values past 1 are clamped: keep the test on the
                // values a white point can be set to.
                let channels = if gray { 1 } else { 3 };
                let t = ToneStage::new(&tone, channels).unwrap().trace(&px);
                if t.levels_in_exact.iter().any(|e| *e >= 1.0) {
                    continue;
                }
                let (out, picked) = pick(&tone, gray, Eyedropper::White, &px);
                assert!(
                    out.iter().all(|o| *o == 1.0),
                    "gray {gray}, v {v}: {out:?} with {:?}",
                    picked.levels
                );
            }
        }
    }
}

#[test]
fn black_near_the_white_point_keeps_the_gap() {
    for gray in [false, true] {
        let mut tone = Tone::default();
        tone.levels.master.gamma = 2.0;
        let white = 0.5_f32;
        if gray {
            tone.levels.master.in_white = white;
        } else {
            tone.levels.red.in_white = white;
            tone.levels.green.in_white = white;
            tone.levels.blue.in_white = white;
        }
        // Exactly at the white point, just below it, and above it.
        for v in [0.21404114_f32, 0.2, 0.9] {
            let (_, picked) = pick(&tone, gray, Eyedropper::Black, &pixel(v, gray));
            let ch = match gray {
                true => picked.levels.master,
                false => picked.levels.red,
            };
            assert!(ch.in_black <= ch.in_white - GAP + 1e-7, "{ch:?}");
        }
    }
}

#[test]
fn white_near_the_black_point_keeps_the_gap() {
    for gray in [false, true] {
        let mut tone = Tone::default();
        tone.levels.master.gamma = 2.0;
        let black = 0.5_f32;
        if gray {
            tone.levels.master.in_black = black;
        } else {
            tone.levels.red.in_black = black;
            tone.levels.green.in_black = black;
            tone.levels.blue.in_black = black;
        }
        for v in [0.21404114_f32, 0.22, 0.01] {
            let (_, picked) = pick(&tone, gray, Eyedropper::White, &pixel(v, gray));
            let ch = match gray {
                true => picked.levels.master,
                false => picked.levels.red,
            };
            assert!(ch.in_white >= ch.in_black + GAP - 1e-7, "{ch:?}");
        }
    }
}

#[test]
fn the_ends_of_the_scale_stay_on_it() {
    for gray in [false, true] {
        let mut tone = Tone::default();
        tone.levels.master.gamma = 9.99;
        let (_, black) = pick(&tone, gray, Eyedropper::Black, &pixel(0.0, gray));
        let (_, white) = pick(&tone, gray, Eyedropper::White, &pixel(1.0, gray));
        let (b, w) = match gray {
            true => (black.levels.master, white.levels.master),
            false => (black.levels.red, white.levels.red),
        };
        assert_eq!(b.in_black, 0.0);
        assert_eq!(w.in_white, 1.0);
    }
}
