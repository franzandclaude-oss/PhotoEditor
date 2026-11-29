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

// ------------------------------------------------------------- exporting

mod common;
use common::{MIB, bw_tone, colour_tone, load, progress, toned_tone, write_file};
use pe_color::IccProfile;
use pe_color::precision::{NEAR_BLACK_MAX_ERROR_U16, NEAR_BLACK_THRESHOLD_U16};
use pe_engine::{
    Destination, DestinationNow, Develop, EditDoc, ExportHooks, GUTTER, Geometry, LevelAt,
    Linearizer, Renderer, Scan, ScanMemory, SourceStamp, TileCache, TileId, Tone, can_keep_old,
    check_export, destination_now, export, export_hooked, render_preview, resolve_output_profile,
};
use pe_io::{SampleDepth, Samples, TiffSource};
use pe_testkit::{Chan, Depth, Endian, PageSpec, Strips, pattern, write_tiff};
use std::fs;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// A scan on disk, loaded; the folder lives as long as the value.
struct Fixture {
    dir: tempfile::TempDir,
    scan: Scan,
    renderer: Renderer,
    mem: Arc<ScanMemory>,
}

impl Fixture {
    fn new(width: u32, height: u32, depth: Depth, chan: Chan, icc: Option<&IccProfile>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let spec = PageSpec {
            strips: Strips::Rows(64),
            icc: icc.map(|p| p.bytes().to_vec()),
            dpi: Some(300.0),
            ..PageSpec::new(width, height, depth, chan)
        };
        let path = write_file(dir.path(), "scan.tif", &write_tiff(&[spec], Endian::Little));
        let mem = ScanMemory::new(512 * MIB);
        let scan = load(&path, &mem, &Linearizer::identity())
            .unwrap()
            .level0_only();
        let renderer = Renderer::new(scan.clone(), Arc::new(TileCache::new(64 * MIB)));
        Fixture {
            dir,
            scan,
            renderer,
            mem,
        }
    }

    fn out(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn export(&self, doc: &EditDoc, spec: &ExportSpec, dest: &Path) -> Result<(), EngineError> {
        let cancel = AtomicBool::new(false);
        export(
            &self.renderer,
            &self.scan,
            doc,
            spec,
            None,
            dest,
            agreed(&self.scan, dest),
            &self.mem,
            &progress(&cancel),
        )
    }
}

fn spec(format: ExportFormat, size: ExportSize, profile: OutputProfile) -> ExportSpec {
    ExportSpec {
        format,
        size,
        profile,
    }
}

const TIFF16: ExportFormat = ExportFormat::Tiff {
    sixteen_bit: true,
    lzw: true,
};

fn read_tiff(path: &Path) -> (TiffSource<BufReader<fs::File>>, Samples) {
    let mut tiff = TiffSource::open(BufReader::new(fs::File::open(path).unwrap())).unwrap();
    let page = tiff.image_page().clone();
    let samples = tiff.read_rows(page.index, 0, page.height).unwrap();
    (tiff, samples)
}

/// What a user choosing `dest` now agrees to: the file there, if it may be
/// replaced, or nothing.
fn agreed(scan: &Scan, dest: &Path) -> Destination {
    match destination_now(dest, scan) {
        DestinationNow::Present(stamp) => Destination::Confirmed(stamp),
        _ => Destination::Absent,
    }
}

fn leftovers(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".part") || n.contains(".replaced"))
        .collect()
}

/// sRGB/Adobe-RGB style encoding to linear, for comparing in linear light.
fn adobe_linear(v: f64) -> f64 {
    v.powf(563.0 / 256.0)
}

#[test]
fn export_tiff16_matches_source() {
    // Measured in Task 5 step 5 (pe-color precision.rs): below this a
    // channel is "near black" and held only to the near-black bound.
    const THRESHOLD: u16 = NEAR_BLACK_THRESHOLD_U16;
    const BOUND: u16 = NEAR_BLACK_MAX_ERROR_U16;
    let adobe = IccProfile::adobe_rgb();
    let f = Fixture::new(96, 70, Depth::U16, Chan::Rgb, Some(&adobe));
    let dest = f.out("out.tif");
    f.export(
        &EditDoc::default(),
        &spec(TIFF16, ExportSize::Original, OutputProfile::Source),
        &dest,
    )
    .unwrap();
    let (tiff, samples) = read_tiff(&dest);
    assert_eq!(tiff.meta().icc.as_deref(), Some(adobe.bytes()));
    let Samples::U16(got) = samples else {
        panic!("not 16-bit")
    };
    for y in 0..70 {
        for x in 0..96 {
            for c in 0..3 {
                let want = pattern(x, y, c, Depth::U16);
                let have = got[((y * 96 + x) * 3 + c) as usize];
                if want >= THRESHOLD {
                    assert!(want.abs_diff(have) <= 1, "({x},{y},{c}) {want} → {have}");
                } else {
                    assert!(
                        want.abs_diff(have) <= BOUND,
                        "({x},{y},{c}) {want} → {have}"
                    );
                }
                let lin = |v: u16| adobe_linear(f64::from(v) / 65535.0);
                assert!((lin(want) - lin(have)).abs() < 4e-5, "({x},{y},{c})");
            }
        }
    }
}

#[test]
fn export_keeps_8bit_source_precision() {
    let srgb = IccProfile::srgb();
    let f = Fixture::new(64, 48, Depth::U8, Chan::Rgb, Some(&srgb));
    let dest = f.out("out.tif");
    f.export(
        &EditDoc::default(),
        &spec(TIFF16, ExportSize::Original, OutputProfile::Source),
        &dest,
    )
    .unwrap();
    let (_, Samples::U16(got)) = read_tiff(&dest) else {
        panic!("not 16-bit")
    };
    for y in 0..48 {
        for x in 0..64 {
            for c in 0..3 {
                let want = u32::from(pattern(x, y, c, Depth::U8)) * 257;
                let have = u32::from(got[((y * 64 + x) * 3 + c) as usize]);
                assert!(want.abs_diff(have) <= 2, "({x},{y},{c}) {want} → {have}");
            }
        }
    }
}

#[test]
fn export_respects_rotation() {
    let srgb = IccProfile::srgb();
    let f = Fixture::new(64, 40, Depth::U8, Chan::Rgb, Some(&srgb));
    let dest = f.out("out.tif");
    let doc = EditDoc {
        geometry: Geometry {
            quarter_turns: 1,
            ..Default::default()
        },
        ..EditDoc::default()
    };
    let format = ExportFormat::Tiff {
        sixteen_bit: false,
        lzw: false,
    };
    f.export(
        &doc,
        &spec(format, ExportSize::Original, OutputProfile::Source),
        &dest,
    )
    .unwrap();
    let (tiff, Samples::U8(got)) = read_tiff(&dest) else {
        panic!("not 8-bit")
    };
    let page = tiff.image_page();
    assert_eq!((page.width, page.height), (40, 64));
    for (ox, oy) in [(0, 0), (39, 0), (0, 63), (39, 63)] {
        let (sx, sy) = doc.geometry.source_of(ox, oy, 64, 40);
        for c in 0..3 {
            let want = pattern(sx, sy, c, Depth::U8);
            let have = got[((oy * 40 + ox) * 3 + c) as usize];
            assert!(want.abs_diff(u16::from(have)) <= 1, "({ox},{oy},{c})");
        }
    }
}

#[test]
fn export_jpeg_is_srgb() {
    let f = Fixture::new(
        64,
        48,
        Depth::U16,
        Chan::Rgb,
        Some(&IccProfile::adobe_rgb()),
    );
    let dest = f.out("out.jpg");
    f.export(
        &EditDoc::default(),
        &spec(
            ExportFormat::Jpeg { quality: 90 },
            ExportSize::Original,
            OutputProfile::AdobeRgb,
        ),
        &dest,
    )
    .unwrap();
    let bytes = fs::read(&dest).unwrap();
    let mut decoder =
        zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(&bytes));
    decoder.decode().unwrap();
    let icc = decoder.icc_profile().unwrap();
    assert_eq!(IccProfile::from_bytes(&icc).unwrap(), IccProfile::srgb());
}

#[test]
fn untagged_grey_exports_gray_gamma22() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Gray, None);
    let dest = f.out("out.tif");
    f.export(
        &EditDoc::default(),
        &spec(TIFF16, ExportSize::Original, OutputProfile::Source),
        &dest,
    )
    .unwrap();
    let (tiff, _) = read_tiff(&dest);
    assert_eq!(tiff.image_page().channels, pe_io::Channels::Gray);
    assert!(tiff.meta().icc.as_deref() == Some(IccProfile::gray_gamma22().bytes()));
}

