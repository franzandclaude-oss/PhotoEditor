//! Resizing and exporting (plan, Task 11).

#![allow(clippy::unwrap_used)]

use pe_engine::{EngineError, Resizer};

/// Runs `rows` through a resizer and collects what comes out.
fn resize(
    src: (u32, u32),
    dst: (u32, u32),
    channels: u8,
    row: impl Fn(u32) -> Vec<f32>,
) -> Vec<Vec<f32>> {
    let mut r = Resizer::new(src.0, src.1, dst.0, dst.1, channels).unwrap();
    let mut out = Vec::new();
    for y in 0..src.1 {
        r.push_row(&row(y), &mut |done| out.push(done.to_vec()));
    }
    r.finish(&mut |done| out.push(done.to_vec()));
    out
}

#[test]
fn resize_identity_is_exact() {
    let row = |y: u32| {
        (0..40 * 3)
            .map(|i| (i as f32 * 0.013 + y as f32 * 0.7).sin())
            .collect()
    };
    let out = resize((40, 25), (40, 25), 3, row);
    assert_eq!(out.len(), 25);
    for (y, got) in out.iter().enumerate() {
        assert_eq!(*got, row(y as u32));
    }
}

#[test]
fn resize_keeps_flat_field_flat() {
    for dst in [(333, 233), (1500, 1050)] {
        let out = resize((1000, 700), dst, 3, |_| vec![0.37; 3000]);
        assert_eq!(out.len(), dst.1 as usize);
        for row in &out {
            assert_eq!(row.len(), dst.0 as usize * 3);
            for v in row {
                assert!((v - 0.37).abs() < 1e-5, "{v} for {dst:?}");
            }
        }
    }
}

#[test]
fn resize_emits_exact_row_count() {
    for (src, dst) in [
        ((100, 77), (31, 13)),
        ((100, 77), (100, 300)),
        ((5, 1), (9, 1)),
        ((1, 9), (1, 2)),
        ((300, 3), (3, 300)),
    ] {
        let out = resize(src, dst, 1, |_| vec![0.5; src.0 as usize]);
        assert_eq!(out.len(), dst.1 as usize, "{src:?} → {dst:?}");
        assert!(out.iter().all(|r| r.len() == dst.0 as usize));
    }
}

#[test]
fn resizer_keeps_overshoot() {
    // A step from 0 to 1 in the middle of each row, enlarged.
    let row = |_| (0..64).map(|x| if x < 32 { 0.0 } else { 1.0 }).collect();
    let out = resize((64, 8), (200, 8), 1, row);
    let all: Vec<f32> = out.concat();
    assert!(all.iter().any(|v| *v < -0.01), "no undershoot");
    assert!(all.iter().any(|v| *v > 1.01), "no overshoot");
}

#[test]
fn resizer_refuses_a_zero_side() {
    for (sw, sh, dw, dh) in [(0, 5, 5, 5), (5, 0, 5, 5), (5, 5, 0, 5), (5, 5, 5, 0)] {
        assert!(matches!(
            Resizer::new(sw, sh, dw, dh, 3),
            Err(EngineError::BadExportSize(_))
        ));
    }
}

// ------------------------------------------------------ sizes and profiles

use pe_engine::{
    ExportFormat, ExportSize, ExportSpec, OutputProfile, output_pixels, resolve_export,
    validate_spec,
};
use pe_io::limits::{MAX_PIXELS, MAX_SIDE};

fn tiff(size: ExportSize) -> ExportSpec {
    ExportSpec {
        format: ExportFormat::Tiff {
            sixteen_bit: true,
            lzw: true,
        },
        size,
        profile: OutputProfile::Source,
    }
}

fn jpeg(size: ExportSize, quality: u8) -> ExportSpec {
    ExportSpec {
        format: ExportFormat::Jpeg { quality },
        size,
        profile: OutputProfile::Srgb,
    }
}

