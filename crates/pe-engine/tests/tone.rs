//! Tone settings in the edit document (Task 3): their stored form, the
//! rules every stored tone keeps (`Tone::validate`), and `Tone::make_valid`,
//! which every edit passes through. And the tone stage (Task 7): which
//! tones count as nothing, the channels each gives, and the stage checked
//! against the slow f64 reference.

#![allow(clippy::unwrap_used)]

use pe_engine::encode::{decode_f64, encode_f64};
use pe_engine::{
    Curve, LevelsChannel, MAX_CURVE_POINTS, Tone, ToneStage, balance_gains, bw_mix, levels_f64,
    reference_levels_curves, reference_tone, tone_grey,
};
use std::sync::Arc;

const STEP: f32 = 1.0 / 255.0;

/// The value `n` on the 0–255 grid, as the panels and editor make it.
fn grid(n: u32) -> f32 {
    n as f32 / 255.0
}

fn curve(points: &[[f32; 2]]) -> Curve {
    Curve {
        points: points.to_vec(),
    }
}

/// A tone whose master curve is `points` and nothing else changed.
fn with_master(points: &[[f32; 2]]) -> Tone {
    let mut tone = Tone::default();
    tone.curves.master = curve(points);
    tone
}

#[test]
fn default_tone_is_valid_and_identity() {
    let tone = Tone::default();
    assert_eq!(tone.validate(), Ok(()));

    // Every group at its neutral value: whichever are on, none changes the
    // picture. (Whether the whole tone counts as nothing is Task 7's
    // `is_identity`.)
    assert!(tone.balance.on);
    assert_eq!((tone.balance.temperature, tone.balance.tint), (0.0, 0.0));
    assert!(tone.levels.on);
    for ch in [
        &tone.levels.master,
        &tone.levels.red,
        &tone.levels.green,
        &tone.levels.blue,
    ] {
        assert_eq!(*ch, LevelsChannel::default());
        assert_eq!(
            (
                ch.in_black,
                ch.in_white,
                ch.gamma,
                ch.out_black,
                ch.out_white
            ),
            (0.0, 1.0, 1.0, 0.0, 1.0)
        );
    }
    assert!(tone.curves.on);
    for c in [
        &tone.curves.master,
        &tone.curves.red,
        &tone.curves.green,
        &tone.curves.blue,
    ] {
        assert!(c.is_identity());
        assert_eq!(c.points, vec![[0.0, 0.0], [1.0, 1.0]]);
        assert_eq!(*c, Curve::identity());
    }
    assert!(tone.saturation.on);
    assert_eq!(
        (tone.saturation.saturation, tone.saturation.vibrance),
        (0.0, 0.0)
    );
    // Black-and-white and toning change the picture when on, so they start off.
    assert!(!tone.bw.on);
    assert_eq!(
        (tone.bw.red, tone.bw.green, tone.bw.blue),
        (21.0, 72.0, 7.0)
    );
    assert!(!tone.toning.on);
    assert!(!tone.toning.split);
    assert_eq!(tone.toning.balance, 0.0);
    assert_eq!(
        (tone.toning.highlights.hue, tone.toning.highlights.strength),
        (0.0, 0.0)
    );
    assert_eq!(
        (tone.toning.shadows.hue, tone.toning.shadows.strength),
        (0.0, 0.0)
    );

    assert!(!curve(&[[0.0, 0.0], [0.5, 0.6], [1.0, 1.0]]).is_identity());
    assert!(!curve(&[[0.0, 0.1], [1.0, 1.0]]).is_identity());
}

/// A tone with every field away from its default.
fn everything_set() -> Tone {
    let mut t = Tone::default();
    t.balance.on = false;
    t.balance.temperature = -37.5;
    t.balance.tint = 12.25;
    t.levels.on = false;
    t.levels.master = LevelsChannel {
        in_black: grid(10),
        in_white: grid(240),
        gamma: 1.37,
        out_black: 0.05,
        out_white: 0.97,
    };
    t.levels.red.gamma = 0.1;
    t.levels.green.out_black = 1.0;
    t.levels.green.out_white = 0.0;
    t.levels.blue.in_white = grid(200);
    t.curves.on = false;
    t.curves.master = curve(&[[0.0, 0.0], [0.25, 0.15], [0.75, 0.85], [1.0, 1.0]]);
    t.curves.red = curve(&[[grid(3), 0.1], [grid(4), 0.9]]);
    t.curves.green = curve(&[[0.0, 1.0], [1.0, 0.0]]);
    t.curves.blue = curve(
        &(0..MAX_CURVE_POINTS)
            .map(|i| [grid(i as u32 * 17), (i % 3) as f32 / 2.0])
            .collect::<Vec<_>>(),
    );
    t.saturation.on = false;
    t.saturation.saturation = -100.0;
    t.saturation.vibrance = 33.3;
    t.bw.on = true;
    t.bw.red = -200.0;
    t.bw.green = 300.0;
    t.bw.blue = 0.5;
    t.toning.on = true;
    t.toning.highlights.hue = 359.5;
    t.toning.highlights.strength = 100.0;
    t.toning.shadows.hue = 210.0;
    t.toning.shadows.strength = 12.0;
    t.toning.split = true;
    t.toning.balance = -100.0;
    t
}