#[test]
fn raw_colour_source_exports_adobe_rgb() {
    let f = Fixture::new(40, 30, Depth::U16, Chan::Rgb, None);
    let dest = f.out("out.tif");
    f.export(
        &EditDoc::default(),
        &spec(TIFF16, ExportSize::Original, OutputProfile::Source),
        &dest,
    )
    .unwrap();
    let (tiff, _) = read_tiff(&dest);
    assert!(tiff.meta().icc.as_deref() == Some(IccProfile::adobe_rgb().bytes()));
}

#[test]
fn refuses_to_overwrite_scan() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let before = fs::read(&f.scan.path).unwrap();
    let tiff = spec(TIFF16, ExportSize::Original, OutputProfile::Source);
    let mut dests = vec![f.scan.path.clone()];
    // The same path in other letter case, where the system ignores case.
    let upper = f.dir.path().join("SCAN.TIF");
    if upper.exists() {
        dests.push(upper);
    }
    // Through a link to the folder.
    let linked = f.dir.path().join("linked");
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(f.dir.path(), &linked).is_ok();
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_dir(f.dir.path(), &linked).is_ok();
    if made {
        dests.push(linked.join("scan.tif"));
    }
    for dest in dests {
        let got = f.export(&EditDoc::default(), &tiff, &dest);
        assert!(
            matches!(got, Err(EngineError::WouldOverwriteScan)),
            "{dest:?}: {got:?}"
        );
    }
    assert_eq!(fs::read(&f.scan.path).unwrap(), before);
    assert!(leftovers(f.dir.path()).is_empty());
}

#[test]
fn failed_export_leaves_no_partial_file() {
    let f = Fixture::new(200, 300, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let tiff = spec(TIFF16, ExportSize::Original, OutputProfile::Source);
    let missing = f.out("no such folder").join("out.tif");
    assert!(matches!(
        f.export(&EditDoc::default(), &tiff, &missing),
        Err(EngineError::SaveFailed(_))
    ));

    // Cancelled part-way.
    let dest = f.out("out.tif");
    let cancel = AtomicBool::new(false);
    let report = |fraction: f32| {
        if fraction > 0.2 {
            cancel.store(true, Ordering::SeqCst);
        }
    };
    let p = pe_engine::Progress {
        report: &report,
        cancel: &cancel,
    };
    let got = export(
        &f.renderer,
        &f.scan,
        &EditDoc::default(),
        &tiff,
        None,
        &dest,
        agreed(&f.scan, &dest),
        &f.mem,
        &p,
    );
    assert!(matches!(got, Err(EngineError::Cancelled)), "{got:?}");
    assert!(!dest.exists());
    assert!(leftovers(f.dir.path()).is_empty());
}

#[test]
fn concurrent_exports_to_one_destination() {
    let f = Fixture::new(120, 80, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let dest = f.out("out.tif");
    let tiff = spec(TIFF16, ExportSize::Original, OutputProfile::Source);
    let docs = [0u8, 1].map(|quarter_turns| EditDoc {
        geometry: Geometry {
            quarter_turns,
            ..Default::default()
        },
        ..EditDoc::default()
    });
    // Both start with the name free. Whichever finishes first is put in
    // place; the other then finds a file it did not agree to replace and
    // leaves it (R6-B1). Before, the second replaced the first. If the
    // second starts only after the first is in place, it is refused before
    // it begins (S2-F1): nothing there was agreed to. Both were asked for
    // with the name free, so both agree to nothing.
    let expected = agreed(&f.scan, &dest);
    assert_eq!(expected, Destination::Absent);
    let run = |doc: &EditDoc| {
        let cancel = AtomicBool::new(false);
        export(
            &f.renderer,
            &f.scan,
            doc,
            &tiff,
            None,
            &dest,
            expected,
            &f.mem,
            &progress(&cancel),
        )
    };
    let results: Vec<_> = std::thread::scope(|s| {
        let runs: Vec<_> = docs.iter().map(|doc| s.spawn(|| run(doc))).collect();
        runs.into_iter().map(|run| run.join().unwrap()).collect()
    });
    let done = results.iter().filter(|r| r.is_ok()).count();
    let kept = results
        .iter()
        .filter(|r| {
            matches!(
                r,
                Err(EngineError::DestinationChanged { kept_at: None, .. })
                    | Err(EngineError::ConfirmAgain(_))
            )
        })
        .count();
    assert_eq!((done, kept), (1, 1), "{results:?}");
    let (tiff_file, _) = read_tiff(&dest);
    let page = tiff_file.image_page();
    assert!(matches!((page.width, page.height), (120, 80) | (80, 120)));
    assert!(leftovers(f.dir.path()).is_empty());
}

/// Exports with `hooks`, cancelling once the export is under way.
fn cancelled_export(f: &Fixture, dest: &Path) -> Result<(), EngineError> {
    let cancel = AtomicBool::new(false);
    let report = |fraction: f32| {
        if fraction > 0.0 {
            cancel.store(true, Ordering::SeqCst);
        }
    };
    let p = pe_engine::Progress {
        report: &report,
        cancel: &cancel,
    };
    let tiff = spec(TIFF16, ExportSize::Original, OutputProfile::Source);
    export(
        &f.renderer,
        &f.scan,
        &EditDoc::default(),
        &tiff,
        None,
        dest,
        agreed(&f.scan, dest),
        &f.mem,
        &p,
    )
}

#[test]
fn cancel_removes_only_its_own_temp() {
    let f = Fixture::new(200, 300, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let dest = f.out("dest.tif");
    let theirs = [
        f.out("dest.tif.part"),
        f.out(".dest.tif.0123456789abcdef.part"),
    ];
    for (i, path) in theirs.iter().enumerate() {
        fs::write(path, [i as u8; 33]).unwrap();
    }
    assert!(matches!(
        cancelled_export(&f, &dest),
        Err(EngineError::Cancelled)
    ));
    for (i, path) in theirs.iter().enumerate() {
        assert_eq!(fs::read(path).unwrap(), [i as u8; 33]);
    }
    assert_eq!(leftovers(f.dir.path()).len(), 2);
}

#[test]
fn failed_export_keeps_the_existing_destination() {
    let f = Fixture::new(200, 300, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let dest = f.out("dest.tif");
    let tiff = spec(TIFF16, ExportSize::Original, OutputProfile::Source);
    f.export(&EditDoc::default(), &tiff, &dest).unwrap();
    let before = fs::read(&dest).unwrap();
    assert!(matches!(
        cancelled_export(&f, &dest),
        Err(EngineError::Cancelled)
    ));
    assert_eq!(fs::read(&dest).unwrap(), before);
}

fn hooked(f: &Fixture, dest: &Path, hooks: &ExportHooks) -> Result<(), EngineError> {
    let cancel = AtomicBool::new(false);
    let tiff = spec(TIFF16, ExportSize::Original, OutputProfile::Source);
    export_hooked(
        &f.renderer,
        &f.scan,
        &EditDoc::default(),
        &tiff,
        None,
        dest,
        agreed(&f.scan, dest),
        &f.mem,
        &progress(&cancel),
        hooks,
    )
}

#[test]
fn link_at_destination_does_not_reach_the_scan() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let before = fs::read(&f.scan.path).unwrap();
    let dest = f.out("dest.tif");
    let scan = f.scan.path.clone();
    // Whether the link was made: a link that can't be made (Windows
    // without the right to make symbolic links) leaves the name free, and
    // then there is nothing to refuse.
    let made = std::cell::Cell::new(false);
    let soft = || {
        let _ = fs::remove_file(&dest);
        #[cfg(unix)]
        made.set(std::os::unix::fs::symlink(&scan, &dest).is_ok());
        #[cfg(windows)]
        made.set(std::os::windows::fs::symlink_file(&scan, &dest).is_ok());
    };
    let hard = || {
        let _ = fs::remove_file(&dest);
        made.set(fs::hard_link(&scan, &dest).is_ok());
    };
    // Each round starts with the name free: a link left from the round
    // before would be seen by the first check, and the link made after the
    // last check would never be tried.
    for (round, make) in [&soft as &dyn Fn(), &hard].into_iter().enumerate() {
        let _ = fs::remove_file(&dest);
        made.set(false);
        let ran = std::cell::Cell::new(false);
        let hook = || {
            ran.set(true);
            make();
        };
        let hooks = ExportHooks {
            after_second_check: Some(&hook),
            ..ExportHooks::default()
        };
        let got = hooked(&f, &dest, &hooks);
        assert!(ran.get(), "round {round}: the hook never ran: {got:?}");
        #[cfg(unix)]
        {
            assert!(made.get(), "round {round}: the link was not made");
            // Either link is found at the name by the final move, which
            // leaves it there rather than replacing it.
            assert!(
                matches!(got, Err(EngineError::DestinationChanged { .. })),
                "round {round}: {got:?}"
            );
        }
        // A link put at the name after the last check is not exported
        // over: the final move fails, and the export says so.
        #[cfg(not(unix))]
        if made.get() {
            assert!(
                got.is_err(),
                "round {round}: the export went through: {got:?}"
            );
        }
        assert!(f.scan.path.exists());
        assert_eq!(fs::read(&f.scan.path).unwrap(), before);
    }
}

#[test]
fn scan_swapped_in_before_rename_is_refused() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let before = fs::read(&f.scan.path).unwrap();
    let dest = f.out("dest.tif");
    let link = || {
        let _ = fs::remove_file(&dest);
        fs::hard_link(&f.scan.path, &dest).unwrap();
    };
    let hooks = ExportHooks {
        before_second_check: Some(&link),
        ..ExportHooks::default()
    };
    let got = hooked(&f, &dest, &hooks);
    assert!(
        matches!(got, Err(EngineError::WouldOverwriteScan)),
        "{got:?}"
    );
    assert_eq!(fs::read(&f.scan.path).unwrap(), before);
    assert!(leftovers(f.dir.path()).is_empty());
}

// R6-B1: the scan opened is guarded wherever it now is, not the file that
// happens to have its old name.

#[test]
fn a_renamed_scan_is_still_refused_as_the_destination() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let before = fs::read(&f.scan.path).unwrap();
    let moved = f.out("moved.tif");
    fs::rename(&f.scan.path, &moved).unwrap();
    let got = hooked(&f, &moved, &ExportHooks::default());
    assert!(
        matches!(got, Err(EngineError::WouldOverwriteScan)),
        "{got:?}"
    );
    assert_eq!(fs::read(&moved).unwrap(), before);
    assert!(leftovers(f.dir.path()).is_empty());
}

// On Windows the export holds the scan without delete sharing, so the
// rename itself is refused; the companion test below checks that.
#[cfg(unix)]
#[test]
fn a_scan_renamed_onto_the_destination_during_export_is_refused() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let before = fs::read(&f.scan.path).unwrap();
    let dest = f.out("dest.tif");
    let rename = || fs::rename(&f.scan.path, &dest).unwrap();
    let hooks = ExportHooks {
        before_second_check: Some(&rename),
        ..ExportHooks::default()
    };
    let got = hooked(&f, &dest, &hooks);
    assert!(
        matches!(got, Err(EngineError::WouldOverwriteScan)),
        "{got:?}"
    );
    assert_eq!(fs::read(&dest).unwrap(), before);
    assert!(leftovers(f.dir.path()).is_empty());
}

