//! The negative conversion's maths (stage 3, Task 4): the f64 reference, the
//! tables built from it, and the one rounding at the end. The reference is
//! checked by hand-worked values (worked outside the code, in python), the
//! tables against the reference bit for bit, and the plan against the f64
//! chain bit for bit.

#![allow(clippy::unwrap_used)]

use pe_color::{Ch, IccProfile, ToWorking};
use pe_engine::{
    BASE_MIN, Conversion, ConversionPlan, Curve, LevelsChannel, Resizer, Tone, ToneStage, V_FLOOR,
    reference_channel,
};
use std::mem::size_of;

/// A small deterministic generator (no `rand` in the workspace).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// The value the cache holds for step `k`.
fn grid(k: usize) -> f32 {
    k as f32 / 65535.0
}

/// A conversion with the same settings in every channel.
#[allow(clippy::too_many_arguments)]
fn conv_all(
    base: f32,
    shadows: f32,
    shadow_balance: f32,
    highlights: f32,
    highlight_balance: f32,
    contrast: f32,
    exposure: f32,
) -> Conversion {
    Conversion {
        base: [base; 3],
        shadows: [shadows; 3],
        shadow_balance: [shadow_balance; 3],
        highlights: [highlights; 3],
        highlight_balance: [highlight_balance; 3],
        contrast,
        exposure,
        ..Conversion::default()
    }
}

/// 40 valid conversions: every field at its ends and middle, per channel,
/// grey and colour alike (a grey plan reads channel 0), with the base at
/// `BASE_MIN` in several.
fn forty() -> Vec<Conversion> {
    let mut all = vec![
        Conversion::default(),
        conv_all(BASE_MIN, 0.0, -100.0, 6.0, 100.0, 100.0, 3.0),
        conv_all(BASE_MIN, 4.0, 100.0, 6.0, -100.0, -100.0, -3.0),
        conv_all(1.0, 0.0, 0.0, 0.05, 0.0, 0.0, 0.0),
    ];
    let mut rng = Lcg(0x5eed);
    let bases = [BASE_MIN, 0.0123, 0.5, 1.0];
    let shadows = [0.0_f32, 1.0, 4.0];
    let highlights = [0.3_f32, 2.0, 6.0];
    let bal = [-100.0_f32, 0.0, 100.0];
    let exposure = [-3.0_f32, 0.0, 3.0];
    let contrast = [-100.0_f32, 0.0, 100.0];
    while all.len() < 40 {
        let mut c = Conversion::default();
        for ch in 0..3 {
            c.base[ch] = bases[rng.below(4) as usize];
            c.shadows[ch] = shadows[rng.below(3) as usize];
            c.highlights[ch] = highlights[rng.below(3) as usize];
            c.shadow_balance[ch] = bal[rng.below(3) as usize];
            c.highlight_balance[ch] = bal[rng.below(3) as usize];
        }
        c.exposure = exposure[rng.below(3) as usize];
        c.contrast = contrast[rng.below(3) as usize];
        c.make_valid();
        all.push(c);
    }
    for c in &mut all {
        c.make_valid();
        assert_eq!(c.validate(), Ok(()));
    }
    all
}

// ---------------------------------------------------------------------------
// The formula by hand. Each case's working was done in python3 with `math`
// (inputs rounded to f32 first, as the program holds them), not with the Rust
// code. Constants: RANGE 2, HEADROOM 1, U_MIN -2, U_MAX 6, V_FLOOR 0.5/65535.
//   d  = log10(base) - log10(max(v, V_FLOOR))
//   lo = shadows + shadow_balance/100 x 0.2     hi = likewise for white
//   t  = (d - lo)/(hi - lo)    k = 2^(contrast/50)
//   u  = clamp(0.5 + (t - 0.5) k, -2, 6)
//   P  = (10^(2(u-1)) - 0.01)/0.99  (u <= 1)    1 + (1 - exp(-S(u-1)))  (u > 1)
//   S  = 2 ln10 / 0.99 = 4.65210...             L = P x 2^exposure
// ---------------------------------------------------------------------------

struct Hand {
    name: &'static str,
    conv: Conversion,
    c: usize,
    v: f32,
    d: f64,
    t: f64,
    u: f64,
    l: f64,
}

