#![allow(clippy::unwrap_used)]

use lcms2::{CIExyY, CIExyYTRIPLE, Profile, ToneCurve};
use pe_color::{Ch, ColorError, FromWorking, IccProfile, ToWorking, quantize_u8, quantize_u16};
use rayon::prelude::*;

fn assert_close(got: &[f32], want: &[f32], tol: f32) {
    assert_eq!(got.len(), want.len());
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert!(
            (g - w).abs() <= tol,
            "component {i}: got {got:?}, want {want:?} within {tol}"
        );
    }
}

/// A linear matrix profile with the ACES AP0 primaries (white D60, which
/// lcms2 adapts to D50 with Bradford). Its primaries lie outside ProPhoto.
fn ap0_linear() -> IccProfile {
    let white = CIExyY {
        x: 0.32168,
        y: 0.33767,
        Y: 1.0,
    };
    let primaries = CIExyYTRIPLE {
        Red: CIExyY {
            x: 0.7347,
            y: 0.2653,
            Y: 1.0,
        },
        Green: CIExyY {
            x: 0.0,
            y: 1.0,
            Y: 1.0,
        },
        Blue: CIExyY {
            x: 0.0001,
            y: -0.0770,
            Y: 1.0,
        },
    };
    let linear = ToneCurve::new(1.0);
    let profile = Profile::new_rgb(&white, &primaries, &[&linear, &linear, &linear]).unwrap();
    IccProfile::from_bytes(&profile.icc().unwrap()).unwrap()
}

fn adobe_red_in_working() -> [f32; 3] {
    let to = ToWorking::new(&IccProfile::adobe_rgb(), Ch::Rgb).unwrap();
    let mut working = [0f32; 3];
    to.apply_u16(&[65535, 0, 0], &mut working);
    working
}

#[test]
fn types_are_thread_safe() {
    fn assert_sync<T: Send + Sync>() {}
    assert_sync::<IccProfile>();
    assert_sync::<ToWorking>();
    assert_sync::<FromWorking>();
}

#[test]
fn srgb_white_and_mid_grey() {
    let to = ToWorking::new(&IccProfile::srgb(), Ch::Rgb).unwrap();
    let mut out = [0f32; 3];
    to.apply_u8(&[255, 255, 255], &mut out);
    assert_close(&out, &[1.0, 1.0, 1.0], 1e-4);
    to.apply_u8(&[128, 128, 128], &mut out);
    assert_close(&out, &[0.2159; 3], 1e-3);
}

#[test]
fn gray_gamma22_mid() {
    let to = ToWorking::new(&IccProfile::gray_gamma22(), Ch::Gray).unwrap();
    let mut out = [0f32; 1];
    to.apply_u8(&[128], &mut out);
    assert_close(&out, &[0.2195], 1e-3);
}

#[test]
fn linear_profiles_are_identity_on_neutrals() {
    let to = ToWorking::new(&IccProfile::linear_gray(), Ch::Gray).unwrap();
    let mut out = [0f32; 1];
    to.apply_u16(&[32768], &mut out);
    assert_close(&out, &[0.5], 1e-4);
}

#[test]
fn wide_gamut_survives_working_space() {
    let working = adobe_red_in_working();
    let from = FromWorking::new(&IccProfile::linear_adobe_rgb(), Ch::Rgb, Ch::Rgb).unwrap();
    let mut out = [0f32; 3];
    from.apply(&working, &mut out);
    assert_close(&out, &[1.0, 0.0, 0.0], 1e-5);
}

#[test]
fn working_space_keeps_out_of_range_values() {
    let ap0 = ap0_linear();
    let to = ToWorking::new(&ap0, Ch::Rgb).unwrap();
    let mut working = [0f32; 3];
    to.apply_u16(&[0, 65535, 0], &mut working);
    assert_close(&working, &[-0.1686, 1.0832, 0.0100], 0.002);
    // Stated outright, so a clamped pipeline cannot pass by tolerance.
    assert!(working[0] < -0.1, "red was clamped: {working:?}");
    assert!(working[1] > 1.05, "green was clamped: {working:?}");

    let from = FromWorking::new(&ap0, Ch::Rgb, Ch::Rgb).unwrap();
    let mut back = [0f32; 3];
    from.apply(&working, &mut back);
    assert_close(&back, &[0.0, 1.0, 0.0], 1e-4);
}

#[test]
fn out_of_gamut_is_clamped_only_at_output() {
    let working = adobe_red_in_working();
    let from = FromWorking::new(&IccProfile::srgb(), Ch::Rgb, Ch::Rgb).unwrap();
    let mut out = [0f32; 3];
    from.apply(&working, &mut out);
    for v in out {
        assert!((0.0..=1.0).contains(&v), "not clamped: {out:?}");
    }
    assert!(out[0] >= 0.99, "red too low: {out:?}");
}

