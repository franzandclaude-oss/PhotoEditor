//! Scanner tiles and the one develop path (stage 3, Task 5, the engine):
//! what the cache holds for a raw negative, that a conversion drag and a
//! tone drag each rebuild only their own part, that a conversion plan is
//! built once however many threads want it, and that a raw negative with the
//! conversion off is the negative stage 2 showed.

#![allow(clippy::unwrap_used)]

mod common;

use base64::Engine as _;
use common::{MIB, colour_tone, load, progress, write_file};
use pe_color::{Ch, IccProfile, ToWorking};
use pe_engine::{
    CacheKey, Conversion, ConversionPlan, Destination, Develop, EditDoc, ExportFormat, ExportSize,
    ExportSpec, FilmKind, FilmSetup, GUTTER, InputProfileChoice, LevelAt, Linearizer, Notice,
    OutputProfile, Raster, Renderer, Resizer, SCANNER_LINEAR, Scan, ScanMemory, ScanType, TILE,
    TileCache, TileId, Tone, ToneStage, Trim, encode::encode_f64, export, plain_bin,
    reference_channel, render_preview, resolve_input_profile,
};
use pe_io::{Channels, SampleDepth, Samples, TiffSource};
use pe_testkit::{Chan, Depth, Endian, PageSpec, Strips, write_tiff};
use rayon::prelude::*;
use std::fs;
use std::io::BufReader;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

/// A generated 16-bit (or 8-bit) RGB scan, loaded as a raw negative is:
/// with the identity linearizer.
fn scan_of(width: u32, height: u32, depth: Depth, icc: Option<Vec<u8>>) -> Scan {
    let dir = tempfile::tempdir().unwrap();
    let spec = PageSpec {
        strips: Strips::Rows(64),
        icc,
        ..PageSpec::new(width, height, depth, Chan::Rgb)
    };
    let path = write_file(dir.path(), "scan.tif", &write_tiff(&[spec], Endian::Little));
    let mem = ScanMemory::new(512 * MIB);
    load(&path, &mem, &Linearizer::identity()).unwrap()
}

/// 4096 × 4096: an 8 × 8 grid of tiles at level 0, made once.
fn big_scan() -> Scan {
    static BIG: OnceLock<Scan> = OnceLock::new();
    BIG.get_or_init(|| scan_of(4096, 4096, Depth::U16, None))
        .clone()
}

fn raw_negative() -> FilmSetup {
    FilmSetup {
        scan_type: ScanType::RawNegative,
        film: FilmKind::ColourNegative,
        ..FilmSetup::default()
    }
}

/// A raw negative with the conversion set (valid, default numbers) and an
/// exposure.
fn converted(exposure: f32) -> EditDoc {
    EditDoc {
        film: raw_negative(),
        conversion: Some(Conversion {
            exposure,
            ..Conversion::default()
        }),
        ..EditDoc::default()
    }
}

fn cache() -> Arc<TileCache> {
    Arc::new(TileCache::new(512 * MIB))
}

fn srgb() -> IccProfile {
    IccProfile::srgb()
}

/// Every tile id of `level`.
fn all_tiles(r: &Renderer, doc: &EditDoc, level: u8) -> Vec<TileId> {
    let (w, h) = r.output_size(doc, level);
    r.tiles_in(doc, level, 0, 0, w, h)
}

// --------------------------------------------------------------- the cache

/// Every value of every cached tile of a raw negative, at every level, is a
/// whole 16-bit step over 65535 (the conversion's tables are indexed by it),
/// whatever profile is embedded or chosen (A15, C12).
#[test]
fn a_raw_negatives_cached_values_are_whole_steps() {
    let adobe = IccProfile::adobe_rgb().bytes().to_vec();
    let scan = scan_of(1300, 900, Depth::U16, Some(adobe));
    let r = Renderer::new(scan.clone(), cache());
    for choice in [InputProfileChoice::Auto, InputProfileChoice::Srgb] {
        let doc = EditDoc {
            film: raw_negative(),
            input_profile: choice,
            ..EditDoc::default()
        };
        for level in 0..scan.level_count() {
            let mut checked = 0u64;
            for id in all_tiles(&r, &doc, level) {
                for &x in r.working_tile(&doc, id).unwrap().iter() {
                    let k = (x * 65535.0).round();
                    assert_eq!((k / 65535.0).to_bits(), x.to_bits(), "level {level}: {x}");
                    checked += 1;
                }
            }
            assert!(checked > 0);
        }
    }
}

/// Eight-bit raw negatives (none is known) are cached on the same grid, as
/// `k × 257`.
#[test]
fn an_8_bit_raw_negative_is_cached_on_the_same_grid() {
    let scan = scan_of(700, 600, Depth::U8, None);
    let r = Renderer::new(scan.clone(), cache());
    let doc = converted(0.0);
    let tile = r
        .working_tile(
            &doc,
            TileId {
                level: 0,
                tx: 0,
                ty: 0,
            },
        )
        .unwrap();
    let Samples::U8(samples) = &scan.level0.samples else {
        panic!("an 8-bit scan");
    };
    let w = TILE as usize;
    let ch = 3;
    for y in [0usize, 7, 300] {
        for x in [0usize, 5, 511] {
            for c in 0..ch {
                let k = u32::from(samples[(y * scan.level0.width as usize + x) * ch + c]) * 257;
                assert_eq!(tile[(y * w + x) * ch + c], k as f32 / 65535.0);
            }
        }
    }
}

/// The tiles are the same whatever the profile: none, an embedded Adobe RGB,
/// a chosen sRGB, an embedded one that cannot be read. None of them fails,
/// and none makes another tile.
#[test]
fn a_raw_negative_ignores_its_profile() {
    let junk = vec![0xAB_u8; 200];
    let adobe = IccProfile::adobe_rgb().bytes().to_vec();
    let plain = scan_of(1100, 700, Depth::U16, None);
    let reference = {
        let r = Renderer::new(plain.clone(), cache());
        let doc = EditDoc {
            film: raw_negative(),
            ..EditDoc::default()
        };
        all_tiles(&r, &doc, 0)
            .into_iter()
            .map(|id| r.working_tile(&doc, id).unwrap())
            .collect::<Vec<_>>()
    };
    let cases = [
        (None, InputProfileChoice::Auto),
        (Some(adobe), InputProfileChoice::Auto),
        (None, InputProfileChoice::Srgb),
        (Some(junk.clone()), InputProfileChoice::Auto),
        (Some(junk), InputProfileChoice::Srgb),
    ];
    for (icc, choice) in cases {
        let scan = scan_of(1100, 700, Depth::U16, icc);
        let r = Renderer::new(scan.clone(), cache());
        let doc = EditDoc {
            film: raw_negative(),
            input_profile: choice.clone(),
            ..EditDoc::default()
        };
        // The profile resolves, whatever it is. A generated scan has no
        // SilverFast markers, so it is a scan marked raw by hand: that
        // notice, whatever the profile (decision 201).
        let (_, notice) = resolve_input_profile(&scan.meta, Channels::Rgb, &doc).unwrap();
        assert_eq!(notice, Some(Notice::RawNegativeNotMarked));
        for (id, want) in all_tiles(&r, &doc, 0).into_iter().zip(&reference) {
            assert_eq!(&*r.working_tile(&doc, id).unwrap(), &**want);
        }
        // Nothing else that draws from the scan fails either: the screen,
        // the histogram, and an export written in "Source".
        let first = TileId {
            level: 0,
            tx: 0,
            ty: 0,
        };
        r.display_tile(&doc, first, &srgb()).unwrap();
        r.histogram(&doc, 0).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("out.tif");
        let spec = ExportSpec {
            format: ExportFormat::Tiff {
                sixteen_bit: true,
                lzw: true,
            },
            size: ExportSize::Original,
            profile: OutputProfile::Source,
        };
        let cancel = AtomicBool::new(false);
        export(
            &r,
            &scan.level0_only(),
            &doc,
            &spec,
            None,
            &dest,
            Destination::Absent,
            &ScanMemory::new(256 * MIB),
            &progress(&cancel),
        )
        .unwrap();
        // Another profile choice makes no new tile.
        let made = r.stats().working_tiles_made;
        let other = EditDoc {
            input_profile: InputProfileChoice::AdobeRgb,
            ..doc.clone()
        };
        for id in all_tiles(&r, &other, 0) {
            r.working_tile(&other, id).unwrap();
        }
        assert_eq!(r.stats().working_tiles_made, made);
    }
}

