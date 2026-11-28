#![allow(clippy::unwrap_used)]
//! The fast display path (stage 2, Task 9 step 4): a matrix and the
//! screen's inverse curves, for matrix-and-curves screens only, within half
//! an 8-bit step of Little CMS (`FromWorking`) before rounding.

use pe_color::{Ch, FastDisplay, FromWorking, IccProfile, Refusal, test_profiles};

const HALF_STEP: f32 = 0.5 / 255.0;

/// `n` values over -0.1..=1.2.
fn axis(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| -0.1 + 1.3 * i as f32 / (n - 1) as f32)
        .collect()
}

/// A 64³ grid of working RGB over -0.1..=1.2.
fn rgb_grid() -> Vec<f32> {
    let axis = axis(64);
    let mut src = Vec::with_capacity(64 * 64 * 64 * 3);
    for &r in &axis {
        for &g in &axis {
            for &b in &axis {
                src.extend([r, g, b]);
            }
        }
    }
    src
}

/// The largest difference between the fast path and Little CMS, and where.
fn worst(profile: &IccProfile, ch: Ch, src: &[f32]) -> (f32, usize) {
    let fast = FastDisplay::new(profile, ch).unwrap();
    let exact = FromWorking::new(profile, ch, Ch::Rgb).unwrap();
    let pixels = match ch {
        Ch::Gray => src.len(),
        Ch::Rgb => src.len() / 3,
    };
    let mut a = vec![0.0f32; pixels * 3];
    let mut b = vec![0.0f32; pixels * 3];
    fast.apply(src, &mut a);
    exact.apply(src, &mut b);
    a.iter()
        .zip(&b)
        .map(|(a, b)| (a - b).abs())
        .enumerate()
        .fold(
            (0.0, 0),
            |(w, at), (i, d)| if d > w { (d, i) } else { (w, at) },
        )
}

fn matched() -> [(&'static str, IccProfile); 4] {
    [
        ("sRGB", IccProfile::srgb()),
        ("Display P3", IccProfile::display_p3()),
        ("calibrator", test_profiles::calibrator()),
        ("sampled sRGB curves", test_profiles::sampled_srgb_curves()),
    ]
}

#[test]
fn fast_display_matches_lcms() {
    let rgb = rgb_grid();
    let grey = axis(64 * 64 * 64);
    for (name, profile) in matched() {
        let (d, at) = worst(&profile, Ch::Rgb, &rgb);
        println!("{name}, colour: {:.4} of a step", d * 255.0);
        assert!(
            d <= HALF_STEP,
            "{name}, colour: {} of a step at {:?}",
            d * 255.0,
            &rgb[at / 3 * 3..at / 3 * 3 + 3]
        );
        let (d, at) = worst(&profile, Ch::Gray, &grey);
        println!("{name}, grey: {:.4} of a step", d * 255.0);
        assert!(
            d <= HALF_STEP,
            "{name}, grey: {} of a step at {}",
            d * 255.0,
            grey[at / 3]
        );
    }
}

/// A ramp of neutral working values whose Little CMS display values sit
/// just either side of every 8-bit rounding threshold, quantised with
/// dither at many places: every 8-bit value of the fast path is within 1
/// of the Little CMS path's (S2-M5).
#[test]
fn fast_display_bytes_are_within_one_step_at_every_threshold() {
    use pe_color::quantize_u8;
    for (name, profile) in matched() {
        for ch in [Ch::Gray, Ch::Rgb] {
            let n = if ch == Ch::Gray { 1 } else { 3 };
            let exact = FromWorking::new(&profile, ch, Ch::Rgb).unwrap();
            let fast = FastDisplay::new(&profile, ch).unwrap();
            let shown = |y: f32| {
                let mut out = [0.0f32; 3];
                exact.apply(&vec![y; n], &mut out);
                out[1]
            };
            let mut ramp = Vec::new();
            for k in 0..255 {
                for offset in [-1e-2f32, -1e-4, -1e-6, 1e-6, 1e-4, 1e-2] {
                    let target = (k as f32 + 0.5 + offset) / 255.0;
                    let (mut lo, mut hi) = (0.0f32, 1.2f32);
                    for _ in 0..48 {
                        let mid = 0.5 * (lo + hi);
                        if shown(mid) < target {
                            lo = mid;
                        } else {
                            hi = mid;
                        }
                    }
                    ramp.extend(std::iter::repeat_n(lo, n));
                    ramp.extend(std::iter::repeat_n(hi, n));
                }
            }
            let pixels = ramp.len() / n;
            let (mut a, mut b) = (vec![0.0f32; pixels * 3], vec![0.0f32; pixels * 3]);
            fast.apply(&ramp, &mut a);
            exact.apply(&ramp, &mut b);
            let (mut qa, mut qb) = (vec![0u8; pixels * 3], vec![0u8; pixels * 3]);
            let mut moved = 0;
            for row in 0..64 {
                for x0 in [0u32, 7, 1000] {
                    quantize_u8(&a, &mut qa, x0, row, 3);
                    quantize_u8(&b, &mut qb, x0, row, 3);
                    for (i, (p, q)) in qa.iter().zip(&qb).enumerate() {
                        assert!(
                            p.abs_diff(*q) <= 1,
                            "{name} {ch:?}: value {i}: {p} against {q}"
                        );
                        moved += usize::from(p != q);
                    }
                }
            }
            println!(
                "{name} {ch:?}: {moved} of {} values one step apart",
                qa.len() * 192
            );
        }
    }
}

#[test]
fn fast_display_refuses_what_it_cannot_match() {
    for ch in [Ch::Rgb, Ch::Gray] {
        assert_eq!(
            FastDisplay::new(&test_profiles::lifted_black(), ch).unwrap_err(),
            Refusal::BlackNotZero
        );
        assert_eq!(
            FastDisplay::new(&test_profiles::with_lookup_tables(), ch).unwrap_err(),
            Refusal::LookupTables
        );
        assert_eq!(
            FastDisplay::new(&IccProfile::gray_gamma22(), ch).unwrap_err(),
            Refusal::NotRgb
        );
    }
    // The tables are really what Little CMS uses for that profile: it
    // draws differently from the plain sRGB profile it was made from.
    let src = [0.2f32, 0.5, 0.8];
    let mut lut = [0.0f32; 3];
    let mut plain = [0.0f32; 3];
    FromWorking::new(&test_profiles::with_lookup_tables(), Ch::Rgb, Ch::Rgb)
        .unwrap()
        .apply(&src, &mut lut);
    FromWorking::new(&IccProfile::srgb(), Ch::Rgb, Ch::Rgb)
        .unwrap()
        .apply(&src, &mut plain);
    assert!(
        lut.iter().zip(&plain).any(|(a, b)| (a - b).abs() > 0.01),
        "{lut:?} against {plain:?}"
    );
}

/// The largest difference from Little CMS over 2 million grey values and
/// 2 million neutral RGB ones over -0.1..=1.2, and a 64³ grid of colours.
fn worst_dense(fast: &FastDisplay, profile: &IccProfile, ch: Ch) -> f32 {
    let exact = FromWorking::new(profile, ch, Ch::Rgb).unwrap();
    let ramp = axis(2_000_000);
    let src: Vec<f32> = match ch {
        Ch::Gray => ramp,
        Ch::Rgb => {
            let mut src: Vec<f32> = ramp.iter().flat_map(|&v| [v; 3]).collect();
            src.extend(rgb_grid());
            src
        }
    };
    let pixels = if ch == Ch::Gray {
        src.len()
    } else {
        src.len() / 3
    };
    let (mut a, mut b) = (vec![0.0f32; pixels * 3], vec![0.0f32; pixels * 3]);
    fast.apply(&src, &mut a);
    exact.apply(&src, &mut b);
    a.iter()
        .zip(&b)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max)
}