#[test]
fn tone_serde_roundtrip() {
    let tone = everything_set();
    assert_eq!(tone.validate(), Ok(()));
    let json = serde_json::to_string(&tone).unwrap();
    let back: Tone = serde_json::from_str(&json).unwrap();
    assert_eq!(back, tone, "{json}");
    assert_eq!(back.validate(), Ok(()));

    let default_json = serde_json::to_string(&Tone::default()).unwrap();
    assert_eq!(
        serde_json::from_str::<Tone>(&default_json).unwrap(),
        Tone::default()
    );

    // Missing fields take their defaults, at every level.
    assert_eq!(serde_json::from_str::<Tone>("{}").unwrap(), Tone::default());
    let partial: Tone = serde_json::from_str(
        r#"{ "levels": { "red": { "gamma": 2 } }, "bw": { "on": true }, "curves": { "blue": {} } }"#,
    )
    .unwrap();
    let mut want = Tone::default();
    want.levels.red.gamma = 2.0;
    want.bw.on = true;
    assert_eq!(partial, want);

    // Fields this version doesn't know are ignored.
    let newer: Tone =
        serde_json::from_str(r#"{ "grain": 3, "balance": { "tint": 4, "auto": true } }"#).unwrap();
    let mut want = Tone::default();
    want.balance.tint = 4.0;
    assert_eq!(newer, want);

    // Points are pairs.
    assert!(serde_json::from_str::<Curve>(r#"{ "points": [[0, 0, 0], [1, 1]] }"#).is_err());
    assert!(serde_json::from_str::<Curve>(r#"{ "points": [[0], [1, 1]] }"#).is_err());
}

/// Every float in a tone, with its name and range. `hue` is the only one
/// whose range is open at the top.
type Field = (&'static str, fn(&mut Tone) -> &mut f32, f32, f32);

fn float_fields() -> Vec<Field> {
    let mut fields: Vec<Field> = vec![
        (
            "balance.temperature",
            |t| &mut t.balance.temperature,
            -100.0,
            100.0,
        ),
        ("balance.tint", |t| &mut t.balance.tint, -100.0, 100.0),
        (
            "saturation.saturation",
            |t| &mut t.saturation.saturation,
            -100.0,
            100.0,
        ),
        (
            "saturation.vibrance",
            |t| &mut t.saturation.vibrance,
            -100.0,
            100.0,
        ),
        ("bw.red", |t| &mut t.bw.red, -200.0, 300.0),
        ("bw.green", |t| &mut t.bw.green, -200.0, 300.0),
        ("bw.blue", |t| &mut t.bw.blue, -200.0, 300.0),
        ("toning.balance", |t| &mut t.toning.balance, -100.0, 100.0),
        (
            "toning.highlights.hue",
            |t| &mut t.toning.highlights.hue,
            0.0,
            360.0,
        ),
        (
            "toning.highlights.strength",
            |t| &mut t.toning.highlights.strength,
            0.0,
            100.0,
        ),
        (
            "toning.shadows.hue",
            |t| &mut t.toning.shadows.hue,
            0.0,
            360.0,
        ),
        (
            "toning.shadows.strength",
            |t| &mut t.toning.shadows.strength,
            0.0,
            100.0,
        ),
    ];
    macro_rules! levels {
        ($ch:ident) => {
            fields.extend_from_slice(&[
                (
                    concat!("levels.", stringify!($ch), ".in_black"),
                    |t: &mut Tone| &mut t.levels.$ch.in_black,
                    0.0,
                    1.0,
                ),
                (
                    concat!("levels.", stringify!($ch), ".in_white"),
                    |t: &mut Tone| &mut t.levels.$ch.in_white,
                    0.0,
                    1.0,
                ),
                (
                    concat!("levels.", stringify!($ch), ".gamma"),
                    |t: &mut Tone| &mut t.levels.$ch.gamma,
                    0.1,
                    9.99,
                ),
                (
                    concat!("levels.", stringify!($ch), ".out_black"),
                    |t: &mut Tone| &mut t.levels.$ch.out_black,
                    0.0,
                    1.0,
                ),
                (
                    concat!("levels.", stringify!($ch), ".out_white"),
                    |t: &mut Tone| &mut t.levels.$ch.out_white,
                    0.0,
                    1.0,
                ),
            ]);
        };
    }
    levels!(master);
    levels!(red);
    levels!(green);
    levels!(blue);
    macro_rules! curve_point {
        ($ch:ident) => {
            fields.extend_from_slice(&[
                (
                    concat!("curves.", stringify!($ch), " first x"),
                    |t: &mut Tone| &mut t.curves.$ch.points[0][0],
                    0.0,
                    1.0,
                ),
                (
                    concat!("curves.", stringify!($ch), " first y"),
                    |t: &mut Tone| &mut t.curves.$ch.points[0][1],
                    0.0,
                    1.0,
                ),
                (
                    concat!("curves.", stringify!($ch), " last x"),
                    |t: &mut Tone| &mut t.curves.$ch.points[1][0],
                    0.0,
                    1.0,
                ),
                (
                    concat!("curves.", stringify!($ch), " last y"),
                    |t: &mut Tone| &mut t.curves.$ch.points[1][1],
                    0.0,
                    1.0,
                ),
            ]);
        };
    }
    curve_point!(master);
    curve_point!(red);
    curve_point!(green);
    curve_point!(blue);
    fields
}

#[test]
fn tone_values_out_of_range_are_invalid() {
    let fields = float_fields();
    assert_eq!(fields.len(), 12 + 4 * 5 + 4 * 4);
    for (name, field, lo, hi) in fields {
        let set = |v: f32| {
            let mut t = Tone::default();
            *field(&mut t) = v;
            t
        };
        let margin = (hi - lo) / 1000.0;
        assert!(set(lo - margin).validate().is_err(), "{name} below {lo}");
        if name.ends_with(".hue") {
            assert!(set(hi).validate().is_err(), "{name} at {hi}");
            assert_eq!(set(hi - margin).validate(), Ok(()), "{name} below {hi}");
        } else {
            assert!(set(hi + margin).validate().is_err(), "{name} above {hi}");
        }
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(set(bad).validate().is_err(), "{name} = {bad}");
        }
        // Both ends are allowed, where the field alone decides it.
        let alone =
            !name.starts_with("levels.") || name.contains(".gamma") || name.contains(".out_");
        if alone && !name.starts_with("curves.") {
            assert_eq!(set(lo).validate(), Ok(()), "{name} = {lo}");
            if !name.ends_with(".hue") {
                assert_eq!(set(hi).validate(), Ok(()), "{name} = {hi}");
            }
        }
    }

    // Levels: input black at least 2/255 below input white.
    let mut t = Tone::default();
    t.levels.green.in_black = 0.8;
    t.levels.green.in_white = 0.2;
    assert!(t.validate().is_err(), "reversed");
    t.levels.green.in_black = 0.5;
    t.levels.green.in_white = 0.5;
    assert!(t.validate().is_err(), "equal");

    // Curves: 2 to 16 points, in order, at least 1/255 apart.
    for (why, points) in [
        ("no points", vec![]),
        ("one point", vec![[0.5, 0.5]]),
        ("out of order", vec![[1.0, 1.0], [0.0, 0.0]]),
        (
            "the same x twice",
            vec![[0.0, 0.0], [0.5, 0.2], [0.5, 0.8], [1.0, 1.0]],
        ),
        (
            "closer than 1/255",
            vec![[0.0, 0.0], [0.5, 0.2], [0.5 + 0.4 * STEP, 0.8], [1.0, 1.0]],
        ),
        (
            "an interior x out of range",
            vec![[0.0, 0.0], [1.5, 0.5], [1.0, 1.0]],
        ),
        (
            "an interior y not a number",
            vec![[0.0, 0.0], [0.5, f32::NAN], [1.0, 1.0]],
        ),
    ] {
        assert!(with_master(&points).validate().is_err(), "{why}");
    }
    let seventeen: Vec<[f32; 2]> = (0..=MAX_CURVE_POINTS)
        .map(|i| [grid(i as u32 * 15), 0.5])
        .collect();
    assert_eq!(seventeen.len(), 17);
    assert!(with_master(&seventeen).validate().is_err(), "17 points");
    assert_eq!(
        with_master(&seventeen[..16]).validate(),
        Ok(()),
        "16 points"
    );
}

#[test]
fn every_point_spacing_the_editor_can_make_is_valid() {
    // Neighbours on the 0–255 grid, one step apart: as end points, and
    // inside a curve.
    for n in 0..255 {
        let (a, b) = (grid(n), grid(n + 1));
        assert_eq!(with_master(&[[a, 0.0], [b, 1.0]]).validate(), Ok(()), "{n}");
        if (1..254).contains(&n) {
            let inside = [[0.0, 0.0], [a, 0.3], [b, 0.7], [1.0, 1.0]];
            assert_eq!(with_master(&inside).validate(), Ok(()), "{n} inside");
        }
        // Two points on the same grid value are never valid.
        assert!(
            with_master(&[[0.0, 0.0], [a, 0.3], [a, 0.7], [1.0, 1.0]])
                .validate()
                .is_err()
        );
    }
    // Every arrow nudge (1/255, Shift 10/255) from every n/255, toward a
    // neighbour it stops one step short of, in either direction.
    for nudge in [1u32, 10] {
        let by = nudge as f32 / 255.0;
        for n in 0..=255u32 {
            let x = grid(n);
            if n + nudge < 255 {
                let moved = x + by;
                let neighbour = grid(n + nudge + 1);
                assert_eq!(
                    with_master(&[[moved, 0.2], [neighbour, 0.8]]).validate(),
                    Ok(()),
                    "{n} + {nudge}"
                );
                assert_eq!(
                    with_master(&[[x, 0.2], [moved, 0.8]]).validate(),
                    Ok(()),
                    "{n} then + {nudge}"
                );
            }
            if n > nudge {
                let moved = x - by;
                let neighbour = grid(n - nudge - 1);
                assert_eq!(
                    with_master(&[[neighbour, 0.2], [moved, 0.8]]).validate(),
                    Ok(()),
                    "{n} - {nudge}"
                );
                assert_eq!(
                    with_master(&[[moved, 0.2], [x, 0.8]]).validate(),
                    Ok(()),
                    "{n} then - {nudge}"
                );
            }
        }
    }
    // Nudged again and again: the error adds up, the spacing still counts.
    let mut x = 0.0f32;
    for i in 0..254 {
        let next = x + STEP;
        assert_eq!(
            with_master(&[[x, 0.0], [next, 1.0]]).validate(),
            Ok(()),
            "nudge {i}"
        );
        x = next;
    }
}

#[test]
fn every_levels_gap_the_panel_allows_is_valid() {
    let with_levels = |in_black: f32, in_white: f32| {
        let mut t = Tone::default();
        t.levels.red.in_black = in_black;
        t.levels.red.in_white = in_white;
        t
    };
    for n in 0..=255u32 {
        for m in 0..=255u32 {
            let result = with_levels(grid(n), grid(m)).validate();
            if m >= n + 2 {
                assert_eq!(result, Ok(()), "{n}..{m}");
            } else {
                assert!(result.is_err(), "{n}..{m}");
            }
        }
    }
    // The black eyedropper stops 2/255 below the input white, wherever that is.
    for i in 0..=10_000u32 {
        let white = 2.0 * STEP + (1.0 - 2.0 * STEP) * (i as f32 / 10_000.0);
        let black = white - 2.0 * STEP;
        assert_eq!(
            with_levels(black.max(0.0), white).validate(),
            Ok(()),
            "{white}"
        );
        // And the white one 2/255 above the input black.
        let black = 1.0 - white;
        let white = black + 2.0 * STEP;
        assert_eq!(
            with_levels(black, white.min(1.0)).validate(),
            Ok(()),
            "{black}"
        );
    }
}

/// A small fixed generator, so the sweep is the same on every run.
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
    /// Mostly ordinary values, often a nasty one.
    fn value(&mut self) -> f32 {
        const NASTY: [f32; 18] = [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            1e30,
            -1e30,
            -0.0,
            0.0,
            1e-7,
            -1e-7,
            1.0,
            1.0 + 1e-7,
            255.0,
            360.0,
            359.99997,
            -360.0,
            0.1,
            9.99,
            f32::MIN_POSITIVE,
        ];
        if self.below(3) == 0 {
            NASTY[self.below(NASTY.len() as u64) as usize]
        } else {
            (self.next() as f32 / (1u64 << 31) as f32) * 800.0 - 400.0
        }
    }
    /// A value near 0..=1, sometimes outside it or not a number.
    fn unit(&mut self) -> f32 {
        match self.below(4) {
            0 => self.value(),
            _ => self.next() as f32 / (1u64 << 31) as f32,
        }
    }
}

fn random_curve(rng: &mut Lcg) -> Curve {
    let len = match rng.below(4) {
        0 => rng.below(4) as usize,
        1 => 200,
        _ => rng.below(20) as usize,
    };
    let mut points: Vec<[f32; 2]> = (0..len).map(|_| [rng.unit(), rng.unit()]).collect();
    if len > 2 && rng.below(2) == 0 {
        // Duplicate x.
        let i = rng.below(len as u64) as usize;
        let j = rng.below(len as u64) as usize;
        points[j][0] = points[i][0];
    }
    if rng.below(3) == 0 {
        // Close neighbours on the grid.
        points.sort_by(|a, b| a[0].total_cmp(&b[0]));
    }
    Curve { points }
}

fn random_levels(rng: &mut Lcg) -> LevelsChannel {
    LevelsChannel {
        in_black: rng.unit(),
        in_white: rng.unit(),
        gamma: if rng.below(2) == 0 {
            rng.value()
        } else {
            rng.unit() * 12.0
        },
        out_black: rng.unit(),
        out_white: rng.unit(),
    }
}

fn random_tone(rng: &mut Lcg) -> Tone {
    let mut t = Tone::default();
    t.balance.temperature = rng.value();
    t.balance.tint = rng.value();
    t.levels.master = random_levels(rng);
    t.levels.red = random_levels(rng);
    t.levels.green = random_levels(rng);
    t.levels.blue = random_levels(rng);
    t.curves.master = random_curve(rng);
    t.curves.red = random_curve(rng);
    t.curves.green = random_curve(rng);
    t.curves.blue = random_curve(rng);
    t.saturation.saturation = rng.value();
    t.saturation.vibrance = rng.value();
    t.bw.red = rng.value();
    t.bw.green = rng.value();
    t.bw.blue = rng.value();
    t.toning.highlights.hue = rng.value();
    t.toning.highlights.strength = rng.value();
    t.toning.shadows.hue = rng.value();
    t.toning.shadows.strength = rng.value();
    t.toning.balance = rng.value();
    t
}

fn made_valid(mut tone: Tone) -> Tone {
    tone.make_valid();
    assert_eq!(tone.validate(), Ok(()), "{tone:?}");
    // Valid stays exactly as it is.
    let again = {
        let mut t = tone.clone();
        t.make_valid();
        t
    };
    assert_eq!(again, tone);
    // A tone that saves always reloads, as it was and valid.
    let json = serde_json::to_string(&tone).unwrap();
    let back: Tone = serde_json::from_str(&json).unwrap();
    assert_eq!(back, tone, "{json}");
    assert_eq!(back.validate(), Ok(()), "{json}");
    tone
}

#[test]
fn make_valid_always_gives_a_valid_tone() {
    // A valid tone is left exactly as it is.
    assert_eq!(made_valid(Tone::default()), Tone::default());
    assert_eq!(made_valid(everything_set()), everything_set());

    // Not a number, or infinite: the default.
    for (name, field, _, _) in float_fields() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut t = Tone::default();
            *field(&mut t) = bad;
            assert_eq!(made_valid(t), Tone::default(), "{name} = {bad}");
        }
    }
    // Out of range: clamped.
    let mut t = Tone::default();
    t.balance.temperature = 1e30;
    t.levels.master.gamma = 0.0;
    t.bw.red = -250.0;
    t.toning.highlights.strength = 1e30;
    let t = made_valid(t);
    assert_eq!(t.balance.temperature, 100.0);
    assert_eq!(t.levels.master.gamma, 0.1);
    assert_eq!(t.bw.red, -200.0);
    assert_eq!(t.toning.highlights.strength, 100.0);
    // A hue goes round the circle.
    for (hue, want) in [(360.0, 0.0), (370.0, 10.0), (-10.0, 350.0), (-1e-7, 0.0)] {
        let mut t = Tone::default();
        t.toning.shadows.hue = hue;
        let got = made_valid(t).toning.shadows.hue;
        assert!((got - want).abs() < 1e-3, "{hue} gave {got}");
    }

    // Levels the wrong way round, or too close.
    for (black, white) in [
        (0.8, 0.2),
        (0.5, 0.5),
        (0.5, 0.5 + STEP),
        (1.0, 1.0),
        (0.0, 0.0),
        (1.0, 0.0),
        (0.0, STEP),
    ] {
        let mut t = Tone::default();
        t.levels.blue.in_black = black;
        t.levels.blue.in_white = white;
        let t = made_valid(t);
        let ch = &t.levels.blue;
        assert!(ch.in_black < ch.in_white, "{black}, {white}: {ch:?}");
    }
    let mut t = Tone::default();
    t.levels.master.in_black = 0.8;
    t.levels.master.in_white = 0.2;
    let t = made_valid(t);
    assert_eq!(
        (t.levels.master.in_black, t.levels.master.in_white),
        (0.2, 0.8)
    );

    // 200 points; duplicate x; out of order; too close; the end points kept.
    let many: Vec<[f32; 2]> = (0..200).map(|i| [i as f32 / 199.0, 0.5]).collect();
    let t = made_valid(with_master(&many));
    let pts = &t.curves.master.points;
    assert!(pts.len() <= MAX_CURVE_POINTS);
    assert_eq!(pts.first(), Some(&[0.0, 0.5]));
    assert_eq!(pts.last(), Some(&[1.0, 0.5]));

    let t = made_valid(with_master(&[
        [0.0, 0.0],
        [0.5, 0.2],
        [0.5, 0.8],
        [1.0, 1.0],
    ]));
    assert_eq!(t.curves.master.points.len(), 3);
    let t = made_valid(with_master(&[[1.0, 1.0], [0.3, 0.4], [0.0, 0.0]]));
    assert_eq!(
        t.curves.master.points,
        vec![[0.0, 0.0], [0.3, 0.4], [1.0, 1.0]]
    );
    let t = made_valid(with_master(&[
        [0.0, 0.0],
        [0.5, 0.5],
        [1.0 - 0.3 * STEP, 0.2],
        [1.0, 1.0],
    ]));
    assert_eq!(
        t.curves.master.points,
        vec![[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]]
    );
    // Too few points, or two ends on one place: the identity.
    for points in [vec![], vec![[0.5, 0.5]], vec![[0.5, 0.0], [0.5, 1.0]]] {
        let t = made_valid(with_master(&points));
        assert!(t.curves.master.is_identity(), "{points:?}");
    }

    // A sweep of broken tones.
    let mut rng = Lcg(0x005E_ED0F_70DE);
    for _ in 0..20_000 {
        made_valid(random_tone(&mut rng));
    }
}

/// A change to a tone, and the words its error must use.
type ErrorCase<'a> = (&'a dyn Fn(&mut Tone), &'a [&'a str]);

