//! The conversion eyedroppers' maths (stage 3, Task 11): the black and
//! white points set from a sample, the film base pick, and the refusals.
//! The session's rules about late samples are in `image_tools.rs`.

#![allow(clippy::unwrap_used)]

use pe_app::tools::{
    BLACK_NOT_DARKER, CLEARER_THAN_BASE, ConversionDropper, NO_CHANGE, NO_CONVERSION, NOT_BORDER,
    SampleOutcome, ScannerSample, WHITE_NOT_LIGHTER, conversion_end, handle_conversion_sample,
    pick_base,
};
use pe_engine::{BaseFrom, Conversion, ConversionPlan, ConversionTrace, MIN_SPAN};

const BASE: [f32; 3] = [0.3, 0.15, 0.056];

/// A conversion on `BASE` with every black at `black` and white at `white`.
fn conv(black: f32, white: f32) -> Conversion {
    let c = Conversion {
        shadows: [black; 3],
        highlights: [white; 3],
        ..Conversion::neutral(BASE, BaseFrom::Border)
    };
    assert!(c.validate().is_ok(), "{c:?}");
    c
}

fn trace_of(c: &Conversion, scanner: [f32; 3], channels: u8) -> ConversionTrace {
    ConversionPlan::new(c, channels).unwrap().trace(&scanner)
}

/// The scanner value of each channel that sits `density` above its base.
fn at_density(base: [f32; 3], density: [f64; 3]) -> [f32; 3] {
    std::array::from_fn(|c| (f64::from(base[c]) * 10f64.powf(-density[c])) as f32)
}

fn pick(
    c: &mut Conversion,
    which: ConversionDropper,
    scanner: [f32; 3],
) -> Result<(), &'static str> {
    let trace = trace_of(c, scanner, 3);
    conversion_end(c, which, &trace, 3)
}

#[test]
fn the_black_eyedropper_makes_the_sample_black() {
    for span in [MIN_SPAN, 0.5, 2.0] {
        for contrast_and_exposure in [(0.0, 0.0), (40.0, 1.0)] {
            let sample = at_density(BASE, [1.0, 1.2, 0.9]);
            let mut c = conv(0.1, 1.0 + span);
            // The white points sit a span above the sample's density.
            let before = trace_of(&c, sample, 3);
            for ch in 0..3 {
                c.highlights[ch] = before.density[ch] as f32 + span;
            }
            c.shadow_balance = [10.0, -20.0, 5.0];
            c.highlight_balance = [-5.0, 0.0, 12.0];
            for ch in 0..3 {
                c.highlights[ch] =
                    before.density[ch] as f32 + span - c.highlight_balance[ch] / 500.0;
            }
            assert!(c.validate().is_ok(), "{c:?}");
            let kept_white = c.highlights;
            pick(&mut c, ConversionDropper::Black, sample).unwrap();
            assert!(c.validate().is_ok(), "{c:?}");
            c.contrast = contrast_and_exposure.0;
            c.exposure = contrast_and_exposure.1;
            let after = trace_of(&c, sample, 3);
            for ch in 0..3 {
                assert!(
                    after.t[ch].abs() < 1e-5,
                    "span {span} ch {ch}: t {}",
                    after.t[ch]
                );
            }
            if contrast_and_exposure == (0.0, 0.0) {
                for ch in 0..3 {
                    assert!(after.out[ch].abs() < 1e-5, "{:?}", after.out);
                }
            }
            // The balances and the white points are as they were.
            assert_eq!(c.shadow_balance, [10.0, -20.0, 5.0]);
            assert_eq!(c.highlights, kept_white, "the white points");
            assert_eq!(c.highlight_balance, [-5.0, 0.0, 12.0]);
        }
    }
}

#[test]
fn the_white_eyedropper_makes_the_sample_white() {
    for span in [MIN_SPAN, 0.5, 2.0] {
        for exposure in [0.0f32, -3.0, 3.0] {
            let sample = at_density(BASE, [2.6, 2.7, 2.5]);
            let mut c = conv(0.1, 3.0);
            let before = trace_of(&c, sample, 3);
            c.shadow_balance = [10.0, -20.0, 5.0];
            for ch in 0..3 {
                c.shadows[ch] = before.density[ch] as f32 - span - c.shadow_balance[ch] / 500.0;
            }
            assert!(c.validate().is_ok(), "{c:?}");
            let kept_black = c.shadows;
            pick(&mut c, ConversionDropper::White, sample).unwrap();
            assert!(c.validate().is_ok(), "{c:?}");
            assert_eq!(c.shadows, kept_black, "the black points");
            assert_eq!(c.highlight_balance, [0.0; 3]);
            c.exposure = exposure;
            let after = trace_of(&c, sample, 3);
            for ch in 0..3 {
                assert!(
                    (after.t[ch] - 1.0).abs() < 1e-5,
                    "span {span} t {}",
                    after.t[ch]
                );
            }
            let want = f64::from(exposure).exp2() as f32;
            for ch in 0..3 {
                assert!(
                    // The working-space matrix's rows sum to 1 only within about
                    // 2e-5 (the engine's, not the pick's): `t` above is the exact check.
                    (after.out[ch] - want).abs() < 5e-5 * want.max(1.0),
                    "exposure {exposure}: {:?} want {want}",
                    after.out
                );
            }
            assert_eq!(c.shadow_balance, [10.0, -20.0, 5.0]);
        }
    }
}