/// Curves that are hard to follow (review I1): a white clipped before the
/// end of the input, a flat stretch, a parametric curve whose two pieces
/// don't meet at the knee. Each is either refused as too far from Little
/// CMS, or keeps the promise on a dense check.
#[test]
fn fast_display_keeps_its_promise_or_refuses_awkward_curves() {
    let awkward = [
        ("white clipped at 95%", test_profiles::clipped_white(0.95)),
        ("white clipped at 90%", test_profiles::clipped_white(0.90)),
        ("5% flat", test_profiles::flat_stretch(0.4, 0.05)),
        ("10% flat", test_profiles::flat_stretch(0.4, 0.10)),
        ("knee slope x1.25", test_profiles::knee_jump(1.25)),
        ("knee slope x1.5", test_profiles::knee_jump(1.5)),
        ("ROMM RGB's curve", test_profiles::romm_curve()),
    ];
    for (name, profile) in awkward {
        for ch in [Ch::Rgb, Ch::Gray] {
            match FastDisplay::new(&profile, ch) {
                Ok(fast) => {
                    let d = worst_dense(&fast, &profile, ch);
                    println!("{name} {ch:?}: taken, {:.3} of a step", d * 255.0);
                    assert!(
                        d <= HALF_STEP,
                        "{name} {ch:?}: taken, but {} of a step out",
                        d * 255.0
                    );
                }
                Err(Refusal::TooFar { steps }) => {
                    println!("{name} {ch:?}: refused, {steps:.2} of a step");
                    assert!(steps > 0.5, "{name} {ch:?}: refused at {steps}");
                }
                Err(other) => panic!("{name} {ch:?}: refused for {other}"),
            }
        }
    }
    // The ordinary ones are still taken, and keep the promise on the same
    // dense check.
    for (name, profile) in matched() {
        for ch in [Ch::Rgb, Ch::Gray] {
            let fast = FastDisplay::new(&profile, ch).unwrap();
            let d = worst_dense(&fast, &profile, ch);
            assert!(d <= HALF_STEP, "{name} {ch:?}: {} of a step out", d * 255.0);
        }
    }
}

