//! The edit document: film setup from a scan's metadata, the input profile
//! it resolves to, quarter-turn geometry, and its stored form.

#![allow(clippy::unwrap_used)]

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use pe_color::{ColorError, IccProfile};
use pe_engine::{
    BaseFrom, Conversion, EditDoc, EngineError, FilmKind, FilmSetup, Geometry, InputProfileChoice,
    Notice, ScanType, Tone, Trim, classify, resolve_input_profile,
};
use pe_io::{Channels, ScanMeta, SilverFastInfo};

fn meta(icc: Option<&IccProfile>, silverfast: Option<SilverFastInfo>) -> ScanMeta {
    ScanMeta {
        icc: icc.map(|profile| profile.bytes().to_vec()),
        xmp: None,
        silverfast,
        dpi: None,
        software: None,
    }
}

fn silverfast(negative: Option<bool>, gamma: Option<f32>, hdr: Option<bool>) -> SilverFastInfo {
    SilverFastInfo {
        negative,
        gamma,
        hdr_scan: hdr,
        film_type: None,
    }
}

/// What SilverFast writes into a raw negative: `Negative=Yes`, `Gamma=1`.
fn marked(icc: Option<&IccProfile>) -> ScanMeta {
    meta(icc, Some(silverfast(Some(true), Some(1.0), Some(true))))
}

fn setup(scan_type: ScanType, film: FilmKind, souped: bool) -> FilmSetup {
    FilmSetup {
        scan_type,
        film,
        souped,
        ..Default::default()
    }
}

fn doc(scan_type: ScanType, film: FilmKind, input_profile: InputProfileChoice) -> EditDoc {
    EditDoc {
        film: setup(scan_type, film, false),
        input_profile,
        geometry: Geometry::default(),
        tone: Tone::default(),
        ..Default::default()
    }
}

#[test]
fn classify_takes_every_tick_from_the_folder() {
    let plain = meta(None, None);
    let raw_negative = meta(None, Some(silverfast(Some(true), Some(1.0), Some(true))));
    for bits in 0..8u8 {
        let folder = FilmSetup {
            film: FilmKind::Slide,
            souped: bits & 1 != 0,
            redscale: bits & 2 != 0,
            cross_processed: bits & 4 != 0,
            ..Default::default()
        };
        for m in [&plain, &raw_negative] {
            let got = classify(m, Channels::Rgb, Some(&folder));
            assert_eq!(got.souped, folder.souped, "{bits}");
            assert_eq!(got.redscale, folder.redscale, "{bits}");
            assert_eq!(got.cross_processed, folder.cross_processed, "{bits}");
        }
    }
    let none = classify(&plain, Channels::Rgb, None);
    assert!(!none.redscale && !none.cross_processed);
}

#[test]
fn classify_table() {
    let raw_negative = meta(None, Some(silverfast(Some(true), Some(1.0), Some(true))));
    assert_eq!(
        classify(&raw_negative, Channels::Rgb, None),
        setup(ScanType::RawNegative, FilmKind::ColourNegative, false)
    );
    assert_eq!(
        classify(&raw_negative, Channels::Gray, None),
        setup(ScanType::RawNegative, FilmKind::BwNegative, false)
    );

    let raw_positive = meta(None, Some(silverfast(Some(false), Some(1.0), Some(true))));
    assert_eq!(
        classify(&raw_positive, Channels::Rgb, None),
        setup(ScanType::RawPositive, FilmKind::Slide, false)
    );

    let plain = meta(None, None);
    assert_eq!(
        classify(&plain, Channels::Gray, None),
        setup(ScanType::DevelopedPositive, FilmKind::BwNegative, false)
    );
    assert_eq!(
        classify(&plain, Channels::Rgb, None),
        setup(ScanType::DevelopedPositive, FilmKind::ColourNegative, false)
    );

    let folder = setup(ScanType::DevelopedPositive, FilmKind::Slide, true);
    assert_eq!(
        classify(&plain, Channels::Rgb, Some(&folder)),
        setup(ScanType::DevelopedPositive, FilmKind::Slide, true)
    );

    // What the scan itself says wins over the folder's film; only `souped`
    // is taken from the folder.
    assert_eq!(
        classify(&raw_negative, Channels::Rgb, Some(&folder)),
        setup(ScanType::RawNegative, FilmKind::ColourNegative, true)
    );

    // A finished SilverFast scan says only `HDRScan="No"`.
    let finished = meta(None, Some(silverfast(None, None, Some(false))));
    assert_eq!(
        classify(&finished, Channels::Rgb, None),
        setup(ScanType::DevelopedPositive, FilmKind::ColourNegative, false)
    );
    // Gamma 1 alone is not a raw scan, and a negative needs gamma 1.
    let gamma_only = meta(None, Some(silverfast(None, Some(1.0), None)));
    assert_eq!(
        classify(&gamma_only, Channels::Rgb, None).scan_type,
        ScanType::DevelopedPositive
    );
    let negative_only = meta(None, Some(silverfast(Some(true), Some(2.2), Some(true))));
    assert_eq!(
        classify(&negative_only, Channels::Rgb, None).scan_type,
        ScanType::DevelopedPositive
    );
}