#[test]
fn output_pixels_values() {
    let print = ExportSize::Print {
        long_edge_mm: 200.0,
        ppi: 360.0,
    };
    assert_eq!(output_pixels(&print, 6000, 4000).unwrap(), (2835, 1890));
    assert_eq!(output_pixels(&print, 4000, 6000).unwrap(), (1890, 2835));
    assert_eq!(
        output_pixels(&ExportSize::LongEdgePx(2048), 4500, 3000).unwrap(),
        (2048, 1365)
    );
    assert_eq!(
        output_pixels(&ExportSize::Original, 4500, 3000).unwrap(),
        (4500, 3000)
    );
}

fn bad(result: Result<impl std::fmt::Debug, EngineError>) -> bool {
    matches!(result, Err(EngineError::BadExportSize(_)))
}

#[test]
fn export_size_validation() {
    let print = |long_edge_mm: f32, ppi: f32| ExportSize::Print { long_edge_mm, ppi };
    let refused_alone = [
        tiff(ExportSize::LongEdgePx(0)),
        tiff(ExportSize::LongEdgePx(MAX_SIDE + 1)),
        tiff(print(0.0, 300.0)),
        tiff(print(-10.0, 300.0)),
        tiff(print(f32::NAN, 300.0)),
        tiff(print(f32::INFINITY, 300.0)),
        tiff(print(5001.0, 300.0)),
        tiff(print(200.0, 0.0)),
        tiff(print(200.0, -10.0)),
        tiff(print(200.0, f32::NAN)),
        tiff(print(200.0, f32::INFINITY)),
        tiff(print(200.0, 10_001.0)),
        jpeg(ExportSize::Original, 0),
        jpeg(ExportSize::Original, 101),
    ];
    for spec in &refused_alone {
        assert!(bad(validate_spec(spec)), "{spec:?}");
        assert!(bad(resolve_export(spec, 4000, 3000, 3)), "{spec:?}");
    }
    // Fine alone, refused for the picture.
    assert!(validate_spec(&tiff(ExportSize::LongEdgePx(100))).is_ok());
    assert!(bad(resolve_export(
        &tiff(ExportSize::LongEdgePx(100)),
        23_651,
        3,
        3
    )));
    let huge = tiff(ExportSize::LongEdgePx(100_000));
    assert!(validate_spec(&huge).is_ok());
    const { assert!(100_000u64 * 100_000 > MAX_PIXELS) };
    assert!(bad(resolve_export(&huge, 5000, 5000, 3)));
    assert!(bad(resolve_export(
        &jpeg(ExportSize::LongEdgePx(70_000), 90),
        7000,
        100,
        3
    )));
    // And what is fine is fine.
    let ok = resolve_export(&jpeg(ExportSize::LongEdgePx(2048), 90), 4500, 3000, 1).unwrap();
    assert_eq!((ok.width, ok.height, ok.out_channels), (2048, 1365, 3));
    assert_eq!(ok.whole_image_bytes, Some(2048 * 1365 * 3));
    let grey = resolve_export(&tiff(ExportSize::Original), 4500, 3000, 1).unwrap();
    assert_eq!((grey.out_channels, grey.whole_image_bytes), (1, None));
}

#[test]
fn grey_scan_and_colour_profile_rules() {
    let with = |profile| ExportSpec {
        profile,
        ..tiff(ExportSize::Original)
    };
    // A grey scan in a colour profile exports as neutral colour.
    let rgb = resolve_export(&with(OutputProfile::AdobeRgb), 100, 80, 1).unwrap();
    assert_eq!(rgb.out_channels, 3);
    // A colour scan can't be written in a grey profile yet.
    assert!(bad(resolve_export(
        &with(OutputProfile::GrayGamma22),
        100,
        80,
        3
    )));
    let grey = resolve_export(&with(OutputProfile::GrayGamma22), 100, 80, 1).unwrap();
    assert_eq!(grey.out_channels, 1);
}