#[test]
fn tone_errors_name_the_value_and_its_range() {
    let message = |change: &dyn Fn(&mut Tone)| {
        let mut t = Tone::default();
        change(&mut t);
        t.validate().unwrap_err().to_string()
    };
    let cases: [ErrorCase; 9] = [
        (
            &|t| t.balance.tint = 101.0,
            &["colour balance tint", "−100 to 100"],
        ),
        (
            &|t| t.balance.temperature = f32::NAN,
            &["colour balance temperature", "isn't a number"],
        ),
        (
            &|t| t.levels.red.gamma = 10.0,
            &["red Levels gamma", "0.10 to 9.99"],
        ),
        (
            &|t| t.levels.blue.in_black = 0.999,
            &["blue Levels input black point", "2/255"],
        ),
        (
            &|t| t.toning.shadows.hue = 360.0,
            &["shadow tint hue", "360"],
        ),
        (
            &|t| t.toning.highlights.strength = -1.0,
            &["highlight tint strength", "0 to 100"],
        ),
        (
            &|t| t.toning.balance = 200.0,
            &["toning balance", "−100 to 100"],
        ),
        (&|t| t.bw.green = 400.0, &["green", "−200 to 300"]),
        (
            &|t| t.curves.green.points = vec![[0.0, 0.0]; MAX_CURVE_POINTS + 1],
            &["green curve", "16 points"],
        ),
    ];
    for (change, words) in cases {
        let text = message(change);
        for word in words {
            assert!(text.contains(word), "{text:?} doesn't say {word:?}");
        }
        assert!(text.ends_with('.'), "{text:?}");
    }
}