#[allow(clippy::vec_init_then_push)]
fn hand_cases() -> Vec<Hand> {
    let mut cases = Vec::new();
    // A, the middle (colour, green). base 0.5, black 0.2, white 1.8, no
    // contrast or exposure, v = 0.05: d = 0.99999999353, lo = 0.2 (f32:
    // 0.20000000298), hi = 1.79999995, t = 0.50000000993, k = 1,
    // u = 0.50000000993, P = L = 0.09090909552596321.
    cases.push(Hand {
        name: "A middle",
        conv: conv_all(0.5, 0.2, 0.0, 1.8, 0.0, 0.0, 0.0),
        c: 1,
        v: 0.05,
        d: 0.999999993528508,
        t: 0.5000000099251565,
        u: 0.5000000099251565,
        l: 0.09090909552596321,
    });
    // B, in the toe (u < 0). Same settings, exposure -3, v = 0.4:
    // d = 0.0969100065, t = -0.06443124982, u = t, P = -0.0025933897,
    // L = P / 8 = -0.00032417371253314027.
    cases.push(Hand {
        name: "B toe",
        conv: conv_all(0.5, 0.2, 0.0, 1.8, 0.0, 0.0, -3.0),
        c: 0,
        v: 0.4,
        d: 0.0969100065365644,
        t: -0.06443124981750584,
        u: -0.06443124981750581,
        l: -0.00032417371253314027,
    });
    // C, in the shoulder (u > 1). Same settings, exposure +3, v = 0.003:
    // d = 2.22184874584, t = 1.2636555043, u = t, P = 1 + (1 - exp(-S x
    // 0.2636555043)) = 1.70666585606, L = P x 8 = 13.653326848479441.
    cases.push(Hand {
        name: "C shoulder",
        conv: conv_all(0.5, 0.2, 0.0, 1.8, 0.0, 0.0, 3.0),
        c: 2,
        v: 0.003,
        d: 2.2218487458413194,
        t: 1.26365550430179,
        u: 1.26365550430179,
        l: 13.653326848479441,
    });
    // D, clamped at U_MIN. Same, contrast +100 (k = 4), exposure 0, v = 0.7
    // (brighter than the base): d = -0.14612802828, t = -0.21633002639,
    // raw u = 0.5 + (t - 0.5) x 4 = -2.36532010556 -> clamped to -2,
    // P(-2) = (1e-6 - 0.01)/0.99 = -0.0101 = L. Unclamped, P(raw u) would be
    // -0.010100822288466593: 8e-7 away, so the clamp is what this checks
    // (see `the_toe_clamp_is_u_min`).
    cases.push(Hand {
        name: "D clamp at U_MIN",
        conv: conv_all(0.5, 0.2, 0.0, 1.8, 0.0, 100.0, 0.0),
        c: 0,
        v: 0.7,
        d: -0.14612802828224702,
        t: -0.2163300263891328,
        u: -2.0,
        l: -0.010100000000000001,
    });
    // E, clamped at U_MAX, and the floor: v = 0 is read as V_FLOOR =
    // 7.6295e-6, d = 4.81647330376525, t = 2.8852959, u = 0.5 + 2.385 x 4 =
    // 10.04 -> 6, P(6) = 1 + (1 - exp(-4.652 x 5)) = 1.9999999999207518 = L.
    cases.push(Hand {
        name: "E clamp at U_MAX",
        conv: conv_all(0.5, 0.2, 0.0, 1.8, 0.0, 100.0, 0.0),
        c: 1,
        v: 0.0,
        d: 4.81647330376525,
        t: 2.885295904353437,
        u: 6.0,
        l: 1.9999999999207518,
    });
    // F, balances, contrast -100 (k = 0.25), exposure -3 (colour, blue).
    // base 0.25, black 0.3 + 50/100 x 0.2 = 0.4, white 2 - 25/100 x 0.2 =
    // 1.95, v = 0.01: d = 1.39794001838, t = 0.64383226715,
    // u = 0.5 + 0.14383 x 0.25 = 0.53595806679, P = 0.10910027540,
    // L = P / 8 = 0.013637534424694947.
    cases.push(Hand {
        name: "F balances",
        conv: conv_all(0.25, 0.3, 50.0, 2.0, -25.0, -100.0, -3.0),
        c: 2,
        v: 0.01,
        d: 1.3979400183792756,
        t: 0.6438322671499268,
        u: 0.5359580667874817,
        l: 0.013637534424694947,
    });
    // G, grey, contrast +100. base 0.4, black 0.1, white 1.5, v = 0.05:
    // d = 0.90308998699, t = 0.57363570454, u = 0.5 + 0.0736 x 4 =
    // 0.79454281816, P = L = 0.38204738478460204.
    cases.push(Hand {
        name: "G grey",
        conv: conv_all(0.4, 0.1, 0.0, 1.5, 0.0, 100.0, 0.0),
        c: 0,
        v: 0.05,
        d: 0.9030899869919436,
        t: 0.5736357045404367,
        u: 0.7945428181617467,
        l: 0.38204738478460204,
    });
    // H, contrast +50 (k = 2), exposure +3, balances: base 0.4, black
    // 0.1 - 50/100 x 0.2 = 0 (f32 0.1 - 0.1), white 1.5 + 0.2 = 1.7,
    // v = 0.01: d = 1.60206000751, t = 0.94238823806, u = 0.5 + 0.4424 x 2 =
    // 1.38477647612, P = 1.83301641313, L = P x 8 = 14.664131305042302.
    cases.push(Hand {
        name: "H contrast and exposure",
        conv: conv_all(0.4, 0.1, -50.0, 1.5, 100.0, 50.0, 3.0),
        c: 1,
        v: 0.01,
        d: 1.6020600075066924,
        t: 0.9423882380577392,
        u: 1.3847764761154784,
        l: 14.664131305042302,
    });
    cases
}