#[test]
fn builtin_descriptions() {
    let cases = [
        (IccProfile::srgb(), "sRGB"),
        (IccProfile::adobe_rgb(), "Adobe RGB"),
        (IccProfile::prophoto(), "ProPhoto"),
        (IccProfile::display_p3(), "Display P3"),
        (IccProfile::gray_gamma22(), "Gray Gamma 2.2"),
        (IccProfile::linear_adobe_rgb(), "Linear Adobe RGB"),
        (IccProfile::linear_gray(), "Linear Gray"),
    ];
    for (profile, text) in cases {
        assert!(
            profile
                .description()
                .to_lowercase()
                .contains(&text.to_lowercase()),
            "{:?} does not contain {text:?}",
            profile.description()
        );
    }
    assert!(
        IccProfile::srgb()
            .description()
            .to_lowercase()
            .contains("srgb")
    );
}

#[test]
fn builtin_bytes_are_stable() {
    assert_eq!(IccProfile::srgb().hash(), IccProfile::srgb().hash());
    assert_eq!(
        IccProfile::from_bytes(IccProfile::srgb().bytes()).unwrap(),
        IccProfile::srgb()
    );
}

#[test]
fn garbage_profile_is_error() {
    assert!(matches!(
        IccProfile::from_bytes(&[0u8; 64]),
        Err(ColorError::BadProfile)
    ));
}

#[test]
fn dither_preserves_mean() {
    let src = vec![100.5f32 / 255.0; 256];
    let mut row_out = vec![0u8; 256];
    let mut sum = 0u64;
    for row in 0..256 {
        quantize_u8(&src, &mut row_out, 0, row, 1);
        for &v in &row_out {
            assert!(v == 100 || v == 101, "unexpected value {v}");
            sum += u64::from(v);
        }
    }
    let mean = sum as f64 / (256.0 * 256.0);
    assert!((100.45..=100.55).contains(&mean), "mean {mean}");
}

#[test]
fn dither_leaves_exact_values_alone() {
    let src = vec![100.0f32 / 255.0; 256];
    let mut row_out = vec![0u8; 256];
    for row in 0..256 {
        quantize_u8(&src, &mut row_out, 0, row, 1);
        assert!(row_out.iter().all(|&v| v == 100), "row {row}: {row_out:?}");
    }
}

#[test]
fn dither_is_deterministic_and_position_based() {
    let width = 200usize;
    let split = 77usize;
    let src: Vec<f32> = (0..width * 3)
        .map(|i| (i as f32 * 0.37).fract() * 0.9 + 0.05)
        .collect();
    let row = 41;

    let mut whole = vec![0u8; width * 3];
    quantize_u8(&src, &mut whole, 10, row, 3);

    let mut again = vec![0u8; width * 3];
    quantize_u8(&src, &mut again, 10, row, 3);
    assert_eq!(whole, again);

    let mut halves = vec![0u8; width * 3];
    let (left, right) = halves.split_at_mut(split * 3);
    quantize_u8(&src[..split * 3], left, 10, row, 3);
    quantize_u8(&src[split * 3..], right, 10 + split as u32, row, 3);
    assert_eq!(whole, halves);
}

#[test]
fn dither_keeps_grey_neutral() {
    let width = 256usize;
    let mut src = Vec::with_capacity(width * 3);
    for x in 0..width {
        let v = (x as f32 + 0.37) / 300.0;
        src.extend_from_slice(&[v, v, v]);
    }
    let mut out = vec![0u8; width * 3];
    for row in 0..64 {
        quantize_u8(&src, &mut out, 0, row, 3);
        for px in out.as_chunks::<3>().0 {
            assert!(px[0] == px[1] && px[1] == px[2], "not neutral: {px:?}");
        }
    }
}

#[test]
fn transform_is_shared_across_threads() {
    let to = ToWorking::new(&IccProfile::adobe_rgb(), Ch::Rgb).unwrap();
    let pixels = 4096usize;
    let src: Vec<u16> = (0..pixels * 3)
        .map(|i| (i as u32).wrapping_mul(2_654_435_761).wrapping_shr(16) as u16)
        .collect();

    let mut single = vec![0f32; pixels * 3];
    to.apply_u16(&src, &mut single);

    let results: Vec<Vec<f32>> = (0..8)
        .into_par_iter()
        .map(|_| {
            let mut out = vec![0f32; pixels * 3];
            to.apply_u16(&src, &mut out);
            out
        })
        .collect();
    assert_eq!(results.len(), 8);
    for out in results {
        assert_eq!(out, single);
    }
}

#[test]
fn quantize_u16_rounds_and_clamps() {
    let mut out = [0u16; 5];
    quantize_u16(&[-0.5, 0.0, 0.5, 1.0, 1.5], &mut out);
    assert_eq!(out, [0, 0, 32768, 65535, 65535]);
}