// ---------------------------------------------------------------------------
// The tone stage (Task 7).
// ---------------------------------------------------------------------------

/// Half a 16-bit step: the accuracy every output channel keeps (S2-B1-R1).
const HALF_16: f64 = 0.5 / 65_535.0;
/// The end-to-end allowance: half a 16-bit step plus 1e-6 for the f32
/// arithmetic after the per-channel part.
const END_TO_END: f64 = HALF_16 + 1e-6;

fn lv(in_black: f32, in_white: f32, gamma: f32, out_black: f32, out_white: f32) -> LevelsChannel {
    LevelsChannel {
        in_black,
        in_white,
        gamma,
        out_black,
        out_white,
    }
}

/// A Levels channel that only moves the input black and the gamma.
fn black_gamma(in_black: f32, gamma: f32) -> LevelsChannel {
    lv(in_black, 1.0, gamma, 0.0, 1.0)
}

fn stage(tone: &Tone, scan_channels: u8) -> Arc<ToneStage> {
    ToneStage::new(tone, scan_channels).unwrap()
}

/// The stage's output for one pixel.
fn apply_one(stage: &ToneStage, px: &[f32]) -> Vec<f32> {
    let mut out = vec![0.0; usize::from(stage.out_channels())];
    stage.apply(px, &mut out);
    out
}

/// Every f32 from `lo` to `hi` (both positive), and four more either side.
fn f32s_around(lo: f64, hi: f64) -> Vec<f32> {
    let mut x = (lo as f32).next_down().next_down().next_down().next_down();
    let end = (hi as f32).next_up().next_up().next_up().next_up();
    let mut all = Vec::new();
    while x <= end {
        all.push(x);
        x = x.next_up();
        assert!(all.len() < 2_000_000, "range too wide: {lo}..{hi}");
    }
    all
}

/// `count` points spaced logarithmically from `from` to `to`.
fn log_spaced(from: f64, to: f64, count: usize) -> impl Iterator<Item = f64> {
    let (a, b) = (from.ln(), to.ln());
    (0..count).map(move |i| (a + (b - a) * i as f64 / (count - 1) as f64).exp())
}

/// The largest tone the rules allow: every group on, every curve 16 points.
fn largest_tone() -> Tone {
    let sixteen = |shift: f32| {
        curve(
            &(0..MAX_CURVE_POINTS)
                .map(|i| {
                    let x = grid(i as u32 * 17);
                    [x, (x + shift * (i as f32 * 1.3).sin()).clamp(0.0, 1.0)]
                })
                .collect::<Vec<_>>(),
        )
    };
    let mut t = Tone::default();
    t.balance.temperature = 35.0;
    t.balance.tint = -20.0;
    t.levels.master = lv(grid(12), grid(240), 1.4, 0.02, 0.98);
    t.levels.red = lv(17.3 / 255.0, grid(250), 0.7, 0.0, 1.0);
    t.levels.green = lv(grid(5), grid(230), 2.2, 0.05, 1.0);
    t.levels.blue = lv(0.0, 200.7 / 255.0, 9.99, 0.0, 0.9);
    t.curves.master = sixteen(0.05);
    t.curves.red = sixteen(0.08);
    t.curves.green = sixteen(-0.06);
    t.curves.blue = sixteen(0.1);
    t.saturation.saturation = 40.0;
    t.saturation.vibrance = 60.0;
    t.bw.on = true;
    t.bw.red = 40.0;
    t.bw.green = 50.0;
    t.bw.blue = 10.0;
    t.toning.on = true;
    t.toning.split = true;
    t.toning.highlights = pe_engine::Tint {
        hue: 35.0,
        strength: 60.0,
    };
    t.toning.shadows = pe_engine::Tint {
        hue: 210.0,
        strength: 40.0,
    };
    t.toning.balance = 20.0;
    assert_eq!(t.validate(), Ok(()));
    t
}