/// The scanner key holds the tile: asked for under it, the cache has it.
#[test]
fn a_raw_negatives_tiles_are_kept_under_the_scanner_key() {
    let scan = scan_of(600, 500, Depth::U16, None);
    let shared = cache();
    let r = Renderer::new(scan.clone(), Arc::clone(&shared));
    let doc = converted(0.0);
    let id = TileId {
        level: 0,
        tx: 0,
        ty: 0,
    };
    let tile = r.working_tile(&doc, id).unwrap();
    let key = CacheKey {
        scan: scan.id,
        input: SCANNER_LINEAR,
        reduced: 0,
        id,
    };
    let kept = shared
        .get_or_insert(key, || Err(pe_engine::EngineError::OutOfRange))
        .expect("the tile is under the scanner key");
    assert!(Arc::ptr_eq(&tile, &kept));
    // A reduced level carries the reduced levels' own generation.
    let id1 = TileId {
        level: 1,
        tx: 0,
        ty: 0,
    };
    let tile1 = r.working_tile(&doc, id1).unwrap();
    let key1 = CacheKey {
        scan: scan.id,
        input: SCANNER_LINEAR,
        reduced: scan.reduced.built_for,
        id: id1,
    };
    let kept1 = shared
        .get_or_insert(key1, || Err(pe_engine::EngineError::OutOfRange))
        .expect("the reduced tile is under the scanner key");
    assert!(Arc::ptr_eq(&tile1, &kept1));
}

/// Every other scan is cached exactly as before: under its profile's hash.
#[test]
fn a_scan_that_is_not_a_raw_negative_is_cached_under_its_profile() {
    let scan = scan_of(
        600,
        500,
        Depth::U16,
        Some(IccProfile::adobe_rgb().bytes().to_vec()),
    );
    let shared = cache();
    let r = Renderer::new(scan.clone(), Arc::clone(&shared));
    let doc = EditDoc::default();
    let id = TileId {
        level: 0,
        tx: 0,
        ty: 0,
    };
    let tile = r.working_tile(&doc, id).unwrap();
    let key = CacheKey {
        scan: scan.id,
        input: IccProfile::adobe_rgb().hash(),
        reduced: 0,
        id,
    };
    let kept = shared
        .get_or_insert(key, || Err(pe_engine::EngineError::OutOfRange))
        .unwrap();
    assert!(Arc::ptr_eq(&tile, &kept));
}

// ------------------------------------------------------------ the counters

/// A hundred conversion steps make no working tile: the plan is rebuilt and
/// the rows run again, from the cached scanner tiles.
#[test]
fn a_conversion_drag_makes_no_working_tiles() {
    let scan = scan_of(1300, 900, Depth::U16, None);
    let r = Renderer::new(scan, cache());
    let doc = converted(0.0);
    let display = srgb();
    let draw = |doc: &EditDoc| {
        for id in all_tiles(&r, doc, 0) {
            r.display_tile(doc, id, &display).unwrap();
        }
    };
    draw(&doc);
    let before = r.stats();
    assert!(before.working_tiles_made > 0);
    for step in 0..100 {
        draw(&converted(-3.0 + 6.0 * step as f32 / 99.0));
    }
    let after = r.stats();
    assert_eq!(after.working_tiles_made, before.working_tiles_made);
    // Each step is a new conversion: one plan each, however many tiles.
    assert_eq!(
        after.conversion_plans_built,
        before.conversion_plans_built + 100,
        "one plan per distinct step, built once for all its tiles"
    );
}

/// A hundred Levels steps with the conversion unchanged build no conversion
/// plan: the plan is kept apart from tone.
#[test]
fn a_tone_drag_builds_no_conversion_plan() {
    let scan = scan_of(1300, 900, Depth::U16, None);
    let r = Renderer::new(scan, cache());
    let display = srgb();
    let mut doc = converted(0.5);
    for id in all_tiles(&r, &doc, 0) {
        r.display_tile(&doc, id, &display).unwrap();
    }
    assert_eq!(r.stats().conversion_plans_built, 1);
    for step in 0..100 {
        doc.tone.levels.master.in_black = 0.001 * (1 + step) as f32;
        for id in all_tiles(&r, &doc, 0) {
            r.display_tile(&doc, id, &display).unwrap();
        }
    }
    assert_eq!(r.stats().conversion_plans_built, 1);
    assert!(r.stats().tone_stages_built >= 100);
}

/// 64 tiles drawn at once on four threads after one conversion change: the
/// new plan is built once, not once per thread.
#[test]
fn a_plan_is_built_once_for_many_tiles() {
    let r = Renderer::new(big_scan(), cache());
    let display = srgb();
    let first = converted(0.0);
    let ids = all_tiles(&r, &first, 0);
    assert_eq!(ids.len(), 64);
    // Warm the tiles, so the drawing below is about the plan.
    for id in &ids {
        r.working_tile(&first, *id).unwrap();
    }
    let doc = converted(1.0);
    thread::scope(|s| {
        for part in ids.chunks(16) {
            let (r, doc, display) = (&r, &doc, &display);
            s.spawn(move || {
                for id in part {
                    r.display_tile(doc, *id, display).unwrap();
                }
            });
        }
    });
    assert_eq!(r.stats().conversion_plans_built, 1);
}

/// A two-thread pool, 64 tiles at once, 50 conversion changes: every tile
/// finishes. A frozen app fails when no tile has finished for 30 seconds
/// (A1; decision 214: the 30 s is a gap between tiles, not a limit on the
/// whole run, which takes about 15 s on the Mac and 37 s on the laptop).
#[test]
fn many_tiles_during_a_conversion_drag_on_a_small_pool() {
    const QUIET_LIMIT: Duration = Duration::from_secs(30);
    let (done, finished) = mpsc::channel();
    let tiles_done = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&tiles_done);
    thread::spawn(move || {
        let r = Renderer::new(big_scan(), cache());
        let display = srgb();
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .build()
            .unwrap();
        let first = converted(0.0);
        let ids = all_tiles(&r, &first, 0);
        let mut drawn = 0usize;
        for step in 0..50 {
            let doc = converted(-3.0 + 6.0 * step as f32 / 49.0);
            pool.install(|| {
                ids.par_iter().for_each(|id| {
                    r.display_tile(&doc, *id, &display).unwrap();
                    counter.fetch_add(1, Ordering::Relaxed);
                });
            });
            drawn += ids.len();
        }
        let _ = done.send((drawn, r.stats().conversion_plans_built));
    });
    let mut seen = 0;
    let mut last_progress = Instant::now();
    let (drawn, plans) = loop {
        match finished.recv_timeout(Duration::from_millis(100)) {
            Ok(result) => break result,
            Err(RecvTimeoutError::Disconnected) => panic!("the drawing thread panicked"),
            Err(RecvTimeoutError::Timeout) => {
                let now = tiles_done.load(Ordering::Relaxed);
                if now != seen {
                    seen = now;
                    last_progress = Instant::now();
                }
                assert!(
                    last_progress.elapsed() < QUIET_LIMIT,
                    "no tile finished for 30 seconds after {seen} of {} (deadlock)",
                    64 * 50
                );
            }
        }
    };
    assert_eq!(drawn, 64 * 50);
    assert_eq!(plans, 50, "one plan per conversion step");
}

// ------------------------------------------------------ the negative view