#[test]
fn an_end_that_cant_be_set_is_refused() {
    // Black: not darker than the white less a span.
    let mut c = conv(0.1, 1.0);
    let before = c.clone();
    let sample = at_density(BASE, [1.0, 1.0, 1.0]); // density 1.0 = the white
    assert_eq!(
        pick(&mut c, ConversionDropper::Black, sample),
        Err(BLACK_NOT_DARKER)
    );
    assert_eq!(c, before, "nothing changed");
    let denser = at_density(BASE, [1.5, 1.5, 1.5]);
    assert_eq!(
        pick(&mut c, ConversionDropper::Black, denser),
        Err(BLACK_NOT_DARKER)
    );
    assert_eq!(c, before);

    // White: not lighter than the black plus a span.
    let mut c = conv(0.5, 2.0);
    let before = c.clone();
    let lighter = at_density(BASE, [0.5, 0.5, 0.5]);
    assert_eq!(
        pick(&mut c, ConversionDropper::White, lighter),
        Err(WHITE_NOT_LIGHTER)
    );
    assert_eq!(c, before);
    let mid = at_density(BASE, [0.52, 0.52, 0.52]);
    assert_eq!(
        pick(&mut c, ConversionDropper::White, mid),
        Err(WHITE_NOT_LIGHTER)
    );
    assert_eq!(c, before);

    // Black: clearer than the film base.
    let mut c = conv(0.1, 2.0);
    let before = c.clone();
    let clearer = [0.5, 0.3, 0.1];
    assert_eq!(
        pick(&mut c, ConversionDropper::Black, clearer),
        Err(CLEARER_THAN_BASE)
    );
    assert_eq!(c, before);
    // ... and one channel alone is enough.
    let one = [0.2, 0.3, 0.04];
    assert_eq!(
        pick(&mut c, ConversionDropper::Black, one),
        Err(CLEARER_THAN_BASE)
    );
    assert_eq!(c, before);
}

#[test]
fn a_black_sample_clearer_than_the_base_through_a_balance_is_refused() {
    // A balance of +100 puts 0.2 on the stored black: a sample 0.1 above
    // the base would need a stored black below zero.
    let mut c = conv(0.3, 2.0);
    c.shadow_balance = [100.0; 3];
    assert!(c.validate().is_ok());
    let before = c.clone();
    let sample = at_density(BASE, [0.1, 0.1, 0.1]);
    assert_eq!(
        pick(&mut c, ConversionDropper::Black, sample),
        Err(CLEARER_THAN_BASE)
    );
    assert_eq!(c, before);
}

#[test]
fn conversion_eyedroppers_at_the_extremes_stay_valid() {
    let half = |a: f32, b: f32| (a + b) / 2.0;
    let cases: Vec<(&str, [f32; 3])> = vec![
        ("a black pixel", [0.0; 3]),
        ("a pixel brighter than the base", [0.9, 0.9, 0.9]),
        ("a pixel equal to the base", BASE),
        ("the holder's opaque edge", [1.0e-5; 3]),
        (
            "a patch half dark and half light",
            [half(0.02, 0.3), half(0.01, 0.15), half(0.003, 0.056)],
        ),
        ("one channel dark", [0.3, 0.15, 1.0e-4]),
    ];
    for gray in [false, true] {
        for (name, scanner) in &cases {
            for which in [ConversionDropper::Black, ConversionDropper::White] {
                for start in [conv(0.1, 2.0), conv(0.5, 1.0), conv(0.0, 0.05)] {
                    let channels = if gray { 1u8 } else { 3 };
                    let mut c = if gray {
                        Conversion {
                            base: [BASE[0]; 3],
                            ..start.clone()
                        }
                    } else {
                        start.clone()
                    };
                    c.make_valid();
                    let scanner = if gray {
                        [scanner[0], 0.0, 0.0]
                    } else {
                        *scanner
                    };
                    let trace = trace_of(&c, scanner, channels);
                    let before = c.clone();
                    match conversion_end(&mut c, which, &trace, usize::from(channels)) {
                        Ok(()) => {
                            assert!(c.validate().is_ok(), "{name} {which:?} gray {gray}: {c:?}")
                        }
                        Err(why) => {
                            assert!(!why.is_empty(), "{name}: a refusal says why");
                            assert_eq!(c, before, "{name}: a refusal changes nothing");
                        }
                    }
                    if gray && c != before {
                        // The grey scan's three channels stay alike.
                        assert_eq!(c.shadows[0], c.shadows[1]);
                        assert_eq!(c.highlights[0], c.highlights[2]);
                    }
                }
            }
        }
    }
}