#[test]
fn the_formula_by_hand() {
    for case in hand_cases() {
        let got = reference_channel(&case.conv, case.c, f64::from(case.v));
        assert!(
            (got - case.l).abs() < 1e-12,
            "{}: got {got}, expected {}",
            case.name,
            case.l
        );
        // The plan's trace of a single value shows the working too.
        let plan = ConversionPlan::new(&case.conv, 1).unwrap();
        // A grey plan reads channel 0: the same settings in every channel
        // here, so it checks the same numbers whichever channel was meant.
        let tr = plan.trace(&[case.v]);
        assert!((tr.density[0] - case.d).abs() < 1e-12, "{}: d", case.name);
        assert!((tr.t[0] - case.t).abs() < 1e-12, "{}: t", case.name);
        assert!((tr.u[0] - case.u).abs() < 1e-12, "{}: u", case.name);
        assert!((tr.l[0] - case.l).abs() < 1e-12, "{}: L", case.name);
        assert_eq!(
            tr.out[0], tr.l[0] as f32,
            "{}: grey has no matrix",
            case.name
        );
    }
}

#[test]
fn the_toe_clamp_is_u_min() {
    assert_eq!(pe_engine::U_MIN, -2.0);
    assert_eq!(pe_engine::U_MAX, 6.0);
    let conv = conv_all(0.5, 0.2, 0.0, 1.8, 0.0, 100.0, 0.0);
    let got = reference_channel(&conv, 0, f64::from(0.7_f32));
    // P at the raw u of -2.3653 (worked in python): what an unclamped, or
    // U_MIN = -3, conversion would give. The clamped value is 8e-7 from it.
    let unclamped = -0.010100822288466593;
    assert!((got - -0.0101).abs() < 1e-12);
    assert!((got - unclamped).abs() > 5e-7);
}