#[test]
fn resolve_table() {
    use Channels::{Gray, Rgb};
    use InputProfileChoice as Choice;
    use ScanType::{DevelopedPositive, RawNegative, RawPositive};

    let none = meta(None, None);
    let custom = |profile: &IccProfile| Choice::Custom {
        name: "picked.icc".to_string(),
        icc_base64: STANDARD.encode(profile.bytes()).into(),
    };

    // (what the scan carries, channels, scan type, choice) → (profile, notice)
    let cases: Vec<(
        ScanMeta,
        Channels,
        ScanType,
        Choice,
        IccProfile,
        Option<Notice>,
    )> = vec![
        // Auto: an embedded profile is used as it is, whatever the scan type.
        (
            meta(Some(&IccProfile::prophoto()), None),
            Rgb,
            DevelopedPositive,
            Choice::Auto,
            IccProfile::prophoto(),
            None,
        ),
        // (Except a raw negative: it has no input profile, stage 3. SilverFast's
        // own raw scan says nothing about it; a scan the user marked "Raw
        // negative" by hand, with no raw markers, says it is not marked,
        // decision 201: its Adobe RGB is not read either.)
        (
            marked(Some(&IccProfile::adobe_rgb())),
            Rgb,
            RawNegative,
            Choice::Auto,
            IccProfile::linear_adobe_rgb(),
            None,
        ),
        (
            meta(Some(&IccProfile::adobe_rgb()), None),
            Rgb,
            RawNegative,
            Choice::Auto,
            IccProfile::linear_adobe_rgb(),
            Some(Notice::RawNegativeNotMarked),
        ),
        // A developed scan (SilverFast's gamma 2.2, no negative marker) marked
        // raw negative by hand: the same.
        (
            meta(None, Some(silverfast(Some(true), Some(2.2), Some(false)))),
            Rgb,
            RawNegative,
            Choice::Auto,
            IccProfile::linear_adobe_rgb(),
            Some(Notice::RawNegativeNotMarked),
        ),
        (
            meta(
                Some(&IccProfile::srgb()),
                Some(silverfast(Some(false), Some(2.2), Some(false))),
            ),
            Rgb,
            RawNegative,
            Choice::Auto,
            IccProfile::linear_adobe_rgb(),
            Some(Notice::RawNegativeNotMarked),
        ),
        (
            meta(Some(&IccProfile::linear_gray()), None),
            Gray,
            DevelopedPositive,
            Choice::Auto,
            IccProfile::linear_gray(),
            None,
        ),
        // Auto, no profile: raw negative.
        (
            marked(None),
            Rgb,
            RawNegative,
            Choice::Auto,
            IccProfile::linear_adobe_rgb(),
            None,
        ),
        (
            marked(None),
            Gray,
            RawNegative,
            Choice::Auto,
            IccProfile::linear_gray(),
            None,
        ),
        // A SilverFast raw POSITIVE (Gamma=1, Negative=No, an HDR scan)
        // marked "Raw negative" by hand: recognised as linear raw data, so
        // no non-linear-data warning (decision 201's reviewer note: "not
        // recognised as linear RAW" and "not marked negative" read
        // differently).
        (
            meta(None, Some(silverfast(Some(false), Some(1.0), Some(true)))),
            Rgb,
            RawNegative,
            Choice::Auto,
            IccProfile::linear_adobe_rgb(),
            None,
        ),
        // Gamma=1 alone, no HDR or negative evidence: not recognised.
        (
            meta(None, Some(silverfast(Some(false), Some(1.0), Some(false)))),
            Rgb,
            RawNegative,
            Choice::Auto,
            IccProfile::linear_adobe_rgb(),
            Some(Notice::RawNegativeNotMarked),
        ),
        // Marked raw negative by hand, no markers in the file (decision 201).
        (
            none.clone(),
            Rgb,
            RawNegative,
            Choice::Auto,
            IccProfile::linear_adobe_rgb(),
            Some(Notice::RawNegativeNotMarked),
        ),
        (
            none.clone(),
            Gray,
            RawNegative,
            Choice::Auto,
            IccProfile::linear_gray(),
            Some(Notice::RawNegativeNotMarked),
        ),
        // Auto, no profile: raw positive.
        (
            none.clone(),
            Rgb,
            RawPositive,
            Choice::Auto,
            IccProfile::linear_adobe_rgb(),
            Some(Notice::AssumedLinearAdobeRgb),
        ),
        (
            none.clone(),
            Gray,
            RawPositive,
            Choice::Auto,
            IccProfile::linear_gray(),
            Some(Notice::AssumedLinearAdobeRgb),
        ),
        // Auto, no profile: developed.
        (
            none.clone(),
            Rgb,
            DevelopedPositive,
            Choice::Auto,
            IccProfile::srgb(),
            Some(Notice::AssumedSrgb),
        ),
        (
            none.clone(),
            Gray,
            DevelopedPositive,
            Choice::Auto,
            IccProfile::gray_gamma22(),
            Some(Notice::AssumedGrayGamma22),
        ),
        // An explicit choice is used as it is, with no notice.
        (
            none.clone(),
            Rgb,
            DevelopedPositive,
            Choice::Srgb,
            IccProfile::srgb(),
            None,
        ),
        (
            none.clone(),
            Rgb,
            DevelopedPositive,
            Choice::AdobeRgb,
            IccProfile::adobe_rgb(),
            None,
        ),
        (
            none.clone(),
            Gray,
            DevelopedPositive,
            Choice::GrayGamma22,
            IccProfile::gray_gamma22(),
            None,
        ),
        (
            none.clone(),
            Rgb,
            DevelopedPositive,
            Choice::LinearAdobeRgb,
            IccProfile::linear_adobe_rgb(),
            None,
        ),
        (
            none.clone(),
            Rgb,
            DevelopedPositive,
            custom(&IccProfile::display_p3()),
            IccProfile::display_p3(),
            None,
        ),
        // It wins over an embedded profile and over the raw rules.
        (
            meta(Some(&IccProfile::prophoto()), None),
            Rgb,
            DevelopedPositive,
            Choice::Srgb,
            IccProfile::srgb(),
            None,
        ),
        // A raw negative has no input profile (stage 3): its tiles are the
        // scanner's own values, so whatever is chosen, the profile handed
        // back is the linear one nothing draws from, and nothing fails.
        (
            marked(None),
            Rgb,
            RawNegative,
            Choice::AdobeRgb,
            IccProfile::linear_adobe_rgb(),
            None,
        ),
        (
            none.clone(),
            Rgb,
            RawNegative,
            Choice::AdobeRgb,
            IccProfile::linear_adobe_rgb(),
            Some(Notice::RawNegativeNotMarked),
        ),
        (
            none.clone(),
            Gray,
            RawPositive,
            custom(&IccProfile::gray_gamma22()),
            IccProfile::gray_gamma22(),
            None,
        ),
    ];

    for (index, (meta, channels, scan_type, choice, want, want_notice)) in
        cases.into_iter().enumerate()
    {
        let film = match channels {
            Rgb => FilmKind::ColourNegative,
            Gray => FilmKind::BwNegative,
        };
        let doc = doc(scan_type, film, choice);
        let (profile, notice) = resolve_input_profile(&meta, channels, &doc).unwrap();
        assert_eq!(profile.description(), want.description(), "case {index}");
        assert_eq!(profile.bytes(), want.bytes(), "case {index}");
        assert_eq!(notice, want_notice, "case {index}");
    }

    // The descriptions told apart above really are different.
    let names = [
        IccProfile::srgb(),
        IccProfile::adobe_rgb(),
        IccProfile::prophoto(),
        IccProfile::display_p3(),
        IccProfile::gray_gamma22(),
        IccProfile::linear_adobe_rgb(),
        IccProfile::linear_gray(),
    ]
    .map(|profile| profile.description().to_string());
    for (i, a) in names.iter().enumerate() {
        assert!(!a.is_empty());
        for b in &names[i + 1..] {
            assert_ne!(a, b);
        }
    }
}