/// A raw negative with the conversion off or not set is the negative stage 2
/// showed (its tiles through linear Adobe RGB to the working space), to
/// within one 16-bit step; with tone on, the screen's 8-bit tiles agree to
/// within one level.
#[test]
fn the_negative_view_is_as_before() {
    let bytes = pe_testkit::hdri_raw(300, 200);
    let dir = tempfile::tempdir().unwrap();
    let path = write_file(dir.path(), "neg.tif", &bytes);
    let mem = ScanMemory::new(256 * MIB);
    let scan = load(&path, &mem, &Linearizer::identity()).unwrap();
    let r = Renderer::new(scan.clone(), cache());
    // The stage 2 reference: the scanner values through linear Adobe RGB.
    let reference = ToWorking::new(&IccProfile::linear_adobe_rgb(), Ch::Rgb).unwrap();
    let Samples::U16(samples) = &scan.level0.samples else {
        panic!("16 bit");
    };
    let mut want = vec![0.0f32; samples.len()];
    reference.apply_u16(samples, &mut want);

    let off = Conversion {
        on: false,
        ..Conversion::default()
    };
    for conversion in [None, Some(off)] {
        let doc = EditDoc {
            film: raw_negative(),
            conversion,
            ..EditDoc::default()
        };
        let develop = r.develop(&doc);
        assert!(!develop.has_conversion());
        let mut got = vec![0.0f32; want.len()];
        // The cached values: the tile of the whole (300 × 200) level.
        let tile = r
            .working_tile(
                &doc,
                TileId {
                    level: 0,
                    tx: 0,
                    ty: 0,
                },
            )
            .unwrap();
        develop.convert(&tile, &mut got);
        let worst = got
            .iter()
            .zip(&want)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(worst <= 1.0 / 65535.0, "worst difference {worst}");

        // The screen: the same picture as the stage 2 path (a raw positive
        // is read through linear Adobe RGB as the old raw negative was).
        for tone in [Tone::default(), colour_tone()] {
            let negative = EditDoc {
                tone: tone.clone(),
                ..doc.clone()
            };
            let stage_2 = EditDoc {
                film: FilmSetup {
                    scan_type: ScanType::RawPositive,
                    film: FilmKind::Slide,
                    ..FilmSetup::default()
                },
                tone,
                ..EditDoc::default()
            };
            let id = TileId {
                level: 0,
                tx: 0,
                ty: 0,
            };
            let a = r.display_tile(&negative, id, &srgb()).unwrap();
            let b = r.display_tile(&stage_2, id, &srgb()).unwrap();
            let worst = a
                .rgba
                .iter()
                .zip(&b.rgba)
                .map(|(x, y)| x.abs_diff(*y))
                .max()
                .unwrap();
            assert!(worst <= 1, "screen differs by {worst} levels");
        }
    }
}

// --------------------------------------------------------------- Develop

/// `apply` is `convert` and then the tone, bit for bit, across the chunks it
/// works in; a scan that is not a raw negative has no conversion at all.
#[test]
fn develop_is_convert_then_tone_and_nothing_else_for_other_scans() {
    let scan = scan_of(700, 520, Depth::U16, None);
    let r = Renderer::new(scan, cache());
    let mut doc = converted(0.7);
    doc.tone = colour_tone();
    let develop = r.develop(&doc);
    assert!(develop.has_conversion() && develop.has_tone());
    let tile = r
        .working_tile(
            &doc,
            TileId {
                level: 0,
                tx: 0,
                ty: 0,
            },
        )
        .unwrap();
    // More than one chunk of pixels (a tile is 512 × 512).
    let mut working = vec![0.0f32; tile.len()];
    develop.convert(&tile, &mut working);
    let stage = ToneStage::new(&doc.tone, 3).unwrap();
    let mut by_hand = vec![0.0f32; tile.len()];
    stage.apply(&working, &mut by_hand);
    let mut got = vec![0.0f32; tile.len()];
    develop.apply(&tile, &mut got);
    assert_eq!(got, by_hand);
    let mut again = vec![0.0f32; tile.len()];
    develop.apply_converted(&working, &mut again);
    assert_eq!(again, by_hand);
    // And with the Curves input.
    let (mut out_a, mut mid_a) = (vec![0.0f32; tile.len()], vec![0.0f32; tile.len()]);
    let (mut out_b, mut mid_b) = (out_a.clone(), mid_a.clone());
    develop.apply_with_curves_input(&tile, &mut out_a, &mut mid_a);
    stage.apply_with_curves_input(&working, &mut out_b, &mut mid_b);
    assert_eq!((out_a, mid_a), (out_b, mid_b));

    // Not a raw negative: a conversion in the document is not used, and the
    // develop is the tone stage alone.
    let developed = EditDoc {
        film: FilmSetup::default(),
        ..doc.clone()
    };
    let plain = r.develop(&developed);
    assert!(!plain.has_conversion() && !plain.is_converting());
    let mut a = vec![0.0f32; tile.len()];
    let mut b = vec![0.0f32; tile.len()];
    plain.apply(&tile, &mut a);
    stage.apply(&tile, &mut b);
    assert_eq!(a, b);
    // And with neither a conversion nor a tone, it is the identity.
    let bare = r.develop(&EditDoc::default());
    assert!(bare.is_identity());
    assert!(Develop::build(&EditDoc::default(), 3).is_identity());
}

/// The conversion changes the sample's two products apart: the scanner mean
/// over the square, and the mean of the converted pixels.
#[test]
fn a_sample_gives_both_products() {
    let scan = scan_of(300, 200, Depth::U16, None);
    let r = Renderer::new(scan.clone(), cache());
    let doc = converted(0.0);
    let got = r.sample_both(&doc, 0, 100, 80, 3).unwrap();
    let develop = r.develop(&doc);
    let tile = r
        .working_tile(
            &doc,
            TileId {
                level: 0,
                tx: 0,
                ty: 0,
            },
        )
        .unwrap();
    let (mut scanner, mut working) = ([0.0f64; 3], [0.0f64; 3]);
    for y in 77..=83usize {
        for x in 97..=103usize {
            let px = &tile[(y * 300 + x) * 3..][..3];
            let mut conv = [0.0f32; 3];
            develop.convert(px, &mut conv);
            for c in 0..3 {
                scanner[c] += f64::from(px[c]);
                working[c] += f64::from(conv[c]);
            }
        }
    }
    for (got, sum) in got.scanner.iter().zip(scanner) {
        assert_eq!(*got, (sum / 49.0) as f32);
    }
    let traced = develop.trace(&[
        (working[0] / 49.0) as f32,
        (working[1] / 49.0) as f32,
        (working[2] / 49.0) as f32,
    ]);
    assert_eq!(got.tone, traced);
    assert!(got.conversion.is_some());
    assert_eq!(r.sample(&doc, 0, 100, 80, 3).unwrap(), got.tone);
}

/// `Develop::build` (for the stored preview) and the renderer's develop do
/// the same thing.
#[test]
fn a_built_develop_matches_the_renderers() {
    let scan = scan_of(300, 200, Depth::U16, None);
    let r = Renderer::new(scan, cache());
    let mut doc = converted(-0.5);
    doc.tone = colour_tone();
    let tile = r
        .working_tile(
            &doc,
            TileId {
                level: 0,
                tx: 0,
                ty: 0,
            },
        )
        .unwrap();
    let (mut a, mut b) = (vec![0.0f32; tile.len()], vec![0.0f32; tile.len()]);
    r.develop(&doc).apply(&tile, &mut a);
    Develop::build(&doc, 3).apply(&tile, &mut b);
    assert_eq!(a, b);
}

/// The renderer keeps the last two develops and plans: going back and forth
/// between two conversions builds each once.
#[test]
fn two_conversions_are_each_built_once() {
    let scan = scan_of(300, 200, Depth::U16, None);
    let r = Renderer::new(scan, cache());
    let (a, b) = (converted(0.0), converted(1.0));
    for _ in 0..5 {
        r.develop(&a);
        r.develop(&b);
    }
    assert_eq!(r.stats().conversion_plans_built, 2);
}

// ------------------------------------------- screen, export, chain, speck

/// A 16-bit RGB scan of `width` × `height` whose pixels are `pixel(x, y)`,
/// loaded as a raw negative is (level 0 only).
fn scan_with(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u16; 3]) -> Scan {
    let base = scan_of(width, height, Depth::U16, None).level0_only();
    let mem = ScanMemory::new(64 * MIB);
    let mut grant = mem
        .reserve(u64::from(width) * u64::from(height) * 6)
        .unwrap();
    let mut raster = Raster::alloc(width, height, 3, SampleDepth::U16, &mut grant).unwrap();
    let Samples::U16(samples) = &mut raster.samples else {
        panic!("not 16-bit")
    };
    for y in 0..height {
        for x in 0..width {
            let at = (y as usize * width as usize + x as usize) * 3;
            samples[at..at + 3].copy_from_slice(&pixel(x, y));
        }
    }
    Scan {
        level0: Arc::new(raster),
        ..base
    }
}

fn export_to(r: &Renderer, scan: &Scan, doc: &EditDoc, spec: &ExportSpec, dest: &Path) {
    let cancel = AtomicBool::new(false);
    export(
        r,
        scan,
        doc,
        spec,
        None,
        dest,
        Destination::Absent,
        &ScanMemory::new(256 * MIB),
        &progress(&cancel),
    )
    .unwrap();
}

