//! The conversion's stored settings: the rules `validate` keeps, and
//! `make_valid`, which brings any values to the nearest ones that keep them.
//! Also the trim. (The edits file's use of both is in `pe-sidecar`'s tests.)

#![allow(clippy::unwrap_used)]

use pe_engine::{
    BASE_MIN, BaseFrom, Conversion, ConversionError, DENSITY_MAX, MIN_SPAN, REACH_SLACK, RECIPE,
    Trim, V_FLOOR,
};

/// A small fixed-seed generator (splitmix64); the workspace has no `rand`.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// 0 up to, not including, 1.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Mostly −1e6..1e6, sometimes `NaN` or an infinity.
    fn wild(&mut self) -> f32 {
        match self.next() % 12 {
            0 => f32::NAN,
            1 => f32::INFINITY,
            2 => f32::NEG_INFINITY,
            3 => 0.0,
            _ => ((self.unit() * 2.0 - 1.0) * 1.0e6) as f32,
        }
    }

    /// A base, from `BASE_MIN` to 1 evenly by decade, or wild.
    fn base(&mut self) -> f32 {
        match self.next() % 6 {
            0 => self.wild(),
            1 => BASE_MIN,
            _ => 10f64.powf(-4.0 * self.unit()) as f32,
        }
    }
}

fn wild_conversion(rng: &mut Rng) -> Conversion {
    let mut c = Conversion {
        recipe: (rng.next() % 4) as u8,
        on: rng.next().is_multiple_of(2),
        ..Conversion::default()
    };
    for i in 0..3 {
        c.base[i] = rng.base();
        c.shadows[i] = rng.wild();
        c.highlights[i] = rng.wild();
        c.shadow_balance[i] = rng.wild();
        c.highlight_balance[i] = rng.wild();
    }
    c.exposure = rng.wild();
    c.contrast = rng.wild();
    c
}

#[test]
fn make_valid_makes_every_conversion_valid() {
    let mut rng = Rng(0x5EED_0002);
    for n in 0..10_000 {
        let mut c = wild_conversion(&mut rng);
        let before = format!("{c:?}");
        c.make_valid();
        if let Err(e) = c.validate() {
            panic!("case {n}: {e}\nfrom {before}\nto {c:?}");
        }
        let once = c.clone();
        c.make_valid();
        assert_eq!(c, once, "case {n}: twice is not once");
    }
}