#[test]
fn mismatched_profile_is_error() {
    let none = meta(None, None);
    let developed = |choice| doc(ScanType::DevelopedPositive, FilmKind::BwNegative, choice);
    let mismatch = |result: Result<(IccProfile, Option<Notice>), EngineError>| {
        matches!(result, Err(EngineError::Color(ColorError::Mismatch(_))))
    };

    // Grey scan, RGB choices.
    for choice in [
        InputProfileChoice::AdobeRgb,
        InputProfileChoice::Srgb,
        InputProfileChoice::LinearAdobeRgb,
        InputProfileChoice::Custom {
            name: "p3.icc".to_string(),
            icc_base64: STANDARD.encode(IccProfile::display_p3().bytes()).into(),
        },
    ] {
        let result = resolve_input_profile(&none, Channels::Gray, &developed(choice.clone()));
        assert!(mismatch(result), "{choice:?}");
    }

    // RGB scan, grey choices.
    for choice in [
        InputProfileChoice::GrayGamma22,
        InputProfileChoice::Custom {
            name: "grey.icc".to_string(),
            icc_base64: STANDARD.encode(IccProfile::linear_gray().bytes()).into(),
        },
    ] {
        let result = resolve_input_profile(&none, Channels::Rgb, &developed(choice.clone()));
        assert!(mismatch(result), "{choice:?}");
    }

    // An embedded profile of the wrong kind is refused too, not swapped.
    let embedded = meta(Some(&IccProfile::srgb()), None);
    let result = resolve_input_profile(
        &embedded,
        Channels::Gray,
        &developed(InputProfileChoice::Auto),
    );
    assert!(mismatch(result));
}