#[test]
fn identity_has_no_stage() {
    // The default tone: Levels, Curves and Saturation on at neutral values.
    let t = Tone::default();
    for (gray, channels) in [(false, 3), (true, 1)] {
        assert!(t.is_identity(gray));
        assert!(ToneStage::new(&t, channels).is_none());
    }
    assert_eq!(t.output_channels(3), 3);
    assert_eq!(t.output_channels(1), 1);

    // Every group switched off, with values set.
    let mut off = everything_set();
    off.balance.on = false;
    off.levels.on = false;
    off.curves.on = false;
    off.saturation.on = false;
    off.bw.on = false;
    off.toning.on = false;
    for (gray, channels) in [(false, 3), (true, 1)] {
        assert!(off.is_identity(gray));
        assert!(ToneStage::new(&off, channels).is_none());
    }

    // A grey scan with only red, green and blue Levels and Curves edits.
    let mut rgb_only = Tone::default();
    rgb_only.levels.red.gamma = 2.0;
    rgb_only.levels.green.in_black = grid(20);
    rgb_only.levels.blue.out_white = 0.5;
    rgb_only.curves.red = curve(&[[0.0, 0.1], [1.0, 0.9]]);
    rgb_only.curves.blue = curve(&[[0.0, 1.0], [1.0, 0.0]]);
    assert!(rgb_only.is_identity(true));
    assert!(ToneStage::new(&rgb_only, 1).is_none());
    assert!(!rgb_only.is_identity(false));
    assert!(ToneStage::new(&rgb_only, 3).is_some());

    // A colour scan with toning on and black-and-white off.
    let mut toned = Tone::default();
    toned.toning.on = true;
    toned.toning.highlights.strength = 50.0;
    toned.toning.highlights.hue = 35.0;
    assert!(toned.is_identity(false));
    assert!(ToneStage::new(&toned, 3).is_none());
    assert_eq!(toned.output_channels(3), 3);
    // On a grey scan the same toning counts.
    assert!(!toned.is_identity(true));

    // Neutral values with every group on: still nothing.
    let mut neutral = Tone::default();
    neutral.toning.on = true;
    neutral.bw.on = false;
    assert!(neutral.is_identity(false) && neutral.is_identity(true));
}

#[test]
fn levels_and_curves_are_exact_at_their_steepest() {
    let mut worst = 0.0_f64;
    // Each tone's stage is built once and checked at many values.
    let mut check = |s: &ToneStage, tone: &Tone, channels: &[usize], v: f64| {
        for &c in channels {
            let got = s.levels_curves(c, v);
            let want = reference_levels_curves(tone, c, v);
            let err = (got - want).abs();
            worst = worst.max(err);
            assert!(err <= 1e-6, "channel {c} at {v:e}: {got} against {want}");
        }
    };

    // The review's case: gamma 9.99, input black 0, perceptual 1/8192.
    let mut review = Tone::default();
    review.levels.master = black_gamma(0.0, 9.99);
    let s = stage(&review, 3);
    let got = s.levels_curves(0, 1.0 / 8192.0);
    assert!((got - 0.405_760_04).abs() <= 1e-6, "{got}");
    assert!((reference_levels_curves(&review, 0, 1.0 / 8192.0) - 0.405_760_04).abs() <= 1e-6);
    let grey = stage(&review, 1);
    assert!((grey.levels_curves(0, 1.0 / 8192.0) - 0.405_760_04).abs() <= 1e-6);

    // 1,000 points from 1e-9 up to 1/4096 above each black point, on and
    // off the grid, for master and for a channel, at both ends of gamma.
    let blacks = [0.0, grid(17), 17.3 / 255.0, grid(128), 200.7 / 255.0];
    for &black in &blacks {
        for gamma in [9.99, 0.10] {
            let mut on_master = Tone::default();
            on_master.levels.master = black_gamma(black, gamma);
            let mut on_red = Tone::default();
            on_red.levels.red = black_gamma(black, gamma);
            let (master_stage, red_stage) = (stage(&on_master, 3), stage(&on_red, 3));
            for d in log_spaced(1e-9, 1.0 / 4096.0, 1_000) {
                let v = f64::from(black) + d;
                check(&master_stage, &on_master, &[0, 1, 2], v);
                check(&red_stage, &on_red, &[0], v);
            }
        }
    }

    // Black points off the grid, with in-range and clipped inputs either side.
    for black in [17.3 / 255.0, 200.7 / 255.0_f32] {
        let mut t = Tone::default();
        t.levels.master = lv(black, grid(250), 9.99, 0.03, 0.97);
        t.levels.green = lv(black, 1.0, 0.1, 0.0, 1.0);
        let b = f64::from(black);
        let s = stage(&t, 3);
        let inputs = (-200..=200).map(|k| b + f64::from(k) * 1e-5).chain([
            -0.5,
            -1e-9,
            0.0,
            1.0,
            1.0 + 1e-9,
            1.5,
        ]);
        for v in inputs {
            check(&s, &t, &[0, 1, 2], v);
        }
    }

    // Two powers composed: a channel's output landing from 1e-9 to 1/4096
    // above master's black point, gamma 0.10 and 9.99 on each.
    let master_black = 17.3 / 255.0_f32;
    let (red_black, red_white) = (0.0_f32, grid(240));
    for red_gamma in [0.10_f32, 9.99] {
        for master_gamma in [0.10, 9.99] {
            let mut t = Tone::default();
            t.levels.red = lv(red_black, red_white, red_gamma, 0.0, 1.0);
            t.levels.master = black_gamma(master_black, master_gamma);
            let s = stage(&t, 3);
            for d in log_spaced(1e-9, 1.0 / 4096.0, 1_000) {
                // The input whose red output is master's black point plus d.
                let target = f64::from(master_black) + d;
                let u = target.powf(f64::from(red_gamma));
                let v = f64::from(red_black) + u * f64::from(red_white - red_black);
                check(&s, &t, &[0, 1, 2], v);
            }
        }
    }

    // Close, steep curves: points 1/255 apart with a full-height jump, on a
    // channel and on master together.
    let mut steep = Tone::default();
    steep.curves.red = curve(&[[0.0, 0.0], [grid(100), 0.0], [grid(101), 1.0], [1.0, 1.0]]);
    steep.curves.master = curve(&[[0.0, 0.0], [grid(140), 1.0], [grid(141), 0.0], [1.0, 1.0]]);
    steep.levels.master = black_gamma(grid(17), 9.99);
    let s = stage(&steep, 3);
    for i in 0..100_000 {
        let v = -0.01 + 1.02 * f64::from(i) / 99_999.0;
        check(&s, &steep, &[0, 1, 2], v);
    }
    eprintln!("Levels and Curves, stage against reference, worst {worst:e}");
}