#[cfg(windows)]
#[test]
fn the_held_scan_cannot_be_renamed_onto_the_destination_during_export() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let before = fs::read(&f.scan.path).unwrap();
    let dest = f.out("dest.tif");
    let renamed = std::cell::Cell::new(None);
    let rename = || renamed.set(Some(fs::rename(&f.scan.path, &dest).is_ok()));
    let hooks = ExportHooks {
        before_second_check: Some(&rename),
        ..ExportHooks::default()
    };
    hooked(&f, &dest, &hooks).unwrap();
    assert_eq!(renamed.get(), Some(false), "the rename was not refused");
    assert_eq!(fs::read(&f.scan.path).unwrap(), before);
    assert_eq!(read_tiff(&dest).1.len(), 40 * 30 * 3);
    assert!(leftovers(f.dir.path()).is_empty());
}

#[test]
fn without_the_scans_identity_an_existing_file_is_never_replaced() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    // As on a system that does not report a file's identity.
    let mut scan = f.scan.clone();
    scan.source.file_id = None;
    let run = |dest: &Path| {
        let cancel = AtomicBool::new(false);
        let tiff = spec(TIFF16, ExportSize::Original, OutputProfile::Source);
        export(
            &f.renderer,
            &scan,
            &EditDoc::default(),
            &tiff,
            None,
            dest,
            agreed(&scan, dest),
            &f.mem,
            &progress(&cancel),
        )
    };
    let existing = f.out("existing.tif");
    fs::write(&existing, b"keep me").unwrap();
    let got = run(&existing);
    assert!(
        matches!(got, Err(EngineError::WouldOverwriteScan)),
        "{got:?}"
    );
    assert_eq!(fs::read(&existing).unwrap(), b"keep me");
    // A new file is still written.
    run(&f.out("new.tif")).unwrap();
    assert!(leftovers(f.dir.path()).is_empty());
}

#[test]
fn a_renamed_scan_still_exports_elsewhere() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let before = fs::read(&f.scan.path).unwrap();
    let moved = f.out("moved.tif");
    fs::rename(&f.scan.path, &moved).unwrap();
    let dest = f.out("dest.tif");
    hooked(&f, &dest, &ExportHooks::default()).unwrap();
    assert_eq!(read_tiff(&dest).1.len(), 40 * 30 * 3);
    assert_eq!(fs::read(&moved).unwrap(), before);
}

// R6-B1, the sign-off check: the export is put in place in one step that
// never replaces a file the export did not agree to replace.

fn is_tiff_export(path: &Path) -> bool {
    read_tiff(path).1.len() == 40 * 30 * 3
}

#[test]
fn a_file_arriving_at_a_new_destination_after_the_last_check_is_kept() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let dest = f.out("dest.tif");
    let arrives = || fs::write(&dest, b"theirs").unwrap();
    let hooks = ExportHooks {
        after_second_check: Some(&arrives),
        ..ExportHooks::default()
    };
    let got = hooked(&f, &dest, &hooks);
    assert!(
        matches!(
            got,
            Err(EngineError::DestinationChanged { kept_at: None, .. })
        ),
        "{got:?}"
    );
    assert_eq!(fs::read(&dest).unwrap(), b"theirs");
    assert!(leftovers(f.dir.path()).is_empty());
}

#[test]
fn replace_keeps_the_old_file_as_replaced() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let dest = f.out("dest.tif");
    fs::write(&dest, b"old export").unwrap();
    hooked(&f, &dest, &ExportHooks::default()).unwrap();
    assert!(is_tiff_export(&dest));
    // Never deleted (R6-B1, the closure check): a delete by name can reach
    // a file that arrived at that name after any check.
    assert_eq!(fs::read(f.out("dest.tif.replaced")).unwrap(), b"old export");
    assert_eq!(leftovers(f.dir.path()), ["dest.tif.replaced"]);
    // Again: the next free name.
    hooked(&f, &dest, &ExportHooks::default()).unwrap();
    assert!(is_tiff_export(&f.out("dest.tif.replaced.2")));
    assert_eq!(leftovers(f.dir.path()).len(), 2);
}

/// macOS, run by hand with `TMPDIR` on an exFAT or FAT disk (a USB drive
/// formatted for Windows), where no file can be moved without the risk of
/// replacing one: `TMPDIR=/Volumes/X/ cargo test -p pe-engine --test
/// export on_a_disk_that -- --ignored`. (Windows moves without replacing
/// on every disk.)
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs TMPDIR on an exFAT or FAT disk"]
fn on_a_disk_that_cannot_move_safely_replace_is_refused_first() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    // A new name: copied into place; the temporary file is removed.
    let fresh = f.out("fresh.tif");
    hooked(&f, &fresh, &ExportHooks::default()).unwrap();
    assert!(is_tiff_export(&fresh));
    // Replace: refused before anything changes.
    let dest = f.out("dest.tif");
    fs::write(&dest, b"old export").unwrap();
    let got = hooked(&f, &dest, &ExportHooks::default());
    assert!(
        matches!(got, Err(EngineError::CantReplaceHere(_))),
        "{got:?}"
    );
    assert_eq!(fs::read(&dest).unwrap(), b"old export");
    let mut left = leftovers(f.dir.path());
    // macOS adds `._` companion files on these disks.
    left.retain(|n| !n.starts_with("._"));
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_file_arriving_after_the_old_one_is_set_aside_keeps_both() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let dest = f.out("dest.tif");
    fs::write(&dest, b"old export").unwrap();
    let arrives = || fs::write(&dest, b"theirs").unwrap();
    let hooks = ExportHooks {
        before_install: Some(&arrives),
        ..ExportHooks::default()
    };
    let got = hooked(&f, &dest, &hooks);
    let kept = f.out("dest.tif.replaced");
    assert!(
        matches!(&got, Err(EngineError::DestinationChanged { kept_at: Some(at), .. }) if *at == kept),
        "{got:?}"
    );
    assert_eq!(fs::read(&dest).unwrap(), b"theirs");
    assert_eq!(fs::read(&kept).unwrap(), b"old export");
    assert_eq!(leftovers(f.dir.path()), ["dest.tif.replaced"]);
}