#[test]
fn unreadable_profile_is_error() {
    let none = meta(None, None);
    let bad = |result: Result<(IccProfile, Option<Notice>), EngineError>| {
        matches!(result, Err(EngineError::Color(ColorError::BadProfile)))
    };
    let with = |choice| {
        doc(
            ScanType::DevelopedPositive,
            FilmKind::ColourNegative,
            choice,
        )
    };

    for icc_base64 in ["not base64 at all!", "", "AAAA"] {
        let choice = InputProfileChoice::Custom {
            name: "broken.icc".to_string(),
            icc_base64: icc_base64.into(),
        };
        assert!(
            bad(resolve_input_profile(&none, Channels::Rgb, &with(choice))),
            "{icc_base64:?}"
        );
    }

    let mut embedded = meta(None, None);
    embedded.icc = Some(vec![7; 200]);
    assert!(bad(resolve_input_profile(
        &embedded,
        Channels::Rgb,
        &with(InputProfileChoice::Auto)
    )));
    // An explicit choice does not look at the embedded profile.
    let (profile, notice) =
        resolve_input_profile(&embedded, Channels::Rgb, &with(InputProfileChoice::Srgb)).unwrap();
    assert_eq!(profile.description(), IccProfile::srgb().description());
    assert_eq!(notice, None);
}

