//! Tests of the cross-channel tone maths.

use super::super::ROMM_Y;
use super::*;

type Matrix = [[f64; 3]; 3];

/// A profile's RGB-to-XYZ matrix, from its colorant tags (s15Fixed16):
/// column j is the XYZ of `rXYZ`, `gXYZ`, `bXYZ`.
fn colorants(icc: &[u8]) -> Matrix {
    let n = u32::from_be_bytes(icc[128..132].try_into().unwrap()) as usize;
    let mut m = [[f64::NAN; 3]; 3];
    for i in 0..n {
        let e = 132 + 12 * i;
        let off = u32::from_be_bytes(icc[e + 4..e + 8].try_into().unwrap()) as usize;
        let col = match &icc[e..e + 4] {
            b"rXYZ" => 0,
            b"gXYZ" => 1,
            b"bXYZ" => 2,
            _ => continue,
        };
        for (row, line) in m.iter_mut().enumerate() {
            let at = off + 8 + 4 * row;
            let v = i32::from_be_bytes(icc[at..at + 4].try_into().unwrap());
            line[col] = f64::from(v) / 65536.0;
        }
    }
    m
}

fn romm() -> Matrix {
    colorants(include_bytes!(
        "../../../../pe-color/profiles/linear_prophoto.icc"
    ))
}

fn srgb() -> Matrix {
    colorants(include_bytes!("../../../../pe-color/profiles/srgb.icc"))
}

fn product(a: &Matrix, b: &Matrix) -> Matrix {
    let mut p = [[0.0; 3]; 3];
    for (i, row) in p.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    p
}

/// The inverse by cofactors.
fn inverse(m: &Matrix) -> Matrix {
    let c = |i: usize, j: usize| {
        let (r0, r1) = ((i + 1) % 3, (i + 2) % 3);
        let (c0, c1) = ((j + 1) % 3, (j + 2) % 3);
        m[r0][c0] * m[r1][c1] - m[r0][c1] * m[r1][c0]
    };
    let det: f64 = (0..3).map(|j| m[0][j] * c(0, j)).sum();
    let mut inv = [[0.0; 3]; 3];
    for (i, row) in inv.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = c(j, i) / det;
        }
    }
    inv
}

fn close(a: &Matrix, b: &Matrix, tol: f64) -> bool {
    a.iter()
        .flatten()
        .zip(b.iter().flatten())
        .all(|(x, y)| (x - y).abs() <= tol)
}

/// Encoded (perceptual) f32 values of a linear working colour.
fn enc(lin: [f64; 3]) -> [f32; 3] {
    lin.map(|c| encode_f64(c) as f32)
}

/// `Y` of an encoded pixel, decoded exactly.
fn y_of(enc: [f32; 3]) -> f64 {
    luminance_f64(enc.map(|c| decode_f64(f64::from(c))))
}

fn y_out(px: [f32; 3]) -> f64 {
    luminance_f64(px.map(f64::from))
}

/// A linear working colour from 8-bit sRGB values.
fn from_srgb8(rgb: [u8; 3]) -> [f64; 3] {
    mul(&SRGB_TO_ROMM, rgb.map(|v| decode_f64(f64::from(v) / 255.0)))
}