#[test]
fn a_different_file_swapped_in_for_the_approved_one_is_kept() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let dest = f.out("dest.tif");
    fs::write(&dest, b"old export").unwrap();
    let swap = || {
        fs::remove_file(&dest).unwrap();
        fs::write(&dest, b"someone else's").unwrap();
    };
    let hooks = ExportHooks {
        after_second_check: Some(&swap),
        ..ExportHooks::default()
    };
    let got = hooked(&f, &dest, &hooks);
    assert!(
        matches!(
            got,
            Err(EngineError::DestinationChanged { kept_at: None, .. })
        ),
        "{got:?}"
    );
    assert_eq!(fs::read(&dest).unwrap(), b"someone else's");
    assert!(leftovers(f.dir.path()).is_empty());
}

#[test]
fn the_moved_scan_swapped_in_for_the_approved_file_is_kept() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let before = fs::read(&f.scan.path).unwrap();
    // Moved before the export, so nothing holds it (Windows) either.
    let moved = f.out("moved.tif");
    fs::rename(&f.scan.path, &moved).unwrap();
    let dest = f.out("dest.tif");
    fs::write(&dest, b"old export").unwrap();
    let swap = || {
        fs::remove_file(&dest).unwrap();
        fs::rename(&moved, &dest).unwrap();
    };
    let hooks = ExportHooks {
        after_second_check: Some(&swap),
        ..ExportHooks::default()
    };
    let got = hooked(&f, &dest, &hooks);
    assert!(
        matches!(got, Err(EngineError::DestinationChanged { .. })),
        "{got:?}"
    );
    assert_eq!(fs::read(&dest).unwrap(), before);
    assert!(leftovers(f.dir.path()).is_empty());
}

#[test]
fn an_approved_file_gone_before_the_end_is_simply_not_there_to_replace() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let dest = f.out("dest.tif");
    fs::write(&dest, b"old export").unwrap();
    let gone = || fs::remove_file(&dest).unwrap();
    let hooks = ExportHooks {
        after_second_check: Some(&gone),
        ..ExportHooks::default()
    };
    hooked(&f, &dest, &hooks).unwrap();
    assert!(is_tiff_export(&dest));
    assert!(leftovers(f.dir.path()).is_empty());
}

#[test]
fn bad_sizes_are_refused_by_export_too() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let dest = f.out("dest.tif");
    fs::write(&dest, b"keep me").unwrap();
    for bad_spec in [
        spec(TIFF16, ExportSize::LongEdgePx(0), OutputProfile::Source),
        spec(
            ExportFormat::Jpeg { quality: 0 },
            ExportSize::Original,
            OutputProfile::Srgb,
        ),
    ] {
        let got = f.export(&EditDoc::default(), &bad_spec, &dest);
        assert!(matches!(got, Err(EngineError::BadExportSize(_))), "{got:?}");
        assert_eq!(fs::read(&dest).unwrap(), b"keep me");
        assert!(leftovers(f.dir.path()).is_empty());
    }
}

#[test]
fn oversized_jpeg_is_refused_before_allocation() {
    let f = Fixture::new(64, 64, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let small = ScanMemory::new(64 * MIB);
    let dest = f.out("big.jpg");
    let cancel = AtomicBool::new(false);
    let jpeg = spec(
        ExportFormat::Jpeg { quality: 90 },
        ExportSize::LongEdgePx(20_000),
        OutputProfile::Srgb,
    );
    let got = export(
        &f.renderer,
        &f.scan,
        &EditDoc::default(),
        &jpeg,
        None,
        &dest,
        Destination::Absent,
        &small,
        &progress(&cancel),
    );
    assert!(matches!(got, Err(EngineError::TooLarge { .. })), "{got:?}");
    assert_eq!(small.used(), 0);
    assert!(!dest.exists());
    assert!(leftovers(f.dir.path()).is_empty());
    // A TIFF streams: no whole-image buffer, so it is not refused.
    let tiff = spec(TIFF16, ExportSize::LongEdgePx(4000), OutputProfile::Source);
    let tiff_dest = f.out("big.tif");
    export(
        &f.renderer,
        &f.scan,
        &EditDoc::default(),
        &tiff,
        None,
        &tiff_dest,
        Destination::Absent,
        &small,
        &progress(&cancel),
    )
    .unwrap();
    assert_eq!(read_tiff(&tiff_dest).0.image_page().width, 4000);
}

#[test]
fn export_to_unicode_path() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let folder = f.out("Søup — Copy (2)");
    fs::create_dir(&folder).unwrap();
    let dest = folder.join("été_1.tif");
    f.export(
        &EditDoc::default(),
        &spec(TIFF16, ExportSize::Original, OutputProfile::Source),
        &dest,
    )
    .unwrap();
    assert_eq!(read_tiff(&dest).0.image_page().width, 40);
}

#[test]
fn cyanoneg_shape() {
    let f = Fixture::new(
        600,
        400,
        Depth::U8,
        Chan::Rgb,
        Some(&IccProfile::adobe_rgb()),
    );
    let dest = f.out("cyanoneg.tif");
    f.export(
        &EditDoc::default(),
        &spec(
            ExportFormat::Tiff {
                sixteen_bit: true,
                lzw: false,
            },
            ExportSize::Print {
                long_edge_mm: 200.0,
                ppi: 360.0,
            },
            OutputProfile::Srgb,
        ),
        &dest,
    )
    .unwrap();
    let (tiff, _) = read_tiff(&dest);
    let page = tiff.image_page();
    assert_eq!(page.depth, SampleDepth::U16);
    assert_eq!((page.width, page.height), (2835, 1890));
    assert_eq!(tiff.meta().dpi, Some(360.0));
    assert_eq!(tiff.meta().icc.as_deref(), Some(IccProfile::srgb().bytes()));
}

#[test]
fn grey_scan_exports_as_neutral_colour_jpeg() {
    let f = Fixture::new(64, 48, Depth::U8, Chan::Gray, None);
    let dest = f.out("grey.jpg");
    f.export(
        &EditDoc::default(),
        &spec(
            ExportFormat::Jpeg { quality: 95 },
            ExportSize::Original,
            OutputProfile::Srgb,
        ),
        &dest,
    )
    .unwrap();
    let bytes = fs::read(&dest).unwrap();
    let mut decoder =
        zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(&bytes));
    let pixels = decoder.decode().unwrap();
    let info = decoder.info().unwrap();
    assert_eq!((info.width, info.height, info.components), (64, 48, 3));
    // Neutral: the three channels of each pixel agree, near enough for JPEG.
    for px in pixels.as_chunks::<3>().0 {
        let (lo, hi) = (px.iter().min().unwrap(), px.iter().max().unwrap());
        assert!(hi - lo <= 3, "{px:?}");
    }
}

/// What an export of `f` at original size, unturned, must hold: every row
/// rendered, converted to `profile` and quantised on its own, in order, the
/// 8-bit dither using the row's own number. However the export splits the
/// work, the file must hold exactly this.
fn one_row_at_a_time(f: &Fixture, profile: &IccProfile, out_ch: u8, sixteen_bit: bool) -> Samples {
    use pe_color::{Ch, FromWorking, quantize_u8, quantize_u16};
    let level = &*f.scan.level0;
    let (w, h, src_ch) = (level.width, level.height, level.channels);
    let ch = |n: u8| if n == 1 { Ch::Gray } else { Ch::Rgb };
    let to_out = FromWorking::new(profile, ch(src_ch), ch(out_ch)).unwrap();
    let mut working = vec![0.0f32; w as usize * usize::from(src_ch)];
    let mut converted = vec![0.0f32; w as usize * usize::from(out_ch)];
    let (mut u8s, mut u16s) = (Vec::new(), Vec::new());
    for y in 0..h {
        f.renderer
            .working_rows(&EditDoc::default(), y, 1, &mut working)
            .unwrap();
        to_out.apply(&working, &mut converted);
        if sixteen_bit {
            let mut row = vec![0u16; converted.len()];
            quantize_u16(&converted, &mut row);
            u16s.extend(row);
        } else {
            let mut row = vec![0u8; converted.len()];
            quantize_u8(&converted, &mut row, 0, y, u32::from(out_ch));
            u8s.extend(row);
        }
    }
    if sixteen_bit {
        Samples::U16(u16s)
    } else {
        Samples::U8(u8s)
    }
}