#[test]
fn rotation_maps_corners() {
    let turned = Geometry::default().rotate_cw();
    assert_eq!(turned.quarter_turns, 1);
    assert_eq!(turned.output_size(2, 3), (3, 2));
    assert_eq!(turned.source_of(0, 0, 2, 3), (0, 2));
    assert_eq!(turned.source_of(2, 0, 2, 3), (0, 0));
    assert_eq!(turned.source_of(2, 1, 2, 3), (1, 0));
}

#[test]
fn every_turn_is_a_bijection() {
    let (w, h) = (2u32, 3u32);
    let mut geometry = Geometry::default();
    assert_eq!(geometry.output_size(w, h), (w, h));
    assert_eq!(geometry.source_of(1, 2, w, h), (1, 2));

    for turns in 0..4u8 {
        assert_eq!(geometry.quarter_turns, turns);
        let (ow, oh) = geometry.output_size(w, h);
        let mut seen = Vec::new();
        for y in 0..oh {
            for x in 0..ow {
                let (sx, sy) = geometry.source_of(x, y, w, h);
                assert!(
                    sx < w && sy < h,
                    "turns {turns}: ({x}, {y}) -> ({sx}, {sy})"
                );
                seen.push((sx, sy));
            }
        }
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), (w * h) as usize, "turns {turns}");
        geometry = geometry.rotate_cw();
    }

    // Half a turn, and a turn the other way.
    let half = Geometry {
        quarter_turns: 2,
        ..Default::default()
    };
    assert_eq!(half.output_size(w, h), (2, 3));
    assert_eq!(half.source_of(0, 0, w, h), (1, 2));
    let ccw = Geometry::default().rotate_ccw();
    assert_eq!(ccw.output_size(w, h), (3, 2));
    assert_eq!(ccw.source_of(0, 0, w, h), (1, 0));
    assert_eq!(ccw.source_of(2, 1, w, h), (0, 2));

    // A value from a damaged file counts as its remainder and never panics.
    let odd = Geometry {
        quarter_turns: 5,
        ..Default::default()
    };
    assert_eq!(odd.output_size(w, h), (3, 2));
    assert_eq!(odd.source_of(0, 0, w, h), (0, 2));
    assert_eq!(odd.rotate_cw().quarter_turns, 2);
    assert_eq!(
        Geometry {
            quarter_turns: 255,
            ..Default::default()
        }
        .rotate_cw()
        .quarter_turns,
        0
    );
    // An empty source has no pixels; asking anyway must not overflow.
    assert_eq!(
        Geometry {
            quarter_turns: 1,
            ..Default::default()
        }
        .source_of(0, 0, 0, 0),
        (0, 0)
    );
}

#[test]
fn four_turns_is_identity() {
    let start = Geometry::default();
    assert_eq!(start.quarter_turns, 0);
    let mut geometry = start.clone();
    for _ in 0..4 {
        geometry = geometry.rotate_cw();
    }
    assert_eq!(geometry.quarter_turns, 0);
    assert_eq!(geometry, start);

    assert_eq!(start.rotate_ccw().quarter_turns, 3);
    assert_eq!(start.rotate_cw().rotate_ccw(), start);
}