/// Three channels with different settings, worked in python3 as the cases
/// above are: contrast -60 (k = 0.43527528164806206), exposure +1.5.
///   red   base 0.5,  black 0.2,  white 1.8,           v = 0.05
///         d 0.999999993528508  lo 0.20000000298023224  hi 1.7999999523162842
///         t 0.5000000099251565  u 0.5000000043201753   L 0.2571297442973266
///   green base 0.25, black 0.3 + 50 balance, white 2 - 25 balance, v = 0.01
///         d 1.3979400183792756  lo 0.4000000134110451  hi 1.949999999254942
///         t 0.6438322671499268  u 0.5626066305937637   L 0.3526038451454113
///   blue  base 0.8,  black 0.1 - 20 balance, white 1.2 + 40 balance, v = 0.2
///         d 0.6020599913279624  lo 0.06000000089406967 hi 1.2800000488758088
///         t 0.4443114500943088  u 0.4757601507552281   L 0.2269530894652029
#[test]
fn each_channel_uses_its_own_settings() {
    let conv = Conversion {
        base: [0.5, 0.25, 0.8],
        shadows: [0.2, 0.3, 0.1],
        shadow_balance: [0.0, 50.0, -20.0],
        highlights: [1.8, 2.0, 1.2],
        highlight_balance: [0.0, -25.0, 40.0],
        contrast: -60.0,
        exposure: 1.5,
        ..Conversion::default()
    };
    assert_eq!(conv.validate(), Ok(()));
    let v = [0.05_f32, 0.01, 0.2];
    let d = [0.999999993528508, 1.3979400183792756, 0.6020599913279624];
    let t = [0.5000000099251565, 0.6438322671499268, 0.4443114500943088];
    let u = [0.5000000043201753, 0.5626066305937637, 0.4757601507552281];
    let l = [0.2571297442973266, 0.3526038451454113, 0.2269530894652029];
    let plan = ConversionPlan::new(&conv, 3).unwrap();
    let tr = plan.trace(&v);
    for c in 0..3 {
        let r = reference_channel(&conv, c, f64::from(v[c]));
        assert!((r - l[c]).abs() < 1e-12, "channel {c}: reference {r}");
        assert!((tr.density[c] - d[c]).abs() < 1e-12, "channel {c}: d");
        assert!((tr.t[c] - t[c]).abs() < 1e-12, "channel {c}: t");
        assert!((tr.u[c] - u[c]).abs() < 1e-12, "channel {c}: u");
        assert!((tr.l[c] - l[c]).abs() < 1e-12, "channel {c}: L");
    }
}

#[test]
fn the_table_indexes_the_reference() {
    for (n, conv) in forty().iter().enumerate() {
        let plan = ConversionPlan::new(conv, 3).unwrap();
        for c in 0..3 {
            let table = plan.table(c);
            for (k, &entry) in table.iter().enumerate() {
                let want = reference_channel(conv, c, f64::from(grid(k)));
                assert_eq!(
                    entry.to_bits(),
                    want.to_bits(),
                    "conversion {n}, channel {c}, step {k}"
                );
            }
        }
        // A grey plan is channel 0's table.
        let grey = ConversionPlan::new(conv, 1).unwrap();
        assert_eq!(grey.table(0)[..], plan.table(0)[..]);
    }
}

fn adobe_matrix() -> [[f64; 3]; 3] {
    ToWorking::matrix_of(&IccProfile::linear_adobe_rgb()).unwrap()
}

/// The f64 chain for one pixel: the references, the matrix summed left to
/// right, rounded once.
fn chain(conv: &Conversion, codes: [u16; 3], m: &[[f64; 3]; 3]) -> [f32; 3] {
    let l: Vec<f64> = (0..3)
        .map(|c| reference_channel(conv, c, f64::from(grid(usize::from(codes[c])))))
        .collect();
    let mut out = [0.0_f32; 3];
    for r in 0..3 {
        out[r] = (m[r][0] * l[0] + m[r][1] * l[1] + m[r][2] * l[2]) as f32;
    }
    out
}

#[test]
fn conversion_matches_the_f64_chain() {
    let m = adobe_matrix();
    // The reviewer's codes, with the default conversion.
    let conv = Conversion::default();
    let plan = ConversionPlan::new(&conv, 3).unwrap();
    let codes = [25164_u16, 24815, 57679];
    let scanner: Vec<f32> = codes.iter().map(|&k| grid(usize::from(k))).collect();
    let mut got = [0.0_f32; 3];
    plan.apply(&scanner, &mut got);
    assert_eq!(
        got.map(f32::to_bits),
        chain(&conv, codes, &m).map(f32::to_bits)
    );

    // 10,000 triples, a base off 1 and settings that are not neutral.
    let mut conv = conv_all(0.6, 0.1, 0.0, 2.0, 0.0, 0.0, 0.0);
    conv.base = [0.6, 0.55, 0.4];
    conv.contrast = 30.0;
    conv.exposure = 0.5;
    conv.make_valid();
    let plan = ConversionPlan::new(&conv, 3).unwrap();
    let base_codes: Vec<u16> = conv
        .base
        .iter()
        .map(|b| (b * 65535.0).round() as u16)
        .collect();
    let mut rng = Lcg(42);
    let mut pixels = Vec::new();
    let mut want = Vec::new();
    for _ in 0..10_000 {
        let mut codes = [0_u16; 3];
        let mode = rng.below(4);
        for (c, code) in codes.iter_mut().enumerate() {
            *code = match (mode, rng.below(4)) {
                (0, _) => rng.below(65536) as u16,
                // Near the base, where the three come out nearly equal and
                // the matrix sums nearly cancel.
                (1, _) => (u32::from(base_codes[c]) + rng.below(41) as u32 - 20) as u16,
                (_, 0) => 0,
                (_, 1) => base_codes[c],
                (_, 2) => 65535,
                _ => rng.below(65536) as u16,
            };
        }
        pixels.extend(codes.iter().map(|&k| grid(usize::from(k))));
        want.extend_from_slice(&chain(&conv, codes, &m));
    }
    let mut got = vec![0.0_f32; pixels.len()];
    plan.apply(&pixels, &mut got);
    for (i, (g, w)) in got.iter().zip(&want).enumerate() {
        assert_eq!(g.to_bits(), w.to_bits(), "value {i}");
    }
    // And trace agrees on a value that is on the grid.
    for px in pixels.chunks(3).take(100) {
        let tr = plan.trace(px);
        let mut one = [0.0_f32; 3];
        plan.apply(px, &mut one);
        assert_eq!(tr.out.map(f32::to_bits), one.map(f32::to_bits));
    }
}