#[test]
fn export_rows_match_one_row_at_a_time() {
    // Tall enough for many strips and a short last one, and for the work to
    // be split however the export likes.
    let cases = [
        (Depth::U8, Chan::Rgb, false, OutputProfile::AdobeRgb, 3),
        (Depth::U16, Chan::Rgb, true, OutputProfile::ProPhoto, 3),
        (Depth::U8, Chan::Gray, false, OutputProfile::Srgb, 3),
        (Depth::U16, Chan::Gray, true, OutputProfile::GrayGamma22, 1),
    ];
    let srgb = IccProfile::srgb();
    for (depth, chan, sixteen_bit, out, out_ch) in cases {
        let icc = (chan == Chan::Rgb).then_some(&srgb);
        let f = Fixture::new(150, 701, depth, chan, icc);
        let dest = f.out("out.tif");
        let format = ExportFormat::Tiff {
            sixteen_bit,
            lzw: true,
        };
        let s = spec(format, ExportSize::Original, out);
        f.export(&EditDoc::default(), &s, &dest).unwrap();
        let profile = pe_engine::resolve_output_profile(&s, &f.scan, &EditDoc::default()).unwrap();
        let want = one_row_at_a_time(&f, &profile, out_ch, sixteen_bit);
        let (_, have) = read_tiff(&dest);
        assert!(have == want, "{depth:?} {chan:?} → {:?}", s.profile);
    }
}

// S2-F1 to S2-F3: the stage 1 sign-off's conditions for export.

/// Exports with what the user agreed to when choosing `dest`.
fn agreed_to(
    f: &Fixture,
    dest: &Path,
    expected: Destination,
    hooks: &ExportHooks,
) -> Result<(), EngineError> {
    let cancel = AtomicBool::new(false);
    let tiff = spec(TIFF16, ExportSize::Original, OutputProfile::Source);
    export_hooked(
        &f.renderer,
        &f.scan,
        &EditDoc::default(),
        &tiff,
        None,
        dest,
        expected,
        &f.mem,
        &progress(&cancel),
        hooks,
    )
}

/// What the window would be told about `dest` now: it must be a file that
/// may be replaced.
fn present(f: &Fixture, dest: &Path) -> SourceStamp {
    match destination_now(dest, &f.scan) {
        DestinationNow::Present(stamp) => stamp,
        other => panic!("{dest:?}: {other:?}"),
    }
}

#[test]
fn confirmed_replace_refuses_a_file_changed_while_waiting() {
    // The reviewer's check: Replace confirmed on old.tif, then, while the
    // job waits, another file takes its name.
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let dest = f.out("old.tif");
    fs::write(&dest, b"the one shown").unwrap();
    let confirmed = Destination::Confirmed(present(&f, &dest));
    let moved = f.out("moved away.tif");
    fs::rename(&dest, &moved).unwrap();
    fs::write(&dest, b"a different file").unwrap();
    let got = agreed_to(&f, &dest, confirmed, &ExportHooks::default());
    assert!(
        matches!(&got, Err(EngineError::ConfirmAgain(at)) if *at == dest),
        "{got:?}"
    );
    assert_eq!(fs::read(&moved).unwrap(), b"the one shown");
    assert_eq!(fs::read(&dest).unwrap(), b"a different file");
    assert!(leftovers(f.dir.path()).is_empty());
}

#[test]
fn the_same_file_changed_in_place_while_waiting_is_asked_again() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let dest = f.out("old.tif");
    fs::write(&dest, b"the one shown").unwrap();
    let confirmed = Destination::Confirmed(present(&f, &dest));
    // The same file, written to: only its modified time changes.
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    fs::File::options()
        .write(true)
        .open(&dest)
        .unwrap()
        .set_modified(later)
        .unwrap();
    let got = agreed_to(&f, &dest, confirmed, &ExportHooks::default());
    assert!(
        matches!(&got, Err(EngineError::ConfirmAgain(at)) if *at == dest),
        "{got:?}"
    );
    assert_eq!(fs::read(&dest).unwrap(), b"the one shown");
    assert!(leftovers(f.dir.path()).is_empty());
}

#[test]
fn absent_destination_refuses_a_file_that_appeared() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let dest = f.out("new.tif");
    assert_eq!(destination_now(&dest, &f.scan), DestinationNow::Absent);
    fs::write(&dest, b"arrived while waiting").unwrap();
    let got = agreed_to(&f, &dest, Destination::Absent, &ExportHooks::default());
    assert!(
        matches!(&got, Err(EngineError::ConfirmAgain(at)) if *at == dest),
        "{got:?}"
    );
    assert!(got.unwrap_err().to_string().contains("new.tif"));
    assert_eq!(fs::read(&dest).unwrap(), b"arrived while waiting");
    assert!(leftovers(f.dir.path()).is_empty());
}

#[test]
fn a_confirmed_file_gone_while_waiting_is_simply_not_there_to_replace() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let dest = f.out("old.tif");
    fs::write(&dest, b"the one shown").unwrap();
    let confirmed = Destination::Confirmed(present(&f, &dest));
    fs::remove_file(&dest).unwrap();
    agreed_to(&f, &dest, confirmed, &ExportHooks::default()).unwrap();
    assert!(is_tiff_export(&dest));
    assert!(leftovers(f.dir.path()).is_empty());
}

#[test]
fn destination_now_names_folders_broken_links_and_the_scan_unusable() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let unusable = |dest: &Path| match destination_now(dest, &f.scan) {
        DestinationNow::Unusable(why) => why,
        other => panic!("{dest:?}: {other:?}"),
    };
    // Nothing there, and an ordinary file.
    assert_eq!(
        destination_now(&f.out("free.tif"), &f.scan),
        DestinationNow::Absent
    );
    let file = f.out("file.tif");
    fs::write(&file, b"an old export").unwrap();
    assert!(matches!(
        destination_now(&file, &f.scan),
        DestinationNow::Present(s) if s.len == 13
    ));
    // A folder.
    let folder = f.out("folder.tif");
    fs::create_dir(&folder).unwrap();
    assert!(unusable(&folder).contains("folder"));
    // A link to nothing.
    #[cfg(unix)]
    {
        let dangling = f.out("dangling.tif");
        std::os::unix::fs::symlink(f.out("nowhere.tif"), &dangling).unwrap();
        assert!(unusable(&dangling).contains("link"));
    }
    // The scan itself, by its name and through a hard link.
    let scan = EngineError::WouldOverwriteScan.to_string();
    assert_eq!(unusable(&f.scan.path), scan);
    let hard = f.out("hard link.tif");
    fs::hard_link(&f.scan.path, &hard).unwrap();
    assert_eq!(unusable(&hard), scan);
    // A file whose identity is unknown could be the scan.
    let mut unknown = f.scan.clone();
    unknown.source.file_id = None;
    assert!(matches!(
        destination_now(&file, &unknown),
        DestinationNow::Unusable(_)
    ));
}

/// S2-F2, by the hook that makes the export copy into place from a source
/// whose reads fail after the new file is made (R-C7).
#[cfg(unix)]
#[test]
fn a_failed_copy_names_what_it_left() {
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let before = fs::read(&f.scan.path).unwrap();
    let dest = f.out("copied.tif");
    let hooks = ExportHooks {
        force_copy_failing_read: true,
        ..ExportHooks::default()
    };
    let got = agreed_to(&f, &dest, Destination::Absent, &hooks);
    assert!(
        matches!(
            &got,
            Err(EngineError::LeftIncomplete { dest: at, emptied: true }) if *at == dest
        ),
        "{got:?}"
    );
    let message = got.unwrap_err().to_string();
    assert_eq!(
        message,
        "Couldn't finish saving copied.tif: an empty file was left with that name. \
         Delete it, or export under a new name."
    );
    // Empty, or not there at all; never a part of the export.
    assert!(fs::metadata(&dest).map_or(true, |m| m.len() == 0));
    assert_eq!(fs::read(&f.scan.path).unwrap(), before);
    // The export's own temporary file is gone; nothing else was touched.
    assert!(leftovers(f.dir.path()).is_empty());
}