/// Conversions at the edges of what `validate` accepts, on every field.
fn edge_conversions() -> Vec<(&'static str, Conversion)> {
    let reach = |c: &Conversion| c.reachable_density(0);
    // The largest f32 white (no balance) the reach allows.
    let at_reach = |base: f32| {
        let mut c = Conversion {
            base: [base; 3],
            ..Conversion::default()
        };
        let mut white = c.reachable_density(0) as f32;
        while f64::from(white) > c.reachable_density(0) {
            white = white.next_down();
        }
        while f64::from(white.next_up()) <= c.reachable_density(0) {
            white = white.next_up();
        }
        c.highlights = [white; 3];
        c
    };
    let mut out: Vec<(&str, Conversion)> = vec![
        ("default", Conversion::default()),
        ("base at the least", at_reach(BASE_MIN)),
        ("base 1 at its reach", at_reach(1.0)),
        (
            "base a half step over 1",
            Conversion {
                base: [1.00004; 3],
                ..Conversion::default()
            },
        ),
        (
            "base a half step under the least",
            Conversion {
                base: [0.000_06; 3],
                highlights: [0.5; 3],
                ..Conversion::default()
            },
        ),
        (
            "black at the most",
            Conversion {
                shadows: [DENSITY_MAX; 3],
                highlights: [DENSITY_MAX + 0.5; 3],
                ..Conversion::default()
            },
        ),
        (
            "black at zero",
            Conversion {
                shadows: [0.0; 3],
                ..Conversion::default()
            },
        ),
        (
            "black a half step below zero",
            Conversion {
                shadows: [0.0; 3],
                shadow_balance: [-0.2; 3],
                ..Conversion::default()
            },
        ),
        (
            "span a half step short",
            Conversion {
                shadows: [0.1; 3],
                highlights: [0.1 + MIN_SPAN - 0.000_4; 3],
                ..Conversion::default()
            },
        ),
        (
            "span exactly",
            Conversion {
                shadows: [0.1; 3],
                highlights: [0.1 + MIN_SPAN; 3],
                ..Conversion::default()
            },
        ),
        (
            "balances at the extremes",
            Conversion {
                shadow_balance: [100.0, -100.0, 100.0],
                highlight_balance: [-100.0, 100.0, -100.0],
                shadows: [0.3, 0.3, 0.3],
                highlights: [1.5, 1.5, 1.5],
                ..Conversion::default()
            },
        ),
        (
            "exposure and contrast at the extremes",
            Conversion {
                exposure: 3.0,
                contrast: -100.0,
                ..Conversion::default()
            },
        ),
        (
            "exposure and contrast at the other extremes",
            Conversion {
                exposure: -3.0,
                contrast: 100.0,
                ..Conversion::default()
            },
        ),
        (
            "off",
            Conversion {
                on: false,
                ..Conversion::default()
            },
        ),
    ];
    let c = at_reach(0.25);
    assert!(f64::from(c.highlights[0]) <= reach(&c));
    out.push(("base 0.25 at its reach", c));
    // The white at its reach with the balance moving it either way.
    for balance in [-100.0_f32, 100.0] {
        let mut c = Conversion {
            base: [0.01; 3],
            highlight_balance: [balance; 3],
            ..Conversion::default()
        };
        c.highlights = [(c.reachable_density(0) - f64::from(balance) / 100.0 * 0.2) as f32; 3];
        while c.effective_ends(0).1 > c.reachable_density(0) {
            c.highlights = [c.highlights[0].next_down(); 3];
        }
        while {
            let mut up = c.clone();
            up.highlights = [c.highlights[0].next_up(); 3];
            up.effective_ends(0).1 <= up.reachable_density(0)
        } {
            c.highlights = [c.highlights[0].next_up(); 3];
        }
        out.push((
            if balance < 0.0 {
                "white at its reach, balance -100"
            } else {
                "white at its reach, balance 100"
            },
            c,
        ));
    }
    out
}

#[test]
fn make_valid_leaves_valid_values_alone() {
    for (what, c) in edge_conversions() {
        c.validate().unwrap_or_else(|e| panic!("{what}: {e}"));
        let mut made = c.clone();
        made.make_valid();
        assert_eq!(made, c, "{what}: changed");
        made.make_valid();
        assert_eq!(made, c, "{what}: changed the second time");
    }
}

#[test]
fn values_just_outside_the_edges_are_refused_and_pulled_in() {
    let mut cases: Vec<(&str, Conversion)> = Vec::new();
    for (what, edit) in [
        (
            "base under the least",
            (|c: &mut Conversion| c.base[1] = 0.000_04) as fn(&mut Conversion),
        ),
        ("base over 1", |c| c.base[2] = 1.000_06),
        ("black over the most", |c| c.shadows[0] = 4.01),
        ("black below zero", |c| {
            c.shadows[0] = 0.0;
            c.shadow_balance[0] = -50.0;
        }),
        ("span too short", |c| c.highlights[1] = c.shadows[1] + 0.04),
        ("white under black", |c| c.highlights[1] = 0.0),
        ("exposure", |c| c.exposure = 3.01),
        ("contrast", |c| c.contrast = -100.5),
        ("balance", |c| c.highlight_balance[2] = 100.5),
    ] {
        let mut c = Conversion::default();
        edit(&mut c);
        cases.push((what, c));
    }
    for (what, c) in cases {
        assert!(c.validate().is_err(), "{what}");
        let mut made = c;
        made.make_valid();
        made.validate().unwrap_or_else(|e| panic!("{what}: {e}"));
    }
}