#[test]
fn doc_serde_roundtrip() {
    let docs = [
        EditDoc {
            film: setup(ScanType::RawNegative, FilmKind::ColourNegative, true),
            input_profile: InputProfileChoice::Custom {
                name: "Scanner – Portra 400.icc".to_string(),
                icc_base64: STANDARD.encode(IccProfile::adobe_rgb().bytes()).into(),
            },
            geometry: Geometry {
                quarter_turns: 3,
                ..Default::default()
            },
            tone: Tone::default(),
            conversion: None,
        },
        EditDoc {
            tone: {
                let mut tone = Tone::default();
                tone.levels.green.gamma = 2.5;
                tone.curves.master.points = vec![[0.0, 0.1], [0.4, 0.6], [1.0, 0.9]];
                tone.bw.on = true;
                tone.toning.shadows.hue = 200.5;
                tone
            },
            ..EditDoc::default()
        },
        doc(
            ScanType::DevelopedPositive,
            FilmKind::BwNegative,
            InputProfileChoice::Auto,
        ),
        doc(
            ScanType::RawPositive,
            FilmKind::Slide,
            InputProfileChoice::Srgb,
        ),
        doc(
            ScanType::RawPositive,
            FilmKind::Slide,
            InputProfileChoice::AdobeRgb,
        ),
        doc(
            ScanType::RawPositive,
            FilmKind::Slide,
            InputProfileChoice::GrayGamma22,
        ),
        doc(
            ScanType::RawPositive,
            FilmKind::Slide,
            InputProfileChoice::LinearAdobeRgb,
        ),
    ];
    for doc in docs {
        let json = serde_json::to_string(&doc).unwrap();
        let back: EditDoc = serde_json::from_str(&json).unwrap();
        assert_eq!(back, doc, "{json}");
    }
}

/// The stored form is read back by later versions and on the other computer,
/// so its names are pinned here. Changing this test means changing the file
/// format.
#[test]
fn doc_json_shape_is_pinned() {
    let doc = EditDoc {
        film: setup(ScanType::RawNegative, FilmKind::BwNegative, false),
        input_profile: InputProfileChoice::Custom {
            name: "a.icc".to_string(),
            icc_base64: "QUJD".into(),
        },
        geometry: Geometry {
            quarter_turns: 1,
            ..Default::default()
        },
        tone: Tone::default(),
        conversion: None,
    };
    let want = serde_json::json!({
        "film": {
            "scan_type": "RawNegative", "film": "BwNegative", "souped": false,
            "redscale": false, "cross_processed": false
        },
        "input_profile": { "Custom": { "name": "a.icc", "icc_base64": "QUJD" } },
        "geometry": { "quarter_turns": 1, "trim": null },
        "conversion": null,
        "tone": {
            "balance": { "on": true, "temperature": 0.0, "tint": 0.0 },
            "levels": {
                "on": true,
                "master": { "in_black": 0.0, "in_white": 1.0, "gamma": 1.0, "out_black": 0.0, "out_white": 1.0 },
                "red": { "in_black": 0.0, "in_white": 1.0, "gamma": 1.0, "out_black": 0.0, "out_white": 1.0 },
                "green": { "in_black": 0.0, "in_white": 1.0, "gamma": 1.0, "out_black": 0.0, "out_white": 1.0 },
                "blue": { "in_black": 0.0, "in_white": 1.0, "gamma": 1.0, "out_black": 0.0, "out_white": 1.0 }
            },
            "curves": {
                "on": true,
                "master": { "points": [[0.0, 0.0], [1.0, 1.0]] },
                "red": { "points": [[0.0, 0.0], [1.0, 1.0]] },
                "green": { "points": [[0.0, 0.0], [1.0, 1.0]] },
                "blue": { "points": [[0.0, 0.0], [1.0, 1.0]] }
            },
            "saturation": { "on": true, "saturation": 0.0, "vibrance": 0.0 },
            "bw": { "on": false, "red": 21.0, "green": 72.0, "blue": 7.0 },
            "toning": {
                "on": false,
                "highlights": { "hue": 0.0, "strength": 0.0 },
                "shadows": { "hue": 0.0, "strength": 0.0 },
                "split": false,
                "balance": 0.0
            }
        }
    });
    assert_eq!(serde_json::to_value(&doc).unwrap(), want);

    // Format 4's additions, set.
    let conversion = Conversion::neutral([0.9, 0.7, 0.5], BaseFrom::Border);
    let full = EditDoc {
        film: FilmSetup {
            redscale: true,
            cross_processed: true,
            ..doc.film.clone()
        },
        geometry: Geometry {
            quarter_turns: 0,
            trim: Some(Trim {
                x0: 1,
                y0: 2,
                x1: 100,
                y1: 200,
            }),
        },
        conversion: Some(conversion),
        ..EditDoc::default()
    };
    let value = serde_json::to_value(&full).unwrap();
    assert_eq!(value["film"]["redscale"], true);
    assert_eq!(value["film"]["cross_processed"], true);
    assert_eq!(
        value["geometry"]["trim"],
        serde_json::json!({ "x0": 1, "y0": 2, "x1": 100, "y1": 200 })
    );
    assert_eq!(
        value["conversion"],
        serde_json::json!({
            "recipe": 1,
            "on": true,
            "base": [0.9f32, 0.7f32, 0.5f32],
            "base_from": "Border",
            "shadows": [0.1f32, 0.1f32, 0.1f32],
            "highlights": [2.0, 2.0, 2.0],
            "shadow_balance": [0.0, 0.0, 0.0],
            "highlight_balance": [0.0, 0.0, 0.0],
            "exposure": 0.0,
            "contrast": 0.0
        })
    );
    assert_eq!(serde_json::from_value::<EditDoc>(value).unwrap(), full);
    for (from, name) in [
        (BaseFrom::Default, "Default"),
        (BaseFrom::Border, "Border"),
        (BaseFrom::Roll, "Roll"),
        (BaseFrom::Estimated, "Estimated"),
        (BaseFrom::Picked, "Picked"),
        (BaseFrom::Preset, "Preset"),
    ] {
        assert_eq!(serde_json::to_value(from).unwrap(), serde_json::json!(name));
    }
    assert!(!FilmSetup::default().colour_intended());
    for (souped, redscale, cross_processed) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let setup = FilmSetup {
            souped,
            redscale,
            cross_processed,
            ..FilmSetup::default()
        };
        assert!(setup.colour_intended());
    }

    let auto = serde_json::to_value(InputProfileChoice::Auto).unwrap();
    assert_eq!(auto, serde_json::json!("Auto"));
    for (kind, name) in [
        (FilmKind::ColourNegative, "ColourNegative"),
        (FilmKind::BwNegative, "BwNegative"),
        (FilmKind::Slide, "Slide"),
    ] {
        assert_eq!(serde_json::to_value(kind).unwrap(), serde_json::json!(name));
    }
    for (scan_type, name) in [
        (ScanType::DevelopedPositive, "DevelopedPositive"),
        (ScanType::RawNegative, "RawNegative"),
        (ScanType::RawPositive, "RawPositive"),
    ] {
        assert_eq!(
            serde_json::to_value(scan_type).unwrap(),
            serde_json::json!(name)
        );
    }
}