/// On a screen whose curve is a plain power (no straight part at black),
/// a dark channel made from large opposite terms of the matrix is where
/// the matrix's own rounding shows most. Worked out in f64 as Little CMS
/// does, it stays within a hundredth of a step there.
#[test]
fn fast_display_follows_little_cms_on_dark_channels_of_bright_colours() {
    use pe_color::ToWorking;
    for profile in [IccProfile::adobe_rgb(), IccProfile::display_p3()] {
        let fast = FastDisplay::new(&profile, Ch::Rgb).unwrap();
        let exact = FromWorking::new(&profile, Ch::Rgb, Ch::Rgb).unwrap();
        let to_working = ToWorking::new(&profile, Ch::Rgb).unwrap();
        // Screen colours with one channel near black and the others bright,
        // taken back to the working space.
        let mut encoded = Vec::new();
        for dark in 0..256u16 {
            for bright in [20_000u16, 45_000, 65_535] {
                encoded.extend([
                    dark, bright, bright, bright, dark, bright, bright, bright, dark,
                ]);
            }
        }
        let mut src = vec![0.0f32; encoded.len()];
        to_working.apply_u16(&encoded, &mut src);
        let nudged: Vec<f32> = src.iter().map(|v| v * 1.000_001).collect();
        src.extend(nudged);
        let (mut a, mut b) = (vec![0.0f32; src.len()], vec![0.0f32; src.len()]);
        fast.apply(&src, &mut a);
        exact.apply(&src, &mut b);
        let worst = a
            .iter()
            .zip(&b)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(
            worst * 255.0 <= 0.01,
            "{}: {} of a step",
            profile.description(),
            worst * 255.0
        );
    }
}

/// Asked to stay closer to Little CMS than the probes find it, the fast
/// path refuses the screen as too far, saying how far it found it.
#[test]
fn fast_display_refuses_a_screen_its_probes_find_too_far() {
    let srgb = IccProfile::srgb();
    match FastDisplay::new_within(&srgb, Ch::Rgb, 0.001) {
        Err(Refusal::TooFar { steps }) => assert!(steps > 0.001 && steps < 0.5, "{steps}"),
        other => panic!("{other:?}"),
    }
    assert!(FastDisplay::new_within(&srgb, Ch::Rgb, 0.5).is_ok());
}

#[test]
fn fast_display_clamps_and_takes_nan_as_black() {
    let fast = FastDisplay::new(&IccProfile::srgb(), Ch::Rgb).unwrap();
    let src = [f32::NAN, -5.0, 9.0, f32::INFINITY, f32::NEG_INFINITY, 0.5];
    let mut out = [0.5f32; 6];
    fast.apply(&src, &mut out);
    for v in out {
        assert!((0.0..=1.0).contains(&v), "{out:?}");
    }
}

/// The fast path's numbers, bit for bit, on probes over every part of its
/// curves: the same on every system (the identity hashes of the display
/// tiles are shared by the Mac and Windows). Recorded on the Mac.
#[test]
fn fast_display_gives_the_same_bits_on_every_system() {
    let mut src: Vec<f32> = axis(4099);
    // Values near black, where the curves are steepest.
    src.extend((0..300).map(|i| 1e-9 * power(1.07, i)));
    src.truncate(src.len() / 3 * 3);
    let mut hasher = Fnv::default();
    for (_, profile) in matched() {
        for ch in [Ch::Rgb, Ch::Gray] {
            let fast = FastDisplay::new(&profile, ch).unwrap();
            let pixels = if ch == Ch::Gray {
                src.len()
            } else {
                src.len() / 3
            };
            let mut out = vec![0.0f32; pixels * 3];
            fast.apply(&src, &mut out);
            for v in out {
                hasher.add(v.to_bits());
            }
        }
    }
    assert_eq!(hasher.0, FAST_DISPLAY_BITS, "got {:#018x}", hasher.0);
}

const FAST_DISPLAY_BITS: u64 = 0x210a_8895_0939_0538;

/// `x` to the power `n`, by repeated squaring in plain `f32`
/// multiplication, so the same on every system. `f32::powi` is not: its
/// rounding is left to the system, and on Windows it gave 106 of the 300
/// values near black differently from the Mac (Windows seems to work it
/// out with the system's `powf`), so the test failed there while the fast
/// path itself gave the same bits. These are the Mac's `powi` values,
/// every one.
fn power(mut x: f32, mut n: u32) -> f32 {
    let mut r = 1.0f32;
    while n > 0 {
        if n & 1 == 1 {
            r *= x;
        }
        n >>= 1;
        x *= x;
    }
    r
}

/// FNV-1a over 32-bit words.
struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv {
    fn add(&mut self, word: u32) {
        for b in word.to_le_bytes() {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}