#[test]
fn kept_copies_are_never_overwritten_and_running_out_says_so() {
    // The reviewer's check: with every `.replaced` name taken, Replace is
    // refused, and no kept copy is overwritten.
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let dest = f.out("dest.tif");
    fs::write(&dest, b"old export").unwrap();
    let kept: Vec<(PathBuf, Vec<u8>)> = (1..=1000u32)
        .map(|n| {
            let name = match n {
                1 => "dest.tif.replaced".to_string(),
                n => format!("dest.tif.replaced.{n}"),
            };
            (f.out(&name), format!("kept {n}").into_bytes())
        })
        .collect();
    // Room while one name is free.
    for (path, bytes) in &kept[..999] {
        fs::write(path, bytes).unwrap();
    }
    assert!(can_keep_old(&dest));
    let (last, bytes) = &kept[999];
    fs::write(last, bytes).unwrap();
    assert!(!can_keep_old(&dest));
    let confirmed = Destination::Confirmed(present(&f, &dest));
    let got = agreed_to(&f, &dest, confirmed, &ExportHooks::default());
    assert!(
        matches!(&got, Err(EngineError::TooManyKept(at)) if *at == dest),
        "{got:?}"
    );
    assert_eq!(
        got.unwrap_err().to_string(),
        "There are already 1,000 kept copies of dest.tif (files ending .replaced). \
         Delete some, or export under a new name."
    );
    assert_eq!(fs::read(&dest).unwrap(), b"old export");
    for (path, bytes) in &kept {
        assert_eq!(&fs::read(path).unwrap(), bytes, "{path:?}");
    }
    let parts = fs::read_dir(f.dir.path())
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".part")
        })
        .count();
    assert_eq!(parts, 0);
}

// ------------------------------------------------- tone (stage 2, Task 8)

const TIFF8: ExportFormat = ExportFormat::Tiff {
    sixteen_bit: false,
    lzw: true,
};

fn toned(tone: Tone) -> EditDoc {
    EditDoc {
        tone,
        ..EditDoc::default()
    }
}

/// Some pixel whose channels are more than `by` apart.
fn has_colour<T: Copy + Into<u32>>(rgb: &[T], by: u32) -> bool {
    rgb.as_chunks::<3>().0.iter().any(|px| {
        let [r, g, b] = px.map(Into::into);
        r.max(g).max(b) - r.min(g).min(b) > by
    })
}

/// The sentence for a toned photo in a greyscale profile (call C15).
const TONED_NEEDS_COLOUR: &str =
    "A toned photo needs a colour profile. Choose sRGB, Adobe RGB or another colour one.";
/// Stage 1's, kept for a colour photo with black-and-white off.
const COLOUR_IN_GREY: &str =
    "That export size can't be used: a colour scan can't be written in a greyscale profile yet.";

#[test]
fn screen_and_export_agree_with_tone_set() {
    let srgb = IccProfile::srgb();
    let f = Fixture::new(300, 200, Depth::U8, Chan::Rgb, Some(&srgb));
    let doc = toned(colour_tone());
    let s = spec(TIFF8, ExportSize::Original, OutputProfile::Srgb);
    let dest = f.out("toned.tif");
    f.export(&doc, &s, &dest).unwrap();
    let (_, Samples::U8(have)) = read_tiff(&dest) else {
        panic!("not 8-bit")
    };
    let plain = f.out("plain.tif");
    f.export(&EditDoc::default(), &s, &plain).unwrap();
    let (_, untoned) = read_tiff(&plain);
    assert!(
        untoned != Samples::U8(have.clone()),
        "the export ignores the tone"
    );

    // The screen's tile at level 0 holds the whole picture.
    let id = TileId {
        level: 0,
        tx: 0,
        ty: 0,
    };
    // The exact promise is the Little CMS path's; the fast display path
    // has its own, within one step (S2-M5).
    f.renderer.use_fast_display(false);
    let tile = f.renderer.display_tile(&doc, id, &srgb).unwrap();
    assert_eq!((tile.width, tile.height), (300, 200));
    let stride = (tile.width + 2 * GUTTER) as usize;
    for y in 0..200usize {
        for x in 0..300usize {
            let at = ((y + GUTTER as usize) * stride + x + GUTTER as usize) * 4;
            let screen = &tile.rgba[at..at + 3];
            let file = &have[(y * 300 + x) * 3..][..3];
            assert_eq!(screen, file, "({x}, {y})");
        }
    }
}

#[test]
fn toned_grey_scan_becomes_rgb_everywhere() {
    let f = Fixture::new(120, 80, Depth::U8, Chan::Gray, None);
    let doc = toned(toned_tone());
    assert_eq!(doc.tone.output_channels(1), 3);

    // The screen.
    let id = TileId {
        level: 0,
        tx: 0,
        ty: 0,
    };
    let tile = f
        .renderer
        .display_tile(&doc, id, &IccProfile::srgb())
        .unwrap();
    let rgb: Vec<u8> = tile
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|px| [px[0], px[1], px[2]])
        .collect();
    assert!(has_colour(&rgb, 4), "the screen shows grey");

    // A TIFF under "Source": RGB, in Adobe RGB (call C3).
    let dest = f.out("toned.tif");
    let s = spec(TIFF16, ExportSize::Original, OutputProfile::Source);
    assert_eq!(check_export(&s, &f.scan, &doc).unwrap().out_channels, 3);
    f.export(&doc, &s, &dest).unwrap();
    let (tiff, samples) = read_tiff(&dest);
    assert_eq!(tiff.image_page().channels, pe_io::Channels::Rgb);
    assert!(tiff.meta().icc.as_deref() == Some(IccProfile::adobe_rgb().bytes()));
    let Samples::U16(samples) = samples else {
        panic!("not 16-bit")
    };
    assert!(has_colour(&samples, 1000), "the TIFF is grey");

    // A JPEG: RGB, and toned.
    let dest = f.out("toned.jpg");
    let s = spec(
        ExportFormat::Jpeg { quality: 95 },
        ExportSize::Original,
        OutputProfile::Srgb,
    );
    f.export(&doc, &s, &dest).unwrap();
    let bytes = fs::read(&dest).unwrap();
    let mut decoder =
        zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(&bytes));
    let pixels = decoder.decode().unwrap();
    assert_eq!(decoder.info().unwrap().components, 3);
    assert!(has_colour(&pixels, 6), "the JPEG is grey");

    // The stored preview.
    let (input, _) = f.renderer.effective_input_profile(&doc).unwrap();
    let (_, _, preview) = render_preview(
        &f.scan.level0,
        LevelAt::of_level0(&f.scan.level0),
        &input,
        &doc,
        &Develop::build(&doc, f.scan.level0.channels),
        256,
    )
    .unwrap();
    assert!(has_colour(&preview, 4), "the preview is grey");
}

#[test]
fn bw_colour_scan_is_one_channel_and_can_be_written_grey() {
    let adobe = IccProfile::adobe_rgb();
    let f = Fixture::new(120, 80, Depth::U16, Chan::Rgb, Some(&adobe));
    let doc = toned(bw_tone());
    assert_eq!(doc.tone.output_channels(3), 1);

    // Gray Gamma 2.2: a one-channel TIFF.
    let s = spec(TIFF16, ExportSize::Original, OutputProfile::GrayGamma22);
    assert_eq!(check_export(&s, &f.scan, &doc).unwrap().out_channels, 1);
    let dest = f.out("grey.tif");
    f.export(&doc, &s, &dest).unwrap();
    let (tiff, samples) = read_tiff(&dest);
    assert_eq!(tiff.image_page().channels, pe_io::Channels::Gray);
    assert!(tiff.meta().icc.as_deref() == Some(IccProfile::gray_gamma22().bytes()));
    let Samples::U16(grey) = samples else {
        panic!("not 16-bit")
    };
    assert_eq!(grey.len(), 120 * 80);
    assert!(grey.iter().any(|v| *v != grey[0]), "the picture is flat");

    // sRGB: exact neutrals, R = G = B in every pixel, in 16 and in 8 bits.
    for format in [TIFF16, TIFF8] {
        let s = spec(format.clone(), ExportSize::Original, OutputProfile::Srgb);
        let dest = f.out("neutral.tif");
        f.export(&doc, &s, &dest).unwrap();
        let (tiff, samples) = read_tiff(&dest);
        assert_eq!(tiff.image_page().channels, pe_io::Channels::Rgb);
        let neutral = match &samples {
            Samples::U16(v) => v
                .as_chunks::<3>()
                .0
                .iter()
                .all(|p| p[0] == p[1] && p[1] == p[2]),
            Samples::U8(v) => v
                .as_chunks::<3>()
                .0
                .iter()
                .all(|p| p[0] == p[1] && p[1] == p[2]),
        };
        assert!(neutral, "{format:?}: a pixel is not neutral");
    }
}

