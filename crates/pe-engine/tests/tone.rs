//! Tone settings in the edit document (Task 3): their stored form, the
//! rules every stored tone keeps (`Tone::validate`), and `Tone::make_valid`,
//! which every edit passes through.

#![allow(clippy::unwrap_used)]

use pe_engine::{Curve, LevelsChannel, MAX_CURVE_POINTS, Tone};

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