/// The ten tones of `stage_matches_the_reference`: every group alone, and
/// all together.
fn ten_tones() -> Vec<(&'static str, Tone)> {
    let base = Tone::default;
    let mut balance = base();
    balance.balance.temperature = 40.0;
    balance.balance.tint = -25.0;

    let mut master_levels = base();
    master_levels.levels.master = lv(grid(17), grid(240), 9.99, 0.05, 0.95);

    let mut channel_levels = base();
    channel_levels.levels.red = lv(17.3 / 255.0, 1.0, 0.10, 0.0, 1.0);
    channel_levels.levels.green = lv(grid(10), grid(245), 1.0, 1.0, 0.0);
    channel_levels.levels.blue = lv(0.0, 200.7 / 255.0, 2.0, 0.0, 1.0);
    channel_levels.levels.master = lv(grid(5), 1.0, 9.99, 0.0, 1.0);

    let mut curves = base();
    curves.curves.master = curve(&[[0.0, 0.0], [0.25, 0.15], [0.75, 0.85], [1.0, 1.0]]);
    curves.curves.red = curve(&[[0.0, 0.0], [grid(100), 0.0], [grid(101), 1.0], [1.0, 1.0]]);
    curves.curves.green = curve(&[[0.0, 1.0], [1.0, 0.0]]);
    curves.curves.blue = largest_tone().curves.blue;

    let mut saturation = base();
    saturation.saturation.saturation = 60.0;

    let mut vibrance = base();
    vibrance.saturation.vibrance = 100.0;
    vibrance.saturation.saturation = -30.0;

    let mut bw = base();
    bw.bw.on = true;

    let mut toning = base();
    toning.bw.on = true;
    toning.bw.red = 60.0;
    toning.bw.green = 30.0;
    toning.bw.blue = 10.0;
    toning.toning = largest_tone().toning;

    let mut no_bw = largest_tone();
    no_bw.bw.on = false;

    vec![
        ("balance", balance),
        ("master Levels", master_levels),
        ("channel Levels", channel_levels),
        ("curves", curves),
        ("saturation", saturation),
        ("vibrance", vibrance),
        ("black-and-white", bw),
        ("toning", toning),
        ("all but black-and-white", no_bw),
        ("all together", largest_tone()),
    ]
}

/// Linear inputs at each Levels input black point ± k steps (k = 0..4,
/// both one f32 step of the input and 1/255 of the encoding), and at each
/// input white point, undoing the balance gains for each channel.
fn levels_points(tone: &Tone) -> Vec<[f32; 3]> {
    let gains = if tone.balance.temperature != 0.0 || tone.balance.tint != 0.0 {
        balance_gains(&tone.balance)
    } else {
        [1.0; 3]
    };
    let mut pts = Vec::new();
    let channels = [
        &tone.levels.master,
        &tone.levels.red,
        &tone.levels.green,
        &tone.levels.blue,
    ];
    for ch in channels {
        for point in [ch.in_black, ch.in_white] {
            for k in -4..=4_i32 {
                let enc = f64::from(point) + f64::from(k) / 255.0;
                for c in 0..3 {
                    let at = (decode_f64(enc) / f64::from(gains[c])) as f32;
                    let mut x = at;
                    for _ in 0..k.unsigned_abs() {
                        x = if k < 0 { x.next_down() } else { x.next_up() };
                    }
                    for v in [at, x] {
                        pts.push([v; 3]);
                        let mut px = [0.3, 0.45, 0.6];
                        px[c] = v;
                        pts.push(px);
                    }
                }
            }
        }
    }
    pts
}

/// The worst end-to-end error of `stage` against `reference_tone` over
/// `pixels`, with where it was.
fn worst_against_reference(
    tone: &Tone,
    channels: u8,
    pixels: &[[f32; 3]],
) -> (f64, [f32; 3], usize) {
    let s = stage(tone, channels);
    let inc = usize::from(channels);
    let outc = usize::from(s.out_channels());
    let src: Vec<f32> = pixels.iter().flat_map(|p| p[..inc].to_vec()).collect();
    let mut dst = vec![f32::NAN; pixels.len() * outc];
    s.apply(&src, &mut dst);
    let mut worst = (0.0, [0.0; 3], 0);
    for (i, px) in pixels.iter().enumerate() {
        let want = reference_tone(tone, channels, &px[..inc]);
        assert_eq!(want.len(), outc);
        for (c, &w) in want.iter().enumerate() {
            let got = f64::from(dst[i * outc + c]);
            let err = (got - w).abs();
            assert!(err.is_finite(), "{px:?}: {got} against {w}");
            if err > worst.0 {
                worst = (err, *px, c);
            }
        }
    }
    worst
}

#[test]
fn stage_matches_the_reference() {
    let n = 64;
    let at = |i: usize| 1.2 * i as f32 / (n - 1) as f32;
    let mut colour: Vec<[f32; 3]> = Vec::with_capacity(n * n * n + 10_000);
    for r in 0..n {
        for g in 0..n {
            for b in 0..n {
                colour.push([at(r), at(g), at(b)]);
            }
        }
    }
    // Dense near black, and below it.
    for i in 0..=1000 {
        let v = 1e-3 * i as f32 / 1000.0;
        colour.push([v; 3]);
        colour.push([v, 1e-3 - v, 0.5 * v]);
        colour.push([v, 0.2, 0.7]);
        let neg = -0.5 * i as f32 / 1000.0;
        colour.push([neg; 3]);
        colour.push([neg, 0.3, 1e-4]);
    }
    let mut worst_all = 0.0_f64;
    for (name, tone) in ten_tones() {
        let mut pixels = colour.clone();
        pixels.extend(levels_points(&tone));
        let (err, px, c) = worst_against_reference(&tone, 3, &pixels);
        eprintln!("{name}, colour: worst {err:e} at {px:?} channel {c}");
        assert!(err <= END_TO_END, "{name}: {err:e} at {px:?} channel {c}");
        worst_all = worst_all.max(err);
        if !tone.is_identity(true) {
            let grey: Vec<[f32; 3]> = pixels.iter().map(|p| [p[0]; 3]).collect();
            let (err, px, c) = worst_against_reference(&tone, 1, &grey);
            eprintln!("{name}, grey: worst {err:e} at {px:?} channel {c}");
            assert!(err <= END_TO_END, "{name} grey: {err:e} at {px:?}");
            worst_all = worst_all.max(err);
        }
    }
    eprintln!("stage against reference, worst over all ten tones {worst_all:e}");
}