const TIFF8: ExportFormat = ExportFormat::Tiff {
    sixteen_bit: false,
    lzw: true,
};
const TIFF16: ExportFormat = ExportFormat::Tiff {
    sixteen_bit: true,
    lzw: true,
};

fn export_spec(format: ExportFormat, size: ExportSize) -> ExportSpec {
    ExportSpec {
        format,
        size,
        profile: OutputProfile::Srgb,
    }
}

fn read_tiff(path: &Path) -> Samples {
    let mut tiff = TiffSource::open(BufReader::new(fs::File::open(path).unwrap())).unwrap();
    let page = tiff.image_page().clone();
    tiff.read_rows(page.index, 0, page.height).unwrap()
}

fn read_jpeg(path: &Path) -> (usize, usize, Vec<u8>) {
    let bytes = fs::read(path).unwrap();
    let mut decoder =
        zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(&bytes));
    let pixels = decoder.decode().unwrap();
    let (w, h) = decoder.dimensions().unwrap();
    (w, h, pixels)
}

/// The Little CMS screen path's level-0 tile of `doc`, as RGB (the gutter
/// left off).
fn screen_rgb(r: &Renderer, doc: &EditDoc) -> (usize, usize, Vec<u8>) {
    r.use_fast_display(false);
    let id = TileId {
        level: 0,
        tx: 0,
        ty: 0,
    };
    let tile = r.display_tile(doc, id, &srgb()).unwrap();
    let (w, h) = (tile.width as usize, tile.height as usize);
    let stride = w + 2 * GUTTER as usize;
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let at = ((y + GUTTER as usize) * stride + x + GUTTER as usize) * 4;
            rgb.extend_from_slice(&tile.rgba[at..at + 3]);
        }
    }
    (w, h, rgb)
}

/// The same pixel of a converted raw negative comes out exactly the same
/// through a display tile (the Little CMS path, S2-M5) and through an 8-bit
/// export: same size, sRGB, no resize (review focus 7).
#[test]
fn screen_and_export_agree_with_a_conversion() {
    let scan = scan_of(300, 200, Depth::U16, None).level0_only();
    let r = Renderer::new(scan.clone(), cache());
    let mut toned = converted(0.5);
    toned.tone = colour_tone();
    let mut off = toned.clone();
    off.conversion.as_mut().unwrap().on = false;
    let mut turned = toned.clone();
    turned.geometry.quarter_turns = 1;
    let cases = [
        ("conversion and tone", toned),
        ("conversion only", converted(-0.5)),
        ("conversion off, tone", off),
        ("conversion, tone, turned", turned),
    ];
    let dir = tempfile::tempdir().unwrap();
    for (name, doc) in cases {
        let dest = dir
            .path()
            .join(format!("{}.tif", name.replace([' ', ','], "_")));
        let spec = export_spec(TIFF8, ExportSize::Original);
        export_to(&r, &scan, &doc, &spec, &dest);
        let Samples::U8(file) = read_tiff(&dest) else {
            panic!("not 8-bit")
        };
        let (w, h, screen) = screen_rgb(&r, &doc);
        assert_eq!(file.len(), w * h * 3, "{name}");
        assert!(file == screen, "{name}: the screen and the file differ");
        // The picture is not flat: this compares something.
        assert!(file.iter().any(|v| *v != file[0]), "{name}: flat");
    }
    // The conversion changes the picture: not the same as with it off.
    let mut with = converted(0.5);
    with.tone = colour_tone();
    let mut without = with.clone();
    without.conversion = None;
    assert!(screen_rgb(&r, &with).2 != screen_rgb(&r, &without).2);
}

struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

/// The value the cache holds for step `k`.
fn grid(k: u16) -> f32 {
    f32::from(k) / 65535.0
}

/// The f64 chain for one pixel, worked here and not by `ConversionPlan`: the
/// reference per channel, the Adobe RGB matrix summed left to right, rounded
/// once.
fn chain(conv: &Conversion, codes: [u16; 3], m: &[[f64; 3]; 3]) -> [f32; 3] {
    let l: Vec<f64> = (0..3)
        .map(|c| reference_channel(conv, c, f64::from(grid(codes[c]))))
        .collect();
    let mut out = [0.0f32; 3];
    for (o, row) in out.iter_mut().zip(m) {
        *o = (row[0] * l[0] + row[1] * l[1] + row[2] * l[2]) as f32;
    }
    out
}

/// Task 4's codes and triples (the reviewer's `[25164, 24815, 57679]`, then
/// 10,000 mixed ones near the base, at the ends and anywhere), through
/// stage 2's tone stage with the reviewer's strong master Levels (black
/// 0.0028569675050675869, gamma 9.99), with a non-identity tone and with
/// none: `Develop`'s output is the tone stage on the once-rounded
/// conversion, bit for bit (S3-P1).
#[test]
fn develop_then_strong_levels_matches_the_f64_chain() {
    let m = ToWorking::matrix_of(&IccProfile::linear_adobe_rgb()).unwrap();
    let mut other = Conversion {
        base: [0.6, 0.55, 0.4],
        shadows: [0.1; 3],
        highlights: [2.0; 3],
        contrast: 30.0,
        exposure: 0.5,
        ..Conversion::default()
    };
    other.make_valid();
    assert_eq!(other.validate(), Ok(()));

    let strong = |tone: &mut Tone| {
        tone.levels.master.in_black = 0.002_856_967_5; // the reviewer's 0.0028569675050675869, as the f32 it is
        tone.levels.master.gamma = 9.99;
    };
    let mut levels_only = Tone::default();
    strong(&mut levels_only);
    let mut busy = colour_tone();
    strong(&mut busy);
    for tone in [&levels_only, &busy] {
        assert_eq!(tone.validate(), Ok(()));
    }
    let tones = [None, Some(levels_only), Some(busy)];

    for conv in [Conversion::default(), other] {
        let base_codes: Vec<u16> = conv
            .base
            .iter()
            .map(|b| (b * 65535.0).round() as u16)
            .collect();
        let mut triples = vec![[25164u16, 24815, 57679]];
        let mut rng = Lcg(42);
        for _ in 0..10_000 {
            let mode = rng.below(4);
            let mut codes = [0u16; 3];
            for (c, code) in codes.iter_mut().enumerate() {
                *code = match (mode, rng.below(4)) {
                    (0, _) => rng.below(65536) as u16,
                    // Near the base, where the matrix sums nearly cancel.
                    (1, _) => (u64::from(base_codes[c]) + rng.below(41) - 20) as u16,
                    (_, 0) => 0,
                    (_, 1) => base_codes[c],
                    (_, 2) => 65535,
                    _ => rng.below(65536) as u16,
                };
            }
            triples.push(codes);
        }
        let cached: Vec<f32> = triples.iter().flatten().map(|&k| grid(k)).collect();
        let converted_once: Vec<f32> = triples
            .iter()
            .flat_map(|&codes| chain(&conv, codes, &m))
            .collect();

        for tone in &tones {
            let doc = EditDoc {
                film: raw_negative(),
                conversion: Some(conv.clone()),
                tone: tone.clone().unwrap_or_default(),
                ..EditDoc::default()
            };
            let develop = Develop::build(&doc, 3);
            let stage = tone.as_ref().map(|t| ToneStage::new(t, 3).unwrap());
            let mut want = vec![0.0f32; cached.len() / 3 * usize::from(develop.out_channels())];
            match &stage {
                Some(stage) => stage.apply(&converted_once, &mut want),
                None => want.copy_from_slice(&converted_once),
            }
            let mut got = vec![0.0f32; want.len()];
            develop.apply(&cached, &mut got);
            for (i, (g, w)) in got.iter().zip(&want).enumerate() {
                assert_eq!(
                    g.to_bits(),
                    w.to_bits(),
                    "tone {} value {i}",
                    stage.is_some()
                );
            }
            // The Curves-input product's final picture is the same bits.
            let mut again = vec![0.0f32; want.len()];
            let mut curves_in = vec![0.0f32; cached.len()];
            develop.apply_with_curves_input(&cached, &mut again, &mut curves_in);
            assert!(
                again
                    .iter()
                    .zip(&want)
                    .all(|(g, w)| g.to_bits() == w.to_bits())
            );
            // And convert, then the tone alone, is apply.
            let mut working = vec![0.0f32; cached.len()];
            develop.convert(&cached, &mut working);
            assert!(
                working
                    .iter()
                    .zip(&converted_once)
                    .all(|(g, w)| g.to_bits() == w.to_bits())
            );
            let mut third = vec![0.0f32; want.len()];
            develop.apply_converted(&working, &mut third);
            assert!(
                third
                    .iter()
                    .zip(&want)
                    .all(|(g, w)| g.to_bits() == w.to_bits())
            );
        }
    }
}