#[test]
fn conversion_is_finite_bounded_and_monotone_everywhere() {
    for (n, conv) in forty().iter().enumerate() {
        let plan = ConversionPlan::new(conv, 3).unwrap();
        let scale = f64::from(conv.exposure).exp2();
        for c in 0..3 {
            let table = plan.table(c);
            for (k, &l) in table.iter().enumerate() {
                assert!(l.is_finite(), "conversion {n} channel {c} step {k}");
                assert!(
                    l > -0.0102 * scale && l < 2.0 * scale,
                    "conversion {n} channel {c} step {k}: {l}"
                );
            }
            // The densest input is step 0: L never falls as v's density
            // rises, so it never rises with k.
            for k in 1..65536 {
                assert!(
                    table[k] <= table[k - 1],
                    "conversion {n} channel {c}: step {k} {} above step {} {}",
                    table[k],
                    k - 1,
                    table[k - 1]
                );
            }
        }
    }
}

#[test]
fn the_ends_land_where_they_should() {
    for exposure in [-3.0_f32, 0.0, 3.0] {
        for (shadows, highlights) in [(0.0_f32, 2.0_f32), (0.1, 1.5), (0.5, 0.6)] {
            let conv = conv_all(0.5, shadows, 0.0, highlights, 0.0, 0.0, exposure);
            let scale = f64::from(exposure).exp2();
            for c in 0..3 {
                let (lo, hi) = conv.effective_ends(c);
                let base = f64::from(conv.base[c]);
                let v_lo = base * 10f64.powf(-lo);
                let v_hi = base * 10f64.powf(-hi);
                assert!(v_hi >= V_FLOOR);
                let black = reference_channel(&conv, c, v_lo);
                let white = reference_channel(&conv, c, v_hi);
                assert!(black.abs() < 1e-12, "black {black}");
                assert!((white - scale).abs() < 1e-12 * scale, "white {white}");
            }
        }
        // The middle stays put at every contrast: P(0.5) = (0.1 - 0.01) /
        // 0.99 = 1/11.
        for contrast in [-100.0_f32, 0.0, 100.0] {
            let conv = conv_all(0.5, 0.2, 0.0, 1.8, 0.0, contrast, exposure);
            let scale = f64::from(exposure).exp2();
            let (lo, hi) = conv.effective_ends(0);
            let v_mid = 0.5 * 10f64.powf(-(lo + hi) / 2.0);
            let mid = reference_channel(&conv, 0, v_mid);
            assert!(
                (mid - scale / 11.0).abs() < 1e-12,
                "contrast {contrast} exposure {exposure}: {mid}"
            );
        }
    }
}