#[test]
fn doc_reads_older_and_newer_files() {
    // Fields this version does not know are ignored.
    let newer = r#"{
        "film": { "scan_type": "RawPositive", "film": "Slide", "souped": true, "stock": "E100" },
        "input_profile": "AdobeRgb",
        "geometry": { "quarter_turns": 2, "flip": true },
        "crop": [0, 0, 10, 10]
    }"#;
    let doc: EditDoc = serde_json::from_str(newer).unwrap();
    assert_eq!(
        doc,
        EditDoc {
            film: setup(ScanType::RawPositive, FilmKind::Slide, true),
            input_profile: InputProfileChoice::AdobeRgb,
            geometry: Geometry {
                quarter_turns: 2,
                ..Default::default()
            },
            tone: Tone::default(),
            conversion: None,
        }
    );

    // Fields that are missing take their defaults.
    let empty: EditDoc = serde_json::from_str("{}").unwrap();
    assert_eq!(empty, EditDoc::default());
    assert_eq!(
        empty,
        EditDoc {
            film: setup(ScanType::DevelopedPositive, FilmKind::ColourNegative, false),
            input_profile: InputProfileChoice::Auto,
            geometry: Geometry {
                quarter_turns: 0,
                ..Default::default()
            },
            tone: Tone::default(),
            conversion: None,
        }
    );
    let partial: EditDoc =
        serde_json::from_str(r#"{ "film": { "film": "Slide" }, "geometry": {} }"#).unwrap();
    assert_eq!(
        partial.film,
        setup(ScanType::DevelopedPositive, FilmKind::Slide, false)
    );
    assert_eq!(partial.geometry, Geometry::default());

    // A value this version does not know is an error, not a guess.
    assert!(serde_json::from_str::<EditDoc>(r#"{ "input_profile": "Cmyk" }"#).is_err());
    assert!(
        serde_json::from_str::<EditDoc>(r#"{ "geometry": { "quarter_turns": 300 } }"#).is_err()
    );
}

#[test]
fn output_of_undoes_source_of() {
    let (w, h) = (5u32, 3u32);
    for turns in 0..4u8 {
        let geometry = Geometry {
            quarter_turns: turns,
            ..Default::default()
        };
        let (ow, oh) = geometry.output_size(w, h);
        for y in 0..oh {
            for x in 0..ow {
                let (sx, sy) = geometry.source_of(x, y, w, h);
                assert_eq!(geometry.output_of(sx, sy, w, h), (x, y), "{turns} turns");
            }
        }
    }
}

/// A raw negative's profile can't fail it: an unreadable embedded profile,
/// a bad or mismatched choice and a grey scan's RGB choice all resolve.
#[test]
fn a_raw_negatives_profile_never_fails() {
    let mut junk = meta(None, None);
    junk.icc = Some(vec![7; 200]);
    let bad_custom = InputProfileChoice::Custom {
        name: "broken.icc".to_string(),
        icc_base64: "not base64 at all!".into(),
    };
    for (meta, channels, choice) in [
        (&junk, Channels::Rgb, InputProfileChoice::Auto),
        (&junk, Channels::Gray, InputProfileChoice::Auto),
        (&meta(None, None), Channels::Rgb, bad_custom.clone()),
        (
            &meta(None, None),
            Channels::Gray,
            InputProfileChoice::AdobeRgb,
        ),
        (
            &meta(None, None),
            Channels::Rgb,
            InputProfileChoice::GrayGamma22,
        ),
    ] {
        let film = match channels {
            Channels::Rgb => FilmKind::ColourNegative,
            Channels::Gray => FilmKind::BwNegative,
        };
        let doc = doc(ScanType::RawNegative, film, choice.clone());
        let (profile, _) = resolve_input_profile(meta, channels, &doc)
            .unwrap_or_else(|err| panic!("{choice:?}: {err}"));
        assert_eq!(profile.is_gray(), channels == Channels::Gray);
    }
    // The same profiles still fail every other kind of scan.
    let developed = doc(
        ScanType::DevelopedPositive,
        FilmKind::ColourNegative,
        InputProfileChoice::Auto,
    );
    assert!(resolve_input_profile(&junk, Channels::Rgb, &developed).is_err());
}

/// The picture going into Levels depends on the conversion and the trim as
/// well as on the film, profile and balance (Task 5); a turn and Levels
/// itself still don't matter to it.
#[test]
fn what_goes_into_levels_and_curves_depends_on_conversion_and_trim() {
    use pe_engine::{Conversion, Trim};
    let base = EditDoc::default();
    let converted = EditDoc {
        conversion: Some(Conversion::default()),
        ..base.clone()
    };
    assert!(!base.same_levels_input(&converted));
    assert!(!base.same_curves_input(&converted));
    let other = EditDoc {
        conversion: Some(Conversion {
            exposure: 1.0,
            ..Conversion::default()
        }),
        ..base.clone()
    };
    assert!(!converted.same_levels_input(&other));
    assert!(!converted.same_curves_input(&other));
    let trimmed = EditDoc {
        geometry: Geometry {
            trim: Some(Trim {
                x0: 0,
                y0: 0,
                x1: 100,
                y1: 100,
            }),
            ..Geometry::default()
        },
        ..base.clone()
    };
    assert!(!base.same_levels_input(&trimmed));
    assert!(!base.same_curves_input(&trimmed));
    let mut turned = base.clone();
    turned.geometry.quarter_turns = 1;
    assert!(base.same_levels_input(&turned));
    assert!(converted.same_curves_input(&converted.clone()));
}