/// Reach, in output pixels, of a source pixel `at` under a resize of
/// `src` to `out` pixels: Lanczos 3 reaches three lobes of the source
/// scale either side; two more source pixels are slack.
fn reach(out: usize, src: usize, at: usize) -> std::ops::RangeInclusive<usize> {
    let scale = src as f64 / out as f64;
    let reach = 3.0 * scale.max(1.0) + 2.0;
    let inside: Vec<usize> = (0..out)
        .filter(|&j| (((j as f64) + 0.5) * scale - (at as f64 + 0.5)).abs() <= reach)
        .collect();
    inside[0]..=inside[inside.len() - 1]
}

/// `reach`, widened to whole 16-pixel blocks (JPEG's DCT and chroma blocks).
fn blocks(range: std::ops::RangeInclusive<usize>, out: usize) -> std::ops::RangeInclusive<usize> {
    (range.start() / 16 * 16)..=((range.end() / 16 * 16 + 15).min(out - 1))
}

/// The impulse response of the half-size resize (128 × 96 to 64 × 48): what
/// one source pixel of weight 1 becomes, as (sum of positive weights, sum of
/// negative weights' magnitudes). Worked with the stage 1 `Resizer` on a
/// single lit pixel, one channel.
fn half_size_lobes() -> (f64, f64) {
    let (w, h) = (128usize, 96usize);
    let mut resizer = Resizer::new(128, 96, 64, 48, 1).unwrap();
    let (mut positive, mut negative) = (0.0f64, 0.0f64);
    let mut add = |row: &[f32]| {
        for &v in row {
            if v > 0.0 {
                positive += f64::from(v);
            } else {
                negative -= f64::from(v);
            }
        }
    };
    for y in 0..h {
        let mut row = vec![0.0f32; w];
        if y == 47 {
            row[63] = 1.0;
        }
        resizer.push_row(&row, &mut add);
    }
    resizer.finish(&mut add);
    (positive, negative)
}

/// The speck's effect on a linear 16-bit export, summed (tone neutral only:
/// the output is then linear in the converted values, and a sum of
/// differences carries through the ProPhoto to Adobe RGB matrix).
///
/// Written in linear Adobe RGB. One source pixel of value `d` (speck minus
/// background, in the output's own channel: `d = [M (v_s - v_b)]_c`) becomes
/// `w * d` over the output, where the weights `w` add up to 1/4 (the area
/// ratio of a half-size resize), `W+` of them positive and `W-` (the
/// Lanczos negative lobes) negative. Before clipping, the picture is
/// `b + w d` over a flat background `b`; clipping to 0..=1 moves each value
/// toward `b` (which is inside 0..=1) and never past it, so each pixel's
/// difference keeps its sign and shrinks in size. Hence, per channel, over the reach:
///
/// - the sum of the rises is at most `(1 + e) |d| W+` (`W-` when `d < 0`):
///   a white block, or any value the filter cannot make, fails this;
/// - the sum of the falls (the dark ring) is at most `(1 + e) |d| W-`
///   (`W+` when `d < 0`), the Lanczos negative lobes' share, which is
///   about 0.15 of the speck's own height (the handover's -0.15 bound);
/// - where nothing is clipped, the signed sum is `d / 4`, within `e`.
///
/// Sixteen-bit rounding adds at most half a step per pixel, so the sums
/// carry `ROUNDING` (half a step over the 17 x 17 pixels of the reach,
/// as a share of full scale) besides; the reach is at most that large.
fn speck_sum_bound(doc: &EditDoc, background: u16, label: &str) {
    const W: u32 = 128;
    const H: u32 = 96;
    // Measured on the first run, over all six cases and three channels:
    // where nothing is clipped the rises, falls and signed sum agree with
    // the bounds to within 0.07% (0.06004 against 0.06000 at worst, and
    // never past the bound by more than 0.00005), which is the 16-bit
    // rounding. e = 2% leaves a margin of about 30 times that.
    const EPSILON: f64 = 0.02;
    let speck_at = (63usize, 47usize);
    let rounding = 0.5 * 17.0 * 17.0 / 65535.0;
    let dir = tempfile::tempdir().unwrap();
    let linear = OutputProfile::Custom {
        name: "linear Adobe RGB".to_string(),
        icc_base64: base64::engine::general_purpose::STANDARD
            .encode(IccProfile::linear_adobe_rgb().bytes()),
    };
    let make = |speck: bool| {
        let scan = scan_with(W, H, |x, y| {
            let code = if speck && (x as usize, y as usize) == speck_at {
                0
            } else {
                background
            };
            [code; 3]
        });
        let r = Renderer::new(scan.clone(), cache());
        let dest = dir.path().join(format!("linear-{speck}.tif"));
        let spec = ExportSpec {
            format: TIFF16,
            size: ExportSize::LongEdgePx(W / 2),
            profile: linear.clone(),
        };
        export_to(&r, &scan, doc, &spec, &dest);
        let Samples::U16(v) = read_tiff(&dest) else {
            panic!("not 16-bit")
        };
        v
    };
    let (with, without) = (make(true), make(false));
    let (ow, oh) = ((W / 2) as usize, (H / 2) as usize);
    let (xs, ys) = (
        reach(ow, W as usize, speck_at.0),
        reach(oh, H as usize, speck_at.1),
    );

    // The two pixels' converted (linear working) values, and d per channel.
    let plan = ConversionPlan::new(doc.conversion.as_ref().unwrap(), 3).unwrap();
    let converted_of = |code: u16| {
        let mut out = [0.0f32; 3];
        plan.apply(&[grid_of(code); 3], &mut out);
        out.map(f64::from)
    };
    let (vs, vb) = (converted_of(0), converted_of(background));
    let adobe = ToWorking::matrix_of(&IccProfile::linear_adobe_rgb()).unwrap();
    let m = invert(&adobe);
    let d: Vec<f64> = (0..3)
        .map(|c| (0..3).map(|k| m[c][k] * (vs[k] - vb[k])).sum())
        .collect();
    let b: Vec<f64> = (0..3)
        .map(|c| (0..3).map(|k| m[c][k] * vb[k]).sum())
        .collect();

    let (w_pos, w_neg) = half_size_lobes();
    assert!(
        ((w_pos - w_neg) - 0.25).abs() < 1e-4,
        "{label}: the weights add up to {}",
        w_pos - w_neg
    );
    for c in 0..3 {
        let (mut rises, mut falls, mut signed) = (0.0f64, 0.0f64, 0.0f64);
        for y in ys.clone() {
            for x in xs.clone() {
                let i = (y * ow + x) * 3 + c;
                let e = (f64::from(with[i]) - f64::from(without[i])) / 65535.0;
                signed += e;
                if e > 0.0 {
                    rises += e;
                } else {
                    falls -= e;
                }
            }
        }
        let (up, down) = if d[c] >= 0.0 {
            (w_pos, w_neg)
        } else {
            (w_neg, w_pos)
        };
        let size = d[c].abs();
        assert!(
            rises <= (1.0 + EPSILON) * size * up + rounding,
            "{label}: channel {c}: the rises sum to {rises}, at most {}",
            size * up
        );
        assert!(
            falls <= (1.0 + EPSILON) * size * down + rounding,
            "{label}: channel {c}: the falls sum to {falls}, at most {}",
            size * down
        );
        // Unclipped: b stays inside 0..=1 for the most the filter can add
        // or take away (its largest weight is 1/4 x 1.2 in each direction,
        // so 0.5 |d| is safe).
        if b[c] > 0.5 * size && b[c] + 0.5 * size < 1.0 {
            let want = d[c] / 4.0;
            assert!(
                (signed - want).abs() <= EPSILON * want.abs() + rounding,
                "{label}: channel {c}: the signed sum is {signed}, expected {want}"
            );
        }
    }
}