#[test]
fn bw_colour_scan_under_source_is_neutral_rgb_in_its_own_profile() {
    // "The scan's own" profile keeps a black-and-white colour photo a colour
    // file in the scan's profile, every pixel neutral; Gray Gamma 2.2 only
    // when chosen (call C3; Ste's choice on decision 42).
    let srgb = IccProfile::srgb();
    let tagged = Fixture::new(64, 48, Depth::U8, Chan::Rgb, Some(&srgb));
    // A colour scan with no profile of its own is read as sRGB and
    // written in Adobe RGB, as in stage 1.
    let untagged = Fixture::new(64, 48, Depth::U16, Chan::Rgb, None);
    let doc = toned(bw_tone());
    for (f, own) in [
        (&tagged, srgb.clone()),
        (&untagged, IccProfile::adobe_rgb()),
    ] {
        for format in [TIFF16, TIFF8] {
            let s = spec(format.clone(), ExportSize::Original, OutputProfile::Source);
            assert_eq!(check_export(&s, &f.scan, &doc).unwrap().out_channels, 3);
            let profile = resolve_output_profile(&s, &f.scan, &doc).unwrap();
            assert!(
                profile.bytes() == own.bytes(),
                "{format:?}: not the scan's own"
            );
            let dest = f.out("source.tif");
            f.export(&doc, &s, &dest).unwrap();
            let (tiff, samples) = read_tiff(&dest);
            assert_eq!(tiff.image_page().channels, pe_io::Channels::Rgb);
            assert!(tiff.meta().icc.as_deref() == Some(own.bytes()));
            let (neutral, flat) = match &samples {
                Samples::U16(v) => {
                    let px = v.as_chunks::<3>().0;
                    (
                        px.iter().all(|p| p[0] == p[1] && p[1] == p[2]),
                        px.iter().all(|p| *p == px[0]),
                    )
                }
                Samples::U8(v) => {
                    let px = v.as_chunks::<3>().0;
                    (
                        px.iter().all(|p| p[0] == p[1] && p[1] == p[2]),
                        px.iter().all(|p| *p == px[0]),
                    )
                }
            };
            assert!(neutral, "{format:?}: a pixel is not neutral");
            assert!(!flat, "{format:?}: the picture is flat");
        }
    }
}