#[test]
fn levels_near_a_black_point_is_accurate_forward() {
    // The re-check's case: gamma 9.99, white 1, black f32(17/255).
    let mut recheck = Tone::default();
    recheck.levels.master = black_gamma(17.0 / 255.0, 9.99);
    // The re-check's linear pixel, 0.005605392158031464, is an f32.
    let x = 0.005_605_392_158_031_464_f64 as f32;
    assert_eq!(f64::from(x), 0.005_605_392_158_031_464);
    let s = stage(&recheck, 3);
    let traced = s.trace(&[x; 3]);
    for c in 0..3 {
        let got = f64::from(traced.curves_in[c]);
        assert!((got - 0.130_369_24).abs() <= HALF_16, "trace {got}");
    }
    let out = apply_one(&s, &[x; 3]);
    let want = decode_f64(0.130_369_235_061_756_5);
    for v in &out {
        let err = (f64::from(*v) - want).abs();
        eprintln!("re-check case: {v} against {want}, error {err:e}");
        assert!(err <= HALF_16, "{v} against {want}");
    }
    let grey = apply_one(&stage(&recheck, 1), &[x]);
    assert!((f64::from(grey[0]) - want).abs() <= HALF_16);

    // Every f32 input whose exact encoding lies within 1e-6 either side of
    // the black point, for a channel alone, master alone (also after
    // balance), and the two composed, at gamma 9.99 and 2.
    let mut worst = (0.0_f64, String::new());
    let mut forward = |tone: &Tone, case: &str, xs: &[f32]| {
        let s = stage(tone, 3);
        let b = &tone.balance;
        let gains = if b.temperature != 0.0 || b.tint != 0.0 {
            balance_gains(b)
        } else {
            [1.0; 3]
        };
        for &x in xs {
            let px = [x, 0.2, 0.6];
            let out = apply_one(&s, &px);
            for c in 0..3 {
                let enc = encode_f64(f64::from(px[c]) * f64::from(gains[c]));
                let want = decode_f64(reference_levels_curves(tone, c, enc));
                let err = (f64::from(out[c]) - want).abs();
                if err > worst.0 {
                    worst = (err, format!("{case}, input {x:e}, channel {c}"));
                }
                assert!(
                    err <= HALF_16,
                    "{case}: {x:e} channel {c}: {} against {want}",
                    out[c]
                );
            }
        }
    };
    let mut counted = 0;
    for black in [17.0 / 255.0, 128.0 / 255.0, 17.3 / 255.0, 200.7 / 255.0_f32] {
        let b = f64::from(black);
        let xs = f32s_around(decode_f64(b - 1e-6), decode_f64(b + 1e-6));
        counted += xs.len();
        for gamma in [9.99, 2.0] {
            let mut red = Tone::default();
            red.levels.red = black_gamma(black, gamma);
            forward(&red, &format!("red alone, black {b}, gamma {gamma}"), &xs);
            let mut master = Tone::default();
            master.levels.master = black_gamma(black, gamma);
            forward(
                &master,
                &format!("master alone, black {b}, gamma {gamma}"),
                &xs,
            );

            // Master after balance: the balanced pixel's exact encoding
            // within 1e-6 either side of the black point.
            let mut balanced = master.clone();
            balanced.balance.temperature = 30.0;
            balanced.balance.tint = 10.0;
            let g = f64::from(balance_gains(&balanced.balance)[0]);
            let xs = f32s_around(decode_f64(b - 1e-6) / g, decode_f64(b + 1e-6) / g);
            counted += xs.len();
            let case = format!("balance then master, black {b}, gamma {gamma}");
            forward(&balanced, &case, &xs);

            // Composed: inputs whose red output lands within 1e-6 either
            // side of master's black point.
            for red_gamma in [2.0_f32, 0.5] {
                let red_levels = lv(0.02, grid(250), red_gamma, 0.0, 1.0);
                let span = f64::from(red_levels.in_white - red_levels.in_black);
                let input_for = |o: f64| {
                    decode_f64(f64::from(red_levels.in_black) + o.powf(f64::from(red_gamma)) * span)
                };
                let xs = f32s_around(input_for(b - 1e-6), input_for(b + 1e-6));
                counted += xs.len();
                let mut both = Tone::default();
                both.levels.red = red_levels.clone();
                both.levels.master = black_gamma(black, gamma);
                // The inputs do land either side of master's black point.
                let lands = |x: f32| levels_f64(&red_levels, encode_f64(f64::from(x)));
                assert!(lands(xs[0]) < b && lands(xs[xs.len() - 1]) > b);
                forward(
                    &both,
                    &format!("red {red_gamma} then master, black {b}, gamma {gamma}"),
                    &xs,
                );
            }
        }
    }
    eprintln!(
        "near a black point, {counted} inputs: worst forward error {:e} ({})",
        worst.0, worst.1
    );
}

#[test]
fn the_stage_is_small_and_quick_to_build() {
    let tone = largest_tone();
    let built = stage(&tone, 3);
    let bytes = built.memory_bytes();
    eprintln!("largest tone: {bytes} bytes");
    assert!(bytes <= 4_096, "{bytes} bytes");
    // The shared encoding tables are built once for the process, not per
    // stage; build them before timing.
    let _ = pe_engine::encode::Encoding::get();
    let start = std::time::Instant::now();
    for _ in 0..1_000 {
        std::hint::black_box(ToneStage::new(std::hint::black_box(&tone), 3));
    }
    let took = start.elapsed();
    eprintln!("1,000 builds: {took:?}");
    assert!(took < std::time::Duration::from_secs(1), "{took:?}");
}

#[test]
fn grey_scan_ignores_colour_groups() {
    let mut master_only = Tone::default();
    master_only.levels.master = lv(grid(10), grid(240), 1.8, 0.0, 1.0);
    master_only.curves.master = curve(&[[0.0, 0.0], [0.5, 0.6], [1.0, 1.0]]);

    let mut everything = largest_tone();
    everything.bw.on = false;
    everything.toning.on = false;
    everything.levels.master = master_only.levels.master.clone();
    everything.curves.master = master_only.curves.master.clone();

    let a = stage(&master_only, 1);
    let b = stage(&everything, 1);
    assert_eq!((b.in_channels(), b.out_channels()), (1, 1));
    assert_eq!(everything.output_channels(1), 1);
    for i in 0..=1000 {
        let v = -0.1 + 1.3 * i as f32 / 1000.0;
        assert_eq!(apply_one(&a, &[v]), apply_one(&b, &[v]), "at {v}");
    }

    // Only colour groups: nothing to do on a grey scan.
    let mut colour_only = largest_tone();
    colour_only.levels.master = LevelsChannel::default();
    colour_only.curves.master = Curve::identity();
    colour_only.toning.on = false;
    assert!(colour_only.is_identity(true));
    assert!(ToneStage::new(&colour_only, 1).is_none());
    assert_eq!(colour_only.output_channels(1), 1);
}

#[test]
fn toning_a_grey_scan_gives_three_channels() {
    let mut t = Tone::default();
    t.toning.on = true;
    t.toning.highlights.hue = 35.0;
    t.toning.highlights.strength = 70.0;
    assert_eq!(t.output_channels(1), 3);
    let s = stage(&t, 1);
    assert_eq!((s.in_channels(), s.out_channels()), (1, 3));
    for v in [0.05_f32, 0.18, 0.5] {
        let out = apply_one(&s, &[v]);
        assert_eq!(out, tone_grey(v, &t.toning).to_vec());
        assert!(out[0] > out[2], "sepia is warm: {out:?}");
    }
    // With toning's strength at 0, nothing to do.
    t.toning.highlights.strength = 0.0;
    assert!(t.is_identity(true));
    assert_eq!(t.output_channels(1), 1);
}

#[test]
fn bw_on_a_colour_scan_gives_one_channel() {
    let mut t = Tone::default();
    t.bw.on = true;
    assert_eq!(t.output_channels(3), 1);
    let s = stage(&t, 3);
    assert_eq!((s.in_channels(), s.out_channels()), (3, 1));
    for px in [[0.2_f32, 0.5, 0.1], [0.9, 0.05, 0.4], [1.2, -0.1, 0.0]] {
        let out = apply_one(&s, &px);
        let want = bw_mix(px, &t.bw);
        assert!(
            (out[0] - want).abs() <= 1e-6,
            "{px:?}: {} against {want}",
            out[0]
        );
    }
}

#[test]
fn toning_on_a_colour_scan_needs_bw() {
    let mut t = Tone::default();
    t.toning.on = true;
    t.toning.highlights.hue = 210.0;
    t.toning.highlights.strength = 80.0;
    // Toning alone on a colour photo: skipped (B9, call C2).
    assert!(t.is_identity(false));
    assert_eq!(t.output_channels(3), 3);

    // With saturation also set, the stage runs, and toning still doesn't.
    let mut with_saturation = t.clone();
    with_saturation.saturation.saturation = 30.0;
    let mut saturation_only = Tone::default();
    saturation_only.saturation.saturation = 30.0;
    let a = stage(&with_saturation, 3);
    let b = stage(&saturation_only, 3);
    assert_eq!(a.out_channels(), 3);
    let px = [0.3_f32, 0.2, 0.1];
    assert_eq!(apply_one(&a, &px), apply_one(&b, &px));

    // With black-and-white on, toning counts and gives three channels.
    t.bw.on = true;
    assert!(!t.is_identity(false));
    assert_eq!(t.output_channels(3), 3);
    let s = stage(&t, 3);
    assert_eq!(s.out_channels(), 3);
    let out = apply_one(&s, &px);
    let want = tone_grey(bw_mix(px, &t.bw), &t.toning);
    for c in 0..3 {
        assert!((out[c] - want[c]).abs() <= 1e-6, "{out:?} against {want:?}");
    }
    assert!(out[2] > out[0], "cyanotype is cool: {out:?}");
}

