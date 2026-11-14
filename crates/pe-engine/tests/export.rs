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
use common::{MIB, load, progress, write_file};
use pe_color::IccProfile;
use pe_color::precision::{NEAR_BLACK_MAX_ERROR_U16, NEAR_BLACK_THRESHOLD_U16};
use pe_engine::{
    EditDoc, ExportHooks, Geometry, Linearizer, Renderer, Scan, ScanMemory, TileCache, export,
    export_hooked,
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
        geometry: Geometry { quarter_turns: 1 },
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
    assert_eq!(
        tiff.meta().icc.as_deref(),
        Some(IccProfile::gray_gamma22().bytes())
    );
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
    assert_eq!(
        tiff.meta().icc.as_deref(),
        Some(IccProfile::adobe_rgb().bytes())
    );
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
        geometry: Geometry { quarter_turns },
        ..EditDoc::default()
    });
    // Both start with the name free. Whichever finishes first is put in
    // place; the other then finds a file it did not agree to replace and
    // leaves it (R6-B1). Before, the second replaced the first.
    let results: Vec<_> = std::thread::scope(|s| {
        let runs: Vec<_> = docs
            .iter()
            .map(|doc| s.spawn(|| f.export(doc, &tiff, &dest)))
            .collect();
        runs.into_iter().map(|run| run.join().unwrap()).collect()
    });
    let done = results.iter().filter(|r| r.is_ok()).count();
    let kept = results
        .iter()
        .filter(|r| {
            matches!(
                r,
                Err(EngineError::DestinationChanged { kept_at: None, .. })
            )
        })
        .count();
    assert!(
        (done, kept) == (1, 1) || (done, kept) == (2, 0),
        "{results:?}"
    );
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
    let soft = || {
        let _ = fs::remove_file(&dest);
        #[cfg(unix)]
        let _ = std::os::unix::fs::symlink(&scan, &dest);
        #[cfg(windows)]
        let _ = std::os::windows::fs::symlink_file(&scan, &dest);
    };
    let hard = || {
        let _ = fs::remove_file(&dest);
        let _ = fs::hard_link(&scan, &dest);
    };
    for make in [&soft as &dyn Fn(), &hard] {
        let hooks = ExportHooks {
            after_second_check: Some(make),
            ..ExportHooks::default()
        };
        let _ = hooked(&f, &dest, &hooks);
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