#[test]
fn every_valid_white_point_is_reached() {
    let mut conversions = Vec::new();
    for base in [BASE_MIN, 3.0e-4, 0.001, 0.01, 0.1, 0.5, 1.0] {
        let mut c = Conversion {
            base: [base; 3],
            ..Conversion::default()
        };
        c.make_valid();
        conversions.push(c);
    }
    // The reviewer's read-grid case.
    let mut c = conv_all(1.0e-4_f32, 0.1, 0.0, 1.1179_f32, 0.0, 0.0, 0.0);
    c.make_valid();
    conversions.push(c);
    for conv in &conversions {
        let plan = ConversionPlan::new(conv, 3).unwrap();
        // The densest input is a scanner value of 0 (read as V_FLOOR).
        let tr = plan.trace(&[0.0, 0.0, 0.0]);
        for c in 0..3 {
            assert!(tr.t[c] >= 1.0, "base {}: t {}", conv.base[c], tr.t[c]);
        }
    }
    // REACH_SLACK: a white whose effective value lies in (reach, reach +
    // 1e-12] is accepted by `validate` (a platform's last-bit log10
    // difference must not refuse it) though `make_valid` would cap it at the
    // reach. A stored f32 white plus a balance rarely lands in a window that
    // narrow, so search (bounded, deterministic) over the white balance.
    let mut found = None;
    'search: for base in [1.0e-4_f32, 3.0e-4, 0.01] {
        let probe = Conversion {
            base: [base; 3],
            ..Conversion::default()
        };
        let reach = probe.reachable_density(0);
        for i in 0..800_000_u32 {
            let balance = -100.0 + i as f32 * 0.00025;
            let term = f64::from(balance) / 100.0 * f64::from(pe_engine::BALANCE_DENSITY);
            let h0 = (reach - term) as f32;
            for h in [h0.next_down(), h0, h0.next_up()] {
                let mut conv = probe.clone();
                conv.highlights = [h; 3];
                conv.highlight_balance = [balance; 3];
                let (_, hi) = conv.effective_ends(0);
                if hi > reach && hi <= reach + pe_engine::REACH_SLACK {
                    found = Some(conv);
                    break 'search;
                }
            }
        }
    }
    let conv = found.expect("a white inside the slack exists in this search");
    let (_, hi) = conv.effective_ends(0);
    assert!(hi > conv.reachable_density(0));
    assert_eq!(conv.validate(), Ok(()));
    let plan = ConversionPlan::new(&conv, 3).unwrap();
    let tr = plan.trace(&[0.0, 0.0, 0.0]);
    for c in 0..3 {
        assert!(tr.t[c] >= 1.0 - 1e-9, "t {}", tr.t[c]);
    }
}