#[test]
fn trace_points_at_each_tool() {
    let mut t = Tone::default();
    t.balance.temperature = 30.0;
    t.levels.master = lv(0.1, 0.9, 2.0, 0.0, 1.0);
    t.curves.master = curve(&[[0.0, 0.0], [0.25, 0.15], [0.75, 0.85], [1.0, 1.0]]);
    let s = stage(&t, 3);
    let gains = balance_gains(&t.balance);
    for px in [[0.2_f32, 0.3, 0.4], [0.05, 0.6, 0.01], [0.8, 0.8, 0.8]] {
        let tr = s.trace(&px);
        let out = apply_one(&s, &px);
        for c in 0..3 {
            let enc = encode_f64(f64::from(px[c]) * f64::from(gains[c]));
            assert!((f64::from(tr.levels_in[c]) - enc).abs() <= 1e-6, "{tr:?}");
            let lev = levels_f64(&t.levels.master, enc);
            assert!((f64::from(tr.curves_in[c]) - lev).abs() <= 1e-6, "{tr:?}");
            let fin = encode_f64(f64::from(out[c]));
            assert!(
                (f64::from(tr.out[c]) - fin).abs() <= 1e-5,
                "{tr:?} against {out:?}"
            );
            let curved = f64::from(t.curves.master.eval(lev as f32));
            assert!((f64::from(tr.out[c]) - curved).abs() <= 1e-6, "{tr:?}");
        }
    }

    // Levels not counting: Curves' input is Levels' input.
    let mut curves_only = t.clone();
    curves_only.levels.master = LevelsChannel::default();
    let tr = stage(&curves_only, 3).trace(&[0.2, 0.3, 0.4]);
    assert_eq!(tr.curves_in, tr.levels_in);

    // A grey pixel gives its value in all three places.
    let tr = stage(&t, 1).trace(&[0.3]);
    for v in [tr.levels_in, tr.curves_in, tr.out] {
        assert_eq!(v, [v[0]; 3]);
    }
    assert!((f64::from(tr.levels_in[0]) - encode_f64(0.3_f32.into())).abs() <= 1e-6);

    // Black-and-white: the one output channel in all three.
    let mut bw = t.clone();
    bw.bw.on = true;
    let s = stage(&bw, 3);
    let tr = s.trace(&[0.2, 0.3, 0.4]);
    let out = apply_one(&s, &[0.2, 0.3, 0.4]);
    assert_eq!(tr.out, [tr.out[0]; 3]);
    assert!((f64::from(tr.out[0]) - encode_f64(f64::from(out[0]))).abs() <= 1e-5);
}

#[test]
fn balance_alone_does_not_clip() {
    let mut t = Tone::default();
    t.balance.temperature = 50.0;
    t.balance.tint = -30.0;
    let gains = balance_gains(&t.balance);
    let s = stage(&t, 3);
    assert_eq!(s.out_channels(), 3);
    for px in [[1.5_f32, -0.2, 0.7], [-1.0, 2.5, 3.0], [1.2, 1.0, -1e-4]] {
        let out = apply_one(&s, &px);
        for c in 0..3 {
            let want = f64::from(px[c]) * f64::from(gains[c]);
            let got = f64::from(out[c]);
            assert!(
                (got - want).abs() <= 1e-6 * want.abs().max(1.0),
                "{px:?}: {out:?}"
            );
        }
        assert!(
            out.iter().any(|&v| v > 1.0) && out.iter().any(|&v| v < 0.0),
            "{out:?}"
        );
    }
}

/// Task 6's odd values: not a number, the infinities, the largest f32s,
/// huge values, minus zero and values below the smallest normal f32.
const ODD: [f32; 10] = [
    f32::NAN,
    f32::INFINITY,
    f32::NEG_INFINITY,
    f32::MAX,
    -f32::MAX,
    1e30,
    -1e30,
    -0.0,
    1e-45,
    f32::MIN_POSITIVE / 2.0,
];

#[test]
fn apply_and_trace_take_any_value() {
    let tiny = |v: f32| v == 0.0 || v.abs() < f32::MIN_POSITIVE;
    let mut colour: Vec<[f32; 3]> = vec![[0.2, 0.4, 0.6]];
    for &odd in &ODD {
        colour.extend([[odd, 0.3, 0.5], [0.2, odd, 0.7], [0.6, 0.1, odd], [odd; 3]]);
        for &other in &ODD {
            colour.push([odd, other, 0.4]);
        }
    }
    for (name, tone) in ten_tones() {
        for channels in [3_u8, 1] {
            let Some(s) = ToneStage::new(&tone, channels) else {
                continue;
            };
            let (inc, outc) = (usize::from(channels), usize::from(s.out_channels()));
            let pixels: Vec<Vec<f32>> = colour.iter().map(|p| p[..inc].to_vec()).collect();
            let src: Vec<f32> = pixels.concat();
            let mut dst = vec![0.0_f32; pixels.len() * outc];
            s.apply(&src, &mut dst);
            for (px, out) in pixels.iter().zip(dst.chunks_exact(outc)) {
                // One pixel at a time gives the same: odd values never spill
                // into their neighbours.
                let alone = apply_one(&s, px);
                let same = alone
                    .iter()
                    .zip(out)
                    .all(|(a, b)| a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()));
                assert!(
                    same,
                    "{name}, {channels}: {px:?} gives {alone:?} and {out:?}"
                );
                // Ordinary, zero and below-normal values stay finite.
                if px
                    .iter()
                    .all(|&v| tiny(v) || (v.is_normal() && v.abs() < 2.0))
                {
                    assert!(
                        out.iter().all(|v| v.is_finite()),
                        "{name}: {px:?} gives {out:?}"
                    );
                }
                let traced = s.trace(px);
                if px.iter().all(|&v| v.is_finite() && v.abs() < 2.0) {
                    let all = [traced.levels_in, traced.curves_in, traced.out];
                    assert!(
                        all.iter().flatten().all(|v| v.is_finite()),
                        "{name}: {traced:?}"
                    );
                }
            }
            // A pixel too short for the stage: its missing channels are NaN.
            let _ = s.trace(&[]);
        }
    }
}

/// The stage's saturation and vibrance come from the `Encoding` tables
/// (the speed work of 26 November): with saturation and vibrance alone,
/// each pixel is the tables' encode then `SaturationPlan::apply_with_tables`,
/// bit for bit, and not the exact plan's result.
#[test]
fn the_stage_takes_saturation_from_the_tables() {
    let tables = pe_engine::encode::Encoding::get();
    let mut tone = Tone::default();
    tone.saturation.saturation = 25.0;
    tone.saturation.vibrance = 15.0;
    let stage = ToneStage::new(&tone, 3).expect("saturation counts");
    let plan = pe_engine::SaturationPlan::new(&tone.saturation).expect("saturation counts");
    let n = 24;
    let at = |i: usize| i as f32 / (n - 1) as f32;
    let mut differs_from_exact = 0;
    for r in 0..n {
        for g in 0..n {
            for b in 0..n {
                let px = [at(r), at(g), at(b)];
                let mut out = [0.0_f32; 3];
                stage.apply(&px, &mut out);
                let enc = px.map(|v| tables.encode(v));
                let want = plan.apply_with_tables(tables, enc);
                assert_eq!(out.map(f32::to_bits), want.map(f32::to_bits), "{px:?}");
                if plan.apply(enc) != want {
                    differs_from_exact += 1;
                }
            }
        }
    }
    // The tables are really in use: their result is not the exact one.
    assert!(differs_from_exact > 0);
}
