#![allow(clippy::unwrap_used)]

use pe_app::panels::levels::Eyedropper;
use pe_app::tools::levels_eyedropper;
use pe_engine::{Tone, ToneStage};

#[test]
fn black_eyedropper_really_clips_its_sample_at_high_gamma() {
    // This is a valid finite working-space pixel, already used in the
    // independent plan's near-black precision case. A constant 5x5 patch
    // gives the same average as this pixel.
    let px = [0.005_605_392_f32; 3];
    let mut tone = Tone::default();
    tone.levels.red.gamma = 9.99;
    tone.levels.green.gamma = 9.99;
    tone.levels.blue.gamma = 9.99;
    let trace = ToneStage::new(&tone, 3).unwrap().trace(&px);
    levels_eyedropper(&mut tone.levels, false, Eyedropper::Black, &trace).unwrap();
    assert!(tone.validate().is_ok());
    let stage = ToneStage::new(&tone, 3).unwrap();
    let mut out = [0.0; 3];
    stage.apply(&px, &mut out);
    let traced = stage.trace(&px);
    eprintln!(
        "picked black = {:?}; linear output = {out:?}; perceptual output = {:?}",
        trace.levels_in, traced.out
    );
    assert!(
        out.iter().all(|value| value.abs() <= 1e-6),
        "the pixel chosen as input black is not black: {out:?}"
    );
}
