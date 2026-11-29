//! Scanner tiles and the one develop path (stage 3, Task 5, the engine):
//! what the cache holds for a raw negative, that a conversion drag and a
//! tone drag each rebuild only their own part, that a conversion plan is
//! built once however many threads want it, and that a raw negative with the
//! conversion off is the negative stage 2 showed.

#![allow(clippy::unwrap_used)]

mod common;

use common::{MIB, colour_tone, load, progress, write_file};
use pe_color::{Ch, IccProfile, ToWorking};
use pe_engine::{
    CacheKey, Conversion, Destination, Develop, EditDoc, ExportFormat, ExportSize, ExportSpec,
    FilmKind, FilmSetup, InputProfileChoice, Linearizer, Notice, OutputProfile, Renderer,
    SCANNER_LINEAR, Scan, ScanMemory, ScanType, TILE, TileCache, TileId, Tone, ToneStage, export,
    resolve_input_profile,
};
use pe_io::{Channels, Samples};
use pe_testkit::{Chan, Depth, Endian, PageSpec, Strips, write_tiff};
use rayon::prelude::*;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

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
        // The profile resolves, whatever it is, with the notice as before.
        let (_, notice) = resolve_input_profile(&scan.meta, Channels::Rgb, &doc).unwrap();
        assert_eq!(
            notice.is_some(),
            scan.meta.icc.is_none() && choice == InputProfileChoice::Auto
        );
        assert!(
            notice.is_none() || notice == Some(Notice::RawNegativeNotConverted),
            "the notice is the one it always was"
        );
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
/// finishes. A frozen app would fail by the deadline (A1).
#[test]
fn many_tiles_during_a_conversion_drag_on_a_small_pool() {
    let (done, finished) = mpsc::channel();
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
                });
            });
            drawn += ids.len();
        }
        let _ = done.send((drawn, r.stats().conversion_plans_built));
    });
    let (drawn, plans) = finished
        .recv_timeout(Duration::from_secs(30))
        .expect("every tile finished within 30 seconds (no deadlock)");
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