#[test]
fn toned_photo_in_a_grey_profile_is_refused() {
    let grey_profiles = [
        OutputProfile::GrayGamma22,
        OutputProfile::Custom {
            name: "My grey".into(),
            icc_base64: base64_of(IccProfile::gray_gamma22().bytes()),
        },
    ];
    let grey_scan = Fixture::new(64, 48, Depth::U8, Chan::Gray, None);
    let colour_scan = Fixture::new(64, 48, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let cases = [
        (&grey_scan, toned_tone(), TONED_NEEDS_COLOUR),
        (&colour_scan, toned_tone(), TONED_NEEDS_COLOUR),
        // A colour photo with black-and-white off keeps stage 1's sentence.
        (&colour_scan, colour_tone(), COLOUR_IN_GREY),
        (&colour_scan, Tone::default(), COLOUR_IN_GREY),
    ];
    for (f, tone, why) in cases {
        let doc = toned(tone);
        for profile in &grey_profiles {
            let s = spec(TIFF16, ExportSize::Original, profile.clone());
            let refused = |result: Result<(), EngineError>| match result {
                Err(err) => err.to_string(),
                Ok(()) => "exported".into(),
            };
            assert_eq!(
                refused(check_export(&s, &f.scan, &doc).map(drop)),
                why,
                "{profile:?}"
            );
            let dest = f.out("refused.tif");
            assert_eq!(refused(f.export(&doc, &s, &dest)), why, "{profile:?}");
            assert!(!dest.exists());
            assert!(leftovers(f.dir.path()).is_empty());
        }
    }
    // The toned photo in a colour profile is fine.
    let doc = toned(toned_tone());
    let s = spec(TIFF16, ExportSize::Original, OutputProfile::Srgb);
    assert!(grey_scan.export(&doc, &s, &grey_scan.out("ok.tif")).is_ok());
}

fn base64_of(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// An export made smaller holds exactly the toned rows resized: tone comes
/// before the Resizer, in design order (A10), for a colour photo, a toned
/// grey scan (one channel to three) and a black-and-white colour photo
/// (three to one).
#[test]
fn a_resized_export_tones_before_it_resizes() {
    use pe_color::{Ch, FromWorking, quantize_u16};
    let srgb = IccProfile::srgb();
    let cases = [
        (Chan::Rgb, colour_tone(), OutputProfile::Srgb),
        (Chan::Gray, toned_tone(), OutputProfile::AdobeRgb),
        (Chan::Rgb, bw_tone(), OutputProfile::GrayGamma22),
    ];
    for (chan, tone, out) in cases {
        let icc = (chan == Chan::Rgb).then_some(&srgb);
        let f = Fixture::new(300, 200, Depth::U8, chan, icc);
        let doc = toned(tone);
        let s = spec(TIFF16, ExportSize::LongEdgePx(110), out.clone());
        let dest = f.out("small.tif");
        f.export(&doc, &s, &dest).unwrap();
        let (_, Samples::U16(have)) = read_tiff(&dest) else {
            panic!("not 16-bit")
        };

        // Every row toned, then resized, then converted and quantised.
        let resolved = check_export(&s, &f.scan, &doc).unwrap();
        let (out_w, out_h, out_ch) = (resolved.width, resolved.height, resolved.out_channels);
        let stage = f.renderer.tone_stage(&doc.tone).unwrap();
        let (scan_ch, tone_ch) = (stage.in_channels(), stage.out_channels());
        let profile = resolve_output_profile(&s, &f.scan, &doc).unwrap();
        let ch = |n: u8| if n == 1 { Ch::Gray } else { Ch::Rgb };
        let to_out = FromWorking::new(&profile, ch(tone_ch), ch(out_ch)).unwrap();
        let mut resizer = Resizer::new(300, 200, out_w, out_h, tone_ch).unwrap();
        let mut working = vec![0.0f32; 300 * usize::from(scan_ch)];
        let mut row = vec![0.0f32; 300 * usize::from(tone_ch)];
        let mut want = Vec::new();
        let mut take = |done: &[f32]| {
            let mut converted = vec![0.0f32; out_w as usize * usize::from(out_ch)];
            to_out.apply(done, &mut converted);
            let mut q = vec![0u16; converted.len()];
            quantize_u16(&converted, &mut q);
            want.extend(q);
        };
        for y in 0..200 {
            f.renderer.working_rows(&doc, y, 1, &mut working).unwrap();
            stage.apply(&working, &mut row);
            resizer.push_row(&row, &mut take);
        }
        resizer.finish(&mut take);
        assert_eq!(want.len(), (out_w * out_h) as usize * usize::from(out_ch));
        assert!(
            have == want,
            "{chan:?} → {out:?}: not toned before resizing"
        );
    }
}

/// Asserts that `f`'s level-0 screen tile in sRGB holds, pixel for pixel,
/// the RGB of an 8-bit export of `doc` in `profile` at original size (an
/// sRGB file: `profile` must come to sRGB).
fn assert_screen_is_the_export(f: &Fixture, doc: &EditDoc, profile: OutputProfile) {
    let srgb = IccProfile::srgb();
    let s = spec(TIFF8, ExportSize::Original, profile.clone());
    let dest = f.out("screen.tif");
    f.export(doc, &s, &dest).unwrap();
    let (tiff, Samples::U8(have)) = read_tiff(&dest) else {
        panic!("not 8-bit")
    };
    assert_eq!(
        tiff.image_page().channels,
        pe_io::Channels::Rgb,
        "{profile:?}"
    );
    assert!(
        tiff.meta().icc.as_deref() == Some(srgb.bytes()),
        "{profile:?}: not sRGB"
    );
    let id = TileId {
        level: 0,
        tx: 0,
        ty: 0,
    };
    // The exact promise is the Little CMS path's (S2-M5).
    f.renderer.use_fast_display(false);
    let tile = f.renderer.display_tile(doc, id, &srgb).unwrap();
    let (w, h) = (tile.width as usize, tile.height as usize);
    assert_eq!(have.len(), w * h * 3);
    let stride = w + 2 * GUTTER as usize;
    for y in 0..h {
        for x in 0..w {
            let at = ((y + GUTTER as usize) * stride + x + GUTTER as usize) * 4;
            let screen = &tile.rgba[at..at + 3];
            let file = &have[(y * w + x) * 3..][..3];
            assert_eq!(screen, file, "{profile:?}: ({x}, {y})");
        }
    }
}

/// The screen and the export agree exactly when tone changes the channel
/// count (A13, A2): a toned grey scan (one channel to three), and a colour
/// photo made black-and-white (three to one) written in sRGB, under
/// "Source" (here the scan's own sRGB, neutral colour), and in Gray Gamma
/// 2.2 when chosen.
#[test]
fn screen_and_export_agree_when_tone_changes_the_channels() {
    let srgb = IccProfile::srgb();
    let grey = Fixture::new(150, 100, Depth::U8, Chan::Gray, None);
    assert_screen_is_the_export(&grey, &toned(toned_tone()), OutputProfile::Srgb);
    let colour = Fixture::new(150, 100, Depth::U8, Chan::Rgb, Some(&srgb));
    let bw = toned(bw_tone());
    assert_screen_is_the_export(&colour, &bw, OutputProfile::Srgb);
    assert_screen_is_the_export(&colour, &bw, OutputProfile::Source);

    // Gray Gamma 2.2 is no RGB screen's profile, so the grey file is held
    // to what the screen is made from: the same toned rows, converted to
    // Gray Gamma 2.2 and dithered by position, exactly.
    use pe_color::{Ch, FromWorking, quantize_u8};
    let s = spec(TIFF8, ExportSize::Original, OutputProfile::GrayGamma22);
    let dest = colour.out("grey.tif");
    colour.export(&bw, &s, &dest).unwrap();
    let (_, Samples::U8(have)) = read_tiff(&dest) else {
        panic!("not 8-bit")
    };
    let stage = colour.renderer.tone_stage(&bw.tone).unwrap();
    let to_grey = FromWorking::new(&IccProfile::gray_gamma22(), Ch::Gray, Ch::Gray).unwrap();
    let mut working = vec![0.0f32; 150 * 3];
    let (mut toned_row, mut encoded) = (vec![0.0f32; 150], vec![0.0f32; 150]);
    let mut want = Vec::new();
    for y in 0..100 {
        colour
            .renderer
            .working_rows(&bw, y, 1, &mut working)
            .unwrap();
        stage.apply(&working, &mut toned_row);
        to_grey.apply(&toned_row, &mut encoded);
        let mut row = vec![0u8; 150];
        quantize_u8(&encoded, &mut row, 0, y, 1);
        want.extend(row);
    }
    assert!(have == want, "the grey file is not the toned rows");
}

/// A JPEG of a black-and-white colour photo is neutral sRGB colour.
#[test]
fn bw_colour_jpeg_is_neutral_srgb() {
    let f = Fixture::new(
        64,
        48,
        Depth::U16,
        Chan::Rgb,
        Some(&IccProfile::adobe_rgb()),
    );
    let dest = f.out("bw.jpg");
    let s = spec(
        ExportFormat::Jpeg { quality: 95 },
        ExportSize::Original,
        OutputProfile::Source,
    );
    f.export(&toned(bw_tone()), &s, &dest).unwrap();
    let bytes = fs::read(&dest).unwrap();
    let mut decoder =
        zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(&bytes));
    let pixels = decoder.decode().unwrap();
    assert_eq!(decoder.info().unwrap().components, 3);
    assert!(decoder.icc_profile().as_deref() == Some(IccProfile::srgb().bytes()));
    assert!(!has_colour(&pixels, 1), "a pixel is not neutral");
    assert!(
        pixels.iter().any(|v| *v != pixels[0]),
        "the picture is flat"
    );
}

/// Runs the ignored test `child` in a child process with `PE_PIPE_DIR` set
/// to a folder this test owns; fails if it hasn't finished within 3 s (a
/// pipe opened to read waits for a writer: the child is then killed), or if
/// it failed (S2-I3).
#[cfg(unix)]
fn bounded_child(child: &str) {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let owned = tempfile::tempdir().unwrap();
    let mut run = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", child, "--nocapture"])
        .env("PE_PIPE_DIR", owned.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(status) = run.try_wait().unwrap() {
            let output = run.wait_with_output().unwrap();
            assert!(
                status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        if Instant::now() >= deadline {
            run.kill().unwrap();
            let output = run.wait_with_output().unwrap();
            panic!(
                "{child} waited on a pipe; killed. {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A pipe with no writer at `path`.
#[cfg(unix)]
fn make_pipe(path: &Path) {
    let made = std::process::Command::new("mkfifo")
        .arg(path)
        .status()
        .unwrap();
    assert!(made.success());
}

/// The folder the parent test gave; `None` when a child is run alone
/// (`--ignored`), which then does nothing.
#[cfg(unix)]
fn pipe_dir() -> Option<PathBuf> {
    std::env::var_os("PE_PIPE_DIR").map(PathBuf::from)
}

#[cfg(unix)]
#[test]
fn a_pipe_or_a_link_to_one_is_not_an_ordinary_file() {
    bounded_child("pipe_destination_child");
}

#[cfg(unix)]
#[test]
#[ignore = "child; run only through a_pipe_or_a_link_to_one_is_not_an_ordinary_file"]
fn pipe_destination_child() {
    let Some(dir) = pipe_dir() else { return };
    let mut page = PageSpec::new(8, 8, Depth::U8, Chan::Rgb);
    page.icc = Some(IccProfile::srgb().bytes().to_vec());
    let path = write_file(&dir, "scan.tif", &write_tiff(&[page], Endian::Little));
    let scan = load(&path, &ScanMemory::new(64 * MIB), &Linearizer::identity()).unwrap();
    let pipe = dir.join("pipe.tif");
    make_pipe(&pipe);
    let link = dir.join("link.tif");
    std::os::unix::fs::symlink(&pipe, &link).unwrap();
    for dest in [&pipe, &link] {
        match destination_now(dest, &scan) {
            DestinationNow::Unusable(why) => {
                assert!(why.contains("isn't an ordinary file"), "{dest:?}: {why}");
            }
            other => panic!("{dest:?}: {other:?}"),
        }
    }
}

#[cfg(unix)]
#[test]
fn an_export_started_at_a_pipe_is_refused_without_waiting() {
    bounded_child("pipe_export_child");
}

#[cfg(unix)]
#[test]
#[ignore = "child; run only through an_export_started_at_a_pipe_is_refused_without_waiting"]
fn pipe_export_child() {
    use std::os::unix::fs::FileTypeExt;
    let Some(dir) = pipe_dir() else { return };
    let f = Fixture::new(40, 30, Depth::U8, Chan::Rgb, Some(&IccProfile::srgb()));
    let before = fs::read(&f.scan.path).unwrap();
    // The pipe arrives after the name was chosen with nothing there.
    let dest = dir.join("export.tif");
    make_pipe(&dest);
    let cancel = AtomicBool::new(false);
    let tiff = spec(TIFF16, ExportSize::Original, OutputProfile::Source);
    let got = export(
        &f.renderer,
        &f.scan,
        &EditDoc::default(),
        &tiff,
        None,
        &dest,
        Destination::Absent,
        &f.mem,
        &progress(&cancel),
    );
    assert!(
        matches!(got, Err(EngineError::NotAnOrdinaryFile(_))),
        "{got:?}"
    );
    assert!(fs::symlink_metadata(&dest).unwrap().file_type().is_fifo());
    assert_eq!(fs::read(&f.scan.path).unwrap(), before);
    assert!(leftovers(f.dir.path()).is_empty());
    assert!(leftovers(&dir).is_empty());
}