fn sat(saturation: f32, vibrance: f32) -> Saturation {
    Saturation {
        on: true,
        saturation,
        vibrance,
    }
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f64 {
    (0..3)
        .map(|i| (f64::from(a[i]) - f64::from(b[i])).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// How far vibrance `v` moves a pixel, as a share of how far
/// saturation `v` would: the saturation that moves the pixel exactly as
/// far (found by bisection on the outputs), divided by `v`. It also
/// checks that this saturation gives the same pixel as the vibrance.
fn vibrance_share(px: [f32; 3], v: f32) -> f64 {
    let base = saturate(px, &sat(0.0, 0.0));
    let target = saturate(px, &sat(0.0, v));
    let want = distance(target, base);
    // Further from 0, further from the base pixel.
    let (mut near, mut far) = (0.0_f32, v);
    for _ in 0..60 {
        let mid = (near + far) / 2.0;
        if distance(saturate(px, &sat(mid, 0.0)), base) < want {
            near = mid;
        } else {
            far = mid;
        }
    }
    let same = distance(saturate(px, &sat(near, 0.0)), target);
    assert!(
        same < 1e-5,
        "{px:?} v {v}: saturation {near} is {same} away"
    );
    f64::from(near) / f64::from(v)
}

/// `px`'s perceptual channels moved about their mean so their spread
/// (largest minus smallest) is `spread`.
fn with_spread(px: [f32; 3], spread: f64) -> [f32; 3] {
    let e = px.map(f64::from);
    let mean = (e[0] + e[1] + e[2]) / 3.0;
    let now = e[0].max(e[1]).max(e[2]) - e[0].min(e[1]).min(e[2]);
    e.map(|c| (mean + (c - mean) * spread / now) as f32)
}

fn spread(px: [f32; 3]) -> f64 {
    let e = px.map(f64::from);
    e[0].max(e[1]).max(e[2]) - e[0].min(e[1]).min(e[2])
}

fn hue_of_enc(px: [f32; 3]) -> f32 {
    srgb_hue(px.map(|c| decode_f64(f64::from(c)) as f32)).unwrap()
}

// ---- The matrices

#[test]
fn the_matrices_are_pinned_to_the_shipped_profiles() {
    let (r, s) = (romm(), srgb());
    assert!(close(&ROMM_TO_SRGB, &product(&inverse(&s), &r), 1e-12));
    assert!(close(&SRGB_TO_ROMM, &product(&inverse(&r), &s), 1e-12));
    let identity = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    assert!(close(
        &product(&ROMM_TO_SRGB, &SRGB_TO_ROMM),
        &identity,
        1e-12
    ));
    // Working white is sRGB white, to the profiles' 1/65536 storage.
    for c in mul(&ROMM_TO_SRGB, [1.0; 3]) {
        assert!((c - 1.0).abs() < 1e-4, "{c}");
    }
    // sRGB's Y row through the matrix is the working space's Y row.
    let y_row = product(&s, &ROMM_TO_SRGB)[1];
    for i in 0..3 {
        assert!((y_row[i] - ROMM_Y[i]).abs() < 1e-12, "{y_row:?}");
    }
}

#[test]
fn srgb_hue_reads_srgb_primaries_and_neutrals() {
    let at = |rgb: [u8; 3]| srgb_hue(from_srgb8(rgb).map(|c| c as f32));
    let near = |h: Option<f32>, want: f32| (h.unwrap() - want).abs() < 0.05;
    assert!(near(at([255, 0, 0]), 0.0) || near(at([255, 0, 0]), 360.0));
    assert!(near(at([0, 255, 0]), 120.0));
    assert!(near(at([0, 0, 255]), 240.0));
    assert!(near(at([255, 128, 0]), 30.1));
    for g in [0.0, 1e-6, 0.18, 1.0, 7.5, -0.02] {
        assert_eq!(srgb_hue([g; 3]), None, "grey {g}");
    }
    assert_eq!(srgb_hue([f32::NAN, 0.0, 0.0]), None);
}

// ---- Saturation and vibrance

fn test_pixels() -> Vec<[f32; 3]> {
    let mut px = Vec::new();
    for r in [-0.1, 0.0, 0.03, 0.2, 0.5, 0.9, 1.0, 1.6] {
        for g in [-0.05, 0.0, 0.1, 0.4, 0.8, 1.0, 2.5] {
            for b in [-0.2, 0.0, 0.05, 0.3, 0.7, 1.0, 1.3] {
                px.push(enc([r, g, b]));
            }
        }
    }
    px
}

#[test]
fn zero_saturation_is_identity() {
    for px in test_pixels() {
        assert_eq!(
            saturate(px, &sat(0.0, 0.0)),
            px.map(super::super::encode::decode)
        );
    }
}

#[test]
fn minus_100_saturation_is_the_true_grey() {
    for px in test_pixels() {
        let y = y_of(px);
        for vibrance in [-100.0, 0.0, 60.0, 100.0] {
            let out = saturate(px, &sat(-100.0, vibrance));
            for c in out {
                assert!((f64::from(c) - y).abs() < 1e-5, "{px:?} → {out:?}, Y {y}");
            }
        }
    }
}

#[test]
fn saturation_keeps_luminance() {
    for px in test_pixels() {
        let y = y_of(px);
        for s in [-70.0, -20.0, 15.0, 50.0, 100.0] {
            for v in [-100.0, 0.0, 40.0, 100.0] {
                let out = saturate(px, &sat(s, v));
                assert!((y_out(out) - y).abs() < 1e-5, "{px:?} s {s} v {v}: {out:?}");
            }
        }
    }
}

/// A blue (sRGB hue near 225°) and a skin tone (sRGB hue 30°).
fn blue() -> [f32; 3] {
    enc(from_srgb8([90, 120, 200]))
}
fn skin() -> [f32; 3] {
    enc(from_srgb8([220, 170, 120]))
}

#[test]
fn vibrance_moves_muted_more_than_saturated() {
    for base in [blue(), skin(), enc(from_srgb8([60, 160, 70]))] {
        let muted = with_spread(base, 0.1);
        let vivid = with_spread(base, 0.6);
        for v in [-50.0, 10.0, 50.0] {
            let (m, s) = (vibrance_share(muted, v), vibrance_share(vivid, v));
            assert!(m > s + 0.2, "v {v}: muted {m}, saturated {s}");
        }
    }
}

#[test]
fn vibrance_spares_skin() {
    for spread_to in [0.05, 0.2, 0.4] {
        let skin = with_spread(skin(), spread_to);
        let blue = with_spread(blue(), spread_to);
        assert!((spread(skin) - spread(blue)).abs() < 1e-6);
        let (hs, hb) = (hue_of_enc(skin), hue_of_enc(blue));
        assert!((25.0..35.0).contains(&hs), "skin hue {hs}");
        assert!((200.0..260.0).contains(&hb), "blue hue {hb}");
        for v in [10.0, 40.0, -40.0] {
            let (s, b) = (vibrance_share(skin, v), vibrance_share(blue, v));
            assert!(
                (s - 0.5 * b).abs() < 1e-4,
                "spread {spread_to} v {v}: skin {s}, blue {b}"
            );
        }
    }
}

#[test]
fn vibrance_factor_never_negative() {
    let steps = [-1.0, -0.3, 0.0, 0.1, 0.25, 0.5, 0.75, 1.0, 1.4, 3.0];
    for r in steps {
        for g in steps {
            for b in steps {
                let e = [r, g, b];
                for v in [-250.0, -100.0, -60.0, -1.0, 0.0, 1.0, 100.0] {
                    let f = vibrance_factor(e, e.map(decode_f64), v);
                    assert!(f.is_finite() && f >= 0.0, "{e:?} v {v}: {f}");
                }
            }
        }
    }
}

#[test]
fn saturation_is_finite_and_continuous_everywhere() {
    let pixels = [
        [0.0, 0.0, 0.0],
        [0.68, -0.25, 0.58],
        [0.07119, -0.0288, 0.0],
        [ROMM_Y[1] * 0.1, -ROMM_Y[0] * 0.1, 0.0],
        [-0.05, -0.1, -0.02],
        [-0.2, 0.3, 0.1],
        [1.5, 2.0, 3.0],
        [4.0, 0.5, 1.2],
    ];
    for lin in pixels {
        let px = enc(lin);
        let y = y_of(px);
        for which in 0..2 {
            let mut last: Option<[f32; 3]> = None;
            for i in -10_000..=10_000 {
                let amount = i as f32 / 100.0;
                let s = if which == 0 {
                    sat(amount, 0.0)
                } else {
                    sat(0.0, amount)
                };
                let out = saturate(px, &s);
                assert!(out.iter().all(|c| c.is_finite()), "{lin:?} {s:?}: {out:?}");
                assert!(
                    (y_out(out) - y).abs() < 1e-5,
                    "{lin:?} {s:?}: {out:?}, Y {y}"
                );
                if let Some(prev) = last {
                    for c in 0..3 {
                        let jump = (out[c] - prev[c]).abs();
                        assert!(jump <= 1e-3, "{lin:?} {s:?}: jump {jump}");
                    }
                }
                last = Some(out);
            }
        }
    }
}

// ---- Black-and-white mix

fn mix(red: f32, green: f32, blue: f32) -> BwMix {
    BwMix {
        on: true,
        red,
        green,
        blue,
    }
}

/// Call C4: Neutral, then the Red, Orange, Yellow and Green filters.
fn c4_presets() -> [BwMix; 5] {
    [
        mix(21.0, 72.0, 7.0),
        mix(80.0, 30.0, -10.0),
        mix(60.0, 50.0, -10.0),
        mix(40.0, 70.0, -10.0),
        mix(10.0, 100.0, -10.0),
    ]
}

#[test]
fn neutral_mix_of_a_neutral_grey_keeps_it() {
    for m in c4_presets() {
        assert_eq!(m.red + m.green + m.blue, 100.0);
        for g in [0.001, 0.05, 0.18, 0.5, 1.0, 2.0] {
            let out = f64::from(bw_mix([g as f32; 3], &m));
            // Within the profiles' 1/65536 storage (see ROMM_TO_SRGB).
            assert!((out - g).abs() <= 1e-4 * g, "{m:?} grey {g}: {out}");
        }
    }
}

#[test]
fn red_filter_darkens_an_srgb_sky_by_at_least_a_stop() {
    let sky = from_srgb8([90, 140, 215]).map(|c| c as f32);
    let [neutral, red, ..] = c4_presets();
    let stops = (f64::from(bw_mix(sky, &neutral)) / f64::from(bw_mix(sky, &red))).log2();
    assert!(stops >= 1.0, "{stops} stops");
}

// ---- Toning

fn toning(hue: f32, strength: f32) -> Toning {
    Toning {
        on: true,
        highlights: Tint { hue, strength },
        shadows: Tint::default(),
        split: false,
        balance: 0.0,
    }
}

fn split(shadows: Tint, highlights: Tint, balance: f32) -> Toning {
    Toning {
        on: true,
        highlights,
        shadows,
        split: true,
        balance,
    }
}

fn greys() -> impl Iterator<Item = f32> {
    (0..=300).map(|i| -0.05 + i as f32 * 0.01)
}

#[test]
fn toning_keeps_linear_luminance() {
    let mut settings = Vec::new();
    for h in (0..24).map(|i| i as f32 * 15.0) {
        settings.push(toning(h, 100.0));
        settings.push(toning(h, 37.0));
        for balance in [-100.0, -30.0, 0.0, 70.0] {
            let shadows = Tint {
                hue: (h + 150.0) % 360.0,
                strength: 80.0,
            };
            settings.push(split(
                shadows,
                Tint {
                    hue: h,
                    strength: 100.0,
                },
                balance,
            ));
        }
    }
    for t in &settings {
        for y in greys() {
            let out = tone_grey(y, t);
            let diff = (y_out(out) - f64::from(y)).abs();
            assert!(diff < 1e-5, "{t:?} Y {y}: {out:?}");
        }
    }
}

#[test]
fn toning_at_black_below_black_and_above_white_is_untinted() {
    let t = split(
        Tint {
            hue: 210.0,
            strength: 100.0,
        },
        Tint {
            hue: 35.0,
            strength: 100.0,
        },
        0.0,
    );
    for y in [0.0, -0.01, -1.0, 1.0, 1.2, 40.0] {
        for t in [&t, &toning(320.0, 100.0)] {
            let out = tone_grey(y, t);
            assert!(out.iter().all(|c| c.is_finite()), "{y}: {out:?}");
            assert_eq!(out, [y; 3], "Y {y}");
        }
    }
    // Just inside the range, there is a tint.
    let out = tone_grey(0.18, &t);
    assert!(out[0] != out[2], "{out:?}");
}

#[test]
fn toning_strength_zero_is_grey() {
    let t = split(
        Tint {
            hue: 120.0,
            strength: 0.0,
        },
        Tint {
            hue: 35.0,
            strength: 0.0,
        },
        20.0,
    );
    for y in greys() {
        assert_eq!(tone_grey(y, &t), [y; 3]);
        assert_eq!(tone_grey(y, &toning(35.0, 0.0)), [y; 3]);
    }
}

#[test]
fn split_toning_crosses_smoothly() {
    let shadows = Tint {
        hue: 210.0,
        strength: 100.0,
    };
    let highlights = Tint {
        hue: 35.0,
        strength: 100.0,
    };
    for balance in [-60.0, 0.0, 60.0] {
        let t = split(shadows.clone(), highlights.clone(), balance);
        let mut last: Option<[f32; 3]> = None;
        for i in 0..=2000 {
            let l = f64::from(i) / 2000.0;
            let y = decode_f64(l) as f32;
            // The tint alone: the toned pixel minus its grey.
            let tinted = tone_grey(y, &t).map(|c| c - y);
            if let Some(prev) = last {
                for c in 0..3 {
                    let jump = (tinted[c] - prev[c]).abs();
                    assert!(jump < 2e-3, "balance {balance} L {l}: jump {jump}");
                }
            }
            last = Some(tinted);
        }
        // The two tints both show: shadows blue, highlights warm.
        let low = tone_grey(decode_f64(0.25) as f32, &t);
        let high = tone_grey(decode_f64(0.75) as f32, &t);
        if balance == 0.0 {
            assert!(low[2] > low[0] && high[0] > high[2], "{low:?} {high:?}");
        }
    }
}

#[test]
fn preset_hues_read_as_srgb() {
    // Call C8: Sepia, Selenium, Cyanotype blue.
    for (hue, strength) in [(35.0, 30.0), (320.0, 15.0), (210.0, 60.0)] {
        for y in [0.02, 0.05, 0.18, 0.4, 0.7] {
            let read = srgb_hue(tone_grey(y, &toning(hue, strength))).unwrap();
            let off = (read - hue + 540.0).rem_euclid(360.0) - 180.0;
            assert!(off.abs() <= 2.0, "hue {hue} at Y {y} reads {read}");
        }
    }
}

// ---- Review round: hue, luminance, skin, non-finite values

#[test]
fn srgb_hue_reads_secondaries_and_wraps() {
    let at = |rgb: [u8; 3]| srgb_hue(from_srgb8(rgb).map(|c| c as f32)).unwrap();
    for (rgb, want) in [
        ([255, 255, 0], 60.0),
        ([0, 255, 255], 180.0),
        ([255, 0, 255], 300.0),
        // Red largest and green below blue: the wrap below 360.
        ([255, 0, 128], 329.9),
    ] {
        let h = at(rgb);
        assert!((h - want).abs() < 0.05, "{rgb:?}: {h}");
    }
}

#[test]
fn luminance_f32_is_the_working_y_row() {
    for (i, unit) in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
        .into_iter()
        .enumerate()
    {
        assert_eq!(luminance_f32(unit), ROMM_Y[i] as f32);
    }
    assert_eq!(luminance_f32([0.5; 3]), 0.5);
    assert_eq!(luminance_f32([1.0; 3]), 1.0);
    let y = luminance_f32([0.2, -0.4, 3.0]);
    let want = 0.2 * ROMM_Y[0] - 0.4 * ROMM_Y[1] + 3.0 * ROMM_Y[2];
    assert!((f64::from(y) - want).abs() < 1e-7, "{y}");
}

#[test]
fn skin_factor_ramp() {
    let f = |h: f64| skin_factor(Some(h));
    assert_eq!(skin_factor(None), 1.0);
    for h in [0.0, 10.0, 50.0, 180.0, 350.0, 359.9] {
        assert_eq!(f(h), 1.0, "{h}");
    }
    for h in [20.0, 30.0, 40.0] {
        assert_eq!(f(h), 0.5, "{h}");
    }
    assert!((f(15.0) - 0.75).abs() < 1e-12);
    assert!((f(45.0) - 0.75).abs() < 1e-12);
    for i in 0..1000 {
        let a = 10.0 + f64::from(i) * 0.01;
        assert!(f(a + 0.01) <= f(a), "falling at {a}");
        let b = 40.0 + f64::from(i) * 0.01;
        assert!(f(b + 0.01) >= f(b), "rising at {b}");
    }
}

#[test]
fn nan_vibrance_does_not_give_grey() {
    let out = saturate(skin(), &sat(0.0, f32::NAN));
    assert!(out.iter().any(|c| !c.is_finite()), "{out:?}");
}

/// Values that aren't finite, and huge ones.
const ODD: [f32; 7] = [
    f32::NAN,
    f32::INFINITY,
    f32::NEG_INFINITY,
    f32::MAX,
    -f32::MAX,
    1e30,
    f32::MIN_POSITIVE,
];

#[test]
fn values_that_are_not_finite_do_not_panic() {
    let mut pixels = Vec::new();
    for r in ODD {
        for g in ODD {
            for b in [ODD[0], ODD[1], 0.5, ODD[4]] {
                pixels.push([r, g, b]);
            }
        }
    }
    let sliders = [f32::NAN, f32::INFINITY, -1e9, 0.0, 50.0];
    for a in sliders {
        for b in sliders {
            let s = sat(a, b);
            let plan = SaturationPlan::new(&s);
            let m = mix(a, b, 7.0);
            let w = bw_weights(&m);
            let tint = Tint {
                hue: a,
                strength: b,
            };
            let t = split(tint.clone(), tint.clone(), a);
            let one = toning(a, b);
            for px in &pixels {
                let _ = saturate(*px, &s);
                if let Some(p) = &plan {
                    let _ = p.apply(*px);
                }
                let _ = bw_mix(*px, &m);
                let _ = srgb_hue(*px);
                let _ = luminance_f32(*px);
                let _ = w;
            }
            for y in ODD {
                let _ = tone_grey(y, &t);
                let _ = tone_grey(y, &one);
                for t in [&t, &one] {
                    if let Some(p) = ToningPlan::new(t) {
                        let _ = p.apply(y);
                    }
                }
            }
        }
    }
}

/// The largest change of any channel between neighbouring outputs.
fn largest_jump(outputs: impl Iterator<Item = [f32; 3]>) -> f32 {
    let mut last: Option<[f32; 3]> = None;
    let mut worst = 0.0_f32;
    for out in outputs {
        assert!(out.iter().all(|c| c.is_finite()), "{out:?}");
        if let Some(prev) = last {
            for c in 0..3 {
                worst = worst.max((out[c] - prev[c]).abs());
            }
        }
        last = Some(out);
    }
    worst
}

#[test]
fn saturation_is_continuous_round_the_hue_circle_and_through_grey() {
    // A ring of perceptual pixels round a grey, every 0.01° of angle.
    let u = [1.0 / 2f64.sqrt(), -1.0 / 2f64.sqrt(), 0.0];
    let v = [1.0 / 6f64.sqrt(), 1.0 / 6f64.sqrt(), -2.0 / 6f64.sqrt()];
    let ring = |deg: f64| {
        let (sn, cs) = deg.to_radians().sin_cos();
        [0, 1, 2].map(|i| (0.5 + 0.15 * (cs * u[i] + sn * v[i])) as f32)
    };
    for s in [
        sat(0.0, -100.0),
        sat(0.0, 50.0),
        sat(0.0, 100.0),
        sat(30.0, 100.0),
    ] {
        let jump = largest_jump((0..=36_000).map(|i| saturate(ring(f64::from(i) / 100.0), &s)));
        assert!(jump <= 1e-3, "{s:?}: jump {jump}");
    }
    // Through grey along a skin-coloured line: the hue turns round and
    // passes through "no hue" at the middle.
    let sk = skin().map(f64::from);
    let mean = (sk[0] + sk[1] + sk[2]) / 3.0;
    let line = |t: f64| [0, 1, 2].map(|i| (0.5 + t * (sk[i] - mean)) as f32);
    assert_eq!(hue_of_enc_opt(line(0.0)), None);
    assert!(hue_of_enc_opt(line(0.01)).is_some() && hue_of_enc_opt(line(-0.01)).is_some());
    for s in [sat(0.0, 100.0), sat(0.0, -100.0), sat(-40.0, 100.0)] {
        let jump =
            largest_jump((-20_000..=20_000).map(|i| saturate(line(f64::from(i) * 1e-6), &s)));
        assert!(jump <= 1e-3, "{s:?}: jump {jump}");
    }
}

fn hue_of_enc_opt(px: [f32; 3]) -> Option<f32> {
    srgb_hue(px.map(|c| decode_f64(f64::from(c)) as f32))
}

#[test]
fn tint_hues_go_round_the_circle() {
    for y in [0.02, 0.18, 0.7] {
        let at = |hue: f32| tone_grey(y, &toning(hue, 60.0));
        assert_eq!(at(0.0), at(360.0));
        for same in [395.0, -325.0, 755.0] {
            assert_eq!(at(same), at(35.0), "{same}");
        }
    }
}

#[test]
fn split_preset_hues_read_as_srgb() {
    // Call C8 presets as the shadows tint and as the highlights tint.
    let presets = [(35.0, 30.0), (320.0, 15.0), (210.0, 60.0)];
    for (sh, ss) in presets {
        for (hh, hs) in presets {
            let t = split(
                Tint {
                    hue: sh,
                    strength: ss,
                },
                Tint {
                    hue: hh,
                    strength: hs,
                },
                0.0,
            );
            // Below L 0.4 only the shadows tint shows; above 0.6 only the
            // highlights tint.
            for (y, want) in [(0.02, sh), (0.05, sh), (0.4, hh), (0.7, hh)] {
                let read = srgb_hue(tone_grey(y, &t)).unwrap();
                let off = (read - want + 540.0).rem_euclid(360.0) - 180.0;
                assert!(off.abs() <= 2.0, "{sh}/{hh} at Y {y} reads {read}");
            }
        }
    }
}

// ---- The plans

fn slider_steps() -> impl Iterator<Item = f32> {
    (-8..=8).map(|i| i as f32 * 12.5)
}

#[test]
fn saturation_plan_is_none_only_when_both_are_zero() {
    assert_eq!(SaturationPlan::new(&sat(0.0, 0.0)), None);
    assert_eq!(SaturationPlan::new(&sat(-0.0, 0.0)), None);
    for s in [
        sat(0.0, 5.0),
        sat(5.0, 0.0),
        sat(-100.0, 0.0),
        sat(0.0, -100.0),
    ] {
        assert!(SaturationPlan::new(&s).is_some(), "{s:?}");
    }
}

#[test]
fn saturation_plan_matches_saturate_exactly() {
    let mut pixels = test_pixels();
    pixels.extend([
        skin(),
        blue(),
        enc([0.68, -0.25, 0.58]),
        enc([4.0, 0.5, 1.2]),
    ]);
    for a in slider_steps() {
        for b in slider_steps() {
            let s = sat(a, b);
            for px in &pixels {
                let want = saturate(*px, &s);
                let got = match SaturationPlan::new(&s) {
                    Some(plan) => plan.apply(*px),
                    None => px.map(super::super::encode::decode),
                };
                assert_eq!(
                    got.map(f32::to_bits),
                    want.map(f32::to_bits),
                    "{s:?} {px:?}"
                );
            }
        }
    }
}

/// The tone stage's saturation with the `Encoding` tables keeps to the
/// stage's end-to-end allowance (half a 16-bit step plus 1e-6, in linear
/// light) against the exact plan: over Task 6's pixels, skin, blue, values
/// below 0 and above 1, and a 17³ grid of perceptual values over 0..=1, at
/// every slider step of both sliders.
#[test]
fn saturation_plan_with_tables_is_within_half_a_16_bit_step() {
    let allowance = 0.5 / 65_535.0 + 1e-6;
    let tables = Encoding::get();
    let mut pixels = test_pixels();
    pixels.extend([
        skin(),
        blue(),
        enc([0.68, -0.25, 0.58]),
        enc([4.0, 0.5, 1.2]),
    ]);
    let at = |i: u32| i as f32 / 16.0;
    for r in 0..=16 {
        for g in 0..=16 {
            for b in 0..=16 {
                pixels.push([at(r), at(g), at(b)]);
            }
        }
    }
    let mut worst = (0.0_f64, [0.0_f32; 3], sat(0.0, 0.0));
    for a in slider_steps() {
        for b in slider_steps() {
            let s = sat(a, b);
            let Some(plan) = SaturationPlan::new(&s) else {
                continue;
            };
            for px in &pixels {
                let want = plan.apply(*px);
                let got = plan.apply_with_tables(tables, *px);
                for c in 0..3 {
                    let err = (f64::from(got[c]) - f64::from(want[c])).abs();
                    assert!(
                        err <= allowance,
                        "{s:?} {px:?} channel {c}: {got:?} against {want:?}"
                    );
                    if err > worst.0 {
                        worst = (err, *px, s.clone());
                    }
                }
            }
        }
    }
    eprintln!(
        "tables against exact: worst {:e} at {:?} {:?}",
        worst.0, worst.1, worst.2
    );
}

fn toning_settings() -> Vec<Toning> {
    let mut all = Vec::new();
    for h in (0..24).map(|i| i as f32 * 15.0) {
        for strength in [0.0, 37.0, 100.0] {
            all.push(toning(h, strength));
            for balance in [-100.0, -30.0, 0.0, 70.0] {
                let shadows = Tint {
                    hue: (h + 150.0) % 360.0,
                    strength: 100.0 - strength,
                };
                all.push(split(shadows, Tint { hue: h, strength }, balance));
            }
        }
    }
    all
}

#[test]
fn toning_plan_is_none_when_nothing_tints() {
    assert_eq!(ToningPlan::new(&toning(35.0, 0.0)), None);
    let zero = Tint {
        hue: 210.0,
        strength: 0.0,
    };
    assert_eq!(
        ToningPlan::new(&split(zero.clone(), zero.clone(), 0.0)),
        None
    );
    // Without split the shadows tint is not used.
    let mut t = toning(35.0, 0.0);
    t.shadows.strength = 80.0;
    assert_eq!(ToningPlan::new(&t), None);
    assert!(ToningPlan::new(&toning(35.0, 1.0)).is_some());
    let one = Tint {
        hue: 210.0,
        strength: 1.0,
    };
    assert!(ToningPlan::new(&split(one, zero, 0.0)).is_some());
}

#[test]
fn toning_plan_matches_tone_grey_exactly() {
    for t in toning_settings() {
        let plan = ToningPlan::new(&t);
        for y in greys() {
            let want = tone_grey(y, &t);
            let got = match &plan {
                Some(p) => p.apply(y),
                None => [y; 3],
            };
            assert_eq!(got.map(f32::to_bits), want.map(f32::to_bits), "{t:?} Y {y}");
        }
    }
}

#[test]
fn bw_weights_match_bw_mix() {
    let mut mixes = c4_presets().to_vec();
    mixes.extend([
        mix(300.0, -200.0, 0.0),
        mix(-200.0, 300.0, 300.0),
        mix(0.0, 0.0, 0.0),
    ]);
    for m in &mixes {
        let w = bw_weights(m);
        for px in test_pixels() {
            let lin = px.map(super::super::encode::decode);
            let got = w[0] * lin[0] + w[1] * lin[1] + w[2] * lin[2];
            let want = bw_mix(lin, m);
            // f32 weights and an f32 sum: a few f32 steps of the terms' size.
            let size: f32 = (0..3).map(|i| (w[i] * lin[i]).abs()).sum::<f32>().max(1.0);
            assert!(
                (got - want).abs() <= 4.0 * f32::EPSILON * size,
                "{m:?} {lin:?}: {got} against {want}"
            );
        }
    }
}

#[test]
fn hue_colour_is_the_full_colour_of_the_hue() {
    assert_eq!(hue_colour(0.0), [1.0, 0.0, 0.0]);
    assert_eq!(hue_colour(120.0), [0.0, 1.0, 0.0]);
    assert_eq!(hue_colour(240.0), [0.0, 0.0, 1.0]);
    assert_eq!(hue_colour(60.0), [1.0, 1.0, 0.0]);
    // The circle closes.
    assert_eq!(hue_colour(360.0), hue_colour(0.0));
}