#[test]
fn reachability_is_exact_not_on_the_read_grid() {
    // The reviewer's case: the white rounds to the same 0.001 cell as the
    // reach (1.1175033) but lies past it.
    let case = |balance: f32| Conversion {
        base: [1.0e-4_f32; 3],
        shadows: [0.1; 3],
        highlights: [1.1179_f32; 3],
        highlight_balance: [balance; 3],
        ..Conversion::default()
    };
    let reaches = |c: &Conversion| {
        (0..3).all(|ch| {
            let (lo, hi) = c.effective_ends(ch);
            // The densest input, a value of V_FLOOR.
            let d = f64::from(c.base[ch]).log10() - V_FLOOR.log10();
            (d - lo) / (hi - lo) >= 1.0
        })
    };
    for balance in [0.0, 100.0, -100.0] {
        let mut c = case(balance);
        if balance != 0.0 {
            // Put the white just past the reach with this balance.
            let past = c.reachable_density(0) + 0.0003 - f64::from(balance) / 100.0 * 0.2;
            c.highlights = [past as f32; 3];
        }
        assert!(
            matches!(c.validate(), Err(ConversionError::Unreachable { .. })),
            "balance {balance}: {:?}",
            c.validate()
        );
        assert!(!reaches(&c), "balance {balance}");
        c.make_valid();
        c.validate().unwrap();
        assert!(reaches(&c), "balance {balance}: nothing reaches white");
        // The largest: one f32 more would be past it.
        for ch in 0..3 {
            let mut up = c.clone();
            up.highlights[ch] = up.highlights[ch].next_up();
            assert!(up.effective_ends(ch).1 > up.reachable_density(ch));
        }
    }
}

/// A conversion whose white (no balance on the black) lies `past` above the
/// reach, found by searching bases and balances: the white's f32 steps are
/// far coarser than the slack. `past` is in `(lo, hi]`.
fn white_past_reach(lo: f64, hi: f64) -> Conversion {
    let mut rng = Rng(0x5EAC_4001);
    for _ in 0..40_000_000 {
        let base = 10f64.powf(-4.0 * rng.unit()) as f32;
        let balance = ((rng.unit() * 2.0 - 1.0) * 100.0) as f32;
        let mut c = Conversion {
            base: [base; 3],
            highlight_balance: [balance; 3],
            ..Conversion::default()
        };
        let reach = c.reachable_density(0);
        c.highlights = [(reach - f64::from(balance) / 100.0 * 0.2) as f32; 3];
        for _ in 0..3 {
            let past = c.effective_ends(0).1 - reach;
            if past > lo && past <= hi {
                return c;
            }
            c.highlights = [c.highlights[0].next_up(); 3];
        }
    }
    panic!("no white found between {lo} and {hi} past the reach");
}

#[test]
fn reach_is_read_with_a_tiny_margin_only() {
    // Platforms' log10 can differ in the last bit: a white that far past the
    // reach is still read.
    let c = white_past_reach(2.0e-13, 8.0e-13);
    assert!(c.effective_ends(0).1 > c.reachable_density(0));
    c.validate().unwrap();
    // `make_valid` leaves what `validate` accepts alone.
    let mut made = c.clone();
    made.make_valid();
    assert_eq!(made, c);
    // 1e-9 past is refused, and pulled in strictly.
    let c = white_past_reach(1.0e-9, 1.0e-8);
    assert!(matches!(
        c.validate(),
        Err(ConversionError::Unreachable { .. })
    ));
    let mut made = c;
    made.make_valid();
    made.validate().unwrap();
    for ch in 0..3 {
        assert!(made.effective_ends(ch).1 <= made.reachable_density(ch));
    }
    let once = made.clone();
    made.make_valid();
    assert_eq!(made, once);
    const { assert!(REACH_SLACK <= 1.0e-12) };
}

#[test]
fn a_newer_recipe_is_newer_and_recipe_0_is_invalid() {
    let newer = Conversion {
        recipe: RECIPE + 1,
        ..Conversion::default()
    };
    assert_eq!(newer.validate(), Err(ConversionError::Newer));
    // Newer is said before anything else is looked at.
    let newer_and_wrong = Conversion {
        recipe: 200,
        base: [0.0; 3],
        ..Conversion::default()
    };
    assert_eq!(newer_and_wrong.validate(), Err(ConversionError::Newer));
    let zero = Conversion {
        recipe: 0,
        ..Conversion::default()
    };
    assert!(matches!(
        zero.validate(),
        Err(ConversionError::OutOfRange { .. })
    ));
}