/// The inverse of a 3 x 3 matrix (by the adjugate).
fn invert(m: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let cof = |r: usize, c: usize| {
        let (r1, r2) = ((r + 1) % 3, (r + 2) % 3);
        let (c1, c2) = ((c + 1) % 3, (c + 2) % 3);
        m[r1][c1] * m[r2][c2] - m[r1][c2] * m[r2][c1]
    };
    let det = m[0][0] * cof(0, 0) + m[0][1] * cof(0, 1) + m[0][2] * cof(0, 2);
    let mut out = [[0.0; 3]; 3];
    for (r, row) in out.iter_mut().enumerate() {
        for (c, v) in row.iter_mut().enumerate() {
            *v = cof(c, r) / det;
        }
    }
    out
}

/// A speck is a raw scanner value 0 in a flat frame (an opaque pixel), and
/// the converted picture has a bounded excursion around it (S3-P8, M2).
#[test]
fn a_speck_in_an_export_and_preview_stays_bounded() {
    const W: u32 = 128;
    const H: u32 = 96;
    let speck_at = (63usize, 47usize);
    let stage = ToneStage::new(&colour_tone(), 3).unwrap();
    let dir = tempfile::tempdir().unwrap();
    for background in [6554u16, 65535] {
        for exposure in [-3.0f32, 0.0, 3.0] {
            for with_tone in [false, true] {
                let mut doc = converted(exposure);
                if with_tone {
                    doc.tone = colour_tone();
                }
                // Linear working values: the bound of Task 4's speck test.
                let scale = f64::from(exposure).exp2();
                let (lo, hi) = if with_tone {
                    (-0.07, 1.07)
                } else {
                    (-0.15 * scale, 2.1 * scale)
                };
                let bound16 = |v: f64| (encode_f64(v).clamp(0.0, 1.0) * 65535.0).round() as u32;
                let bound8 = |v: f64| (encode_f64(v).clamp(0.0, 1.0) * 255.0).round() as u32;
                let label = format!("background {background} exposure {exposure} tone {with_tone}");

                let make = |speck: bool| {
                    let scan = scan_with(W, H, |x, y| {
                        let code = if speck && (x as usize, y as usize) == speck_at {
                            0
                        } else {
                            background
                        };
                        [code; 3]
                    });
                    let r = Renderer::new(scan.clone(), cache());
                    let half = ExportSize::LongEdgePx(W / 2);
                    let (tiff, jpeg) = (
                        dir.path()
                            .join(format!("{label}-{speck}.tif").replace(' ', "_")),
                        dir.path()
                            .join(format!("{label}-{speck}.jpg").replace(' ', "_")),
                    );
                    export_to(&r, &scan, &doc, &export_spec(TIFF16, half.clone()), &tiff);
                    export_to(
                        &r,
                        &scan,
                        &doc,
                        &export_spec(ExportFormat::Jpeg { quality: 90 }, half),
                        &jpeg,
                    );
                    let Samples::U16(tiff) = read_tiff(&tiff) else {
                        panic!("not 16-bit")
                    };
                    let (_, _, jpeg) = read_jpeg(&jpeg);
                    let develop = Develop::build(&doc, 3);
                    let (pw, ph, preview) = render_preview(
                        &scan.level0,
                        LevelAt::of_level0(&scan.level0),
                        &srgb(),
                        &doc,
                        &develop,
                        W / 4,
                    )
                    .unwrap();
                    assert_eq!((pw, ph), (W / 4, H / 4));
                    (tiff, jpeg, preview)
                };
                if with_tone {
                    // The sum bound below needs a linear output, which a tone
                    // curve (non-linear: Levels gamma, Curves, saturation)
                    // is not: a sum of differences does not carry through
                    // it. The checks here stand for the toned cases.
                } else {
                    speck_sum_bound(&doc, background, &label);
                }
                let (tiff_with, jpeg_with, preview_with) = make(true);
                let (tiff_without, jpeg_without, preview_without) = make(false);
                let (ow, oh) = ((W / 2) as usize, (H / 2) as usize);
                assert_eq!(tiff_with.len(), ow * oh * 3, "{label}");
                assert_eq!(jpeg_with.len(), ow * oh * 3, "{label}");

                // A 16-bit TIFF at half size: outside the filter's reach every
                // value is the speck-free one exactly; inside, within the
                // bound's 16-bit value.
                let (xs, ys) = (
                    reach(ow, W as usize, speck_at.0),
                    reach(oh, H as usize, speck_at.1),
                );
                let mut outside = 0;
                let mut moved = false;
                for y in 0..oh {
                    for x in 0..ow {
                        for c in 0..3 {
                            let i = (y * ow + x) * 3 + c;
                            if xs.contains(&x) && ys.contains(&y) {
                                moved |= tiff_with[i] != tiff_without[i];
                                assert!(
                                    u32::from(tiff_with[i]) <= bound16(hi)
                                        && u32::from(tiff_with[i]) >= bound16(lo),
                                    "{label}: TIFF ({x}, {y}) is {}",
                                    tiff_with[i]
                                );
                            } else {
                                outside += 1;
                                assert_eq!(
                                    tiff_with[i], tiff_without[i],
                                    "{label}: TIFF ({x}, {y})"
                                );
                            }
                        }
                    }
                }
                assert!(outside > ow * oh, "{label}: the reach covers too much");
                // The speck is felt near itself unless, once toned and
                // limited to 0..1, it and the background are the same value.
                let seen = |code: u16| {
                    let plan = ConversionPlan::new(doc.conversion.as_ref().unwrap(), 3).unwrap();
                    let mut linear = [0.0f32; 3];
                    plan.apply(&[grid(code); 3], &mut linear);
                    let mut toned = [0.0f32; 3];
                    if with_tone {
                        stage.apply(&linear, &mut toned);
                    } else {
                        toned = linear;
                    }
                    toned.map(|v| bound16(f64::from(v)))
                };
                if seen(0) != seen(background) {
                    assert!(moved, "{label}: the speck is not felt");
                }

                // The JPEG: the reach widened to whole 16 × 16 blocks may move;
                // everywhere else within 2 levels; inside, not past the bound.
                let (bx, by) = (blocks(xs.clone(), ow), blocks(ys.clone(), oh));
                for y in 0..oh {
                    for x in 0..ow {
                        for c in 0..3 {
                            let i = (y * ow + x) * 3 + c;
                            let (a, b) = (jpeg_with[i], jpeg_without[i]);
                            if bx.contains(&x) && by.contains(&y) {
                                assert!(
                                    u32::from(a) <= bound8(hi) && u32::from(a) >= bound8(lo),
                                    "{label}: JPEG ({x}, {y}) is {a}"
                                );
                            } else {
                                assert!(a.abs_diff(b) <= 2, "{label}: JPEG ({x}, {y}): {a} vs {b}");
                            }
                        }
                    }
                }

                // The stored preview (a quarter size): the reach, then within 2.
                let (pw, ph) = ((W / 4) as usize, (H / 4) as usize);
                let (px, py) = (
                    blocks(reach(pw, W as usize, speck_at.0), pw),
                    blocks(reach(ph, H as usize, speck_at.1), ph),
                );
                for y in 0..ph {
                    for x in 0..pw {
                        for c in 0..3 {
                            let i = (y * pw + x) * 3 + c;
                            let (a, b) = (preview_with[i], preview_without[i]);
                            if px.contains(&x) && py.contains(&y) {
                                assert!(
                                    u32::from(a) <= bound8(hi) && u32::from(a) >= bound8(lo),
                                    "{label}: preview ({x}, {y}) is {a}"
                                );
                            } else {
                                assert!(
                                    a.abs_diff(b) <= 2,
                                    "{label}: preview ({x}, {y}): {a} vs {b}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

/// A speck on a trim's edge, and one a pixel inside it, stays within the
/// speck bound in the 16-bit export and the stored preview; one just
/// outside the trim changes nothing at all (S3-P8, IH2-S11): resizing
/// never reaches past the kept part.
#[test]
fn a_speck_on_a_trim_edge_stays_bounded() {
    const W: u32 = 128;
    const H: u32 = 96;
    let trim = Trim {
        x0: 20,
        y0: 16,
        x1: 100,
        y1: 80,
    };
    let (mid_x, mid_y) = ((trim.x0 + trim.x1) / 2, (trim.y0 + trim.y1) / 2);
    // On each edge, one pixel inside it, and one just outside it.
    let on_and_in = [
        (trim.x0, mid_y),
        (trim.x0 + 1, mid_y),
        (trim.x1 - 1, mid_y),
        (trim.x1 - 2, mid_y),
        (mid_x, trim.y0),
        (mid_x, trim.y0 + 1),
        (mid_x, trim.y1 - 1),
        (mid_x, trim.y1 - 2),
    ];
    let outside = [
        (trim.x0 - 1, mid_y),
        (trim.x1, mid_y),
        (mid_x, trim.y0 - 1),
        (mid_x, trim.y1),
    ];
    let dir = tempfile::tempdir().unwrap();
    for background in [6554u16, 65535] {
        for exposure in [-3.0f32, 0.0, 3.0] {
            for with_tone in [false, true] {
                let mut doc = converted(exposure);
                doc.geometry.trim = Some(trim);
                if with_tone {
                    doc.tone = colour_tone();
                }
                let scale = f64::from(exposure).exp2();
                let (lo, hi) = if with_tone {
                    (-0.07, 1.07)
                } else {
                    (-0.15 * scale, 2.1 * scale)
                };
                let bound16 = |v: f64| (encode_f64(v).clamp(0.0, 1.0) * 65535.0).round() as u32;
                let bound8 = |v: f64| (encode_f64(v).clamp(0.0, 1.0) * 255.0).round() as u32;
                let label = format!("background {background} exposure {exposure} tone {with_tone}");
                let make = |speck: Option<(u32, u32)>, name: &str| {
                    let scan = scan_with(W, H, |x, y| {
                        [if Some((x, y)) == speck { 0 } else { background }; 3]
                    });
                    let r = Renderer::new(scan.clone(), cache());
                    let tiff = dir
                        .path()
                        .join(format!("{label}-{name}.tif").replace(' ', "_"));
                    // The kept part is 80 × 64: half size is 40 × 32.
                    export_to(
                        &r,
                        &scan,
                        &doc,
                        &export_spec(TIFF16, ExportSize::LongEdgePx(40)),
                        &tiff,
                    );
                    let Samples::U16(tiff) = read_tiff(&tiff) else {
                        panic!("not 16-bit")
                    };
                    let develop = Develop::build(&doc, 3);
                    let (pw, ph, preview) = render_preview(
                        &scan.level0,
                        LevelAt::of_level0(&scan.level0),
                        &srgb(),
                        &doc,
                        &develop,
                        20,
                    )
                    .unwrap();
                    assert_eq!((pw, ph), (20, 16), "{label}");
                    (tiff, preview)
                };
                let (tiff_clean, preview_clean) = make(None, "clean");
                assert_eq!(tiff_clean.len(), 40 * 32 * 3, "{label}");
                for (i, &at) in on_and_in.iter().enumerate() {
                    let (tiff, preview) = make(Some(at), &format!("on{i}"));
                    for (i, &v) in tiff.iter().enumerate() {
                        assert!(
                            u32::from(v) <= bound16(hi) && u32::from(v) >= bound16(lo),
                            "{label}: speck at {at:?}: TIFF value {i} is {v}"
                        );
                    }
                    for (i, &v) in preview.iter().enumerate() {
                        assert!(
                            u32::from(v) <= bound8(hi) && u32::from(v) >= bound8(lo),
                            "{label}: speck at {at:?}: preview value {i} is {v}"
                        );
                    }
                }
                for (i, &at) in outside.iter().enumerate() {
                    let (tiff, preview) = make(Some(at), &format!("out{i}"));
                    assert_eq!(tiff, tiff_clean, "{label}: speck at {at:?}: TIFF");
                    assert_eq!(preview, preview_clean, "{label}: speck at {at:?}: preview");
                }
            }
        }
    }
}

// ------------------------------------------------ the graphs, eyedroppers

/// Bins of one channel of interleaved three-channel values, worked here
/// with `plain_bin` (not by the histogram's own counting).
fn bins_of(values: &[f32]) -> [[u32; 256]; 3] {
    let mut bins = [[0u32; 256]; 3];
    for px in values.as_chunks::<3>().0 {
        for c in 0..3 {
            bins[c][plain_bin(px[c])] += 1;
        }
    }
    bins
}

/// On a converted raw negative, the Levels graph is the histogram of the
/// converted, balanced values and the Curves graph that of
/// `apply_with_curves_input`'s product, not of the negative (A2, S3-P3).
#[test]
fn the_levels_and_curves_graphs_count_the_positive() {
    let scan = scan_of(300, 200, Depth::U16, None).level0_only();
    let r = Renderer::new(scan, cache());
    let mut balance_only = Tone::default();
    balance_only.balance.temperature = 30.0;
    balance_only.balance.tint = -15.0;
    let mut levels_only = Tone::default();
    levels_only.levels.master.in_black = 0.05;
    levels_only.levels.master.gamma = 1.4;
    for (name, tone) in [
        ("no tone", Tone::default()),
        ("balance only", balance_only),
        ("levels only", levels_only),
        ("everything", colour_tone()),
    ] {
        let doc = EditDoc {
            tone: tone.clone(),
            ..converted(0.5)
        };
        let id = TileId {
            level: 0,
            tx: 0,
            ty: 0,
        };
        // The scanner's values, and their conversion worked here from the
        // plan alone.
        let cached = r.working_tile(&doc, id).unwrap();
        let plan = ConversionPlan::new(doc.conversion.as_ref().unwrap(), 3).unwrap();
        let mut converted_values = vec![0.0f32; cached.len()];
        plan.apply(&cached, &mut converted_values);
        let gains = tone.gains_before_levels(3);
        let balanced: Vec<f32> = converted_values
            .iter()
            .zip(gains.iter().cycle())
            .map(|(&v, &g)| v * g)
            .collect();
        let want_levels = bins_of(&balanced);
        // Curves' input: the stage's product after balance and Levels.
        let want_curves = match ToneStage::new(&tone, 3) {
            Some(stage) => {
                let mut out = vec![0.0f32; cached.len()];
                let mut mid = vec![0.0f32; cached.len()];
                stage.apply_with_curves_input(&converted_values, &mut out, &mut mid);
                bins_of(&mid)
            }
            None => bins_of(&converted_values),
        };

        let got = r.histograms(&doc, 0).unwrap();
        let pixels = 300 * 200;
        assert_eq!(got.levels_input.pixels, pixels, "{name}");
        assert_eq!(got.curves_input.pixels, pixels, "{name}");
        assert_eq!(
            [
                got.levels_input.red,
                got.levels_input.green,
                got.levels_input.blue
            ],
            want_levels,
            "{name}: Levels graph"
        );
        assert_eq!(
            [
                got.curves_input.red,
                got.curves_input.green,
                got.curves_input.blue
            ],
            want_curves,
            "{name}: Curves graph"
        );
        // Not the negative's: the scanner's own values bin differently.
        let negative = bins_of(&cached);
        assert!(
            negative != want_levels,
            "{name}: the converted picture bins like the negative"
        );
    }
}

/// The mean of the converted pixels of the 25 at `(x, y)` radius 2, and the
/// mean of the scanner values, worked by hand from the plan.
fn patch_means(scan: &Scan, conv: &Conversion, (cx, cy): (u32, u32)) -> ([f32; 3], [f32; 3]) {
    let plan = ConversionPlan::new(conv, 3).unwrap();
    let Samples::U16(samples) = &scan.level0.samples else {
        panic!("not 16-bit")
    };
    let w = scan.level0.width as usize;
    let (mut raw, mut positive) = ([0.0f64; 3], [0.0f64; 3]);
    for y in cy - 2..=cy + 2 {
        for x in cx - 2..=cx + 2 {
            let at = (y as usize * w + x as usize) * 3;
            let px: Vec<f32> = samples[at..at + 3].iter().map(|&k| grid_of(k)).collect();
            let mut out = [0.0f32; 3];
            plan.apply(&px, &mut out);
            for c in 0..3 {
                raw[c] += f64::from(px[c]);
                positive[c] += f64::from(out[c]);
            }
        }
    }
    (
        raw.map(|v| (v / 25.0) as f32),
        positive.map(|v| (v / 25.0) as f32),
    )
}

fn grid_of(k: u16) -> f32 {
    f32::from(k) / 65535.0
}

/// A tone eyedropper averages the converted pixels, not the scanner's
/// (the reviewer's 5 × 5 patch: 12 pixels at 52056, 13 at 655, where the
/// average of the negative converts to 0.0115 and the average of the
/// positive is 0.520). The base eyedropper's own product is the mean of
/// the scanner values (S3-P3).
#[test]
fn a_tone_eyedropper_averages_the_positive() {
    const CODES: ([u16; 3], [u16; 3]) = ([52056, 46850, 41645], [655, 590, 524]);
    // A 5 × 5 patch centred on each of these (source pixels), on 30000.
    let centres = [(200u32, 100u32), (511, 100), (200, 250)];
    let scan = scan_with(700, 300, |x, y| {
        for (cx, cy) in centres {
            if x.abs_diff(cx) <= 2 && y.abs_diff(cy) <= 2 {
                let k = ((y + 2 - cy) * 5 + (x + 2 - cx)) as usize;
                return if k % 2 == 1 { CODES.0 } else { CODES.1 };
            }
        }
        [30000; 3]
    });
    let r = Renderer::new(scan.clone(), cache());
    let encode3 = |v: [f32; 3]| v.map(|x| encode_f64(f64::from(x)));

    for (what, centre, turns, exposure) in [
        ("middle", (200u32, 100u32), 0u8, 0.0f32),
        ("tile edge", (511, 100), 0, 0.0),
        ("turned", (200, 250), 1, 0.0),
        ("after a conversion change", (200, 100), 0, 1.5),
    ] {
        let mut doc = converted(exposure);
        doc.geometry.quarter_turns = turns;
        // The sample point in output coordinates: a quarter turn clockwise
        // takes source (sx, sy) to (last_row - sy, sx).
        let (ox, oy) = match turns {
            0 => centre,
            _ => (299 - centre.1, centre.0),
        };
        let conv = doc.conversion.clone().unwrap();
        let (raw_mean, positive_mean) = patch_means(&scan, &conv, centre);
        let got = r.sample_both(&doc, 0, ox, oy, 2).unwrap();

        // The Levels sample's working mean is the mean of the 25 converted
        // pixels (no tone: what is seen is the pixel encoded).
        let want = encode3(positive_mean);
        for (c, (g, w)) in got.tone.levels_in_exact.iter().zip(want).enumerate() {
            assert!((g - w).abs() < 1e-6, "{what}: channel {c}: {g} vs {w}");
        }
        // The base sample's scanner mean is the mean of the 25 scanner values.
        for (c, (g, w)) in got.scanner.iter().zip(raw_mean).enumerate() {
            assert!((g - w).abs() < 1e-6, "{what}: scanner {c}");
        }
        // And that is not what converting the average would give.
        let plan = ConversionPlan::new(&conv, 3).unwrap();
        let of_the_mean = plan.trace(&raw_mean).out;
        assert!(
            (0..3).any(|c| (of_the_mean[c] - positive_mean[c]).abs() > 0.05),
            "{what}: the patch cannot tell the two means apart: {of_the_mean:?} vs {positive_mean:?}"
        );
        assert!(got.conversion.is_some(), "{what}");
    }
}

// ------------------------------------------- the negative view, more cases

fn level0_tile(r: &Renderer, doc: &EditDoc) -> Arc<[f32]> {
    r.working_tile(
        doc,
        TileId {
            level: 0,
            tx: 0,
            ty: 0,
        },
    )
    .unwrap()
}

/// A raw negative's embedded profile is ignored ON PURPOSE (plan A4, C12):
/// its scanner values are read as linear, whatever the file embeds. This
/// DEPARTS from stage 2, which honoured an embedded profile on a raw
/// negative. Ste's real HDRi RAW embeds none, so it is unaffected. The
/// conversion-off view of a scan with an embedded gamma Adobe RGB profile
/// is exactly the view of the same pixels with no profile.
#[test]
fn a_raw_negatives_embedded_profile_is_ignored_on_purpose() {
    let with_profile = scan_of(
        300,
        200,
        Depth::U16,
        Some(IccProfile::adobe_rgb().bytes().to_vec()),
    );
    let without = scan_of(300, 200, Depth::U16, None);
    let (a, b) = (
        Renderer::new(with_profile, cache()),
        Renderer::new(without, cache()),
    );
    let off = Conversion {
        on: false,
        ..Conversion::default()
    };
    for (conversion, tone) in [(None, Tone::default()), (Some(off), colour_tone())] {
        let doc = EditDoc {
            film: raw_negative(),
            conversion,
            tone,
            ..EditDoc::default()
        };
        let (ta, tb) = (level0_tile(&a, &doc), level0_tile(&b, &doc));
        assert!(ta == tb, "the embedded profile changed the cached values");
        let (da, db) = (a.develop(&doc), b.develop(&doc));
        let (mut oa, mut ob) = (vec![0.0f32; ta.len()], vec![0.0f32; tb.len()]);
        da.apply(&ta, &mut oa);
        db.apply(&tb, &mut ob);
        assert!(oa == ob, "the view differs");
        let id = TileId {
            level: 0,
            tx: 0,
            ty: 0,
        };
        assert_eq!(
            a.display_tile(&doc, id, &srgb()).unwrap().rgba,
            b.display_tile(&doc, id, &srgb()).unwrap().rgba
        );
    }
}

/// A grey (one-channel) raw negative with the conversion off or unset is
/// the negative as stage 2 showed it: one channel, the scanner's values
/// read as linear grey, no matrix.
#[test]
fn a_grey_raw_negative_with_the_conversion_off_is_as_before() {
    let dir = tempfile::tempdir().unwrap();
    let spec = PageSpec {
        strips: Strips::Rows(64),
        ..PageSpec::new(300, 200, Depth::U16, Chan::Gray)
    };
    let path = write_file(dir.path(), "grey.tif", &write_tiff(&[spec], Endian::Little));
    let scan = load(&path, &ScanMemory::new(64 * MIB), &Linearizer::identity()).unwrap();
    let r = Renderer::new(scan.clone(), cache());
    let Samples::U16(samples) = &scan.level0.samples else {
        panic!("16 bit")
    };
    let off = Conversion {
        on: false,
        ..Conversion::default()
    };
    for conversion in [None, Some(off)] {
        let negative = EditDoc {
            film: FilmSetup {
                scan_type: ScanType::RawNegative,
                film: FilmKind::BwNegative,
                ..FilmSetup::default()
            },
            conversion,
            ..EditDoc::default()
        };
        let develop = r.develop(&negative);
        assert!(!develop.has_conversion() && develop.is_identity());
        assert_eq!(develop.out_channels(), 1);
        let tile = level0_tile(&r, &negative);
        // The scanner's values on the grid, and the develop gives them back.
        assert_eq!(tile.len(), samples.len());
        for (x, &k) in tile.iter().zip(samples.iter()) {
            assert_eq!(x.to_bits(), grid_of(k).to_bits());
        }
        let mut out = vec![0.0f32; tile.len()];
        develop.apply(&tile, &mut out);
        assert!(out == tile.to_vec());
        // The screen, as stage 2's grey raw scan (read as linear grey).
        let stage_2 = EditDoc {
            film: FilmSetup {
                scan_type: ScanType::RawPositive,
                film: FilmKind::Slide,
                ..FilmSetup::default()
            },
            ..EditDoc::default()
        };
        let id = TileId {
            level: 0,
            tx: 0,
            ty: 0,
        };
        let a = r.display_tile(&negative, id, &srgb()).unwrap();
        let b = r.display_tile(&stage_2, id, &srgb()).unwrap();
        let worst = a
            .rgba
            .iter()
            .zip(&b.rgba)
            .map(|(x, y)| x.abs_diff(*y))
            .max()
            .unwrap();
        assert!(worst <= 1, "screen differs by {worst} levels");
    }
}

/// A develop says whether it was made for a raw negative (its input is the
/// scanner's own values): `Develop::build` and `Renderer::develop` set it
/// from the document, and `render_preview` checks it against its document.
/// (That an incomplete develop is not cached is not tested: a plan build
/// fails only by panic.)
#[test]
fn a_develop_says_whether_it_reads_scanner_values() {
    let doc = converted(0.0);
    assert!(Develop::build(&doc, 3).reads_scanner());
    assert!(!Develop::build(&EditDoc::default(), 3).reads_scanner());
    let scan = scan_of(300, 200, Depth::U16, None);
    let r = Renderer::new(scan, cache());
    assert!(r.develop(&doc).reads_scanner());
    assert!(!r.develop(&EditDoc::default()).reads_scanner());
}