#[test]
fn a_white_pick_on_a_black_pixel_stays_valid() {
    // The densest value any input reaches: the white sits at the reach and
    // f32 rounding must not tip it past.
    for base in [[0.3, 0.15, 0.056], [1.0, 1.0, 1.0], [0.97, 0.5, 0.0123]] {
        let mut c = Conversion::neutral(base, BaseFrom::Border);
        let scanner = [0.0f32; 3];
        let trace = trace_of(&c, scanner, 3);
        let result = conversion_end(&mut c, ConversionDropper::White, &trace, 3);
        assert!(result.is_ok(), "{base:?}: {result:?}");
        assert!(c.validate().is_ok(), "{base:?}: {c:?}");
    }
}

#[test]
fn an_eyedropper_point_survives_save_and_reopen() {
    let sample = at_density(BASE, [0.9, 1.1, 0.8]);
    for which in [ConversionDropper::Black, ConversionDropper::White] {
        let mut c = conv(0.3, 2.0);
        c.shadow_balance = [10.0, -20.0, 5.0];
        pick(&mut c, which, sample).unwrap();
        let text = serde_json::to_string(&c).unwrap();
        let back: Conversion = serde_json::from_str(&text).unwrap();
        assert!(back.validate().is_ok(), "{back:?}");
        assert_eq!(back, c, "{which:?}");
        let mut again = back.clone();
        again.make_valid();
        assert_eq!(again, back, "make_valid moves nothing");
    }
}

fn scanner_sample(scanner: [f32; 3], median: Option<[f32; 3]>) -> ScannerSample {
    ScannerSample {
        scanner,
        conversion: None,
        median,
    }
}

#[test]
fn the_base_pick_sets_the_base_and_says_picked() {
    let mut c = conv(0.1, 2.0);
    let picked = [0.31, 0.16, 0.06];
    pick_base(&mut c, &scanner_sample(picked, Some([0.05, 0.02, 0.01])), 3).unwrap();
    assert_eq!(c.base, picked);
    assert_eq!(c.base_from, BaseFrom::Picked);
    assert!(c.validate().is_ok());
    // A grey scan: the one channel, widened.
    let mut g = Conversion::neutral([0.3; 3], BaseFrom::Border);
    pick_base(
        &mut g,
        &scanner_sample([0.4, 0.0, 0.0], Some([0.1, 0.1, 0.1])),
        1,
    )
    .unwrap();
    assert_eq!(g.base, [0.4; 3]);
}

#[test]
fn the_base_eyedropper_refuses_the_picture() {
    let mut c = conv(0.1, 2.0);
    let before = c.clone();
    let median = [0.2, 0.1, 0.04];
    // Darker than the median in one channel is enough.
    for dark in [[0.1, 0.1, 0.04], [0.2, 0.1, 0.03], [0.0; 3]] {
        let said = pick_base(&mut c, &scanner_sample(dark, Some(median)), 3);
        assert_eq!(said, Err(NOT_BORDER), "{dark:?}");
        assert_eq!(c, before);
    }
    // No median to judge by: not picked either.
    assert!(pick_base(&mut c, &scanner_sample([0.3; 3], None), 3).is_err());
    assert_eq!(c, before);
    // Exactly the median passes.
    assert!(pick_base(&mut c, &scanner_sample(median, Some(median)), 3).is_ok());
}

/// A pick that would change nothing says so (it used to end silently).
#[test]
fn a_pick_that_changes_nothing_says_so() {
    let median = [0.05, 0.02, 0.01];
    let picked = [0.31, 0.16, 0.06];
    let mut doc = pe_engine::EditDoc {
        conversion: Some(conv(0.1, 2.0)),
        ..Default::default()
    };
    let sample = || scanner_sample(picked, Some(median));
    // The first pick changes the base: an edit.
    assert!(matches!(
        handle_conversion_sample(&doc, false, ConversionDropper::Base, sample()),
        SampleOutcome::Edit(_)
    ));
    // The same pick again, on the conversion it made: nothing to change.
    pick_base(doc.conversion.as_mut().unwrap(), &sample(), 3).unwrap();
    match handle_conversion_sample(&doc, false, ConversionDropper::Base, sample()) {
        SampleOutcome::Message(said) => assert_eq!(said, NO_CHANGE),
        _ => panic!("it ended without a word"),
    }
    // No conversion to change at all.
    let bare = pe_engine::EditDoc::default();
    match handle_conversion_sample(&bare, false, ConversionDropper::Base, sample()) {
        SampleOutcome::Message(said) => assert_eq!(said, NO_CONVERSION),
        _ => panic!("it ended without a word"),
    }
}