#[test]
fn conversion_validate_refuses_nan() {
    type Poke = fn(&mut Conversion);
    let pokes: [(&str, Poke); 9] = [
        ("base", |c| c.base[1] = f32::NAN),
        ("shadows", |c| c.shadows[2] = f32::NAN),
        ("highlights", |c| c.highlights[0] = f32::NAN),
        ("shadow balance", |c| c.shadow_balance[0] = f32::NAN),
        ("highlight balance", |c| c.highlight_balance[1] = f32::NAN),
        ("exposure", |c| c.exposure = f32::NAN),
        ("contrast", |c| c.contrast = f32::NAN),
        ("base infinity", |c| c.base[0] = f32::INFINITY),
        ("highlights infinity", |c| c.highlights[2] = f32::INFINITY),
    ];
    for (what, poke) in pokes {
        let mut c = Conversion::default();
        poke(&mut c);
        assert!(
            matches!(c.validate(), Err(ConversionError::NotANumber { .. })),
            "{what}: {:?}",
            c.validate()
        );
    }
}

#[test]
fn neutral_is_valid_on_every_base() {
    for step in 0..=4000 {
        let base = 10f64.powf(-4.0 * f64::from(step) / 4000.0) as f32;
        let base = base.clamp(BASE_MIN, 1.0);
        let c = Conversion::neutral(
            [base, base * 0.9_f32.max(BASE_MIN / base), base],
            BaseFrom::Border,
        );
        c.validate().unwrap_or_else(|e| panic!("base {base}: {e}"));
        assert_eq!(c.base_from, BaseFrom::Border);
    }
    for base in [BASE_MIN, 1.0] {
        let c = Conversion::neutral([base; 3], BaseFrom::Picked);
        c.validate().unwrap();
        assert_eq!(c.base, [base; 3]);
        assert_eq!(c.base_from, BaseFrom::Picked);
    }
    // A base light enough keeps the plain black 0.1 and white 2.0.
    let plain = Conversion::neutral([1.0; 3], BaseFrom::Default);
    assert_eq!(plain, Conversion::default());
}

#[test]
fn an_empty_conversion_reads_as_the_default() {
    let c: Conversion = serde_json::from_str("{}").unwrap();
    assert_eq!(c, Conversion::default());
    assert!(c.on);
    assert_eq!(c.recipe, RECIPE);
    c.validate().unwrap();
}

#[test]
fn every_conversion_the_editor_can_make_is_valid() {
    // The panel's own steps: Exposure -3.0..=3.0 by 0.05; Contrast
    // -100..=100 by 1; each balance -100..=100 by 1, per channel.
    let exposures = (-60..=60).map(|n| n as f32 * 0.05);
    let integers = (-100..=100).map(|n| n as f32);
    for base in [BASE_MIN, 0.003, 0.5, 1.0] {
        for (shadows, highlights) in [(0.0, 0.05), (0.1, 2.0), (4.0, 4.5), (0.1, 6.0)] {
            for exposure in exposures.clone().step_by(6) {
                for contrast in integers.clone().step_by(25) {
                    for sb in integers.clone() {
                        for hb in integers
                            .clone()
                            .filter(|n| (n + 100.0) % 7.0 == 0.0 || *n == 100.0)
                        {
                            let mut c = Conversion {
                                base: [base; 3],
                                shadows: [shadows; 3],
                                highlights: [highlights; 3],
                                shadow_balance: [sb, -sb, sb],
                                highlight_balance: [-hb, hb, hb],
                                exposure,
                                contrast,
                                ..Conversion::default()
                            };
                            c.make_valid();
                            c.validate().unwrap_or_else(|e| {
                                panic!("base {base} sb {sb} hb {hb}: {e}\n{c:?}")
                            });
                            // Values the panel can set stay as set.
                            assert_eq!(c.exposure, exposure);
                            assert_eq!(c.contrast, contrast);
                            assert_eq!(c.shadow_balance, [sb, -sb, sb]);
                            assert_eq!(c.highlight_balance, [-hb, hb, hb]);
                        }
                    }
                }
            }
        }
    }
    // Every step of each balance, alone, in each channel and at both ends of
    // the base range.
    for base in [BASE_MIN, 1.0] {
        for channel in 0..3 {
            for step in integers.clone() {
                for (shadow, white) in [(true, false), (false, true)] {
                    let mut c = Conversion {
                        base: [base; 3],
                        ..Conversion::default()
                    };
                    if shadow {
                        c.shadow_balance[channel] = step;
                    }
                    if white {
                        c.highlight_balance[channel] = step;
                    }
                    let want = c.clone();
                    c.make_valid();
                    c.validate().unwrap_or_else(|e| {
                        panic!("channel {channel} balance {step} (shadow {shadow}): {e}")
                    });
                    assert_eq!(c.shadow_balance, want.shadow_balance);
                    assert_eq!(c.highlight_balance, want.highlight_balance);
                }
            }
        }
    }
    // Every step of each, alone.
    for exposure in exposures {
        let mut c = Conversion {
            exposure,
            ..Conversion::default()
        };
        c.make_valid();
        c.validate().unwrap();
        assert_eq!(c.exposure, exposure);
    }
    for contrast in integers.clone() {
        let mut c = Conversion {
            contrast,
            ..Conversion::default()
        };
        c.make_valid();
        c.validate().unwrap();
        assert_eq!(c.contrast, contrast);
    }
}

