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
    src.extend((0..300).map(|i| 1e-9 * 1.07f32.powi(i)));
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

const FAST_DISPLAY_BITS: u64 = 0xed3f_fc84_9372_8775;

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