#[test]
fn an_opaque_pixel_resizes_without_a_block_or_ring() {
    // A tone with a strong master Levels and a Curve.
    let mut tone = Tone::default();
    tone.levels.master = LevelsChannel {
        in_black: 0.1,
        in_white: 0.8,
        gamma: 1.6,
        out_black: 0.0,
        out_white: 1.0,
    };
    tone.curves.master = Curve {
        points: vec![[0.0, 0.0], [0.4, 0.2], [0.7, 0.9], [1.0, 1.0]],
    };
    assert_eq!(tone.validate(), Ok(()));
    let stage = ToneStage::new(&tone, 3).unwrap();

    // Backgrounds: code 6554 is v = 0.1 (density 1, the middle of the default
    // black and white points: a mid-grey positive); code 65535 is clear film
    // (density 0: a black positive, the worst case for a white speck's ring).
    for background in [6554_usize, 65535] {
        for exposure in [-3.0_f32, 0.0, 3.0] {
            let conv = conv_all(1.0, 0.1, 0.0, 2.0, 0.0, 0.0, exposure);
            let plan = ConversionPlan::new(&conv, 3).unwrap();
            let scale = f64::from(exposure).exp2() as f32;
            for with_tone in [false, true] {
                // Converted (and toned) row of 64 pixels, one at code 0 (an
                // opaque speck) or not, resized to 32 on linear values.
                let resized = |speck: bool| -> Vec<f32> {
                    let mut raw = vec![0.0_f32; 64 * 3];
                    for px in 0..64 {
                        let code = if speck && px == 31 { 0 } else { background };
                        raw[px * 3..px * 3 + 3].fill(grid(code));
                    }
                    let mut row = vec![0.0_f32; 64 * 3];
                    plan.apply(&raw, &mut row);
                    if with_tone {
                        // The tone stage on the converted row, as stage 2's
                        // own tests apply it: `ToneStage::apply` on linear
                        // working values, before any encoding.
                        let mut toned = vec![0.0_f32; 64 * 3];
                        stage.apply(&row, &mut toned);
                        row = toned;
                    }
                    let mut r = Resizer::new(64, 1, 32, 1, 3).unwrap();
                    let mut out = Vec::new();
                    let mut emit = |o: &[f32]| out.extend_from_slice(o);
                    r.push_row(&row, &mut emit);
                    r.finish(&mut emit);
                    out
                };
                let with = resized(true);
                let without = resized(false);
                assert_eq!(with.len(), 32 * 3);
                // Lanczos-3 at 2:1 has a most negative weight of -0.0667, so
                // a speck of height h pulls a neighbour down by up to
                // 0.0667 h. Without tone h is at most 2.0102 x 2^exposure
                // (the toe's floor of -0.0102 is the background): the least
                // output is about -0.0102 - 0.0667 x 2.0102 = -0.144, hence
                // -0.15. With tone the speck is at most 1 (the tone's
                // output is 0..=1), and -0.07 is the ring floor for any
                // white speck, as in stage 2: no 2^exposure scale there.
                let (lo, hi) = if with_tone {
                    (-0.07, 1.07)
                } else {
                    (-0.15 * scale, 2.1 * scale)
                };
                for (i, &v) in with.iter().enumerate() {
                    assert!(
                        v >= lo && v <= hi,
                        "background {background} exposure {exposure} tone {with_tone}: \
                         output {i} is {v}"
                    );
                }
                // Output j is centred on source pixel 2j + 0.5; the filter
                // reaches at most 6 source pixels either side (3 lobes at a
                // scale of 2); 8 is safe. Beyond it nothing has moved.
                let mut far = 0;
                for j in 0..32 {
                    if ((2 * j) as f64 + 0.5 - 31.0).abs() > 8.0 {
                        far += 1;
                        for c in 0..3 {
                            assert_eq!(
                                with[j * 3 + c].to_bits(),
                                without[j * 3 + c].to_bits(),
                                "output {j} moved"
                            );
                        }
                    }
                }
                assert!(far > 20);
                // The speck is felt near itself, unless the tone stage gives
                // the speck and the background the same value. That happens
                // at exposure +3 on the mid-grey background: both clip to
                // 1.0 through this tone, so there is nothing to feel and
                // the row does not change (checked as equal). The clear-film
                // background stays black and the speck is felt at +3 too.
                let toned_equal = with_tone && {
                    let mut px = [[0.0_f32; 3]; 2];
                    for (p, code) in px.iter_mut().zip([0, background]) {
                        let mut w = [0.0_f32; 3];
                        plan.apply(&[grid(code); 3], &mut w);
                        stage.apply(&w, p);
                    }
                    px[0] == px[1]
                };
                if toned_equal {
                    assert_eq!(with, without);
                } else {
                    assert_ne!(with, without);
                }
            }
        }
    }
}

#[test]
fn the_matrix_is_the_profile() {
    let m = adobe_matrix();
    let to = ToWorking::new(&IccProfile::linear_adobe_rgb(), Ch::Rgb).unwrap();
    let mut rng = Lcg(7);
    let mut codes = Vec::new();
    for _ in 0..1000 * 3 {
        codes.push(rng.below(65536) as u16);
    }
    let mut want = vec![0.0_f32; codes.len()];
    to.apply_u16(&codes, &mut want);
    for (px, w) in codes.chunks(3).zip(want.chunks(3)) {
        let v: Vec<f64> = px.iter().map(|&k| f64::from(k) / 65535.0).collect();
        for r in 0..3 {
            let got = m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2];
            assert!((got - f64::from(w[r])).abs() < 1e-6, "{px:?} row {r}");
        }
    }
    assert_eq!(ToWorking::matrix_of(&IccProfile::srgb()), None);
}

#[test]
fn the_plan_is_small() {
    assert_eq!(3 * size_of::<[f64; 65536]>(), 3 * 512 * 1024);
    let plan = ConversionPlan::new(&Conversion::default(), 3).unwrap();
    assert_eq!(plan.memory_bytes(), 3 * 512 * 1024);
}

#[test]
#[ignore = "timing: run by hand in release"]
fn the_plan_is_quick_to_build() {
    let conv = Conversion::default();
    let _warm = ConversionPlan::new(&conv, 3).unwrap();
    let start = std::time::Instant::now();
    let _plan = ConversionPlan::new(&conv, 3).unwrap();
    let took = start.elapsed();
    assert!(took.as_millis() < 10, "took {took:?}");
}

#[test]
fn off_is_no_plan() {
    let conv = Conversion {
        on: false,
        ..Conversion::default()
    };
    assert!(ConversionPlan::new(&conv, 3).is_none());
    assert!(ConversionPlan::new(&conv, 1).is_none());
}