// ------------------------------------------------------------------- trim

#[test]
fn trim_validate_checks_the_scan_and_the_least_side() {
    let ok = Trim {
        x0: 10,
        y0: 20,
        x1: 74,
        y1: 84,
    };
    ok.validate(100, 100).unwrap();
    ok.validate(74, 84).unwrap();
    assert!(ok.validate(73, 100).is_err(), "x1 past the width");
    assert!(ok.validate(100, 83).is_err(), "y1 past the height");
    for (what, trim) in [
        (
            "zero size",
            Trim {
                x0: 5,
                y0: 5,
                x1: 5,
                y1: 5,
            },
        ),
        (
            "x0 after x1",
            Trim {
                x0: 90,
                y0: 0,
                x1: 10,
                y1: 90,
            },
        ),
        (
            "y0 after y1",
            Trim {
                x0: 0,
                y0: 90,
                x1: 90,
                y1: 10,
            },
        ),
        (
            "a side of 63",
            Trim {
                x0: 0,
                y0: 0,
                x1: 63,
                y1: 90,
            },
        ),
        (
            "a side of 63 (y)",
            Trim {
                x0: 0,
                y0: 0,
                x1: 90,
                y1: 63,
            },
        ),
    ] {
        assert!(trim.validate(100, 100).is_err(), "{what}");
    }
    let least = Trim {
        x0: 0,
        y0: 0,
        x1: 64,
        y1: 64,
    };
    least.validate(64, 64).unwrap();
    // Nothing wraps near the top of the range.
    let huge = Trim {
        x0: u32::MAX,
        y0: 0,
        x1: 0,
        y1: 100,
    };
    assert!(huge.validate(u32::MAX, u32::MAX).is_err());
}

#[test]
fn trim_make_valid_gives_none_on_a_small_scan() {
    let any = Some(Trim {
        x0: 0,
        y0: 0,
        x1: 63,
        y1: 63,
    });
    assert_eq!(Trim::make_valid(any, 63, 200), None);
    assert_eq!(Trim::make_valid(any, 200, 63), None);
    assert_eq!(
        Trim::make_valid(any, 64, 64),
        Some(Trim {
            x0: 0,
            y0: 0,
            x1: 64,
            y1: 64
        })
    );
    assert_eq!(Trim::make_valid(None, 64, 64), None);
    assert_eq!(Trim::make_valid(None, 10, 10), None);
}

#[test]
fn trim_make_valid_makes_every_trim_valid_and_keeps_valid_ones() {
    let mut rng = Rng(0x0071_214D);
    for n in 0..10_000 {
        let (w, h) = (
            64 + (rng.next() % 300) as u32,
            64 + (rng.next() % 300) as u32,
        );
        let mut any = || (rng.next() % 800) as u32;
        let trim = Trim {
            x0: any(),
            y0: any(),
            x1: any(),
            y1: any(),
        };
        let made = Trim::make_valid(Some(trim), w, h).unwrap();
        made.validate(w, h)
            .unwrap_or_else(|e| panic!("case {n}: {trim:?} in {w}x{h} -> {made:?}: {e}"));
        assert_eq!(Trim::make_valid(Some(made), w, h), Some(made));
        if trim.validate(w, h).is_ok() {
            assert_eq!(made, trim);
        }
    }
    // The extremes of the number range.
    let huge = Trim {
        x0: u32::MAX,
        y0: u32::MAX,
        x1: u32::MAX,
        y1: 0,
    };
    Trim::make_valid(Some(huge), 100, 100)
        .unwrap()
        .validate(100, 100)
        .unwrap();
}