#[test]
fn wrong_kind_of_profile_is_mismatch() {
    assert!(matches!(
        ToWorking::new(&IccProfile::srgb(), Ch::Gray),
        Err(ColorError::Mismatch(_))
    ));
    assert!(matches!(
        ToWorking::new(&IccProfile::gray_gamma22(), Ch::Rgb),
        Err(ColorError::Mismatch(_))
    ));
    assert!(matches!(
        FromWorking::new(&IccProfile::gray_gamma22(), Ch::Rgb, Ch::Rgb),
        Err(ColorError::Mismatch(_))
    ));
}

#[test]
fn grey_to_rgb_output_is_neutral() {
    let from = FromWorking::new(&IccProfile::srgb(), Ch::Gray, Ch::Rgb).unwrap();
    let mut out = [0f32; 6];
    from.apply(&[0.2159, 1.0], &mut out);
    assert_close(&out[..3], &[128.0 / 255.0; 3], 1e-3);
    assert_close(&out[3..], &[1.0; 3], 1e-4);
    for px in out.as_chunks::<3>().0 {
        assert!((px[0] - px[1]).abs() < 1e-4 && (px[1] - px[2]).abs() < 1e-4);
    }
}

/// One line of the near-black measurement.
struct Sweep {
    /// Largest error, in 16-bit steps, in the channel being swept.
    max_error: u32,
    /// The input value where that largest error was seen.
    max_error_at: u16,
    /// Highest input value whose error is more than 1 step, if any.
    threshold: Option<u16>,
    /// Largest error in the channels that were held still.
    max_error_held: u32,
    /// The swept input value where that largest held-channel error was seen.
    max_error_held_at: u16,
}

/// Sends every 16-bit value through `ToWorking` → `FromWorking` →
/// `quantize_u16` in channel `swept`, with the other channels held at `held`.
fn sweep(to: &ToWorking, from: &FromWorking, channels: usize, swept: usize, held: u16) -> Sweep {
    let mut src = vec![held; 65536 * channels];
    for v in 0..=65535u16 {
        src[usize::from(v) * channels + swept] = v;
    }
    let mut working = vec![0f32; src.len()];
    to.apply_u16(&src, &mut working);
    let mut encoded = vec![0f32; src.len()];
    from.apply(&working, &mut encoded);
    let mut out = vec![0u16; src.len()];
    quantize_u16(&encoded, &mut out);

    let mut result = Sweep {
        max_error: 0,
        max_error_at: 0,
        threshold: None,
        max_error_held: 0,
        max_error_held_at: 0,
    };
    for v in 0..=65535u16 {
        let px = &out[usize::from(v) * channels..][..channels];
        for (c, &got) in px.iter().enumerate() {
            if c == swept {
                let error = u32::from(got.abs_diff(v));
                if error > result.max_error {
                    result.max_error = error;
                    result.max_error_at = v;
                }
                if error > 1 {
                    result.threshold = Some(v);
                }
            } else {
                let error = u32::from(got.abs_diff(held));
                if error > result.max_error_held {
                    result.max_error_held = error;
                    result.max_error_held_at = v;
                }
            }
        }
    }
    result
}

/// Measures how far a 16-bit value can move in a round trip through the
/// working space. Not a pass/fail test: it prints the figures that
/// `pe_color::precision` records. Run it with
/// `cargo test -p pe-color -- --ignored --nocapture measure_near_black_roundtrip`.
#[test]
#[ignore = "a measurement, run by hand on each platform"]
fn measure_near_black_roundtrip() {
    let show = |t: Option<u16>| t.map_or("none".to_string(), |v| v.to_string());
    println!(
        "platform: {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    println!(
        "profile | others at | swept | max error (steps) | at input | threshold (highest input with error > 1) | max error in held channels | at swept input"
    );

    let rgb_profiles = [
        ("Adobe RGB", IccProfile::adobe_rgb()),
        ("sRGB", IccProfile::srgb()),
        ("ProPhoto", IccProfile::prophoto()),
    ];
    for (name, profile) in rgb_profiles {
        let to = ToWorking::new(&profile, Ch::Rgb).unwrap();
        let from = FromWorking::new(&profile, Ch::Rgb, Ch::Rgb).unwrap();
        for held in [0u16, 32768, 65535] {
            for (swept, label) in ["R", "G", "B"].iter().enumerate() {
                let s = sweep(&to, &from, 3, swept, held);
                println!(
                    "{name} | {held} | {label} | {} | {} | {} | {} | {}",
                    s.max_error,
                    s.max_error_at,
                    show(s.threshold),
                    s.max_error_held,
                    s.max_error_held_at
                );
            }
        }
    }

    let profile = IccProfile::gray_gamma22();
    let to = ToWorking::new(&profile, Ch::Gray).unwrap();
    let from = FromWorking::new(&profile, Ch::Gray, Ch::Gray).unwrap();
    let s = sweep(&to, &from, 1, 0, 0);
    println!(
        "Gray Gamma 2.2 | - | grey | {} | {} | {} | - | -",
        s.max_error,
        s.max_error_at,
        show(s.threshold)
    );
}
