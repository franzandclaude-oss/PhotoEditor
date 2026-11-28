//! Independent regressions for the composition error in decision 196.
#![allow(clippy::unwrap_used)]
use pe_engine::{Tone, ToneStage, levels_f64, reference_levels_curves, reference_tone};

const ALLOWANCE: f64 = 0.5 / 65_535.0 + 1e-6;

#[test]
fn a_channel_power_does_not_cross_the_master_black_point() {
    let encoded = 63.0_f64 / 64.0;
    let mut tone = Tone::default();
    tone.levels.red.gamma = 0.5;
    tone.levels.master.in_black = (encoded * encoded) as f32;
    tone.levels.master.gamma = 9.99;
    tone.validate().unwrap();
    let stage = ToneStage::new(&tone, 3).unwrap();
    let want = reference_levels_curves(&tone, 0, encoded);
    assert_eq!(want, 0.0, "the reference channel is exactly on black");
    let got = stage.levels_curves(0, encoded);
    eprintln!("perceptual result: {got:.17e}; reference {want:.17e}");
    assert!((got - want).abs() <= 1e-6, "{got} versus {want}");
}

#[test]
fn a_real_pixel_stays_black_through_render_histogram_and_sampling() {
    // This working-space f32 is exactly representable. Its sRGB encoding
    // is on the linear segment. sqrt(encoded) is exactly 1615/8192,
    // the selected master black point, in the independent powf reference.
    let linear = (201_875.0_f64 / 67_108_864.0) as f32;
    let black = 1615.0_f32 / 8192.0;
    let mut tone = Tone::default();
    tone.levels.red.gamma = 2.0;
    tone.levels.master.in_black = black;
    tone.levels.master.gamma = 9.99;
    tone.validate().unwrap();
    let stage = ToneStage::new(&tone, 3).unwrap();
    let px = [linear; 3];
    let encoded = 12.92 * f64::from(linear);
    assert_eq!(encoded.powf(0.5), f64::from(black));
    let own = levels_f64(&tone.levels.red, encoded);
    eprintln!(
        "own Levels {own:.17e}; reference own {:.17e}",
        f64::from(black)
    );
    let want = reference_tone(&tone, 3, &px);
    assert!(want.iter().all(|v| *v == 0.0), "{want:?}");
    let mut out = [0.0; 3];
    stage.apply(&px, &mut out);
    let mut histogram_out = [0.0; 3];
    let mut into_curves = [0.0; 3];
    stage.apply_with_curves_input(&px, &mut histogram_out, &mut into_curves);
    let trace = stage.trace(&px);
    let sampled = trace
        .out
        .map(|v| pe_engine::encode::decode_f64(f64::from(v)));
    eprintln!("linear input {linear:.17e}; master black {black:.17e}");
    eprintln!(
        "render {out:?}; histogram render {histogram_out:?}; sampled linear {sampled:?}; reference {want:?}"
    );
    for c in 0..3 {
        assert!(
            (f64::from(out[c]) - want[c]).abs() <= ALLOWANCE
                && (f64::from(histogram_out[c]) - want[c]).abs() <= ALLOWANCE
                && (sampled[c] - want[c]).abs() <= ALLOWANCE,
            "channel {c}: render {out:?}, histogram {histogram_out:?}, sample {sampled:?}, reference {want:?}"
        );
    }
}
